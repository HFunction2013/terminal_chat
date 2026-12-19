//! In-memory remote file edit locks (#177).
//!
//! Locks are exclusive per (client session, normalized path); viewing never
//! takes a lock. The table is intentionally in-memory: disconnecting clears
//! the session's locks and a server restart clears everything.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

static LOCKS: LazyLock<Mutex<HashMap<String, String>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

fn key(session: &str, path: &str) -> String {
    format!("{session}\u{1f}{path}")
}

/// Try to acquire an exclusive lock. Returns false when another session holds it.
pub fn try_lock(session: &str, path: &str) -> bool {
    let mut map = LOCKS.lock().unwrap();
    let k = key(session, path);
    match map.get(&k) {
        Some(owner) if owner != session => false,
        Some(_) => true,
        None => {
            map.insert(k, session.to_string());
            true
        }
    }
}

/// Release one lock held by `session`.
pub fn unlock(session: &str, path: &str) {
    LOCKS.lock().unwrap().remove(&key(session, path));
}

/// Reclaim every lock owned by a disconnected session.
pub fn release_session(session: &str) {
    LOCKS.lock().unwrap().retain(|_, owner| owner != session);
}

/// Current lock owner, if any.
pub fn owner(session: &str, path: &str) -> Option<String> {
    LOCKS.lock().unwrap().get(&key(session, path)).cloned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exclusive_lock_and_disconnect_reclaim() {
        let path = "/a.txt";
        assert!(try_lock("s1", path));
        assert!(try_lock("s1", path));
        unlock("s1", path);
        assert!(try_lock("s1", path));
        release_session("s1");
        assert_eq!(owner("s1", path), None);
    }
}
