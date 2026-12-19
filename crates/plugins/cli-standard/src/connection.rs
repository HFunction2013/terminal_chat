//! 连接门面：把命令层对网络的调用转交 cli-core 的网络原语。
//!
//! 传输层（TCP、帧编码、ECDH 握手、AES-256-GCM 会话密钥）已下沉到 cli-core：
//! 插件只递交明文 prost 字节的 base64 文本，不持有 socket、不接触密钥。
//! 本模块保留 i18n 提示、`SERVER`/`PORT` 解析与超时/错误包装，命令层无需感知
//! 调用形态变化。

use crate::LIB;
use anyhow::{Context, Result, anyhow};
use base64::Engine as _;
use base64::engine::general_purpose;
use safer_ffi::option::TaggedOption;
use safer_ffi::prelude::*;
use std::mem::ManuallyDrop;

/// 经 coreapi 读取一个全局选项；未设置或调用失败返回 `None`。
pub(crate) fn read_global(key: &str) -> Option<safer_ffi::String> {
    let lib = LIB.get().expect("`cli-core` not initialized");
    cli_core_macros::load_core_symbols!(lib, get_global_option);
    let mut buf: ManuallyDrop<TaggedOption<safer_ffi::String>> =
        ManuallyDrop::new(TaggedOption::None);
    let _res = get_global_option(&key.into(), Out::from(&mut buf));
    match ManuallyDrop::into_inner(buf) {
        TaggedOption::Some(v) => Some(v),
        TaggedOption::None => None,
    }
}

const DEFAULT_PORT: &str = "50051";

/// 把 `host:port` 拆成 `(host, 可选 port)`；末段非纯数字时整串视为 host。
pub(crate) fn split_host_port(input: &str) -> (String, Option<String>) {
    let input = input.trim();
    match input.rfind(':') {
        Some(i) => {
            let host = &input[..i];
            let port = &input[i + 1..];
            if !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) {
                return (host.to_string(), Some(port.to_string()));
            }
            (input.to_string(), None)
        }
        None => (input.to_string(), None),
    }
}

/// 读取 SERVER / PORT 全局配置（PORT 缺省 50051）。
/// SERVER 内嵌的 `:port` 优先于全局 PORT，避免 host 带端口再拼一次端口。
fn server_config() -> Result<(String, String)> {
    let raw = read_global("SERVER")
        .ok_or_else(|| anyhow!("{}", crate::tr("std.err.conn.server_not_set")))?;
    let (host, embedded_port) = split_host_port(&raw.to_string());
    let port = embedded_port
        .or_else(|| read_global("PORT").map(|v| v.to_string()))
        .unwrap_or_else(|| DEFAULT_PORT.to_string());
    Ok((host, port))
}

/// 当前是否已连接（宿主与插件层共用，经 core 原语查询）。
pub fn is_connected() -> bool {
    let Some(lib) = LIB.get() else { return false };
    cli_core_macros::load_core_symbols!(lib, server_connected);
    let mut active: i32 = 0;
    let _ = server_connected(Out::from(&mut active));
    active == 1
}

/// 建立到服务器的连接并完成握手；提示文案由插件本地化。
pub fn connect_now() -> Result<()> {
    let lib = LIB.get().expect("`cli-core` not initialized");
    cli_core_macros::load_core_symbols!(lib, print_content, server_connect);

    let res = server_connect();
    match res.code {
        0 => {
            let addr = match server_config() {
                Ok((host, port)) => format!("{host}:{port}"),
                Err(_) => "?".to_string(),
            };
            print_content(&crate::tr("std.prompt.conn.connected").replace("{addr}", &addr).into());
            Ok(())
        }
        1 => {
            print_content(&crate::tr("std.prompt.conn.already_connected").into());
            Ok(())
        }
        _ => Err(anyhow!("{}", res.message.to_string())),
    }
}

/// 断开当前连接：由 core 发 DisconnectRequest 并关闭。
pub fn disconnect_now() -> Result<()> {
    let lib = LIB.get().expect("`cli-core` not initialized");
    cli_core_macros::load_core_symbols!(lib, print_content, server_disconnect);

    let res = server_disconnect();
    match res.code {
        0 => {
            print_content(&crate::tr("std.prompt.conn.disconnected").into());
            Ok(())
        }
        1 => {
            print_content(&crate::tr("std.prompt.conn.not_connected").into());
            Ok(())
        }
        _ => Err(anyhow!("{}", res.message.to_string())),
    }
}

/// 通过 Packet 信封向服务器发送一个 RPC 请求并等待响应（core 负责编解码与加密）。
pub fn send_request(channel: &str, payload: &[u8]) -> Result<Vec<u8>> {
    let lib = LIB.get().expect("`cli-core` not initialized");
    cli_core_macros::load_core_symbols!(lib, server_request);

    let payload_b64 = general_purpose::STANDARD.encode(payload);
    let mut out: ManuallyDrop<safer_ffi::String> =
        ManuallyDrop::new(safer_ffi::String::from(String::new()));
    let res = server_request(&channel.into(), &payload_b64.into(), Out::from(&mut out));
    if res.code != 0 {
        return Err(anyhow!("{}", res.message.to_string()));
    }
    let encoded = ManuallyDrop::into_inner(out).to_string();
    if encoded.is_empty() {
        return Ok(Vec::new());
    }
    general_purpose::STANDARD
        .decode(encoded)
        .context("core returned a response that is not valid base64")
}

/// 取走并清空推送队列（宿主单实例），由 cli 主程序后台线程经 FFI 调用。
pub fn take_pushes() -> Vec<String> {
    let Some(lib) = LIB.get() else { return Vec::new() };
    type DrainFn = unsafe extern "C" fn() -> safer_ffi::Vec<safer_ffi::String>;
    match unsafe { lib.get::<DrainFn>(b"tc_cli_push_drain") } {
        Ok(drain) => {
            let items: Vec<safer_ffi::String> = unsafe { drain() }.into();
            items.into_iter().map(|s| s.to_string()).collect()
        }
        Err(_) => Vec::new(),
    }
}

/// 发送 RPC 请求并解码响应（类型安全的便捷封装）。
pub fn rpc<T: prost::Message + Default, R: prost::Message + Default>(
    channel: &str,
    req: &T,
) -> Result<R> {
    let bytes = send_request(channel, &req.encode_to_vec())?;
    if bytes.is_empty() {
        return Err(anyhow!("server returned an empty response for `{channel}`"));
    }
    R::decode(&bytes[..]).context(format!("Failed to decode response for `{channel}`"))
}

#[cfg(test)]
mod tests {
    use super::split_host_port;

    #[test]
    fn splits_numeric_port_from_host() {
        assert_eq!(
            split_host_port("127.0.0.1:50051"),
            ("127.0.0.1".to_string(), Some("50051".to_string()))
        );
        assert_eq!(
            split_host_port("example.com:8080"),
            ("example.com".to_string(), Some("8080".to_string()))
        );
    }

    #[test]
    fn keeps_plain_host_untouched() {
        assert_eq!(split_host_port("127.0.0.1"), ("127.0.0.1".to_string(), None));
        // 末段非数字：不视为端口。
        assert_eq!(split_host_port("host:http"), ("host:http".to_string(), None));
    }
}
