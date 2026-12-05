//! Settings shared by the native form and its validation tests.
use std::path::Path;
use crate::appearance::{Accent, Theme};
use crate::push;

#[derive(Clone, PartialEq, Eq)]
pub struct Form {
    pub enabled: bool,
    pub url: String,
    pub org: String,
    pub bucket: String,
    pub token: String,
    /// Where the dashboard is, from its Connect link. Empty when the server was entered by hand.
    pub dashboard: String,
    pub pc: String,
    pub updates: bool,
    /// The in-game overlay. Off until someone turns it on.
    pub overlay: bool,
    /// Shows or hides it, such as Ctrl+Shift+F10. Empty for none.
    pub hotkey: String,
    pub theme: Theme,
    pub accent: Accent,
}

pub const HOTKEY: &str = "Ctrl+Shift+F10";

impl Default for Form {
    fn default() -> Self {
        Self { enabled: false, url: String::new(), org: "home".into(), bucket: "hopwatch".into(), token: String::new(), dashboard: String::new(), pc: push::computer_name(), updates: true, overlay: false, hotkey: HOTKEY.into(), theme: Theme::default(), accent: Accent::default() }
    }
}

impl Form {
    pub fn parse(text: &str) -> Self {
        let mut f = Self { enabled: true, ..Default::default() };
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else { continue };
            let value = value.trim();
            match key.trim() {
                "enabled" => f.enabled = value != "false" && value != "0",
                "url" => f.url = value.into(),
                "org" => f.org = value.into(),
                "bucket" => f.bucket = value.into(),
                "token" => f.token = value.into(),
                "dashboard" if is_origin(value) => f.dashboard = value.into(),
                "updates" => f.updates = value != "false" && value != "0",
                "overlay" => f.overlay = value == "true" || value == "1",
                "overlay_hotkey" => f.hotkey = value.into(),
                "theme" => f.theme = Theme::parse(value),
                "accent" => f.accent = Accent::parse(value),
                "pc" if !value.is_empty() => f.pc = value.into(),
                _ => {},
            }
        }
        f
    }

    /// Fills in the server from the dashboard's Connect link: playscope://connect?url=…&org=…&bucket=…&token=…
    /// The PC name stays as it is. None if the link is incomplete or unsafe.
    pub fn with_link(mut self, link: &str) -> Option<Self> {
        let query = link.strip_prefix("playscope://connect")?.trim_start_matches('/').strip_prefix('?')?;
        self.enabled = true;
        for slot in [&mut self.url, &mut self.org, &mut self.bucket, &mut self.token, &mut self.dashboard] { slot.clear() }
        for pair in query.split('&') {
            let (key, value) = pair.split_once('=')?;
            let value = unescape(value)?;
            match key {
                "url" => self.url = value,
                "org" => self.org = value,
                "bucket" => self.bucket = value,
                "token" => self.token = value,
                "dashboard" if is_origin(&value) => self.dashboard = value,
                _ => {},
            }
        }
        self.config().ok()?;
        Some(self)
    }

    /// The address to open: the one the Connect link gave, or else the usual port on the same server.
    pub fn dashboard_url(&self) -> Option<String> {
        if !self.enabled { return None }
        if is_origin(&self.dashboard) { return Some(self.dashboard.clone()) }
        let host = self.config().ok()?.host;
        Some(format!("http://{host}:3060"))
    }

    fn validate_fields(&self) -> Result<(), String> {
        for (name, value) in [("Server URL", &self.url), ("Organization", &self.org), ("Bucket", &self.bucket), ("Token", &self.token), ("PC name", &self.pc), ("Overlay shortcut", &self.hotkey)] {
            if value.chars().any(char::is_control) { return Err(format!("{name} must be a single line.")) }
        }
        if !self.hotkey.trim().is_empty() && hotkey(&self.hotkey).is_none() {
            return Err(format!("That overlay shortcut can't be used. Try one like {HOTKEY} or Alt+O, or leave it empty for none."))
        }
        Ok(())
    }

    pub fn config(&self) -> Result<push::Config, String> {
        self.validate_fields()?;
        let authority = self.url.trim().strip_prefix("http://").ok_or("Use an http:// InfluxDB LAN address (port 8086).")?.trim_end_matches('/');
        let (host, port) = authority.rsplit_once(':').unwrap_or((authority, "80"));
        if host.is_empty() || !host.bytes().all(|b| b.is_ascii_alphanumeric() || b".-".contains(&b)) || port.parse::<u16>().ok().filter(|p| *p > 0).is_none() {
            return Err("Use an HTTP hostname or IPv4 address, e.g. http://192.168.1.10:8086 (no path).".into())
        }
        if self.org.trim().is_empty() { return Err("Enter your InfluxDB organization.".into()) }
        if self.bucket.trim().is_empty() { return Err("Enter your InfluxDB bucket.".into()) }
        if self.token.trim().is_empty() { return Err("Enter a write-only InfluxDB API token.".into()) }
        push::parse_config(&self.serialize(true)).ok_or("Check the server settings.".into())
    }

    fn serialize(&self, enabled: bool) -> String {
        format!("# PlayScope settings. Changes apply within a few seconds.\r\nenabled={enabled}\r\nurl={}\r\norg={}\r\nbucket={}\r\ntoken={}\r\ndashboard={}\r\npc={}\r\nupdates={}\r\noverlay={}\r\noverlay_hotkey={}\r\ntheme={}\r\naccent={}\r\n",
            self.url.trim().trim_end_matches('/'), self.org.trim(), self.bucket.trim(), self.token.trim(), self.dashboard.trim(), self.pc.trim(), self.updates, self.overlay, self.hotkey.trim(), self.theme.name(), self.accent.name())
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        self.validate_fields()?;
        if self.enabled { self.config()?; }
        let temp = path.with_extension("ini.tmp");
        std::fs::write(&temp, self.serialize(self.enabled)).map_err(|e| format!("Could not save settings: {e}"))?;
        std::fs::rename(&temp, path).map_err(|e| format!("Could not replace settings: {e}"))
    }
}

/// "Ctrl+Shift+F10" to the modifiers and key that Windows' RegisterHotKey takes.
/// Letters and digits need Ctrl or Alt, because the game no longer gets the keys it is made of.
pub fn hotkey(text: &str) -> Option<(u32, u32)> {
    let (mut modifiers, mut key) = (0, None);
    for part in text.split('+') {
        let part = part.trim().to_ascii_uppercase();
        let modifier = match part.as_str() { "ALT" => 1, "CTRL" | "CONTROL" => 2, "SHIFT" => 4, _ => 0 };
        if modifier != 0 { modifiers |= modifier; continue }
        let named = match part.as_str() {
            "PAGEUP" => 0x21, "PAGEDOWN" => 0x22, "END" => 0x23, "HOME" => 0x24, "INSERT" => 0x2D, "DELETE" => 0x2E,
            _ => 0,
        };
        let function = part.strip_prefix('F').and_then(|n| n.parse::<u32>().ok()).filter(|n| (1..=24).contains(n));
        let code = match (named, function, part.as_bytes()) {
            (1.., ..) => named,
            (_, Some(n), _) => 0x6F + n,
            (.., [c]) if c.is_ascii_alphanumeric() => *c as u32,
            _ => return None,
        };
        if key.replace(code).is_some() { return None }
    }
    let key = key?;
    (modifiers & 3 != 0 || !(0x30..=0x5A).contains(&key)).then_some((modifiers, key))
}

/// http(s)://host or http(s)://host:port and nothing else, because it is handed to Windows to open.
fn is_origin(s: &str) -> bool {
    let Some(rest) = s.strip_prefix("http://").or_else(|| s.strip_prefix("https://")) else { return false };
    let (host, port) = rest.split_once(':').map_or((rest, None), |(h, p)| (h, Some(p)));
    !host.is_empty() && host.bytes().all(|b| b.is_ascii_alphanumeric() || b".-".contains(&b)) && port.map_or(true, |p| p.parse::<u16>().is_ok_and(|p| p > 0))
}

/// Decodes %XX. None if it is cut short or isn't text.
fn unescape(s: &str) -> Option<String> {
    let mut bytes = s.bytes();
    let mut out = Vec::new();
    while let Some(b) = bytes.next() {
        out.push(if b == b'%' {
            let (high, low) = (bytes.next()? as char, bytes.next()? as char);
            (high.to_digit(16)? * 16 + low.to_digit(16)?) as u8
        } else { b });
    }
    String::from_utf8(out).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn valid() -> Form { Form { enabled: true, url: "http://192.168.1.10:8086/".into(), token: "test=token".into(), ..Default::default() } }
    #[test]
    fn loads_legacy_settings_and_preserves_token() {
        let f = Form::parse("# old file\nurl=http://server:8086\norg=home\nbucket=hopwatch\ntoken=abc==\nprofile=undervolt\n");
        assert!(f.enabled);
        assert_eq!(f.token, "abc==");
        assert!(f.config().is_ok());
    }
    #[test]
    fn pc_name_survives_a_save_and_must_be_a_single_line() {
        let f = Form { pc: "Living room".into(), ..valid() };
        assert_eq!(Form::parse(&f.serialize(true)).pc, "Living room");
        assert_eq!(f.config().unwrap().pc, "Living room");
        assert_eq!(Form::parse("url=http://server:8086\n").pc, push::computer_name());
        assert!(Form { pc: "a\nb".into(), ..valid() }.config().is_err());
    }
    #[test]
    fn update_checks_are_on_until_turned_off() {
        assert!(Form::parse("url=http://server:8086\n").updates);
        assert!(!Form::parse(&Form { updates: false, ..valid() }.serialize(true)).updates);
    }
    #[test]
    fn the_overlay_is_off_until_turned_on() {
        assert!(!Form::default().overlay);
        assert!(!Form::parse("url=http://server:8086\n").overlay);
        assert!(Form::parse(&Form { overlay: true, ..valid() }.serialize(true)).overlay);
        // It doesn't need a dashboard.
        assert!(Form::parse(&Form { overlay: true, ..Default::default() }.serialize(false)).overlay);
    }
    #[test]
    fn the_theme_follows_windows_until_chosen_and_is_kept() {
        let f = Form::parse("url=http://server:8086\n");
        assert_eq!((f.theme, f.accent), (Theme::System, Accent::Green));
        let saved = Form { theme: Theme::Light, accent: Accent::Rose, ..valid() }.serialize(true);
        let f = Form::parse(&saved);
        assert_eq!((f.theme, f.accent), (Theme::Light, Accent::Rose));
        // Connecting to a dashboard leaves them alone, and the uploader doesn't mind them.
        let f = f.with_link("playscope://connect?url=http%3A%2F%2Fnas%3A8086&org=home&bucket=hopwatch&token=t").unwrap();
        assert_eq!((f.theme, f.accent), (Theme::Light, Accent::Rose));
        assert!(push::parse_config(&saved).is_some());
        assert_eq!(Form::parse("theme=sepia\naccent=\n").theme, Theme::System);
    }
    #[test]
    fn reads_shortcuts() {
        assert_eq!(hotkey(HOTKEY), Some((6, 0x79)));
        assert_eq!(hotkey("alt + o"), Some((1, 0x4F)));
        assert_eq!(hotkey("Insert"), Some((0, 0x2D)));
        assert_eq!(hotkey("F"), None);
        for bad in ["", "W", "Shift+W", "5", "Ctrl", "Ctrl+", "Ctrl+A+B", "F25", "F0", "Ctrl+Nonsense"] { assert_eq!(hotkey(bad), None, "{bad}") }
    }
    #[test]
    fn the_shortcut_is_kept_and_can_be_none() {
        assert_eq!(Form::parse("overlay=true\n").hotkey, HOTKEY);
        for text in ["Alt+O", ""] {
            assert_eq!(Form::parse(&Form { hotkey: text.into(), ..valid() }.serialize(true)).hotkey, text);
            assert!(Form { hotkey: text.into(), ..valid() }.validate_fields().is_ok());
        }
        assert!(Form { hotkey: "W".into(), ..valid() }.validate_fields().is_err());
    }
    #[test]
    fn a_connect_link_fills_in_the_server_and_keeps_the_pc() {
        let before = Form { pc: "Living room".into(), dashboard: "http://old:3060".into(), enabled: false, ..valid() };
        for path in ["connect?", "connect/?"] {
            let f = before.clone().with_link(&format!("playscope://{path}url=http%3A%2F%2F192.168.1.20%3A8086&org=my%20home&bucket=hopwatch&token=a%2Bb%2Fc%3D%3D")).unwrap();
            assert_eq!((f.url.as_str(), f.org.as_str(), f.token.as_str()), ("http://192.168.1.20:8086", "my home", "a+b/c=="));
            assert_eq!((f.pc.as_str(), f.dashboard.as_str(), f.enabled), ("Living room", "", true));
        }
    }
    #[test]
    fn the_dashboard_address_comes_from_the_link_or_is_guessed_and_is_only_ever_a_web_address() {
        let link = "playscope://connect?url=http%3A%2F%2Fnas%3A8086&org=home&bucket=hopwatch&token=t&dashboard=";
        let f = valid().with_link(&format!("{link}https%3A%2F%2Fgames.example.com")).unwrap();
        assert_eq!(Form::parse(&f.serialize(true)).dashboard_url().unwrap(), "https://games.example.com");
        assert_eq!(valid().dashboard_url().unwrap(), "http://192.168.1.10:3060");
        assert_eq!(Form { enabled: false, ..valid() }.dashboard_url(), None);
        for bad in ["file%3A%2F%2F%2FC%3A%2FWindows%2Fnotepad.exe", "http%3A%2F%2Fhost%2F%22%20x", "http%3A%2F%2Fuser%40host", "calc.exe", "http%3A%2F%2Fhost%3A0"] {
            assert_eq!(valid().with_link(&format!("{link}{bad}")).unwrap().dashboard_url().unwrap(), "http://nas:3060", "{bad}");
        }
    }
    #[test]
    fn a_bad_connect_link_is_refused() {
        for link in ["", "playscope://other?url=x", "playscope://connect", "playscope://connect?",
            "playscope://connect?url=http%3A%2F%2Fhost%3A8086&org=home&bucket=hopwatch", // no token: never reuse the saved one
            "playscope://connect?url=https%3A%2F%2Fhost&org=home&bucket=hopwatch&token=t",
            "playscope://connect?url=http%3A%2F%2Fhost%3A8086&org=home&bucket=hopwatch&token=t%0D%0Aenabled=true",
            "playscope://connect?url=http%3A%2F%2Fhost%3A8086&org=home&bucket=hopwatch&token=t%2"] {
            assert!(valid().with_link(link).is_none(), "{link}");
        }
    }
    #[test]
    fn rejects_invalid_or_unsafe_input() {
        for url in ["https://host:8086", "http://", "http://host:0", "http://host:65536", "http://host/api", "http://user@host", "http://host?x=1", "http://host\r\nx:1"] {
            let mut f=valid(); f.url=url.into(); assert!(f.config().is_err(), "{url}");
        }
        let mut f=valid(); f.token="abc\r\nInjected: yes".into(); assert!(f.config().is_err());
        let mut f=valid(); f.org.clear(); assert!(f.config().is_err());
        let mut f=valid(); f.bucket.clear(); assert!(f.config().is_err());
        let mut f=valid(); f.token.clear(); assert!(f.config().is_err());
    }
    #[test]
    fn saves_disabled_standalone_and_replaces_existing_file() {
        let dir=std::env::temp_dir().join(format!("playscope-settings-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path=dir.join("push.ini");
        Form::default().save(&path).unwrap();
        assert!(Form::parse(&std::fs::read_to_string(&path).unwrap()) == Form::default());
        valid().save(&path).unwrap();
        let saved=Form::parse(&std::fs::read_to_string(&path).unwrap());
        assert_eq!(saved.config().unwrap().token, "test=token");
        assert_eq!(saved.url, "http://192.168.1.10:8086");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
