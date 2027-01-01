//! 客户端网络原语：连接、握手、请求-响应与推送订阅。
//!
//! 传输细节（TCP、帧编码、ECDH 握手、AES-256-GCM 会话密钥）全部留在 core，
//! 插件只递交明文 prost 字节的 base64 文本，从不接触 socket 或密钥。
//!
//! 服务器地址与身份来自全局选项：`SERVER`（可含 `:port`）、`PORT`（缺省
//! 50051）、`USERNAME`（未设置时拒绝任何云端操作）、可选的 `SERVER_PASSWORD`。
//!
//! 推送帧（`channel == "notification_push"`）由后台读线程旁路解析成一行文本后
//! 写入 core 的推送队列；其余响应帧按 seq 与 [`server_request`] 匹配。

use ::safer_ffi::prelude::*;
use base64::Engine as _;
use base64::engine::general_purpose;
use cli_core_types::Result;
use hook_macro::register_hook;
use net_frame::frame_type;
use net_frame::{SessionCipher, TcpFramed};
use prost::Message;
use std::collections::VecDeque;
use std::net::TcpStream;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const DEFAULT_PORT: &str = "50051";
/// 单次请求等待响应的上限。
const RESPONSE_TIMEOUT: Duration = Duration::from_secs(60);

/// 当前活动连接（`None` = 未连接）。加密帧封装由 `net-frame` 持有。
static CONNECTION: LazyLock<Mutex<Option<TcpFramed>>> = LazyLock::new(|| Mutex::new(None));

/// 响应帧队列：后台读线程把非推送的 PACKET 帧入队，请求方按 seq 取用。
static RESP_QUEUE: LazyLock<Mutex<VecDeque<protos::models::packet::Packet>>> =
    LazyLock::new(|| Mutex::new(VecDeque::new()));

/// 递增序号，用于请求-响应关联。
static SEQ: AtomicU64 = AtomicU64::new(1);

/// Friendly text announced by the server just before it closes the connection
/// (a `SERVER_SHUTDOWN` frame). Kept until the next successful connect so
/// follow-up errors can point at the real reason instead of a generic
/// "connection closed" message.
static SHUTDOWN_NOTICE: LazyLock<Mutex<Option<String>>> = LazyLock::new(|| Mutex::new(None));

/// Text to show for a `SERVER_SHUTDOWN` payload: the server's own message when
/// present, otherwise the caller-provided localized fallback.
fn shutdown_notice_text(payload: &[u8], fallback: &str) -> String {
    if let Ok(resp) = protos::connection::session::DisconnectResponse::decode(payload) {
        let msg = resp.message.trim();
        if !msg.is_empty() {
            return msg.to_string();
        }
    }
    fallback.to_string()
}

/// Record the shutdown notice and surface it in the output queue. Returns the
/// notice text that was recorded.
fn record_server_shutdown(payload: &[u8]) -> String {
    let fallback = crate::i18n::translate("std.prompt.conn.server_shutdown");
    let text = shutdown_notice_text(payload, &fallback);
    *SHUTDOWN_NOTICE.lock().unwrap() = Some(text.clone());
    crate::notifications::push_static(&format!("[system] {text}"));
    text
}

/// Error message for a request that lost its connection: the shutdown notice
/// when one was received, otherwise the generic closed-connection text.
fn connection_closed_message(channel: &str) -> String {
    if let Some(notice) = SHUTDOWN_NOTICE.lock().unwrap().clone() {
        return notice;
    }
    format!("connection closed while waiting for response to `{channel}`")
}

/// 丢弃当前连接与残留响应队列：对端断开 / 写失败后调用。
fn drop_connection() {
    CONNECTION.lock().unwrap().take();
    RESP_QUEUE.lock().unwrap().clear();
}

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
fn server_config() -> std::result::Result<(String, String), String> {
    let raw = crate::global_settings::raw_option("SERVER")
        .ok_or_else(|| "server not configured; run `setg SERVER <host>`".to_string())?;
    let (host, embedded_port) = split_host_port(&raw);
    let port = embedded_port
        .or_else(|| crate::global_settings::raw_option("PORT"))
        .unwrap_or_else(|| DEFAULT_PORT.to_string());
    Ok((host, port))
}

/// 读取全局 `USERNAME`；未设置或为空时返回错误（不允许加入）。
fn require_username() -> std::result::Result<String, String> {
    match crate::global_settings::raw_option("USERNAME") {
        Some(name) if !name.trim().is_empty() => Ok(name),
        Some(_) => Err("USERNAME is empty; run `setg USERNAME <name>`".to_string()),
        None => Err("USERNAME not set; run `setg USERNAME <name>`".to_string()),
    }
}

/// `VERIFY_SERVER_CERTIFICATE`: absent or off/false/0 disables verification.
fn verify_server_certificate_enabled() -> std::result::Result<bool, String> {
    let Some(raw) = crate::global_settings::raw_option("VERIFY_SERVER_CERTIFICATE") else {
        return Ok(false);
    };
    match raw.trim().to_ascii_lowercase().as_str() {
        "" | "off" | "no" | "false" | "0" => Ok(false),
        "on" | "yes" | "true" | "1" => Ok(true),
        other => Err(format!("invalid VERIFY_SERVER_CERTIFICATE value `{other}` (use on or off)")),
    }
}

/// Read the optional custom CA bundle for `VERIFY_SERVER_CERTIFICATE`.
fn trusted_ca_pem() -> std::result::Result<Option<String>, String> {
    let Some(path) = crate::global_settings::raw_option("SERVER_CA_CERTIFICATE") else {
        return Ok(None);
    };
    let path = path.trim();
    if path.is_empty() {
        return Ok(None);
    }
    std::fs::read_to_string(path)
        .map(Some)
        .map_err(|e| format!("failed to read SERVER_CA_CERTIFICATE `{path}`: {e}"))
}

fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// 建立连接并完成握手。code 0=成功，1=已连接，其它=失败（message 为原因）。
#[register_hook]
pub fn server_connect() -> Result {
    if CONNECTION.lock().unwrap().is_some() {
        return Result { code: 1, message: "already connected".into() };
    }
    match connect_inner() {
        Ok(()) => Result::success(),
        Err((code, message)) => Result { code, message: message.into() },
    }
}

/// 握手阶段读失败的说明。
///
/// 服务端在 `tcsrvinit.toml` 的 `[access]` 拒绝连接时不会走到握手，旧版服务端甚至
/// 只关连接，客户端看到的都是"读到 EOF"。这句话把用户指向真正的原因，而不是留一个
/// `failed to fill whole buffer`。
fn handshake_peer_closed(err: &anyhow::Error) -> bool {
    err.chain().filter_map(|cause| cause.downcast_ref::<std::io::Error>()).any(|io| {
        matches!(
            io.kind(),
            std::io::ErrorKind::UnexpectedEof
                | std::io::ErrorKind::ConnectionReset
                | std::io::ErrorKind::ConnectionAborted
                | std::io::ErrorKind::BrokenPipe
        )
    })
}

fn handshake_closed_message(addr: &str) -> String {
    format!(
        "{addr} closed the connection during the handshake; this address is probably not allowed by the server's access policy (tcsrvinit.toml [access])"
    )
}

fn handshake_read_failure(addr: &str, err: &anyhow::Error) -> String {
    if handshake_peer_closed(err) {
        handshake_closed_message(addr)
    } else {
        format!("handshake read failed: {err}")
    }
}

/// 握手阶段写失败的说明：对端提前关闭时与读失败给同一句可操作提示。
fn handshake_write_failure(addr: &str, err: &anyhow::Error) -> String {
    if handshake_peer_closed(err) {
        handshake_closed_message(addr)
    } else {
        format!("handshake write failed: {err}")
    }
}

/// 连接 + 握手 + 启动读线程；失败返回 (code, message)。
fn connect_inner() -> std::result::Result<(), (i32, String)> {
    let (server, port) = server_config().map_err(|m| (12, m))?;
    let username = require_username().map_err(|m| (12, m))?;
    let verify_certificate = verify_server_certificate_enabled().map_err(|m| (12, m))?;
    let addr = format!("{server}:{port}");

    let stream =
        TcpStream::connect(&addr).map_err(|e| (12, format!("failed to connect to {addr}: {e}")))?;
    let mut framed = TcpFramed::new(stream);

    // 握手：ConnectRequest → ConnectResponse，携带用户名与 ECDH 临时公钥。
    let handshake = net_frame::Handshake::generate();
    let client_public = handshake.public_bytes();
    let mut sync_keys = std::collections::HashMap::new();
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
    framed
        .write_frame(frame_type::CONNECT_REQUEST, &req.encode_to_vec())
        .map_err(|e| (12, handshake_write_failure(&addr, &e)))?;

    let (ty, resp_buf) =
        framed.read_frame().map_err(|e| (12, handshake_read_failure(&addr, &e)))?;
    if ty != frame_type::CONNECT_RESPONSE {
        return Err((12, format!("unexpected frame type {ty} during handshake")));
    }
    let resp = protos::connect::ConnectResponse::decode(&resp_buf[..])
        .map_err(|e| (12, format!("bad ConnectResponse: {e}")))?;
    if resp.status != protos::connect::ConnectStatus::ConnectSuccess as i32 {
        // 服务端的拒因（例如准入策略）已经可读，补上地址才知道是"哪台"服务端拒的。
        let reason = resp.message.unwrap_or_else(|| "server rejected the connection".to_string());
        return Err((13, format!("{addr}: {reason}")));
    }

    // 用服务端公钥收敛会话密钥：读用 s→c，写用 c→s，之后所有帧自动加密。
    let server_public = resp.ecdh_pubkey;
    if server_public.len() != net_frame::PUBLIC_KEY_LEN {
        return Err((
            12,
            format!(
                "server returned an invalid ECDH public key ({} bytes, expected {})",
                server_public.len(),
                net_frame::PUBLIC_KEY_LEN
            ),
        ));
    }
    if verify_certificate {
        let ca_pem = trusted_ca_pem().map_err(|m| (12, m))?;
        let host = server.trim_start_matches('[').trim_end_matches(']');
        let transcript = net_frame::cert::certificate_transcript(&client_public, &server_public);
        net_frame::cert::verify_server_identity(
            &resp.server_certificate,
            &resp.certificate_chain,
            &resp.handshake_signature,
            &transcript,
            host,
            ca_pem.as_deref(),
        )
        .map_err(|e| (12, format!("server certificate verification failed: {e}")))?;
    }
    let shared =
        handshake.shared_secret(&server_public).map_err(|e| (12, format!("ECDH failed: {e}")))?;
    let keys = net_frame::derive_session_keys(&shared, &client_public, &server_public)
        .map_err(|e| (12, format!("key derivation failed: {e}")))?;
    framed.install_ciphers(
        Arc::new(SessionCipher::new(&keys.server_to_client)),
        Arc::new(SessionCipher::new(&keys.client_to_server)),
    );

    // 服务端启用密码校验时，在加密会话内完成认证后才进入正常帧循环。
    if resp.password_required {
        let password = crate::global_settings::raw_option("SERVER_PASSWORD").unwrap_or_default();
        let auth = protos::connect::ConnectAuthRequest { password };
        framed
            .write_frame(frame_type::AUTH_REQUEST, &auth.encode_to_vec())
            .map_err(|e| (12, format!("handshake auth write failed: {e}")))?;
        let (auth_ty, auth_buf) =
            framed.read_frame().map_err(|e| (12, format!("handshake auth read failed: {e}")))?;
        if auth_ty != frame_type::AUTH_RESPONSE {
            return Err((12, format!("unexpected frame type {auth_ty} during handshake auth")));
        }
        let auth_resp = protos::connect::ConnectAuthResponse::decode(&auth_buf[..])
            .map_err(|e| (12, format!("bad ConnectAuthResponse: {e}")))?;
        if auth_resp.status != protos::connect::ConnectStatus::ConnectSuccess as i32 {
            let reason =
                auth_resp.message.unwrap_or_else(|| "server password is incorrect".to_string());
            return Err((13, format!("{addr}: {reason}")));
        }
    }

    // 常驻读线程：推送帧进推送队列，其余响应入队供请求匹配；出错即清连接。
    let mut reader = framed.try_clone().map_err(|e| (12, format!("clone failed: {e}")))?;
    thread::spawn(move || {
        loop {
            match reader.read_frame() {
                Ok((ft, buf)) => {
                    if ft == frame_type::SERVER_SHUTDOWN {
                        // The server announced its own shutdown: show the notice
                        // and drop the connection instead of a generic error.
                        record_server_shutdown(&buf);
                        drop_connection();
                        break;
                    }
                    if ft != frame_type::PACKET {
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
                Err(_) => {
                    drop_connection();
                    break;
                }
            }
        }
    });

    RESP_QUEUE.lock().unwrap().clear();
    SHUTDOWN_NOTICE.lock().unwrap().take();
    *CONNECTION.lock().unwrap() = Some(framed);
    Ok(())
}

/// 断开当前连接：发送 DisconnectRequest 后关闭。code 0=已断开，1=本就未连接。
#[register_hook]
pub fn server_disconnect() -> Result {
    let mut guard = CONNECTION.lock().unwrap();
    match guard.take() {
        Some(mut framed) => {
            let req = protos::connection::session::DisconnectRequest {};
            let _ = framed.write_frame(frame_type::DISCONNECT_REQUEST, &req.encode_to_vec());
            // 读线程读到 DisconnectResponse 后到 EOF 自然退出；稍等响应帧到达。
            thread::sleep(Duration::from_millis(100));
            RESP_QUEUE.lock().unwrap().clear();
            SHUTDOWN_NOTICE.lock().unwrap().take();
            Result::success()
        }
        None => Result { code: 1, message: "not connected".into() },
    }
}

/// 当前是否已连接（1=是，0=否）。
#[register_hook]
pub fn server_connected(out: Out<'_, i32>) -> Result {
    out.write(CONNECTION.lock().unwrap().is_some() as i32);
    Result::success()
}

/// 发送一次 RPC 并等待响应：`channel` 为路由键，`payload_b64` 为请求字节的
/// base64，出参为响应字节的 base64。插件只处理明文 proto，不接触传输层。
#[register_hook]
pub fn server_request(
    channel: &safer_ffi::String,
    payload_b64: &safer_ffi::String,
    out: Out<'_, safer_ffi::String>,
) -> Result {
    let channel = channel.to_string();
    let Ok(payload) = general_purpose::STANDARD.decode(payload_b64.to_string()) else {
        return Result { code: 20, message: "request payload is not valid base64".into() };
    };
    match send_request(&channel, &payload) {
        Ok(bytes) => {
            let encoded = general_purpose::STANDARD.encode(bytes);
            out.write(encoded.into());
            Result::success()
        }
        Err((code, message)) => Result { code, message: message.into() },
    }
}

/// 发送请求并等待匹配 seq 的响应帧；返回响应 payload 字节。
fn send_request(channel: &str, payload: &[u8]) -> std::result::Result<Vec<u8>, (i32, String)> {
    let mut guard = CONNECTION.lock().unwrap();
    let framed =
        guard.as_mut().ok_or_else(|| (21, "not connected; run `connect` first".to_string()))?;
    let user = require_username().map_err(|m| (21, m))?;

    let req = protos::models::packet::Packet {
        channel: channel.to_string(),
        sender: user,
        payload: general_purpose::STANDARD.encode(payload),
        timestamp: now_secs(),
        seq: SEQ.fetch_add(1, Ordering::Relaxed),
    };
    if let Err(e) = framed.write_frame(frame_type::PACKET, &req.encode_to_vec()) {
        drop(guard);
        drop_connection();
        if let Some(notice) = SHUTDOWN_NOTICE.lock().unwrap().clone() {
            return Err((22, notice));
        }
        return Err((22, format!("write failed: {e}")));
    }
    drop(guard);

    let deadline = Instant::now() + RESPONSE_TIMEOUT;
    loop {
        if Instant::now() > deadline {
            return Err((23, format!("timeout waiting for response to `{channel}`")));
        }
        if CONNECTION.lock().unwrap().is_none() {
            RESP_QUEUE.lock().unwrap().clear();
            return Err((24, connection_closed_message(channel)));
        }
        let resp = { RESP_QUEUE.lock().unwrap().pop_front() };
        if let Some(resp) = resp {
            if resp.seq != req.seq {
                continue;
            }
            if resp.payload.is_empty() {
                return Ok(Vec::new());
            }
            return general_purpose::STANDARD
                .decode(&resp.payload)
                .map_err(|e| (25, format!("response payload is not valid base64: {e}")));
        }
        thread::sleep(Duration::from_millis(20));
    }
}

/// 解析一条推送帧并写入 core 推送队列；`QUIET` 开启时静音。
fn collect_push(frame: &protos::models::packet::Packet) {
    let Ok(bytes) = general_purpose::STANDARD.decode(&frame.payload) else { return };
    let Ok(msg) = protos::frequency::notification::NotificationMessage::decode(&bytes[..]) else {
        return;
    };
    // 服务端通知格式为 `[kind:freq] ...`，这里保留 kind、去掉 `0.5] ` 前缀。
    let text = msg.text.split_once(']').map(|(_, rest)| rest.trim()).unwrap_or(msg.text.as_str());
    let raw = format!("[{}] {}", msg.kind, text);
    // 收到的消息/通知落盘到 savedInstance（QUIET 只静音显示，不丢记录，#208）。
    crate::saved_instances::record_received(&crate::notifications::static_line(&raw));
    if crate::global_settings::quiet_enabled() {
        return;
    }
    // 所有服务端推送（消息、加入/离开等）统一走 notification 概念，由 core 加 `!!` 前缀。
    crate::notifications::push_static(&raw);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handshake_eof_points_at_the_access_policy() {
        let eof = anyhow::Error::new(std::io::Error::new(
            std::io::ErrorKind::UnexpectedEof,
            "failed to fill whole buffer",
        ));
        let hint = handshake_read_failure("127.0.0.1:50051", &eof);
        assert!(hint.contains("access policy"), "{hint}");
        assert!(!hint.contains("failed to fill whole buffer"), "{hint}");

        let reset = anyhow::Error::new(std::io::Error::new(
            std::io::ErrorKind::ConnectionReset,
            "connection reset by peer",
        ));
        assert!(handshake_read_failure("h:1", &reset).contains("access policy"));

        // Anything else keeps the original diagnostic instead of guessing.
        let other = anyhow::anyhow!("frame too large: 1 MiB");
        let plain = handshake_read_failure("h:1", &other);
        assert!(plain.starts_with("handshake read failed"), "{plain}");
        assert!(!plain.contains("access policy"), "{plain}");
    }

    #[test]
    fn shutdown_frame_maps_to_the_server_message() {
        let resp = protos::connection::session::DisconnectResponse {
            result: protos::connection::session::DisconnectResult::DisconnectSuccess as i32,
            message: "Server is shutting down; connection closed.".to_string(),
        };
        assert_eq!(
            shutdown_notice_text(&resp.encode_to_vec(), "fallback"),
            "Server is shutting down; connection closed."
        );
        // A blank message falls back to the caller's localized text.
        let blank = protos::connection::session::DisconnectResponse {
            result: 1,
            message: "   ".to_string(),
        };
        assert_eq!(shutdown_notice_text(&blank.encode_to_vec(), "fallback"), "fallback");
        // A malformed payload falls back too instead of panicking.
        assert_eq!(shutdown_notice_text(&[0xff, 0xff], "fallback"), "fallback");
    }

    #[test]
    fn shutdown_notice_replaces_the_generic_closed_error() {
        *SHUTDOWN_NOTICE.lock().unwrap() = Some("bye bye".to_string());
        assert_eq!(connection_closed_message("send_message"), "bye bye");
        SHUTDOWN_NOTICE.lock().unwrap().take();
        let generic = connection_closed_message("send_message");
        assert!(generic.contains("send_message"), "{generic}");
    }

    #[test]
    fn verify_certificate_option_defaults_off_and_parses_bool_values() {
        assert!(!verify_server_certificate_enabled().unwrap());
        crate::global_settings::set_raw_option("VERIFY_SERVER_CERTIFICATE", "off");
        assert!(!verify_server_certificate_enabled().unwrap());
        crate::global_settings::set_raw_option("VERIFY_SERVER_CERTIFICATE", "on");
        assert!(verify_server_certificate_enabled().unwrap());
        crate::global_settings::set_raw_option("VERIFY_SERVER_CERTIFICATE", "maybe");
        assert!(
            verify_server_certificate_enabled().unwrap_err().contains("VERIFY_SERVER_CERTIFICATE")
        );
        crate::global_settings::remove_raw_option("VERIFY_SERVER_CERTIFICATE");
    }

    #[test]
    fn splits_numeric_port_from_host() {
        assert_eq!(
            split_host_port("127.0.0.1:50051"),
            ("127.0.0.1".to_string(), Some("50051".to_string()))
        );
        assert_eq!(split_host_port("host:http"), ("host:http".to_string(), None));
    }

    #[test]
    fn not_connected_reports_its_own_code() {
        let mut buf: std::mem::ManuallyDrop<i32> = std::mem::ManuallyDrop::new(-1);
        unsafe {
            let _ = server_connected(Out::from(&mut buf));
        }
        let connected = std::mem::ManuallyDrop::into_inner(buf);
        assert_eq!(connected, if CONNECTION.lock().unwrap().is_some() { 1 } else { 0 });
    }
}
