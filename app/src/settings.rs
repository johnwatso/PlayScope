//! Server settings shared by the native form and its validation tests.
use std::path::Path;
use crate::push;

#[derive(Clone, PartialEq, Eq)]
pub struct Form {
    pub enabled: bool,
    pub url: String,
    pub org: String,
    pub bucket: String,
    pub token: String,
    pub profile: String,
    pub pc: String,
    pub updates: bool,
}

impl Default for Form {
    fn default() -> Self {
        Self { enabled: false, url: String::new(), org: "home".into(), bucket: "hopwatch".into(), token: String::new(), profile: "auto".into(), pc: push::computer_name(), updates: true }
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
                "profile" => f.profile = value.into(),
                "updates" => f.updates = value != "false" && value != "0",
                "pc" if !value.is_empty() => f.pc = value.into(),
                _ => {},
            }
        }
        f
    }

    /// Fills in the server from the dashboard's Connect link: playscope://connect?url=…&org=…&bucket=…&token=…
    /// The PC name and tuning profile stay as they are. None if the link is incomplete or unsafe.
    pub fn with_link(mut self, link: &str) -> Option<Self> {
        let query = link.strip_prefix("playscope://connect")?.trim_start_matches('/').strip_prefix('?')?;
        self.enabled = true;
        for slot in [&mut self.url, &mut self.org, &mut self.bucket, &mut self.token] { slot.clear() }
        for pair in query.split('&') {
            let (key, value) = pair.split_once('=')?;
            let value = unescape(value)?;
            match key {
                "url" => self.url = value,
                "org" => self.org = value,
                "bucket" => self.bucket = value,
                "token" => self.token = value,
                _ => {},
            }
        }
        self.config().ok()?;
        Some(self)
    }

    fn validate_fields(&self) -> Result<(), String> {
        for (name, value) in [("Server URL", &self.url), ("Organization", &self.org), ("Bucket", &self.bucket), ("Token", &self.token), ("Profile", &self.profile), ("PC name", &self.pc)] {
            if value.chars().any(char::is_control) { return Err(format!("{name} must be a single line.")) }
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
        format!("# PlayScope server settings. Changes apply within a few seconds.\r\nenabled={enabled}\r\nurl={}\r\norg={}\r\nbucket={}\r\ntoken={}\r\nprofile={}\r\npc={}\r\nupdates={}\r\n",
            self.url.trim().trim_end_matches('/'), self.org.trim(), self.bucket.trim(), self.token.trim(), self.profile.trim(), self.pc.trim(), self.updates)
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        self.validate_fields()?;
        if self.enabled { self.config()?; }
        let temp = path.with_extension("ini.tmp");
        std::fs::write(&temp, self.serialize(self.enabled)).map_err(|e| format!("Could not save settings: {e}"))?;
        std::fs::rename(&temp, path).map_err(|e| format!("Could not replace settings: {e}"))
    }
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
        assert_eq!(f.profile, "undervolt");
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
    fn a_connect_link_fills_in_the_server_and_keeps_the_pc() {
        let before = Form { pc: "Living room".into(), profile: "undervolt".into(), enabled: false, ..valid() };
        for path in ["connect?", "connect/?"] {
            let f = before.clone().with_link(&format!("playscope://{path}url=http%3A%2F%2F192.168.1.20%3A8086&org=my%20home&bucket=hopwatch&token=a%2Bb%2Fc%3D%3D")).unwrap();
            assert_eq!((f.url.as_str(), f.org.as_str(), f.token.as_str()), ("http://192.168.1.20:8086", "my home", "a+b/c=="));
            assert_eq!((f.pc.as_str(), f.profile.as_str(), f.enabled), ("Living room", "undervolt", true));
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
