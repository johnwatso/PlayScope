//! Version comparison and update installation policy.

fn parts(v: &str) -> Option<Vec<u32>> { v.trim().split('.').map(|p| p.parse().ok()).collect() }

/// Manual installation is an explicit choice; automatic installation waits until the game closes.
pub fn may_close_for_update(game_open: bool, manual: bool) -> bool { manual || !game_open }

/// Whether the feed offers a later version than `current`. False for anything unreadable.
pub fn feed_is_newer(feed: &str, current: &str) -> bool {
    let offered = feed.split_once("<sparkle:version>").and_then(|(_, rest)| rest.split_once("</sparkle:version>")).and_then(|(v, _)| parts(v));
    match (offered, parts(current)) { (Some(offered), Some(current)) => offered > current, _ => false }
}

#[cfg(test)]
mod tests {
    use super::*;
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
