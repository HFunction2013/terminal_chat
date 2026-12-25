//! srv-standard：服务端标准插件（cdylib）。
//!
//! 实现 terminal_chat 的服务端业务：频点（freq）管理、用户管理、
//! 消息（msg/reply/call@user）、远程文件系统。
//!
//! 通信方式：客户端把请求 proto 编码后 base64 放入 `Packet.payload`，
//! 以 `Packet` 帧发给服务器；服务器按 `packet.channel` 路由到本插件
//! 注册的 handler，handler 处理后把响应 proto 编码 + base64 放入
//! `PacketResult.payload`，由 srv 主程序写回客户端。
//!
//! 用户身份：`packet.sender` 由 srv 主程序规范化为 `user@ip` 形式。

mod i18n_compiled {
    include!(concat!(env!("OUT_DIR"), "/trans.rs"));
}

/// 词典查询：先问 srv-core 的运行时覆盖表（`translation-srv` 上报），
/// 没有覆盖再落到编译期内置词典（#180）。
mod i18n {
    // Re-exported for the dictionary tests in this crate.
    #[allow(unused_imports)]
    pub(crate) use crate::i18n_compiled::{Lang, entries, t as t_compiled, t_lang};

    pub(crate) fn t(key: &str) -> &'static str {
        if let Some(text) = crate::core_translate(key) {
            return Box::leak(text.into_boxed_str());
        }
        // SAFETY: the compiled table only ever returns `'static` strings
        // (`TABLE` entries or the static fallback), so widening the lifetime
        // here is sound.
        unsafe { std::mem::transmute::<&str, &'static str>(t_compiled(key)) }
    }
}

use libloading::{Library, Symbol};
use prost::Message;
use safer_ffi::ffi_export;
use safer_ffi::option::TaggedOption;
use safer_ffi::prelude::*;
use serde::{Deserialize, Serialize};
use srv_core_types::RegisterChannelFn;
use srv_core_types::Result as SrvResult;
use srv_core_types::channels::ChannelMetadata;
use srv_core_types::packets::{Packet, PacketResult};
use srv_core_types::plugin_fn_types::{ChannelHandlerFn, SetChannelHandlerFn};
use srv_core_types::plugins::{SrvHostMetadata, SrvPluginMetadata, SrvPluginResult};
use std::collections::{HashMap, HashSet};
use std::sync::{LazyLock, Mutex, OnceLock};

// ---------------------------------------------------------------------------
// 服务端业务状态
// ---------------------------------------------------------------------------

/// 频点（frequency）：0~1 之间的小数（字符串保存），是聊天/通话的基本单位。
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct FreqRoom {
    name: String,
    password: Option<String>,
    max_members: i32,                 // 0 = 无限制
    creator: String,                  // user@ip
    members: HashMap<String, Member>, // user@ip -> member
    banned: HashSet<String>,          // 被 ban 的 user（user@ip）
    no_mod: bool,                     // -n/--no-mod：无版主，创建者也可退出
    #[allow(dead_code)] // 元数据保留
    created_at: u64,
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Member {
    user: String, // user@ip
    nickname: String,
    is_moderator: bool,
    away: String,     // "" / "away" / "busy"
    muted_until: u64, // 禁言截止（Unix 秒），0 = 未禁言
    #[allow(dead_code)] // 元数据保留
    joined_at: u64,
}

/// 用户档案（跨频点）。
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct UserProfile {
    user: String, // user@ip
    nickname: String,
    online: bool,
    freq: String, // 当前所在频点（"" = 未加入任何频点）
    away: String, // "" / "away" / "busy"
    connected_at: u64,
    ignored: HashSet<String>, // 忽略的用户（user@ip）
}

#[derive(Clone, Serialize, Deserialize, Default)]
pub(crate) struct ServerState {
    #[serde(default)]
    freqs: HashMap<String, FreqRoom>,
    #[serde(default)]
    users: HashMap<String, UserProfile>,
    #[serde(default)]
    last_speaker: HashMap<String, String>, // freq -> 最近发言者 user@ip
}

/// savedInstance 落盘结构：业务状态 + 未读通知 backlog（#208）。
#[derive(Serialize, Deserialize, Default)]
pub(crate) struct SavedState {
    #[serde(default)]
    pub(crate) state: ServerState,
    #[serde(default)]
    pub(crate) notifications: HashMap<String, Vec<String>>,
}

/// 远程虚拟文件系统：freq -> 该频点共享的文件树。
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct VfsEntry {
    is_dir: bool,
    size: u64,
    /// 有序块 hash（SHA256 hex）索引；块内容按 hash 落盘于 `storage` 目录，
    /// 条目不持有整块。
    chunks: Vec<String>,
    modified_at: u64,
}

#[derive(Clone, Serialize, Deserialize, Default)]
pub(crate) struct VfsUser {
    cwd: String,
    files: HashMap<String, VfsEntry>, // 绝对路径 -> 条目
}

/// 测试共享锁：所有会改写进程级 `STATE` / `NOTIFICATIONS` 的测试都要持有它。
#[cfg(test)]
pub(crate) static STATE_TEST_LOCK: Mutex<()> = Mutex::new(());

pub(crate) static STATE: LazyLock<Mutex<ServerState>> = LazyLock::new(|| {
    Mutex::new(ServerState {
        freqs: HashMap::new(),
        users: HashMap::new(),
        last_speaker: HashMap::new(),
    })
});

pub(crate) static VFS: LazyLock<Mutex<HashMap<String, VfsUser>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// 上次 GC 时间戳（unix 秒）；块内容与 VFS 索引落盘于 `storage` 模块的数据目录。
pub(crate) static LAST_GC: LazyLock<Mutex<u64>> = LazyLock::new(|| Mutex::new(0));

/// 按用户（user@ip）排队的待读通知（文本），由 `notifications` RPC 拉取后清空。
pub(crate) static NOTIFICATIONS: LazyLock<Mutex<HashMap<String, Vec<String>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// 向用户追加一条待读通知，并尝试通过长连接推送帧实时下发。
/// 推送失败（目标离线/通道断开）时静默——通知仍留在队列，
/// 可经 `notifications` 命令或下次心跳拉取。
pub(crate) fn notify(target: &str, text: String) {
    NOTIFICATIONS.lock().unwrap().entry(target.to_string()).or_default().push(text.clone());
    push_notification(target, &text);
}

/// 把一条通知编码为 `notification_push` 帧并投递给在线用户。
fn push_notification(target: &str, text: &str) -> bool {
    // 插件未初始化（LIB 未加载）时不推送。
    let Some(lib) = LIB.get() else { return false };
    let (kind, rest) = text.split_once(':').unwrap_or(("msg", text));
    let kind = kind.trim_start_matches('[').to_string();
    let msg = protos::frequency::notification::NotificationMessage {
        kind: kind.clone(),
        from: String::new(),
        text: rest.to_string(),
        at: now_ts() as i64,
    };
    let packet = protos::models::packet::Packet {
        channel: "notification_push".to_string(),
        sender: "srv".to_string(),
        payload: b64e(&msg.encode_to_vec()),
        timestamp: now_ts(),
        seq: 0,
    };
    let bytes = packet.encode_to_vec();
    // tc_srv_pusher_push(user: *const c_char, bytes: *const u8, len: u32) -> i32
    type PusherPushFn = extern "C" fn(*const std::os::raw::c_char, *const u8, u32) -> i32;
    let Ok(push) = (unsafe { lib.get::<PusherPushFn>(b"tc_srv_pusher_push") }) else {
        return false;
    };
    let Ok(user_c) = std::ffi::CString::new(target) else { return false };
    push(user_c.as_ptr(), bytes.as_ptr(), bytes.len() as u32) == 1
}

// ---------------------------------------------------------------------------
// savedInstance 持久化与离线语义（#208）
// ---------------------------------------------------------------------------

const SAVED_PLUGIN: &str = "srv-standard";
const SAVED_STATE_KEY: &str = "state";

/// 最近一次成功写入 savedInstance 的序列化文本，避免只读 RPC 反复落盘。
static LAST_PERSISTED: LazyLock<Mutex<Option<String>>> = LazyLock::new(|| Mutex::new(None));

pub(crate) fn core_saved_put(key: &str, value: &str) -> bool {
    let Some(lib) = LIB.get() else { return false };
    let Ok(f): Result<Symbol<srv_core_types::SavedInstancePutFn>, _> =
        (unsafe { lib.get(b"saved_instance_put\0") })
    else {
        return false;
    };
    f(&SAVED_PLUGIN.into(), &key.into(), &value.into()).code == 0
}

pub(crate) fn core_saved_get(key: &str) -> Option<String> {
    let lib = LIB.get()?;
    let f: Symbol<srv_core_types::SavedInstanceGetFn> =
        unsafe { lib.get(b"saved_instance_get\0") }.ok()?;
    let mut buf: std::mem::ManuallyDrop<TaggedOption<safer_ffi::String>> =
        std::mem::ManuallyDrop::new(TaggedOption::None);
    let ret = f(&SAVED_PLUGIN.into(), &key.into(), Out::from(&mut buf));
    if ret.code != 0 {
        return None;
    }
    match std::mem::ManuallyDrop::into_inner(buf) {
        TaggedOption::Some(s) => Some(s.to_string()),
        TaggedOption::None => None,
    }
}

/// 把当前业务状态与未读通知写入 savedInstance；内容未变化时跳过写盘。
pub(crate) fn persist_state() {
    let text = {
        let state = STATE.lock().unwrap();
        let notifications = NOTIFICATIONS.lock().unwrap().clone();
        let saved = SavedState { state: state.clone(), notifications };
        match serde_yaml::to_string(&saved) {
            Ok(t) => t,
            Err(_) => return,
        }
    };
    {
        let mut last = LAST_PERSISTED.lock().unwrap();
        if last.as_deref() == Some(text.as_str()) {
            return;
        }
        *last = Some(text.clone());
    }
    if !core_saved_put(SAVED_STATE_KEY, &text) {
        // 写入失败（旧 core / 无 savedInstance 符号）时清掉缓存，下次重试。
        *LAST_PERSISTED.lock().unwrap() = None;
    }
}

/// 启动时从 savedInstance 恢复业务状态与未读通知；所有用户先视为离线。
pub(crate) fn restore_state() {
    let Some(text) = core_saved_get(SAVED_STATE_KEY) else { return };
    apply_restored(&text);
}

/// 应用一份 savedInstance 文本：恢复频点/成员/未读通知，并把全部用户标为离线
/// （频点成员关系原样保留，等客户端重连后再上线）。
fn apply_restored(text: &str) -> bool {
    let Ok(saved) = serde_yaml::from_str::<SavedState>(text) else { return false };
    let mut state = saved.state;
    for profile in state.users.values_mut() {
        profile.online = false;
    }
    *STATE.lock().unwrap() = state;
    *NOTIFICATIONS.lock().unwrap() = saved.notifications;
    *LAST_PERSISTED.lock().unwrap() = Some(text.to_string());
    true
}

/// 会话建立：成员资格不变，标记在线并把离线期间积压的通知补投出去。
fn on_session_opened(full_user: &str) {
    {
        let mut state = STATE.lock().unwrap();
        if let Some(profile) = state.users.get_mut(full_user) {
            profile.online = true;
            profile.connected_at = now_ts();
        }
    }
    flush_retained(full_user);
    persist_state();
}

/// 会话关闭：只标 offline，不退出 freq、不清理成员（保留未读与 backlog），
/// 并向同一频点的其他成员推送离线提示。
fn on_session_closed(full_user: &str) {
    let mut pushes: Vec<(String, String)> = Vec::new();
    {
        let mut state = STATE.lock().unwrap();
        let Some(profile) = state.users.get_mut(full_user) else { return };
        if !profile.online {
            return;
        }
        profile.online = false;
        let freq = profile.freq.clone();
        if !freq.is_empty() {
            let who = display_user(&state, &freq, full_user);
            let label = i18n::t("srv.user.offline");
            let text = i18n::t("srv.notify.presence")
                .replace("{freq}", &freq)
                .replace("{who}", &who)
                .replace("{label}", label);
            if let Some(room) = state.freqs.get(&freq) {
                for member in room.members.keys() {
                    if member != full_user {
                        pushes.push((member.clone(), text.clone()));
                    }
                }
            }
        }
    }
    for (target, text) in pushes {
        notify(&target, text);
    }
    persist_state();
}

/// 把未读队列中积压的通知经推送通道补投给刚上线的用户；
/// 投递失败的按原顺序放回队列。
fn flush_retained(full_user: &str) {
    let items: Vec<String> = {
        let mut queue = NOTIFICATIONS.lock().unwrap();
        match queue.get_mut(full_user) {
            Some(v) if !v.is_empty() => std::mem::take(v),
            _ => return,
        }
    };
    let mut failed: Vec<String> = Vec::new();
    for text in items {
        if !push_notification(full_user, &text) {
            failed.push(text);
        }
    }
    let mut queue = NOTIFICATIONS.lock().unwrap();
    if failed.is_empty() {
        if queue.get(full_user).map(|v| v.is_empty()).unwrap_or(false) {
            queue.remove(full_user);
        }
    } else {
        let entry = queue.entry(full_user.to_string()).or_default();
        failed.append(entry);
        *entry = failed;
    }
}

/// srv-core 会话生命周期回调 `(full_user CStr, event)`：0=打开，1=关闭。
extern "C" fn on_session_event(user: *const std::os::raw::c_char, event: i32) {
    if user.is_null() {
        return;
    }
    let Ok(full) = (unsafe { std::ffi::CStr::from_ptr(user) }).to_str() else { return };
    match event {
        0 => on_session_opened(full),
        1 => on_session_closed(full),
        _ => {}
    }
}

pub(crate) fn now_ts() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn b64e(bytes: &[u8]) -> String {
    base64::Engine::encode(&base64::engine::general_purpose::STANDARD, bytes)
}

fn b64d(s: &str) -> Option<Vec<u8>> {
    base64::Engine::decode(&base64::engine::general_purpose::STANDARD, s).ok()
}

/// freq 是否合法：0~1 之间的小数（字符串保存）。
pub(crate) fn valid_freq(s: &str) -> bool {
    let t = s.trim();
    if t.is_empty() || t.len() > 32 {
        return false;
    }
    match t.parse::<f64>() {
        Ok(v) => (0.0..=1.0).contains(&v),
        Err(_) => false,
    }
}

/// 用户名的 user 部分（去掉 @ip）。
pub(crate) fn user_part(full: &str) -> String {
    full.split('@').next().unwrap_or(full).to_string()
}

/// 展示用用户名：freq 内该用户名唯一时省略 @IP，否则显示完整 user@ip。
pub(crate) fn display_user(state: &ServerState, freq: &str, user: &str) -> String {
    let name = user_part(user);
    let room = state.freqs.get(freq);
    let same_name = room
        .map(|r| r.members.values().filter(|m| user_part(&m.user) == name).count())
        .unwrap_or(0);
    if same_name <= 1 { name } else { user.to_string() }
}

/// 把参数中的用户标识解析为完整 user@ip（#14：freq 内用户名唯一时允许省略 @IP）。
/// - 已含 '@'：原样返回（语义由调用方决定）。
/// - 裸名：先按 freq 成员匹配；无结果再按全局用户匹配；多于一个匹配视为歧义。
pub(crate) fn resolve_user(state: &ServerState, freq: &str, name: &str) -> Result<String, String> {
    let name_trim = name.trim();
    if name_trim.is_empty() {
        return Err(crate::i18n::t("srv.user.empty").to_string());
    }
    if name_trim.contains('@') {
        return Ok(name_trim.to_string());
    }
    let mut cands: Vec<String> = Vec::new();
    if let Some(room) = state.freqs.get(freq) {
        for m in room.members.keys() {
            if user_part(m) == name_trim {
                cands.push(m.clone());
            }
        }
    }
    if cands.is_empty() {
        for u in state.users.keys() {
            if user_part(u) == name_trim {
                cands.push(u.clone());
            }
        }
    }
    match cands.len() {
        0 => Err(crate::i18n::t("srv.user.not_found").replace("{target}", name_trim).to_string()),
        1 => Ok(cands[0].clone()),
        _ => Err(crate::i18n::t("srv.user.ambiguous")
            .replace("{target}", name_trim)
            .replace("{list}", &cands.join(", "))
            .to_string()),
    }
}

// ---------------------------------------------------------------------------
// RPC handler 基础设施
// ---------------------------------------------------------------------------

/// 取请求字节（base64 decode payload）。
fn request_bytes(p: &Packet) -> Result<Vec<u8>, String> {
    b64d(&p.payload).ok_or_else(|| "payload is not valid base64".to_string())
}

/// 构造带响应负载的结果。
fn respond(resp_bytes: &[u8], msg: impl Into<String>) -> PacketResult {
    PacketResult::handled_with(msg, b64e(resp_bytes))
}

/// 生成一个 RPC handler：decode 请求 -> 业务函数 -> encode 响应。
mod handlers;
mod packets;
mod storage;
use handlers::freq::handle_active_freqs;
use handlers::freq::handle_active_users;
use handlers::freq::handle_create_freq;
use handlers::freq::handle_disband_freq;
use handlers::freq::handle_freq_info;
use handlers::freq::handle_join_freq;
use handlers::freq::handle_leave_freq;
use handlers::freq::handle_moderators;
use handlers::fs::handle_download;
use handlers::fs::handle_file_info;
use handlers::fs::handle_lock_file;
use handlers::fs::handle_remote_cd;
use handlers::fs::handle_remote_checksum;
use handlers::fs::handle_remote_cp;
use handlers::fs::handle_remote_ls;
use handlers::fs::handle_remote_mkdir;
use handlers::fs::handle_remote_mv;
use handlers::fs::handle_remote_pwd;
use handlers::fs::handle_remote_rm;
use handlers::fs::handle_remote_tree;
use handlers::fs::handle_unlock_file;
use handlers::fs::handle_upload;
use handlers::messaging::handle_call_user;
use handlers::messaging::handle_reply_message;
use handlers::messaging::handle_send_message;
use handlers::moderation::handle_ban;
use handlers::moderation::handle_deop;
use handlers::moderation::handle_kick;
use handlers::moderation::handle_mute;
use handlers::moderation::handle_op;
use handlers::moderation::handle_trop;
use handlers::moderation::handle_unban;
use handlers::moderation::handle_unmute;
use handlers::session::handle_notifications;
use handlers::session::handle_route;
use handlers::session::handle_send_feedback;
use handlers::session::handle_status;
use handlers::user::handle_ignore;
use handlers::user::handle_set_presence;
use handlers::user::handle_unignore;
use handlers::user::handle_user_info;
use handlers::user::handle_whoami;

macro_rules! rpc_handler {
    ($name:ident, $req_ty:ty, $resp_ty:ty, $handler:expr) => {
        extern "C" fn $name(packet: *const Packet) -> PacketResult {
            let p = unsafe { &*packet };
            let bytes = match request_bytes(p) {
                Ok(b) => b,
                Err(e) => {
                    return PacketResult::unhandled(format!(
                        "bad {} request: {e}",
                        stringify!($name)
                    ))
                }
            };
            let req = match <$req_ty as prost::Message>::decode(&bytes[..]) {
                Ok(r) => r,
                Err(e) => {
                    return PacketResult::unhandled(format!(
                        "bad {} request: {e}",
                        stringify!($name)
                    ))
                }
            };
            let resp: $resp_ty = $handler(p.sender.to_string(), req);
            crate::persist_state();
            respond(&resp.encode_to_vec(), format!("{} ok", stringify!($name)))
        }
    };
}

// ---------------------------------------------------------------------------
// 会话/用户辅助
// ---------------------------------------------------------------------------

/// 获取或初始化用户档案。
pub(crate) fn ensure_user(state: &mut ServerState, user: &str) {
    let profile = state.users.entry(user.to_string()).or_insert_with(|| UserProfile {
        user: user.to_string(),
        nickname: user_part(user),
        online: true,
        freq: String::new(),
        away: String::new(),
        connected_at: now_ts(),
        ignored: HashSet::new(),
    });
    profile.online = true;
}

/// 取用户当前所在频点。
pub(crate) fn user_freq(state: &ServerState, user: &str) -> Option<String> {
    state.users.get(user).map(|u| u.freq.clone()).filter(|f| !f.is_empty())
}

// ---------------------------------------------------------------------------
// 消息：msg / reply / call(@user)
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// 用户：user_info / whoami / ignore / unignore / away
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// 频点：create / join / leave / info / disband / active 系列
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// 频点管理：kick / ban / unban / mute / unmute / op / deop / trop
// ---------------------------------------------------------------------------

/// 校验操作者是否为频点创建者或管理员。
pub(crate) fn mod_auth(state: &ServerState, freq: &str, operator: &str) -> bool {
    match state.freqs.get(freq) {
        Some(r) => {
            r.creator == operator
                || r.members.get(operator).map(|m| m.is_moderator).unwrap_or(false)
        }
        None => false,
    }
}

// ---------------------------------------------------------------------------
// 远程文件系统
// ---------------------------------------------------------------------------

/// 规范化路径：以 / 开头，解析 . 和 ..，不允许逃逸根目录。
pub(crate) fn norm_path(cwd: &str, path: &str) -> String {
    let combined = if path.starts_with('/') { path.to_string() } else { format!("{cwd}/{path}") };
    let mut parts: Vec<String> = Vec::new();
    for seg in combined.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            s => parts.push(s.to_string()),
        }
    }
    format!("/{}", parts.join("/"))
}

pub(crate) fn vfs_ensure_dirs(vfs: &mut VfsUser, path: &str, now: u64) {
    // 确保路径的所有父目录存在。
    let mut acc = String::new();
    for seg in path.split('/').filter(|s| !s.is_empty()) {
        acc = format!("{acc}/{seg}");
        vfs.files.entry(acc.clone()).or_insert_with(|| VfsEntry {
            is_dir: true,
            size: 0,
            chunks: Vec::new(),
            modified_at: now,
        });
    }
}

/// 把当前 VFS 树与 GC 时间戳落盘索引（VFS 变更后调用）。
pub(crate) fn persist_index() {
    let vfs = VFS.lock().unwrap();
    persist_index_locked(&vfs);
}

/// 持锁场景下落盘索引：调用方已持有 VFS 锁，这里只读取 GC 时间戳。
pub(crate) fn persist_index_locked(vfs: &HashMap<String, VfsUser>) {
    let last_gc = *LAST_GC.lock().unwrap();
    storage::save_index(vfs, last_gc);
}

// ---------------------------------------------------------------------------
// 会话：status（ping）/ route
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// RPC handler 注册
// ---------------------------------------------------------------------------

rpc_handler!(
    on_send_message,
    protos::messaging::message::SendMessageRequest,
    protos::messaging::message::SendMessageResponse,
    handle_send_message
);
rpc_handler!(
    on_reply_message,
    protos::messaging::message::ReplyMessageRequest,
    protos::messaging::message::ReplyMessageResponse,
    handle_reply_message
);
rpc_handler!(on_call_user, protos::call::CallRequest, protos::call::CallResponse, handle_call_user);
rpc_handler!(
    on_user_info,
    protos::messaging::user::UserInfoRequest,
    protos::messaging::user::UserInfoResponse,
    handle_user_info
);
rpc_handler!(
    on_whoami,
    protos::messaging::user::WhoamiRequest,
    protos::messaging::user::WhoamiResponse,
    handle_whoami
);
rpc_handler!(
    on_ignore,
    protos::messaging::user::IgnoreRequest,
    protos::messaging::user::IgnoreResponse,
    handle_ignore
);
rpc_handler!(
    on_unignore,
    protos::messaging::user::UnignoreRequest,
    protos::messaging::user::UnignoreResponse,
    handle_unignore
);
rpc_handler!(
    on_send_feedback,
    protos::feedback::FeedbackRequest,
    protos::feedback::FeedbackResponse,
    handle_send_feedback
);
rpc_handler!(
    on_set_presence,
    protos::connection::session::SetPresenceRequest,
    protos::connection::session::SetPresenceResponse,
    handle_set_presence
);
rpc_handler!(
    on_create_freq,
    protos::frequency::basic::CreateFreqRequest,
    protos::frequency::basic::CreateFreqResponse,
    handle_create_freq
);
rpc_handler!(
    on_join_freq,
    protos::frequency::basic::JoinFreqRequest,
    protos::frequency::basic::JoinFreqResponse,
    handle_join_freq
);
rpc_handler!(
    on_leave_freq,
    protos::utils::empty::Empty,
    protos::frequency::basic::LeaveFreqResponse,
    handle_leave_freq
);
rpc_handler!(
    on_freq_info,
    protos::frequency::basic::FreqInfoRequest,
    protos::frequency::basic::FreqInfoResponse,
    handle_freq_info
);
rpc_handler!(
    on_disband_freq,
    protos::frequency::mod_ops::DisbandRequest,
    protos::frequency::mod_ops::DisbandResponse,
    handle_disband_freq
);
rpc_handler!(
    on_active_freqs,
    protos::frequency::status::ActiveFreqsRequest,
    protos::frequency::status::ActiveFreqsResponse,
    handle_active_freqs
);
rpc_handler!(
    on_active_users,
    protos::frequency::status::ActiveUsersRequest,
    protos::frequency::status::ActiveUsersResponse,
    handle_active_users
);
rpc_handler!(
    on_moderators,
    protos::frequency::status::ModeratorsRequest,
    protos::frequency::status::ModeratorsResponse,
    handle_moderators
);
rpc_handler!(
    on_kick,
    protos::frequency::mod_ops::KickRequest,
    protos::frequency::mod_ops::KickResponse,
    handle_kick
);
rpc_handler!(
    on_ban,
    protos::frequency::mod_ops::BanRequest,
    protos::frequency::mod_ops::BanResponse,
    handle_ban
);
rpc_handler!(
    on_unban,
    protos::frequency::mod_ops::UnbanRequest,
    protos::frequency::mod_ops::UnbanResponse,
    handle_unban
);
rpc_handler!(
    on_mute,
    protos::frequency::mod_ops::MuteRequest,
    protos::frequency::mod_ops::MuteResponse,
    handle_mute
);
rpc_handler!(
    on_unmute,
    protos::frequency::mod_ops::UnmuteRequest,
    protos::frequency::mod_ops::UnmuteResponse,
    handle_unmute
);
rpc_handler!(
    on_op,
    protos::frequency::mod_ops::OpRequest,
    protos::frequency::mod_ops::OpResponse,
    handle_op
);
rpc_handler!(
    on_deop,
    protos::frequency::mod_ops::DeopRequest,
    protos::frequency::mod_ops::DeopResponse,
    handle_deop
);
rpc_handler!(
    on_trop,
    protos::frequency::mod_ops::TropRequest,
    protos::frequency::mod_ops::TropResponse,
    handle_trop
);
rpc_handler!(
    on_remote_pwd,
    protos::remote::fs::PwdRequest,
    protos::remote::fs::PwdResponse,
    handle_remote_pwd
);
rpc_handler!(
    on_remote_ls,
    protos::remote::fs::LsRequest,
    protos::remote::fs::LsResponse,
    handle_remote_ls
);
rpc_handler!(
    on_remote_cd,
    protos::remote::fs::CdRequest,
    protos::remote::fs::CdResponse,
    handle_remote_cd
);
rpc_handler!(
    on_remote_mkdir,
    protos::remote::fs::MkdirRequest,
    protos::remote::fs::MkdirResponse,
    handle_remote_mkdir
);
rpc_handler!(
    on_lock_file,
    protos::remote::lock::LockRequest,
    protos::remote::lock::LockResponse,
    handle_lock_file
);
rpc_handler!(
    on_unlock_file,
    protos::remote::lock::UnlockRequest,
    protos::remote::lock::UnlockResponse,
    handle_unlock_file
);
rpc_handler!(
    on_file_info,
    protos::remote::fs::RemoteFileInfoRequest,
    protos::remote::fs::RemoteFileInfoResponse,
    handle_file_info
);
rpc_handler!(
    on_remote_checksum,
    protos::remote::fs::RemoteChecksumRequest,
    protos::remote::fs::RemoteChecksumResponse,
    handle_remote_checksum
);
rpc_handler!(
    on_upload,
    protos::remote::fs::UploadRequest,
    protos::remote::fs::UploadResponse,
    handle_upload
);
rpc_handler!(
    on_download,
    protos::remote::fs::DownloadRequest,
    protos::remote::fs::DownloadResponse,
    handle_download
);
rpc_handler!(
    on_remote_rm,
    protos::remote::fs::RemoteRmRequest,
    protos::remote::fs::RemoteRmResponse,
    handle_remote_rm
);
rpc_handler!(
    on_remote_mv,
    protos::remote::fs::RemoteMvRequest,
    protos::remote::fs::RemoteMvResponse,
    handle_remote_mv
);
rpc_handler!(
    on_remote_cp,
    protos::remote::fs::RemoteCpRequest,
    protos::remote::fs::RemoteCpResponse,
    handle_remote_cp
);
rpc_handler!(
    on_remote_tree,
    protos::remote::fs::RemoteTreeRequest,
    protos::remote::fs::RemoteTreeResponse,
    handle_remote_tree
);
rpc_handler!(
    on_status,
    protos::connection::session::StatusRequest,
    protos::connection::session::StatusResponse,
    handle_status
);
rpc_handler!(
    on_route,
    protos::connection::session::RouteRequest,
    protos::connection::session::RouteResponse,
    handle_route
);
rpc_handler!(
    on_notifications,
    protos::frequency::notification::NotificationsRequest,
    protos::frequency::notification::NotificationsResponse,
    handle_notifications
);

// ---------------------------------------------------------------------------
// 插件生命周期
// ---------------------------------------------------------------------------

static METADATA: LazyLock<SrvPluginMetadata> = LazyLock::new(|| SrvPluginMetadata {
    name: "srv-standard".into(),
    dylib_name: "srv_standard".into(),
    version: env!("CARGO_PKG_VERSION").into(),
    author: option_env!("CARGO_PKG_AUTHORS").unwrap_or("").into(),
    description: "srv standard channels: freq / user / message / remote fs.".into(),
    homepage: "".into(),
    license: option_env!("CARGO_PKG_LICENSE").unwrap_or("UNLICENSED").into(),
    min_host_version: TaggedOption::Some("0.1.0".into()),
    max_host_version: TaggedOption::None,
});

static LIB: OnceLock<Library> = OnceLock::new();

/// srv-core `tc_srv_translate` 的符号类型。
type TranslateFn = extern "C" fn(&safer_ffi::String) -> safer_ffi::String;

/// 查询运行时翻译覆盖；未上报该 key 时返回 `None`。
fn core_translate(key: &str) -> Option<String> {
    let lib = LIB.get()?;
    let symbol: Symbol<TranslateFn> = unsafe { lib.get(b"tc_srv_translate\0") }.ok()?;
    let text = symbol(&key.into()).to_string();
    if text.is_empty() { None } else { Some(text) }
}

fn init_library(path: &str) -> &'static Library {
    LIB.get_or_init(|| unsafe { Library::new(path).expect("Failed to load library") })
}

fn channel_metadata(name: &str, desc: &str) -> ChannelMetadata {
    ChannelMetadata {
        name: name.into(),
        channel_type: srv_core_types::channels::channel_type::CHAT,
        description: desc.into(),
        version: env!("CARGO_PKG_VERSION").into(),
        author: option_env!("CARGO_PKG_AUTHORS").unwrap_or("").into(),
        capacity: -1,
    }
}

fn register_channel_with_handler(
    lib: &Library,
    metadata: &ChannelMetadata,
    handler: ChannelHandlerFn,
) {
    let register_channel: Symbol<RegisterChannelFn> =
        unsafe { lib.get(b"register_channel") }.expect("Failed to find symbol 'register_channel'");
    let set_channel_handler: Symbol<SetChannelHandlerFn> =
        unsafe { lib.get(b"set_channel_handler") }
            .expect("Failed to find symbol 'set_channel_handler'");

    let registered = register_channel(metadata);
    if registered.code != 0 {
        println!("[srv-standard] channel '{}' already registered, skipping.", metadata.name);
        return;
    }
    let bound = set_channel_handler(&metadata.name, handler);
    if bound.code != 0 {
        println!("[srv-standard] failed to bind handler for channel '{}'.", metadata.name);
    }
}

#[ffi_export]
pub fn get_plugin_metadata(out: Out<'_, SrvPluginMetadata>) -> SrvResult {
    out.write(METADATA.clone());
    SrvResult::success()
}

#[ffi_export]
pub fn on_init_plugin(h_meta: SrvHostMetadata) -> SrvPluginResult {
    let lib = init_library(&h_meta.srv_core_path);

    // 恢复 savedInstance（频点/成员/未读通知 backlog）；启动时用户一律离线。
    restore_state();
    // 订阅会话生命周期，用于在线标记与离线 backlog 补投。
    type RegisterSessionCallbackFn = extern "C" fn(srv_core_types::SessionEventFn) -> SrvResult;
    if let Ok(register) =
        unsafe { lib.get::<RegisterSessionCallbackFn>(b"register_session_callback\0") }
    {
        let _ = register(on_session_event);
    }

    // 从磁盘恢复 VFS 索引与上次 GC 时间戳；启动后台 GC 心跳。
    let (restored, last_gc) = storage::load_index();
    {
        let mut vfs = VFS.lock().unwrap();
        *vfs = restored;
        *LAST_GC.lock().unwrap() = last_gc;
    }
    storage::spawn_gc_heartbeat();

    for packet in packets::PACKETS {
        register_channel_with_handler(
            lib,
            &channel_metadata(packet.name, packet.description),
            packet.handler,
        );
    }
    println!("[srv-standard] registered {} channel(s).", packets::PACKETS.len());

    SrvPluginResult { success: true.into(), exit_code: 0, msg: TaggedOption::None }
}

#[ffi_export]
pub fn on_shutdown_plugin() -> SrvPluginResult {
    // 关闭/卸载前停止 GC 心跳线程，并把 VFS 索引 flush 到磁盘；
    // 块内容已在上传时落盘。
    storage::stop_gc_heartbeat();
    persist_index();
    persist_state();
    SrvPluginResult { success: true.into(), exit_code: 0, msg: TaggedOption::None }
}

#[cfg(test)]
mod tests {
    use super::i18n::{Lang, t, t_lang};
    use super::packets::PACKETS;

    #[test]
    fn packets_lock_matches_generated_table() {
        let lock = include_str!("../packets.lock");
        for packet in PACKETS {
            let needle = format!("\"{}\"", packet.name);
            assert_eq!(
                lock.matches(&needle).count(),
                1,
                "packets.lock must list `{}` exactly once",
                packet.name
            );
        }
    }

    #[test]
    fn every_packet_has_a_group_folder() {
        for packet in PACKETS {
            assert!(
                ["messaging", "user", "freq", "moderation", "fs", "session"]
                    .contains(&packet.group),
                "unexpected packet group `{}`",
                packet.group
            );
        }
    }

    #[test]
    fn i18n_selects_en_and_zh() {
        assert_eq!(t_lang(Lang::En, "srv.common.found"), "found");
        assert_eq!(t_lang(Lang::ZhCn, "srv.common.found"), "已找到");
        // Placeholders survive lookup for the caller to fill with replace.
        assert!(t_lang(Lang::ZhCn, "srv.freq.invalid").contains("{freq}"));
        assert!(t_lang(Lang::En, "srv.freq.joined").contains("{count}"));
    }

    #[test]
    fn i18n_unknown_key_falls_back_to_generic_text() {
        assert_eq!(t_lang(Lang::En, "srv.no.such.key"), "(message unavailable)");
        assert_eq!(t_lang(Lang::ZhCn, "srv.no.such.key"), "（消息不可用）");
    }

    #[test]
    fn i18n_missing_zh_falls_back_to_en() {
        // Probe entry ships with an empty zh to exercise the en fallback.
        assert_eq!(t_lang(Lang::En, "srv.test.zh_fallback_probe"), "fallback probe");
        assert_eq!(t_lang(Lang::ZhCn, "srv.test.zh_fallback_probe"), "fallback probe");
    }

    #[test]
    fn i18n_t_resolves_known_key() {
        // `t()` goes through the env-locale detector; known keys resolve either way.
        assert!(!t("srv.session.direct").is_empty());
    }

    #[test]
    fn zh_tw_and_ja_entries_populated_except_probe() {
        // The fallback probe intentionally ships empty non-en columns; every
        // other entry must carry a zh-tw and ja translation.
        for (key, _en, _zh, zh_tw, ja) in super::i18n::entries() {
            if *key == "srv.test.zh_fallback_probe" {
                continue;
            }
            assert!(!zh_tw.is_empty(), "missing zh-tw: {key}");
            assert!(!ja.is_empty(), "missing ja: {key}");
        }
    }
}

#[cfg(test)]
mod saved_state_tests {
    use super::*;

    fn profile(user: &str, freq: &str, online: bool) -> UserProfile {
        UserProfile {
            user: user.to_string(),
            nickname: user_part(user),
            online,
            freq: freq.to_string(),
            away: String::new(),
            connected_at: 1,
            ignored: HashSet::new(),
        }
    }

    fn member(user: &str) -> Member {
        Member {
            user: user.to_string(),
            nickname: user_part(user),
            is_moderator: false,
            away: String::new(),
            muted_until: 0,
            joined_at: 1,
        }
    }

    /// Seeds `f1` with alice (online) and bob (offline, still a member) and an
    /// offline notification backlog for bob.
    fn seed() {
        let mut state = STATE.lock().unwrap();
        *state = ServerState::default();
        let mut members = HashMap::new();
        members.insert("alice@1".to_string(), member("alice@1"));
        members.insert("bob@2".to_string(), member("bob@2"));
        state.freqs.insert(
            "f1".to_string(),
            FreqRoom {
                name: "f1".to_string(),
                password: None,
                max_members: 0,
                creator: "alice@1".to_string(),
                members,
                banned: HashSet::new(),
                no_mod: false,
                created_at: 1,
            },
        );
        state.users.insert("alice@1".to_string(), profile("alice@1", "f1", true));
        state.users.insert("bob@2".to_string(), profile("bob@2", "f1", false));
        state.last_speaker.insert("f1".to_string(), "alice@1".to_string());
        NOTIFICATIONS.lock().unwrap().clear();
        NOTIFICATIONS.lock().unwrap().insert("bob@2".to_string(), vec!["[msg:f1] hi".to_string()]);
    }

    /// #208: closing a session only marks the user offline; the freq membership
    /// and the unread backlog stay intact, and the other members are told.
    #[test]
    fn session_close_marks_offline_keeps_membership_and_notifies_others() {
        let _guard = crate::STATE_TEST_LOCK.lock().unwrap();
        seed();
        on_session_closed("alice@1");

        let state = STATE.lock().unwrap();
        let alice = state.users.get("alice@1").unwrap();
        assert!(!alice.online, "closing the session must mark the user offline");
        assert_eq!(alice.freq, "f1", "freq membership must be kept while offline");
        let room = state.freqs.get("f1").unwrap();
        assert!(room.members.contains_key("alice@1"), "offline user stays in the member list");
        drop(state);

        let bob = NOTIFICATIONS.lock().unwrap().get("bob@2").cloned().unwrap_or_default();
        assert!(bob.iter().any(|n| n.contains("[presence:f1]")), "offline notice queued: {bob:?}");
        // Closing again is a no-op (no duplicate notice).
        let before = bob.len();
        on_session_closed("alice@1");
        let after = NOTIFICATIONS.lock().unwrap().get("bob@2").cloned().unwrap_or_default();
        assert_eq!(after.len(), before);
    }

    /// #208: an offline user's backlog survives a session close and is only
    /// consumed once the user is online again (`flush_retained` keeps items that
    /// could not be pushed, e.g. when no pusher channel exists).
    #[test]
    fn offline_backlog_is_kept_and_flush_preserves_order_on_failure() {
        let _guard = crate::STATE_TEST_LOCK.lock().unwrap();
        seed();
        on_session_closed("alice@1");
        // alice's own backlog stayed untouched, and her closure did not remove bob's.
        assert!(NOTIFICATIONS.lock().unwrap().contains_key("bob@2"));

        {
            let mut q = NOTIFICATIONS.lock().unwrap();
            q.insert(
                "bob@2".to_string(),
                vec!["[msg:f1] one".to_string(), "[msg:f1] two".to_string()],
            );
        }
        // No LIB in unit tests => no pusher => nothing is delivered, nothing is lost.
        flush_retained("bob@2");
        let q = NOTIFICATIONS.lock().unwrap().get("bob@2").cloned().unwrap_or_default();
        assert_eq!(q, vec!["[msg:f1] one".to_string(), "[msg:f1] two".to_string()]);
    }

    /// #208: the savedInstance payload round-trips server state + backlog, and
    /// restoring marks every user offline while keeping freq membership.
    #[test]
    fn saved_state_round_trips_and_restores_users_offline() {
        let _guard = crate::STATE_TEST_LOCK.lock().unwrap();
        seed();
        STATE.lock().unwrap().users.get_mut("alice@1").unwrap().online = true;
        let text = {
            let state = STATE.lock().unwrap();
            let notifications = NOTIFICATIONS.lock().unwrap().clone();
            let saved = SavedState { state: state.clone(), notifications };
            serde_yaml::to_string(&saved).unwrap()
        };
        // Wipe memory, then restore from the payload.
        *STATE.lock().unwrap() = ServerState::default();
        NOTIFICATIONS.lock().unwrap().clear();
        assert!(apply_restored(&text));

        let state = STATE.lock().unwrap();
        assert!(state.freqs.contains_key("f1"));
        assert_eq!(state.freqs["f1"].members.len(), 2);
        assert_eq!(state.users["alice@1"].freq, "f1");
        assert!(!state.users["alice@1"].online, "restored users start offline");
        assert_eq!(state.last_speaker.get("f1").map(String::as_str), Some("alice@1"));
        drop(state);
        assert_eq!(
            NOTIFICATIONS.lock().unwrap().get("bob@2").cloned().unwrap_or_default(),
            vec!["[msg:f1] hi".to_string()]
        );
        // A fresh user opens a session: marked online, membership unchanged.
        on_session_opened("alice@1");
        assert!(STATE.lock().unwrap().users["alice@1"].online);
        assert_eq!(STATE.lock().unwrap().users["alice@1"].freq, "f1");
        assert!(apply_restored("not: [valid") == false);
    }
}
