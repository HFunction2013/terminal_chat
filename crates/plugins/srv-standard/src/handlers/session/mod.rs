//! //! 会话：status（ping）/ route / notifications

#[allow(unused_imports)]
use crate::{
    FreqRoom, Member, NOTIFICATIONS, STATE, ServerState, UserProfile, VFS, VfsEntry, VfsUser,
    display_user, ensure_user, mod_auth, norm_path, notify, now_ts, user_freq, user_part,
    valid_freq, vfs_ensure_dirs,
};
#[allow(unused_imports)]
use std::collections::{HashMap, HashSet};

pub(crate) fn handle_status(
    sender: String,
    req: protos::connection::session::StatusRequest,
) -> protos::connection::session::StatusResponse {
    use protos::connection::session::StatusResponse;
    StatusResponse {
        nonce: req.nonce,
        rtt_ms: 1,
        server_version: env!("CARGO_PKG_VERSION").to_string(),
        message: crate::i18n::t("srv.session.pong").replace("{user}", &sender).to_string(),
    }
}

pub(crate) fn handle_route(
    _sender: String,
    _req: protos::connection::session::RouteRequest,
) -> protos::connection::session::RouteResponse {
    use protos::connection::session::RouteResponse;
    RouteResponse {
        server: "srv-standard".to_string(),
        hops: vec![],
        success: true,
        message: crate::i18n::t("srv.session.direct").to_string(),
    }
}

pub(crate) fn handle_notifications(
    sender: String,
    _req: protos::frequency::notification::NotificationsRequest,
) -> protos::frequency::notification::NotificationsResponse {
    use protos::frequency::notification::{NotificationMessage, NotificationsResponse};
    let now = now_ts();
    let mut all = NOTIFICATIONS.lock().unwrap();
    let items = all
        .remove(&sender)
        .unwrap_or_default()
        .into_iter()
        .map(|text| {
            let (kind, rest) = text.split_once(':').unwrap_or(("msg", text.as_str()));
            NotificationMessage {
                kind: kind.trim_start_matches('[').to_string(),
                from: String::new(),
                text: rest.to_string(),
                at: now as i64,
            }
        })
        .collect();
    NotificationsResponse {
        success: true,
        items,
        message: crate::i18n::t("srv.session.notifications").to_string(),
    }
}

/// Accept a client feedback report, append it to the server-side feedback log,
/// and acknowledge (#184).
pub(crate) fn handle_send_feedback(
    sender: String,
    req: protos::feedback::FeedbackRequest,
) -> protos::feedback::FeedbackResponse {
    let line = format!(
        "from={sender} client_version={} system={} content={}",
        req.client_version, req.system, req.content
    );
    let path = std::env::var("HOME")
        .map(|h| format!("{h}/.terminal_chat/logs/feedback.log"))
        .unwrap_or_else(|_| "feedback.log".to_string());
    if let Some(parent) = std::path::Path::new(&path).parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        use std::io::Write;
        let _ = writeln!(f, "{line}");
    }
    protos::feedback::FeedbackResponse {
        success: true,
        message: crate::i18n::t("srv.feedback.received").to_string(),
    }
}
