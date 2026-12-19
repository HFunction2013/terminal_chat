//! In-memory remote file edit locks (#177).
//!
//! A lock is exclusive per remote path: exactly one client session may hold it.
//! Viewing never takes a lock. Locks are dropped when the owner releases them,
//! when the owner disconnects, or when the owner has not touched the lock for
//! longer than [`DEFAULT_TTL_SECS`] (a client that vanished without a clean
//! disconnect). The table lives in memory, so a server restart clears it.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

/// A lock untouched for this long is treated as abandoned.
pub const DEFAULT_TTL_SECS: u64 = 30 * 60;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Entry {
    owner: String,
    touched: u64,
}

static LOCKS: LazyLock<Mutex<HashMap<String, Entry>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// Acquire the exclusive lock for `path`.
///
/// Returns `Ok(())` for the owner (re-entrant) and `Err(current_owner)` when
/// another session holds it.
pub fn try_lock(session: &str, path: &str, now: u64) -> Result<(), String> {
    let mut map = LOCKS.lock().unwrap();
    match map.get_mut(path) {
        Some(entry) if entry.owner != session => Err(entry.owner.clone()),
        Some(entry) => {
            entry.touched = now;
            Ok(())
        }
        None => {
            map.insert(path.to_string(), Entry { owner: session.to_string(), touched: now });
            Ok(())
        }
    }
}

/// Refresh the keep-alive timestamp of a lock still held by `session`.
pub fn touch(session: &str, path: &str, now: u64) {
    let mut map = LOCKS.lock().unwrap();
    if let Some(entry) = map.get_mut(path)
        && entry.owner == session
    {
        entry.touched = now;
    }
}

/// Release one lock. Returns whether `session` actually owned it.
pub fn unlock(session: &str, path: &str) -> bool {
    let mut map = LOCKS.lock().unwrap();
    match map.get(path) {
        Some(entry) if entry.owner == session => {
            map.remove(path);
            true
        }
        _ => false,
    }
}

/// Reclaim every lock owned by a disconnected session; returns the count.
pub fn release_session(session: &str) -> usize {
    let mut map = LOCKS.lock().unwrap();
    let before = map.len();
    map.retain(|_, entry| entry.owner != session);
    before - map.len()
}

/// Drop every lock (tests only).
#[cfg(test)]
pub fn clear() {
    LOCKS.lock().unwrap().clear();
}

/// Current lock owner for `path`, if any.
pub fn owner(path: &str) -> Option<String> {
    LOCKS.lock().unwrap().get(path).map(|e| e.owner.clone())
}

/// Reclaim locks not touched within `ttl` seconds; returns the count.
pub fn reclaim_idle(now: u64, ttl: u64) -> usize {
    let mut map = LOCKS.lock().unwrap();
    let before = map.len();
    map.retain(|_, entry| now.saturating_sub(entry.touched) < ttl);
    before - map.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The lock table is process-global, so tests must not interleave.
    static TEST_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn lock_is_exclusive_across_sessions() {
        let _guard = TEST_LOCK.lock().unwrap();
        clear();
        let path = "/exclusive.txt";
        assert_eq!(try_lock("s1", path, 10), Ok(()));
        assert_eq!(try_lock("s1", path, 11), Ok(()));
        assert_eq!(try_lock("s2", path, 12), Err("s1".to_string()));
        assert_eq!(owner(path), Some("s1".to_string()));
        assert!(!unlock("s2", path));
        assert!(unlock("s1", path));
        assert_eq!(try_lock("s2", path, 13), Ok(()));
    }

    #[test]
    fn disconnect_and_idle_reclaim() {
        let _guard = TEST_LOCK.lock().unwrap();
        clear();
        let path = "/reclaim.txt";
        assert_eq!(try_lock("s1", path, 100), Ok(()));
        assert_eq!(release_session("s1"), 1);
        assert_eq!(owner(path), None);

        assert_eq!(try_lock("s2", path, 200), Ok(()));
        touch("s2", path, 210);
        assert_eq!(reclaim_idle(220, DEFAULT_TTL_SECS), 0);
        assert_eq!(reclaim_idle(210 + DEFAULT_TTL_SECS, DEFAULT_TTL_SECS), 1);
        assert_eq!(owner(path), None);
    }
}
