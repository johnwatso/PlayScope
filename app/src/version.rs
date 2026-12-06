//! Version comparison and update installation policy.

fn parts(v: &str) -> Option<Vec<u32>> { v.trim().split('.').map(|p| p.parse().ok()).collect() }

/// Manual installation is an explicit choice; automatic installation waits until the game closes.
pub fn may_close_for_update(game_open: bool, manual: bool) -> bool { manual || !game_open }

/// The installer must wait until the sampler has saved its recording and paused.
pub struct InstallGate {
    requested: std::sync::atomic::AtomicBool,
    ready: std::sync::Mutex<bool>,
    changed: std::sync::Condvar,
}

impl InstallGate {
    pub const fn new() -> Self {
        Self { requested: std::sync::atomic::AtomicBool::new(false), ready: std::sync::Mutex::new(false), changed: std::sync::Condvar::new() }
    }
    pub fn requested(&self) -> bool { self.requested.load(std::sync::atomic::Ordering::SeqCst) }
    pub fn prepare(&self, timeout: std::time::Duration) -> bool {
        let mut ready = self.ready.lock().unwrap();
        if !self.requested.swap(true, std::sync::atomic::Ordering::SeqCst) { *ready = false }
        let (ready, _) = self.changed.wait_timeout_while(ready, timeout, |r| !*r && self.requested()).unwrap();
        let saved = *ready && self.requested();
        if !saved { self.requested.store(false, std::sync::atomic::Ordering::SeqCst) }
        saved
    }
    pub fn acknowledge(&self) {
        let mut ready = self.ready.lock().unwrap();
        if self.requested() { *ready = true; self.changed.notify_all() }
    }
    pub fn cancel(&self) {
        let mut ready = self.ready.lock().unwrap();
        self.requested.store(false, std::sync::atomic::Ordering::SeqCst);
        *ready = false;
        self.changed.notify_all();
    }
}

/// Whether the feed offers a later version than `current`. False for anything unreadable.
pub fn feed_is_newer(feed: &str, current: &str) -> bool {
    let offered = feed.split_once("<sparkle:version>").and_then(|(_, rest)| rest.split_once("</sparkle:version>")).and_then(|(v, _)| parts(v));
    match (offered, parts(current)) { (Some(offered), Some(current)) => offered > current, _ => false }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn installer_waits_for_saved_recording_and_cancellation_resumes_sampling() {
        use std::{sync::Arc, time::Duration};
        let gate = Arc::new(InstallGate::new());
        let worker = gate.clone();
        let install = std::thread::spawn(move || worker.prepare(Duration::from_secs(2)));
        let limit = std::time::Instant::now() + Duration::from_secs(1);
        while !gate.requested() && std::time::Instant::now() < limit { std::thread::yield_now(); }
        assert!(gate.requested());
        assert!(!install.is_finished());
        gate.acknowledge();
        assert!(install.join().unwrap());
        assert!(gate.requested());
        assert!(gate.prepare(Duration::from_millis(10))); // repeated readiness checks keep the saved pause
        gate.acknowledge();
        gate.cancel();
        assert!(!gate.requested());
        assert!(!gate.prepare(Duration::from_millis(10)));
        assert!(!gate.requested());
        let worker = gate.clone();
        let install = std::thread::spawn(move || worker.prepare(Duration::from_secs(2)));
        let limit = std::time::Instant::now() + Duration::from_secs(1);
        while !gate.requested() && std::time::Instant::now() < limit { std::thread::yield_now(); }
        assert!(gate.requested());
        gate.cancel();
        assert!(!install.join().unwrap());
    }
    #[test]
    fn manual_updates_can_close_the_app_during_a_game_but_automatic_ones_wait() {
        assert!(may_close_for_update(true, true));
        assert!(!may_close_for_update(true, false));
        assert!(may_close_for_update(false, false));
        assert!(may_close_for_update(false, true));
    }
    #[test]
    fn only_a_later_version_is_newer() {
        let feed = |v: &str| format!("<item><sparkle:version>{v}</sparkle:version></item>");
        assert!(feed_is_newer(&feed("0.10.0"), "0.9.9"));
        for (offered, current) in [("0.6.0", "0.6.0"), ("0.5.9", "0.6.0"), ("", "0.6.0"), ("beta", "0.6.0")] {
            assert!(!feed_is_newer(&feed(offered), current), "{offered}");
        }
        assert!(!feed_is_newer("<html>Not found</html>", "0.6.0"));
    }
}
