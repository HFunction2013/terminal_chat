//! srv：terminal_chat 服务端（二进制）。
//!
//! 启动流程：
//! 1. 用 `which_dylib` 定位并加载 `srv_core`（libsrv_core.so）；
//! 2. 通过 srv-core 的 `load_plugin` 默认加载 `srv_standard`
//!    （libsrv_standard.so），由它注册通话/聊天等频道及 handler；
//! 3. 启动 TCP 监听（`--port` / `SRV_PORT` / 默认 50051），
//!    为每个客户端连接建立会话，处理握手、数据包分发与断开。
//!
//! 传输协议（自定义帧，prost 编码，不用 tonic）：
//! - 帧：u32 大端长度前缀 + prost 编码的消息字节；
//! - 握手：客户端发 `ConnectRequest` → 服务端回 `ConnectResponse`；
//! - 数据：双方互发 `models.packet.Packet`，服务端按 channel
//!   交给 srv-core 的 `on_recieve_packet` 分发；
//! - 断开：客户端发 `DisconnectRequest` → 服务端回
//!   `DisconnectResponse` 后关闭连接并注销会话。

use anyhow::{Context, Result, anyhow};
use libloading::Library;
use prost::Message;
use safer_ffi::prelude::Out;
use socket2::{Domain, Protocol, Socket as Socket2, Type};
use srv_core_types::sessions::SessionInfo;
use srv_core_types::{
    AddSessionFn, LoadPluginFn, OnRecievePacketFn, RemoveSessionFn, SessionCountFn,
};
use std::collections::HashMap;
use std::ffi::CString;
use std::net::{Ipv6Addr, SocketAddrV6, TcpListener, TcpStream};
use std::os::raw::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, LazyLock, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use which_dylib::{FindError, FindLibBuilder};

mod init;
mod logging;
use logging::{Level, srv_log};

mod i18n {
    include!(concat!(env!("OUT_DIR"), "/i18n_srv.rs"));
}

mod built_info {
    include!(concat!(env!("OUT_DIR"), "/built.rs"));
}

/// Human-readable branch label. Detached HEAD falls back to the short hash,
/// matching the cli's `branch_label_of` convention.
fn branch_label_of(head_ref: Option<&str>, short_hash: Option<&str>) -> String {
    match head_ref {
        Some(r) => r.strip_prefix("refs/heads/").unwrap_or(r).to_string(),
        None => {
            short_hash.map(|h| format!("detached:{h}")).unwrap_or_else(|| "unknown".to_string())
        }
    }
}

/// One-line startup build banner, in the same format as the cli welcome text.
pub(crate) fn welcome_text() -> String {
    format!(
        "{} {}({}) ({}, {}, {})\n[{}] on {}",
        built_info::PKG_NAME,
        built_info::PKG_VERSION,
        built_info::PROFILE,
        branch_label_of(built_info::GIT_HEAD_REF, built_info::GIT_COMMIT_HASH_SHORT),
        built_info::GIT_COMMIT_HASH_SHORT.unwrap_or("unknown"),
        built_info::BUILT_TIME_UTC,
        built_info::RUSTC_VERSION,
        built_info::CFG_OS,
    )
}

/// Full `=== built::info ===` block, mirroring the cli `build_info_text` layout.
/// Kept for parity with the cli; a future server-side version/about command can
/// surface it the same way.
#[allow(dead_code)]
pub(crate) fn build_info_text() -> String {
    format!(
        r"=== built::info ===
PKG_NAME: {}
PKG_VERSION: {}
TARGET: {}
HOST: {} ({})
PROFILE: {} (OPT_LEVEL: {})
RUSTC_VERSION: {}
BUILT_TIME_UTC: {}
GIT_BRANCH :{}
GIT_VERSION: {:?}
GIT_DIRTY: {:?}
GIT_COMMIT_HASH: {:?}
=== end of built::info ===",
        built_info::PKG_NAME,
        built_info::PKG_VERSION,
        built_info::TARGET,
        built_info::HOST,
        built_info::CFG_OS,
        built_info::PROFILE,
        built_info::OPT_LEVEL,
        built_info::RUSTC_VERSION,
        built_info::BUILT_TIME_UTC,
        branch_label_of(built_info::GIT_HEAD_REF, built_info::GIT_COMMIT_HASH_SHORT),
        built_info::GIT_VERSION.unwrap_or("unknown"),
        built_info::GIT_DIRTY.unwrap_or(false),
        built_info::GIT_COMMIT_HASH.unwrap_or("unknown"),
    )
}

static SRV_CORE: OnceLock<Library> = OnceLock::new();

/// 会话用户名：peer("ip:port") -> username（握手时写入）。
static SESSION_USERS: LazyLock<Mutex<HashMap<String, String>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// Set by the Ctrl-C / termination handler; polled by the accept loop and each
/// client's writer thread.
static SHUTTING_DOWN: AtomicBool = AtomicBool::new(false);

/// How often an idle per-client writer wakes up to check for a shutdown request.
const PUSH_POLL: Duration = Duration::from_millis(100);
/// Upper bound for flushing the shutdown notice to one client.
const SHUTDOWN_WRITE_TIMEOUT: Duration = Duration::from_millis(500);
/// How long the server waits for connected clients to drain after a shutdown request.
const SHUTDOWN_DRAIN_TIMEOUT: Duration = Duration::from_secs(3);

/// The payload of a `SERVER_SHUTDOWN` frame: a `DisconnectResponse` whose
/// message is localized once by the server.
fn shutdown_payload() -> Vec<u8> {
    protos::connection::session::DisconnectResponse {
        result: protos::connection::session::DisconnectResult::DisconnectSuccess as i32,
        message: crate::i18n::t("srv.shutdown").to_string(),
    }
    .encode_to_vec()
}

/// Notify one client that the server is going away, then close its socket.
///
/// Half-open or already-closed peers must not stall the shutdown: the write is
/// bounded by a short timeout, failures are ignored, and the socket is shut
/// down either way so the connection's reader thread wakes up and cleans up.
fn send_shutdown_notice(framed: &mut TcpFramed) {
    let _ = framed.stream().set_write_timeout(Some(SHUTDOWN_WRITE_TIMEOUT));
    if let Err(err) = framed.write_frame(frame_type::SERVER_SHUTDOWN, &shutdown_payload()) {
        srv_log!(Level::Info, "[srv] failed to send shutdown notice to a client: {err}");
    }
    let _ = framed.stream().shutdown(std::net::Shutdown::Both);
}

/// 从 peer 地址（"ip:port"）提取 ip 部分（兼容 IPv6-mapped IPv4 显示）。
fn peer_ip(peer: &str) -> String {
    let host = peer.rsplit_once(':').map(|(h, _)| h).unwrap_or(peer);
    host.trim_start_matches('[').trim_end_matches(']').trim_start_matches("::ffff:").to_string()
}

fn get_srv_core() -> &'static Library {
    match FindLibBuilder::new().find_result("srv_core") {
        Ok(s) => {
            let lib_path = s.to_str().expect("Failed to convert `PathBuf` to `&str`");

            SRV_CORE.get_or_init(|| unsafe {
                Library::new(lib_path)
                    .unwrap_or_else(|e| panic!("Failed to load library '{}': {}", lib_path, e))
            })
        }
        Err(e) => match e {
            FindError::NotFound(s) => panic!("NotFoundError: {}", s),
            FindError::Ambiguous(v) => panic!("AmbiguousError: {:?}", v),
        },
    }
}

fn now_ts() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// 帧消息类型（帧头第 1 字节；空消息（如 DisconnectRequest）也能明确区分）。
use net_frame::frame_type;
use net_frame::{SessionCipher, TcpFramed};

/// Constant-time comparison for the optional shared server password.
fn password_matches(expected: &str, supplied: &str) -> bool {
    let expected = expected.as_bytes();
    let supplied = supplied.as_bytes();
    let mut diff = expected.len() ^ supplied.len();
    let max = expected.len().max(supplied.len());
    for index in 0..max {
        let a = expected.get(index).copied().unwrap_or(0);
        let b = supplied.get(index).copied().unwrap_or(0);
        diff |= usize::from(a ^ b);
    }
    diff == 0
}

/// Verify the encrypted post-handshake password frame from the client.
fn authenticate_client(framed: &mut TcpFramed, expected: &str, peer: &str) -> bool {
    let (ty, buf) = match framed.read_frame() {
        Ok(frame) => frame,
        Err(err) => {
            srv_log!(Level::Info, "[srv] password frame read failed from {peer}: {err}");
            return false;
        }
    };
    if ty != frame_type::AUTH_REQUEST {
        srv_log!(
            Level::Warn,
            "[srv] rejected {peer}: expected password authentication frame, got {ty}"
        );
        return false;
    }
    let req = match protos::connect::ConnectAuthRequest::decode(&buf[..]) {
        Ok(req) => req,
        Err(err) => {
            srv_log!(Level::Warn, "[srv] rejected {peer}: bad password frame: {err}");
            return false;
        }
    };
    let ok = password_matches(expected, &req.password);
    let resp = protos::connect::ConnectAuthResponse {
        status: if ok {
            protos::connect::ConnectStatus::ConnectSuccess as i32
        } else {
            protos::connect::ConnectStatus::ConnectError as i32
        },
        message: if ok {
            None
        } else {
            Some(crate::i18n::t("srv.auth.wrong_password").to_string())
        },
    };
    if let Err(err) = framed.write_frame(frame_type::AUTH_RESPONSE, &resp.encode_to_vec()) {
        srv_log!(Level::Info, "[srv] failed to send password response to {peer}: {err}");
        return false;
    }
    if ok {
        srv_log!(Level::Info, "[srv] password accepted for {peer}");
    } else {
        srv_log!(Level::Warn, "[srv] rejected {peer}: wrong password");
    }
    ok
}

/// 处理单个客户端连接：握手 → 会话注册 → 帧循环 → 断开清理。
fn handle_client(
    stream: TcpStream,
    symbols: SrvSymbols,
    certificate: Option<Arc<net_frame::cert::ServerIdentity>>,
    password: Option<String>,
) {
    let peer = match stream.peer_addr() {
        Ok(a) => a.to_string(),
        Err(_) => "unknown".to_string(),
    };
    let _ = stream.set_read_timeout(Some(Duration::from_secs(300)));
    let mut framed = TcpFramed::new(stream);

    // 握手：读 ConnectRequest（含客户端 ECDH 公钥）→ 回 ConnectResponse（含服务端公钥）。
    let mut username = "anonymous".to_string();
    let mut session_keys: Option<net_frame::SessionKeys> = None;
    let handshake_ok = match framed.read_frame() {
        Ok((ty, buf)) if ty == frame_type::CONNECT_REQUEST => {
            match protos::connect::ConnectRequest::decode(&buf[..]) {
                Ok(req) => {
                    // 提取用户名（cli 侧强制 `setg USERNAME`；此处兜底 anonymous）。
                    username = req
                        .sync_keys
                        .get("username")
                        .cloned()
                        .filter(|u| !u.trim().is_empty())
                        .unwrap_or_else(|| "anonymous".to_string());
                    srv_log!(
                        Level::Info,
                        "[srv] handshake from {peer}: user={username} vers={}",
                        req.prog_vers
                    );

                    // 协商会话密钥：客户端公钥 → 服务端临时密钥对 → HKDF 派生双向 AES-256 密钥。
                    match negotiate_keys(&req.ecdh_pubkey) {
                        Ok((server_public, keys)) => {
                            let transcript = net_frame::cert::certificate_transcript(
                                &req.ecdh_pubkey,
                                &server_public,
                            );
                            let signed = match &certificate {
                                Some(identity) => identity.sign(&transcript).map(|signature| {
                                    (identity.leaf().to_vec(), identity.intermediates(), signature)
                                }),
                                None => Ok((Vec::new(), Vec::new(), Vec::new())),
                            };
                            match signed {
                                Ok((
                                    server_certificate,
                                    certificate_chain,
                                    handshake_signature,
                                )) => {
                                    let welcome = crate::i18n::t("srv.welcome")
                                        .replace("{user}", &username)
                                        .replace("{ip}", &peer_ip(&peer));
                                    let resp = protos::connect::ConnectResponse {
                                        status: protos::connect::ConnectStatus::ConnectSuccess
                                            as i32,
                                        message: Some(welcome),
                                        ecdh_pubkey: server_public.to_vec(),
                                        server_certificate,
                                        certificate_chain,
                                        handshake_signature,
                                        password_required: password.is_some(),
                                    };
                                    // 握手帧必须保持明文，故在装配密钥之前写出。
                                    match framed.write_frame(
                                        frame_type::CONNECT_RESPONSE,
                                        &resp.encode_to_vec(),
                                    ) {
                                        Ok(()) => {
                                            session_keys = Some(keys);
                                            true
                                        }
                                        Err(e) => {
                                            srv_log!(
                                                Level::Info,
                                                "[srv] failed to write ConnectResponse to {peer}: {e}"
                                            );
                                            false
                                        }
                                    }
                                }
                                Err(e) => {
                                    srv_log!(Level::Info, "[srv] certificate signing failed: {e}");
                                    false
                                }
                            }
                        }
                        Err(e) => {
                            srv_log!(Level::Info, "[srv] key negotiation failed for {peer}: {e}");
                            false
                        }
                    }
                }
                Err(e) => {
                    srv_log!(Level::Info, "[srv] bad ConnectRequest from {peer}: {e}");
                    false
                }
            }
        }
        Ok((ft, _)) => {
            srv_log!(Level::Info, "[srv] unexpected handshake frame type {ft} from {peer}");
            false
        }
        Err(e) => {
            srv_log!(Level::Info, "[srv] handshake read failed from {peer}: {e}");
            false
        }
    };
    let Some(keys) = session_keys.filter(|_| handshake_ok) else {
        return;
    };
    // 握手完成：此后所有帧都用 AES-256-GCM 加解密（读用 c→s 密钥，写用 s→c 密钥）。
    framed.install_ciphers(
        Arc::new(SessionCipher::new(&keys.client_to_server)),
        Arc::new(SessionCipher::new(&keys.server_to_client)),
    );

    // 握手后的密码校验在加密会话内完成，密码不会以明文出现在握手帧里。
    if let Some(expected) = password.as_deref() {
        if !authenticate_client(&mut framed, expected, &peer) {
            return;
        }
    }
    SESSION_USERS.lock().unwrap().insert(peer.clone(), username.clone());

    // 注册推送通道：写线程消费 mpsc，向本连接的克隆连接写 PACKET 帧。
    let full_user = format!("{username}@{}", peer_ip(&peer));
    let (push_tx, push_rx) = mpsc::channel::<Vec<u8>>();
    let mut writer_framed = match framed.try_clone() {
        Ok(f) => f,
        Err(e) => {
            srv_log!(Level::Info, "[srv] try_clone failed for {peer}: {e}");
            return;
        }
    };
    thread::spawn(move || {
        loop {
            // A graceful shutdown sends the notice before anything else.
            if SHUTTING_DOWN.load(Ordering::SeqCst) {
                send_shutdown_notice(&mut writer_framed);
                break;
            }
            match push_rx.recv_timeout(PUSH_POLL) {
                Ok(bytes) => {
                    if writer_framed.write_frame(frame_type::PACKET, &bytes).is_err() {
                        break;
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
    });
    let push_name = CString::new(full_user.clone()).unwrap_or_default();
    let push_tx_ptr = Box::into_raw(Box::new(push_tx)) as *mut c_void;
    (symbols.pusher_register)(push_name.as_ptr(), push_tx_ptr);
    srv_log!(Level::Info, "[srv] pusher registered for {full_user}");

    // 注册会话。
    let session = SessionInfo {
        id: peer.clone().into(),
        peer_addr: peer.clone().into(),
        connected_at: now_ts(),
        channel: "".into(),
        state: 0,
    };
    let _ = (symbols.add_session)(&session);
    // 通知插件：会话已建立（srv-standard 据此复活 savedInstance 并补投离线通知）。
    (symbols.session_event)(push_name.as_ptr(), 0);
    let mut count_buf = 0i32;
    let _ = (symbols.session_count)(Out::from(&mut count_buf));
    srv_log!(Level::Info, "[srv] session registered: {peer} (total={count_buf})");

    // 帧循环：Packet 分发 / DisconnectRequest 断开 / EOF 清理。
    loop {
        let (ty, buf) = match framed.read_frame() {
            Ok(f) => f,
            Err(_) => break, // EOF、超时或解密失败 → 视为断开
        };
        match ty {
            frame_type::PACKET => {
                if let Ok(packet) = protos::models::packet::Packet::decode(&buf[..]) {
                    // 用户标识统一为握手注册的 `USERNAME@ip`（以服务端记录为准）。
                    let username = SESSION_USERS
                        .lock()
                        .unwrap()
                        .get(&peer)
                        .cloned()
                        .unwrap_or_else(|| "anonymous".to_string());
                    let full_user = format!("{username}@{}", peer_ip(&peer));
                    let sp = srv_core_types::packets::Packet {
                        channel: packet.channel.clone().into(),
                        sender: full_user.clone().into(),
                        payload: packet.payload.into(),
                        timestamp: packet.timestamp,
                        seq: packet.seq,
                    };
                    let res = (symbols.on_recieve_packet)(&sp);
                    srv_log!(
                        Level::Info,
                        "[srv] packet from {peer}: channel={} handled={} code={} msg={}",
                        sp.channel,
                        res.handled,
                        res.code,
                        res.message
                    );
                    // 若 handler 携带了响应负载（base64），构造响应 Packet 写回客户端。
                    if !res.payload.is_empty() {
                        let resp_packet = protos::models::packet::Packet {
                            channel: sp.channel.clone().into(),
                            sender: "srv".to_string(),
                            payload: res.payload.clone().into(),
                            timestamp: now_ts(),
                            seq: sp.seq,
                        };
                        if let Err(e) =
                            framed.write_frame(frame_type::PACKET, &resp_packet.encode_to_vec())
                        {
                            srv_log!(Level::Info, "[srv] failed to write response to {peer}: {e}");
                            break;
                        }
                    }
                }
            }
            frame_type::DISCONNECT_REQUEST => {
                let resp = protos::connection::session::DisconnectResponse {
                    result: protos::connection::session::DisconnectResult::DisconnectSuccess as i32,
                    message: crate::i18n::t("srv.bye").to_string(),
                };
                let _ = framed.write_frame(frame_type::DISCONNECT_RESPONSE, &resp.encode_to_vec());
                srv_log!(Level::Info, "[srv] disconnect requested by {peer}");
                break;
            }
            other => {
                srv_log!(Level::Info, "[srv] unknown frame type {other} from {peer}, ignoring");
            }
        }
    }

    // 清理会话与推送通道。
    let cleanup_name = CString::new(full_user.clone()).unwrap_or_default();
    (symbols.pusher_unregister)(cleanup_name.as_ptr());
    srv_log!(Level::Info, "[srv] pusher removed for {full_user}");
    SESSION_USERS.lock().unwrap().remove(&peer);
    let removed = (symbols.remove_session)(&peer.clone().into());
    srv_log!(Level::Info, "[srv] session removed: {peer} removed={}", removed.code == 0);
    // 通知插件：会话已关闭（srv-standard 据此把用户标记为离线并保留其未读）。
    (symbols.session_event)(cleanup_name.as_ptr(), 1);
}

/// 用客户端公钥完成一次 ECDH 协商，返回（服务端临时公钥，双向会话密钥）。
///
/// 服务端每次连接都生成新的临时密钥对，因此会话密钥不复用。
fn negotiate_keys(
    client_public: &[u8],
) -> Result<([u8; net_frame::PUBLIC_KEY_LEN], net_frame::SessionKeys)> {
    if client_public.len() != net_frame::PUBLIC_KEY_LEN {
        return Err(anyhow!(
            "handshake carries no valid ECDH public key ({} bytes, expected {})",
            client_public.len(),
            net_frame::PUBLIC_KEY_LEN
        ));
    }
    let handshake = net_frame::Handshake::generate();
    let server_public = handshake.public_bytes();
    let shared = handshake.shared_secret(client_public)?;
    let keys = net_frame::derive_session_keys(&shared, client_public, &server_public)?;
    Ok((server_public, keys))
}

/// 线程内需要的 srv-core fn 指针（fn 指针是 Copy+Send，可直接跨线程）。
#[derive(Clone, Copy)]
struct SrvSymbols {
    on_recieve_packet: OnRecievePacketFn,
    add_session: AddSessionFn,
    remove_session: RemoveSessionFn,
    session_count: SessionCountFn,
    pusher_register: PusherRegisterFn,
    pusher_unregister: PusherUnregisterFn,
    session_event: SessionEventFn,
}

/// srv-core 提供的推送通道符号（C ABI 函数指针）。
type PusherRegisterFn = extern "C" fn(*const std::os::raw::c_char, *mut c_void) -> i32;
type PusherUnregisterFn = extern "C" fn(*const std::os::raw::c_char) -> i32;
/// srv-core 会话生命周期事件符号（见 `sessions.rs` 的 `tc_srv_session_event`）。
type SessionEventFn = extern "C" fn(*const std::os::raw::c_char, i32) -> i32;

/// 告知对端为什么被拒，再断开。
///
/// 握手阶段的帧是明文，所以这里可以直接写一条 `ConnectResponse`，客户端在读到
/// EOF 之前就拿到了原因。写完后半关闭写端，再短暂排空接收缓冲：客户端可能已经
/// 发出 `ConnectRequest`，带着未读数据的 close 会变成 RST，把刚发出的拒绝帧丢掉。
fn refuse_connection(stream: TcpStream, peer: &str) {
    let mut framed = TcpFramed::new(stream);
    let resp = protos::connect::ConnectResponse {
        status: protos::connect::ConnectStatus::ConnectError as i32,
        message: Some(crate::i18n::t("srv.refused.policy").to_string()),
        ecdh_pubkey: Vec::new(),
        server_certificate: Vec::new(),
        certificate_chain: Vec::new(),
        handshake_signature: Vec::new(),
        password_required: false,
    };
    if let Err(err) = framed.write_frame(frame_type::CONNECT_RESPONSE, &resp.encode_to_vec()) {
        srv_log!(Level::Warn, "[srv] failed to send the refusal to {peer}: {err}");
        return;
    }
    let stream = framed.stream();
    let _ = stream.shutdown(std::net::Shutdown::Write);
    let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
    let mut sink = [0u8; 1024];
    let mut reader = stream;
    loop {
        match std::io::Read::read(&mut reader, &mut sink) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
    }
}

fn main() -> Result<()> {
    // 获取 srv-core 符号（fn 指针，便于跨线程调用）。
    let load_plugin: LoadPluginFn = *unsafe { get_srv_core().get(b"load_plugin") }
        .map_err(|e| anyhow!("Failed to find symbol 'load_plugin': {e}"))?;
    let on_recieve_packet: OnRecievePacketFn = *unsafe { get_srv_core().get(b"on_recieve_packet") }
        .map_err(|e| anyhow!("Failed to find symbol 'on_recieve_packet': {e}"))?;
    let add_session: AddSessionFn = *unsafe { get_srv_core().get(b"add_session") }
        .map_err(|e| anyhow!("Failed to find symbol 'add_session': {e}"))?;
    let remove_session: RemoveSessionFn = *unsafe { get_srv_core().get(b"remove_session") }
        .map_err(|e| anyhow!("Failed to find symbol 'remove_session': {e}"))?;
    let session_count: SessionCountFn = *unsafe { get_srv_core().get(b"session_count") }
        .map_err(|e| anyhow!("Failed to find symbol 'session_count': {e}"))?;
    let pusher_register: PusherRegisterFn =
        *unsafe { get_srv_core().get(b"tc_srv_pusher_register") }
            .map_err(|e| anyhow!("Failed to find symbol 'tc_srv_pusher_register': {e}"))?;
    let pusher_unregister: PusherUnregisterFn =
        *unsafe { get_srv_core().get(b"tc_srv_pusher_unregister") }
            .map_err(|e| anyhow!("Failed to find symbol 'tc_srv_pusher_unregister': {e}"))?;
    let session_event: SessionEventFn = *unsafe { get_srv_core().get(b"tc_srv_session_event") }
        .map_err(|e| anyhow!("Failed to find symbol 'tc_srv_session_event': {e}"))?;

    // 启动配置：`<data>/tcsrvinit.toml` 与 `./tcsrvinit.toml`（后者逐键覆盖前者）。
    let config = match init::load() {
        Ok(config) => config,
        Err(err) => {
            srv_log!(Level::Error, "[srv] init config: {err}");
            std::process::exit(1);
        }
    };
    // 数据目录：portable 放在可执行文件旁的 terminal_chat/，否则沿用
    // TC_SRV_DATA_DIR / ~/.terminal_chat/server。解析结果同时传给插件
    //（插件通过 TC_SRV_DATA_DIR 读取），再初始化日志文件。
    let data_dir = logging::resolve_data_dir(config.data_dir_mode);
    unsafe { std::env::set_var(logging::DATA_ENV, &data_dir) };
    logging::set_data_dir(data_dir);
    logging::init();
    srv_log!(Level::Info, "{}", welcome_text());
    srv_log!(Level::Info, "[srv] config: {}", config.describe());
    let certificate = match &config.certificate {
        Some(cfg) => {
            let cert_pem = std::fs::read_to_string(&cfg.cert)
                .with_context(|| format!("failed to read certificate {}", cfg.cert.display()))?;
            let key_pem = std::fs::read_to_string(&cfg.key)
                .with_context(|| format!("failed to read private key {}", cfg.key.display()))?;
            let identity = net_frame::cert::ServerIdentity::from_pem(&cert_pem, &key_pem)
                .with_context(|| format!("invalid certificate/key in {}", cfg.cert.display()))?;
            srv_log!(Level::Info, "[srv] server certificate loaded from {}", cfg.cert.display());
            Some(Arc::new(identity))
        }
        None => None,
    };

    // 插件清单来自配置；缺省或为空时回退到 srv_standard。
    for name in &config.plugins {
        let res = load_plugin(&name.clone().into());
        if res.success != 1 {
            srv_log!(
                Level::Error,
                "Failed to load plugin {name}: exit_code={} msg={:?}",
                res.exit_code,
                res.msg
            );
            std::process::exit(1);
        }
        srv_log!(Level::Info, "[srv] plugin {name} loaded.");
    }

    // 端口：--port <N> 参数 > SRV_PORT 环境变量 > tcsrvinit.toml 的 port > 默认 50051。
    let port = std::env::args()
        .position(|a| a == "--port")
        .and_then(|i| std::env::args().nth(i + 1))
        .or_else(|| std::env::var("SRV_PORT").ok())
        .or_else(|| config.port.map(|p| p.to_string()))
        .unwrap_or_else(|| "50051".to_string());
    let port_str = port;
    let port: u16 =
        port_str.parse().with_context(|| format!("invalid listen port `{port_str}`"))?;
    let bind_addr = SocketAddrV6::new(Ipv6Addr::UNSPECIFIED, port, 0, 0);
    // 显式双栈：Windows 的 IPv6 socket 默认 IPV6_V6ONLY=1（仅收 IPv6），
    // 必须在 bind 前关闭，才能同时接受 IPv4 映射连接（如 127.0.0.1）。
    let socket = Socket2::new(Domain::IPV6, Type::STREAM, Some(Protocol::TCP))?;
    socket.set_only_v6(false)?;
    socket.bind(&bind_addr.into())?;
    socket.listen(128)?;
    let listener: TcpListener = socket.into();
    srv_log!(Level::Info, "[srv] listening on [::]:{port} (TCP dual-stack, prost frames)");

    let symbols = SrvSymbols {
        on_recieve_packet,
        add_session,
        remove_session,
        session_count,
        pusher_register,
        pusher_unregister,
        session_event,
    };

    // Graceful shutdown: Ctrl-C (plus SIGTERM/SIGHUP on Unix via the
    // `termination` feature) flips SHUTTING_DOWN; the accept loop stops taking
    // new connections and each client's writer thread sends a shutdown notice.
    // A second signal stops waiting for clients and exits immediately.
    if let Err(err) = ctrlc::set_handler(|| {
        if SHUTTING_DOWN.swap(true, Ordering::SeqCst) {
            std::process::exit(130);
        }
    }) {
        srv_log!(Level::Warn, "[srv] failed to install the shutdown handler: {err}");
    }

    // Non-blocking accept so the loop can observe SHUTTING_DOWN even when no
    // new client arrives.
    listener.set_nonblocking(true)?;
    loop {
        if SHUTTING_DOWN.load(Ordering::SeqCst) {
            break;
        }
        match listener.accept() {
            Ok((stream, _)) => {
                if SHUTTING_DOWN.load(Ordering::SeqCst) {
                    drop(stream);
                    break;
                }
                // Windows sockets inherit the listener's non-blocking mode on
                // accept; the per-connection code expects blocking I/O.
                let _ = stream.set_nonblocking(false);
                // 连接准入在 accept 之后、握手之前判定：被拒的对端拿不到任何字节。
                match stream.peer_addr() {
                    Ok(peer) if !config.access.allows(peer.ip()) => {
                        srv_log!(Level::Warn, "[srv] rejected {peer}: access policy denies it");
                        // 拒绝要写帧并等对端关闭，放在独立线程里做：被拒连接的洪峰
                        // 不能拖住 accept 循环。
                        thread::spawn(move || refuse_connection(stream, &peer.to_string()));
                        continue;
                    }
                    Err(err) => {
                        srv_log!(
                            Level::Warn,
                            "[srv] accepted a connection without a peer address: {err}"
                        );
                    }
                    _ => {}
                }
                let symbols = symbols;
                let certificate = certificate.clone();
                let password = config.access.password.clone();
                thread::spawn(move || handle_client(stream, symbols, certificate, password));
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(50));
            }
            Err(e) => {
                srv_log!(Level::Info, "[srv] accept error: {e}");
            }
        }
    }
    // Stop accepting new clients while the existing ones are being notified.
    drop(listener);

    // Wait for every client connection to receive the notice and clean up,
    // bounded so a stalled peer cannot hang the process.
    let deadline = Instant::now() + SHUTDOWN_DRAIN_TIMEOUT;
    while !SESSION_USERS.lock().unwrap().is_empty() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(25));
    }
    srv_log!(
        Level::Info,
        "[srv] shutdown complete ({} session(s) still registered)",
        SESSION_USERS.lock().unwrap().len()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn built_info_renders_cli_format() {
        use crate::built_info;
        let welcome = crate::welcome_text();
        assert!(welcome.contains(built_info::PKG_NAME));
        assert!(welcome.contains(built_info::PKG_VERSION));
        assert!(welcome.contains(built_info::RUSTC_VERSION));
        let info = crate::build_info_text();
        assert!(info.contains("=== built::info ==="));
        assert!(info.contains("=== end of built::info ==="));
        assert!(info.contains(built_info::TARGET));
    }

    #[test]
    fn i18n_lookup_en_zh() {
        use crate::i18n::{Lang, t_lang};
        assert_eq!(t_lang(Lang::En, "srv.bye"), "bye");
        assert_eq!(t_lang(Lang::ZhCn, "srv.bye"), "再见");
        // Welcome template keeps its placeholders for the caller to fill.
        assert!(t_lang(Lang::En, "srv.welcome").contains("{user}"));
        assert!(t_lang(Lang::ZhCn, "srv.welcome").contains("{ip}"));
        // The shutdown notice is present in every locale.
        assert!(t_lang(Lang::En, "srv.shutdown").contains("shutting down"));
        assert!(!t_lang(Lang::ZhCn, "srv.shutdown").contains("message unavailable"));
    }

    /// Build a server/client `TcpFramed` pair sharing a fixed session key,
    /// skipping the ECDH handshake (the cipher wiring is what matters here).
    fn framed_pair() -> (net_frame::TcpFramed, net_frame::TcpFramed) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let client_stream = std::net::TcpStream::connect(addr).unwrap();
        let (server_stream, _) = listener.accept().unwrap();
        let key = [7u8; net_frame::SESSION_KEY_LEN];
        let mut server = net_frame::TcpFramed::new(server_stream);
        let mut client = net_frame::TcpFramed::new(client_stream);
        server.install_ciphers(
            std::sync::Arc::new(net_frame::SessionCipher::new(&key)),
            std::sync::Arc::new(net_frame::SessionCipher::new(&key)),
        );
        client.install_ciphers(
            std::sync::Arc::new(net_frame::SessionCipher::new(&key)),
            std::sync::Arc::new(net_frame::SessionCipher::new(&key)),
        );
        (server, client)
    }

    #[test]
    fn shutdown_notice_reaches_the_client_over_an_encrypted_session() {
        use prost::Message;
        let (mut server, mut client) = framed_pair();
        crate::send_shutdown_notice(&mut server);
        let (ty, buf) = client.read_frame().unwrap();
        assert_eq!(ty, net_frame::frame_type::SERVER_SHUTDOWN);
        let resp = protos::connection::session::DisconnectResponse::decode(&buf[..]).unwrap();
        assert_eq!(
            resp.result,
            protos::connection::session::DisconnectResult::DisconnectSuccess as i32
        );
        assert_eq!(resp.message, crate::i18n::t("srv.shutdown"));
        // The server closes the socket right after the notice.
        assert!(client.read_frame().is_err());
    }

    #[test]
    fn password_comparison_matches_exactly() {
        assert!(super::password_matches("secret", "secret"));
        assert!(!super::password_matches("secret", "Secret"));
        assert!(!super::password_matches("secret", "secre"));
        assert!(!super::password_matches("secret", "secret "));
        assert!(super::password_matches("密码", "密码"));
    }

    #[test]
    fn shutdown_notice_does_not_hang_on_a_closed_peer() {
        let (mut server, client) = framed_pair();
        drop(client);
        let start = std::time::Instant::now();
        crate::send_shutdown_notice(&mut server);
        assert!(start.elapsed() < std::time::Duration::from_secs(2));
    }
}
