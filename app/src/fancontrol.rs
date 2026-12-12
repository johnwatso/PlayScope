// Writes PlayScope's current game/match state to ProgramData\Hopwatch\fancontrol-state.json
// so the FanControl.PlayScope plugin can expose virtual sensors to Fan Control (getfancontrol.com).
// Pure std so unit tests run standalone on any OS:
//   rustc --edition 2021 --test app/src/fancontrol.rs -o /tmp/test-fancontrol && /tmp/test-fancontrol

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub const STATE_FILE: &str = "fancontrol-state.json";
/// Re-write the state file at least this often so the plugin can tell PlayScope is alive.
pub const HEARTBEAT: Duration = Duration::from_secs(5);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Snapshot {
    pub game_active: bool,
    pub in_match: bool,
    pub in_session: bool,
    pub session_kind: &'static str,
    pub game: String,
}

impl Snapshot {
    pub fn idle() -> Self {
        Self {
            game_active: false,
            in_match: false,
            in_session: false,
            session_kind: "idle",
            game: String::new(),
        }
    }

    pub fn from_activity(
        game_active: bool,
        in_match: bool,
        in_play_session: bool,
        game: Option<&str>,
    ) -> Self {
        let in_session = in_match || in_play_session;
        let session_kind = if in_match {
            "match"
        } else if in_play_session {
            "play"
        } else {
            "idle"
        };
        Self {
            game_active: game_active || in_session,
            in_match,
            in_session,
            session_kind,
            game: game.unwrap_or("").trim().to_string(),
        }
    }

    pub fn to_json(&self, updated_unix: u64) -> String {
        format!(
            "{{\"version\":1,\"updated_unix\":{},\"game_active\":{},\"in_match\":{},\"in_session\":{},\"session_kind\":\"{}\",\"game\":\"{}\"}}\n",
            updated_unix,
            self.game_active,
            self.in_match,
            self.in_session,
            self.session_kind,
            escape_json(&self.game),
        )
    }
}

fn escape_json(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub struct Writer {
    path: PathBuf,
    last: Option<Snapshot>,
    last_write: Option<Instant>,
}

impl Writer {
    pub fn new(data_dir: &Path) -> Self {
        Self {
            path: data_dir.join(STATE_FILE),
            last: None,
            last_write: None,
        }
    }

    /// Writes immediately on state change, or every HEARTBEAT seconds while unchanged.
    /// Returns true if the file was written.
    pub fn publish(&mut self, snap: Snapshot) -> bool {
        self.publish_at(snap, Instant::now(), unix_now())
    }

    fn publish_at(&mut self, snap: Snapshot, now: Instant, updated_unix: u64) -> bool {
        let changed = self.last.as_ref() != Some(&snap);
        let due = self.last_write.map_or(true, |t| now.saturating_duration_since(t) >= HEARTBEAT);
        if !changed && !due {
            return false;
        }
        let body = snap.to_json(updated_unix);
        if write_atomic(&self.path, body.as_bytes()).is_ok() {
            self.last = Some(snap);
            self.last_write = Some(now);
            true
        } else {
            false
        }
    }

    /// Resets the state file to idle (e.g. when PlayScope exits or pauses for an update).
    pub fn clear(&mut self) {
        let idle = Snapshot::idle();
        let body = idle.to_json(unix_now());
        if write_atomic(&self.path, body.as_bytes()).is_ok() {
            self.last = Some(idle);
            self.last_write = Some(Instant::now());
        }
    }
}

fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, bytes)?;
    match fs::rename(&tmp, path) {
        Ok(()) => Ok(()),
        Err(_) => {
            // On Windows, rename over an existing file can fail if the reader briefly holds a handle;
            // fall back to a direct overwrite and remove the temp file.
            let res = fs::write(path, bytes);
            let _ = fs::remove_file(&tmp);
            res
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!(
            "playscope-fc-test-{}-{}",
            name,
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn json_escapes_game_name_and_sets_flags() {
        let s = Snapshot::from_activity(true, true, false, Some("Counter-Strike \"2\" \\ Beta\n"));
        assert!(s.game_active);
        assert!(s.in_match);
        assert!(s.in_session);
        assert_eq!(s.session_kind, "match");
        let j = s.to_json(1_700_000_000);
        assert_eq!(
            j,
            "{\"version\":1,\"updated_unix\":1700000000,\"game_active\":true,\"in_match\":true,\"in_session\":true,\"session_kind\":\"match\",\"game\":\"Counter-Strike \\\"2\\\" \\\\ Beta\"}\n"
        );
    }

    #[test]
    fn play_session_sets_in_session_but_not_in_match() {
        let s = Snapshot::from_activity(false, false, true, Some("Elden Ring"));
        assert!(s.game_active);
        assert!(!s.in_match);
        assert!(s.in_session);
        assert_eq!(s.session_kind, "play");
    }

    #[test]
    fn writer_publishes_on_change_and_heartbeat_and_clears() {
        let dir = temp_dir("writer");
        let mut w = Writer::new(&dir);
        let t0 = Instant::now();

        let idle = Snapshot::idle();
        assert!(w.publish_at(idle.clone(), t0, 100));
        // Unchanged within HEARTBEAT -> skipped
        assert!(!w.publish_at(idle.clone(), t0 + Duration::from_secs(2), 102));
        // Unchanged at HEARTBEAT -> written
        assert!(w.publish_at(idle, t0 + HEARTBEAT, 105));

        // State change -> written immediately
        let active = Snapshot::from_activity(true, true, false, Some("The Finals"));
        assert!(w.publish_at(active, t0 + HEARTBEAT + Duration::from_secs(1), 106));
        let content = fs::read_to_string(dir.join(STATE_FILE)).unwrap();
        assert!(content.contains("\"in_match\":true"));
        assert!(content.contains("\"game\":\"The Finals\""));

        // Clear resets to idle
        w.clear();
        let cleared = fs::read_to_string(dir.join(STATE_FILE)).unwrap();
        assert!(cleared.contains("\"game_active\":false"));
        assert!(cleared.contains("\"in_match\":false"));
        assert!(cleared.contains("\"session_kind\":\"idle\""));

        let _ = fs::remove_dir_all(&dir);
    }
}
