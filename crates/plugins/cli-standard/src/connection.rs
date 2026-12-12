//! TCP 连接管理：connect / disconnect / reconnect 命令的公共逻辑。
//!
//! 服务器地址来自全局配置（`setg SERVER <addr>` / `setg PORT <port>`，
//! PORT 缺省 50051）。传输层使用 `net-frame`：自定义帧
//! （1 字节 type + u32 大端长度 + 内容），握手期明文交换 ECDH 公钥，
//! 之后所有帧由该 crate 内部用 AES-256-GCM 加解密——插件只递交明文
//! prost 字节，不接触密钥。

use crate::LIB;
use anyhow::{Context, Result, anyhow};
use net_frame::frame_type;
use net_frame::{SessionCipher, TcpFramed};
use prost::Message;
use safer_ffi::option::TaggedOption;
use safer_ffi::prelude::*;
use std::collections::{HashMap, VecDeque};
use std::mem::ManuallyDrop;
use std::net::TcpStream;
use std::sync::{Arc, LazyLock, Mutex};
use std::thread;

/// 经 coreapi 读取一个全局选项；未设置或调用失败返回 `None`。
fn read_global(key: &str) -> Option<safer_ffi::String> {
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

/// 当前活动连接（`None` = 未连接）。加密帧封装由 `net-frame` 持有。
pub static CONNECTION: LazyLock<Mutex<Option<TcpFramed>>> = LazyLock::new(|| Mutex::new(None));

/// 响应帧队列：后台读线程把非推送的 PACKET 帧入队，`send_request` 取出匹配。
pub static RESP_QUEUE: LazyLock<Mutex<VecDeque<protos::models::packet::Packet>>> =
    LazyLock::new(|| Mutex::new(VecDeque::new()));

/// 丢弃当前连接与残留响应队列：对端断开 / 写失败后调用，避免误报“已连接”、
/// 向死连接写帧，或上一条死连接的残留响应污染下次重连后的请求匹配。
fn drop_connection() {
    CONNECTION.lock().unwrap().take();
    RESP_QUEUE.lock().unwrap().clear();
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
    let raw = match read_global("SERVER") {
        Some(v) => v.to_string(),
        None => {
            return Err(anyhow!("{}", crate::tr("std.err.conn.server_not_set")));
        }
    };
    let (host, embedded_port) = split_host_port(&raw);
    let port = embedded_port
        .or_else(|| read_global("PORT").map(|v| v.to_string()))
        .unwrap_or_else(|| DEFAULT_PORT.to_string());
    Ok((host, port))
}

/// 建立到服务器的连接并完成握手。
pub fn connect_now() -> Result<()> {
    let lib = LIB.get().expect("`cli-core` not initialized");
    cli_core_macros::load_core_symbols!(lib, print_content);

    if CONNECTION.lock().unwrap().is_some() {
        print_content(&crate::tr("std.prompt.conn.already_connected").into());
        return Ok(());
    }

    let (server, port) = server_config()?;

    // 必须先用 `setg USERNAME` 设置用户名，否则不允许加入。
    let username = require_username()?;

    let addr = format!("{server}:{port}");
    let stream =
        TcpStream::connect(&addr).with_context(|| format!("Failed to connect to {addr}"))?;
    let mut framed = TcpFramed::new(stream);

    // 握手：ConnectRequest → ConnectResponse，携带用户名与 ECDH 临时公钥。
    let handshake = net_frame::Handshake::generate();
    let client_public = handshake.public_bytes();
    let mut sync_keys = HashMap::new();
    sync_keys.insert("username".to_string(), username);
    let req = protos::connect::ConnectRequest {
        sync_keys,
        system_info: Some(protos::models::system::SystemInfo {
            name: std::env::consts::OS.to_string(),
            arch: std::env::consts::ARCH.to_string(),
            bits: (std::mem::size_of::<usize>() * 8).to_string(),
            vers: "unknown".to_string(),
        }),
        prog_vers: env!("CARGO_PKG_VERSION").to_string(),
        ecdh_pubkey: client_public.to_vec(),
    };
    framed.write_frame(frame_type::CONNECT_REQUEST, &req.encode_to_vec())?;

    let (ty, resp_buf) = framed.read_frame()?;
    if ty != frame_type::CONNECT_RESPONSE {
        return Err(anyhow!("unexpected frame type {ty} during handshake"));
    }
    let resp = protos::connect::ConnectResponse::decode(&resp_buf[..])
        .context("Failed to decode ConnectResponse")?;
    let status_str = match resp.status {
        1 => "success",
        2 => "version not compatible",
        100 => "error",
        _ => "unknown",
    };
    print_content(&format!("Connect: {status_str} {}.", resp.message.unwrap_or_default()).into());
    if resp.status != 1 {
        return Err(anyhow!("server rejected the connection"));
    }

    // 用服务端公钥收敛会话密钥：读用 s→c，写用 c→s，之后所有帧自动 AES-256-GCM 加密。
    let server_public = resp.ecdh_pubkey;
    if server_public.len() != net_frame::PUBLIC_KEY_LEN {
        return Err(anyhow!(
            "server returned no valid ECDH public key ({} bytes, expected {})",
            server_public.len(),
            net_frame::PUBLIC_KEY_LEN
        ));
    }
    let shared = handshake.shared_secret(&server_public).context("ECDH key agreement failed")?;
    let keys = net_frame::derive_session_keys(&shared, &client_public, &server_public)
        .context("Failed to derive session keys")?;
    framed.install_ciphers(
        Arc::new(SessionCipher::new(&keys.server_to_client)),
        Arc::new(SessionCipher::new(&keys.client_to_server)),
    );

    // 常驻后台读线程：持续读帧，推送帧旁路收集，其余响应入队供 send_request 取用。
    let mut reader = framed.try_clone().context("Failed to clone framed connection for reader")?;
    thread::spawn(move || {
        loop {
            match reader.read_frame() {
                Ok((ft, buf)) => {
                    if ft != frame_type::PACKET {
                        // 非 PACKET 帧（如 DisconnectResponse）由主流程处理/忽略。
                        continue;
                    }
                    if let Ok(p) = protos::models::packet::Packet::decode(&buf[..]) {
                        if p.channel == "notification_push" {
                            collect_push(&p);
                        } else {
                            RESP_QUEUE.lock().unwrap().push_back(p);
                        }
                    }
                }
                Err(e) => {
                    eprintln!("[cli-standard] reader error: {e}");
                    // 对端断开/读出错：清掉存储的连接与残留响应，避免后续误报“已连接”并向死连接写帧。
                    drop_connection();
                    break;
                }
            }
        }
    });

    // 清掉上一条连接遗留的响应帧，避免旧 seq 帧混入新会话的匹配。
    RESP_QUEUE.lock().unwrap().clear();
    *CONNECTION.lock().unwrap() = Some(framed);
    crate::local::append_log_at(
        crate::local::LogLevel::Info,
        &format!("[{}] connected to {addr}", crate::local::now_secs()),
    );
    print_content(&crate::tr("std.prompt.conn.connected").replace("{addr}", &addr).into());
    Ok(())
}

/// 断开当前连接：发送 DisconnectRequest，收到响应后关闭。
pub fn disconnect_now() -> Result<()> {
    let lib = LIB.get().expect("`cli-core` not initialized");
    cli_core_macros::load_core_symbols!(lib, print_content);

    let mut guard = CONNECTION.lock().unwrap();
    match guard.take() {
        Some(mut framed) => {
            crate::local::append_log_at(
                crate::local::LogLevel::Info,
                &format!("[{}] disconnected", crate::local::now_secs()),
            );
            let req = protos::connection::session::DisconnectRequest {};
            let _ = framed.write_frame(frame_type::DISCONNECT_REQUEST, &req.encode_to_vec());
            // 读线程收到 DisconnectResponse 后读到 EOF 自然退出；
            // 这里稍等让响应帧有机会到达，再关闭连接。
            std::thread::sleep(std::time::Duration::from_millis(100));
            print_content(&crate::tr("std.prompt.conn.disconnected").into());
            Ok(())
        }
        None => {
            print_content(&crate::tr("std.prompt.conn.not_connected").into());
            Ok(())
        }
    }
}

/// 递增序号，用于请求-响应关联。
static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// 读取全局 `USERNAME`；未设置时返回错误（不允许加入）。
fn require_username() -> Result<String> {
    match read_global("USERNAME") {
        Some(v) => {
            let name = v.to_string();
            if name.trim().is_empty() {
                Err(anyhow!("{}", crate::tr("std.err.conn.username_empty")))
            } else {
                Ok(name)
            }
        }
        None => Err(anyhow!("{}", crate::tr("std.err.conn.username_not_set"))),
    }
}

/// 通过 Packet 信封向服务器发送一个 RPC 请求并等待响应。
///
/// - `channel`：路由键（如 `send_message`、`create_freq`）；
/// - `payload`：请求 proto 的编码字节；
/// - 返回：响应 proto 的编码字节。
pub fn send_request(channel: &str, payload: &[u8]) -> Result<Vec<u8>> {
    let mut guard = CONNECTION.lock().unwrap();
    let framed =
        guard.as_mut().ok_or_else(|| anyhow!("{}", crate::tr("std.err.conn.not_connected")))?;
    // 未设置 USERNAME 不允许参与任何云端操作（加入约束）。
    let user = require_username()?;

    let req = protos::models::packet::Packet {
        channel: channel.to_string(),
        sender: user,
        payload: base64::Engine::encode(&base64::engine::general_purpose::STANDARD, payload),
        timestamp: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0),
        seq: SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
    };
    if let Err(e) = framed.write_frame(frame_type::PACKET, &req.encode_to_vec()) {
        drop(guard);
        // 写失败通常意味着对端已断开：清掉死连接与残留队列，下次可重新 `connect`。
        drop_connection();
        return Err(e.into());
    }
    drop(guard); // 读由后台线程负责，释放连接锁避免与读线程无关的等待。

    // 等待匹配 seq 的响应帧（推送帧已由读线程旁路）。
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    loop {
        if std::time::Instant::now() > deadline {
            return Err(anyhow!("timeout waiting for response to `{channel}`"));
        }
        // 读线程已判定对端断开并清掉连接：不再干等超时，立即报错走重连。
        if CONNECTION.lock().unwrap().is_none() {
            RESP_QUEUE.lock().unwrap().clear();
            return Err(anyhow!(
                "connection closed by the server while waiting for response to `{channel}`"
            ));
        }
        let resp = {
            let mut q = RESP_QUEUE.lock().unwrap();
            q.pop_front()
        };
        if let Some(resp) = resp {
            if resp.seq == req.seq {
                if !resp.payload.is_empty() {
                    let bytes = base64::Engine::decode(
                        &base64::engine::general_purpose::STANDARD,
                        &resp.payload,
                    )
                    .context("Failed to base64-decode response payload")?;
                    return Ok(bytes);
                }
                return Ok(Vec::new());
            }
            // seq 不匹配（理论顺序队列不应出现）：丢弃继续等。
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

/// 解析并暂存一条服务端推送帧（notification_push 信封 → NotificationMessage）。
fn collect_push(frame: &protos::models::packet::Packet) {
    let Ok(bytes) =
        base64::Engine::decode(&base64::engine::general_purpose::STANDARD, &frame.payload)
    else {
        return;
    };
    let Ok(msg) = protos::frequency::notification::NotificationMessage::decode(&bytes[..]) else {
        return;
    };
    // 服务端通知格式为 `[kind:freq] ...`，这里保留 kind、去掉 `0.5] ` 前缀。
    let text = msg.text.split_once(']').map(|(_, rest)| rest.trim()).unwrap_or(msg.text.as_str());
    let display = format!("!! [{}] {}", msg.kind, text);
    // QUIET on/true/1/yes 时静音：推送到达即判定，不入队不显示。
    if LIB.get().is_some() {
        if let Some(v) = read_global("QUIET") {
            let q = v.to_string().to_lowercase();
            if matches!(q.as_str(), "on" | "true" | "1" | "yes") {
                return;
            }
        }
    }
    // `log verbose` 及以上把收到的通知追加到日志文件。
    let ts = crate::local::now_secs();
    crate::local::append_log_at(crate::local::LogLevel::Verbose, &format!("[{ts}] push {display}"));
    // 写入宿主单实例队列（经 LIB 调 cli_core 的 tc_cli_push_enqueue）。
    if let Some(lib) = LIB.get() {
        type EnqueueFn = extern "C" fn(&safer_ffi::String);
        if let Ok(enqueue) = unsafe { lib.get::<EnqueueFn>(b"tc_cli_push_enqueue") } {
            let text: safer_ffi::String = display.into();
            enqueue(&text);
        }
    }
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

    #[test]
    fn drop_connection_clears_stale_state() {
        use super::{CONNECTION, RESP_QUEUE, drop_connection};
        // 塞一条上一条死连接遗留的响应帧。
        RESP_QUEUE.lock().unwrap().push_back(protos::models::packet::Packet {
            channel: "stale".to_string(),
            sender: "x".to_string(),
            payload: String::new(),
            timestamp: 0,
            seq: 1,
        });
        drop_connection();
        assert!(CONNECTION.lock().unwrap().is_none());
        assert!(RESP_QUEUE.lock().unwrap().is_empty());
    }
}
