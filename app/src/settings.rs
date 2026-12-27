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
    /// Where on the screen the overlay sits: top-center, top-left, top-right, bottom-left, bottom-right.
    pub overlay_position: String,
    /// Shows or hides it, such as Ctrl+Shift+F10. Empty for none.
    pub hotkey: String,
    pub theme: Theme,
    pub accent: Accent,
    /// Games recorded their own way: programs of other stores as play sessions, and Steam games
    /// as play sessions, online matches only or not at all, instead of by what Steam says they are.
    pub play: Vec<PlayGame>,
    /// Steam games are recorded by what Steam says they are: single-player ones as play sessions,
    /// games with both outside their online matches. On unless turned off.
    pub auto_play: bool,
}

/// A game recorded its own way: a Steam install by its app id, or a program of another store by its file name,
/// always recorded as play sessions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlayGame {
    Steam { app: u32, name: String, mode: Mode },
    Program { exe: String, name: String },
}

/// How a Steam game is recorded, instead of by what Steam says it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// A play session while it runs, whatever its network traffic.
    Play,
    /// Only its online matches.
    Matches,
    /// Nothing.
    Ignore,
}

impl Mode {
    fn name(self) -> &'static str { match self { Mode::Play => "play", Mode::Matches => "matches", Mode::Ignore => "ignore" } }
    fn parse(value: &str) -> Option<Self> {
        match value { "play" => Some(Mode::Play), "matches" => Some(Mode::Matches), "ignore" => Some(Mode::Ignore), _ => None }
    }
}

/// More than anyone plays, and the settings file stays small.
pub const PLAY_GAMES: usize = 50;

/// Launchers, stores and tools: never a game, so they can't be added by name.
const NOT_GAMES: &[&str] = &["steam.exe", "steamwebhelper.exe", "epicgameslauncher.exe", "epicwebhelper.exe", "xboxpcapp.exe",
    "gamingservices.exe", "xboxapp.exe", "battle.net.exe", "eadesktop.exe", "origin.exe", "ubisoftconnect.exe", "upc.exe",
    "galaxyclient.exe", "riotclientservices.exe", "explorer.exe", "playscope.exe", "presentmon.exe", "discord.exe", "obs64.exe",
    "chrome.exe", "msedge.exe", "firefox.exe", "taskmgr.exe", "cmd.exe", "powershell.exe"];

/// A launcher, store, browser or other program that is never a game.
pub fn not_a_game(exe: &str) -> bool { NOT_GAMES.contains(&exe.to_lowercase().as_str()) }

/// For a name shown and kept in comma-separated files: one line, no commas, quotes or bars.
fn clean_name(name: &str) -> String {
    name.chars().map(|c| if c.is_control() || matches!(c, ',' | '"' | '|') { ' ' } else { c }).collect::<String>()
        .split_whitespace().collect::<Vec<_>>().join(" ").chars().take(64).collect()
}

impl PlayGame {
    /// A program of another store, by its file name as Task Manager shows it, such as eldenring.exe.
    pub fn program(exe: &str, name: &str) -> Result<Self, String> {
        let exe = exe.trim().trim_matches('"');
        let exe = exe.rsplit(['\\', '/']).next().unwrap_or_default().to_lowercase();
        if exe.is_empty() { return Err("Enter the game's program, such as eldenring.exe.".into()) }
        if !exe.ends_with(".exe") || exe.len() <= 4 || exe.len() > 64 || exe.chars().any(|c| c.is_control() || matches!(c, ',' | '"' | '|' | ':' | '*' | '?' | '<' | '>')) {
            return Err("Enter the game's program as Task Manager shows it under Details, such as eldenring.exe.".into())
        }
        if NOT_GAMES.contains(&exe.as_str()) { return Err(format!("{exe} isn't a game, so it can't be recorded.")) }
        let name = match clean_name(name) { n if n.is_empty() => clean_name(&exe[..exe.len() - 4]), n => n };
        Ok(PlayGame::Program { exe, name })
    }

    /// A Steam game recorded as play sessions.
    pub fn steam(app: u32, name: &str) -> Option<Self> { Self::steam_as(app, name, Mode::Play) }

    pub fn steam_as(app: u32, name: &str, mode: Mode) -> Option<Self> {
        let name = clean_name(name);
        (app > 0 && !name.is_empty()).then_some(PlayGame::Steam { app, name, mode })
    }

    /// How it is recorded. Programs of other stores are always play sessions.
    pub fn mode(&self) -> Mode { match self { PlayGame::Steam { mode, .. } => *mode, PlayGame::Program { .. } => Mode::Play } }

    /// Stays the same when the name changes: what a play session remembers it was started by.
    pub fn key(&self) -> String {
        match self { PlayGame::Steam { app, .. } => format!("steam:{app}"), PlayGame::Program { exe, .. } => format!("exe:{exe}") }
    }

    pub fn name(&self) -> &str { match self { PlayGame::Steam { name, .. } | PlayGame::Program { name, .. } => name } }

    /// The same game, whatever it is called.
    pub fn same(&self, other: &PlayGame) -> bool {
        match (self, other) {
            (PlayGame::Steam { app: a, .. }, PlayGame::Steam { app: b, .. }) => a == b,
            (PlayGame::Program { exe: a, .. }, PlayGame::Program { exe: b, .. }) => a == b,
            _ => false,
        }
    }

    /// What it is in the list of chosen games.
    pub fn label(&self) -> String {
        match self {
            PlayGame::Steam { name, mode, .. } => format!("{name} · {}", match mode { Mode::Play => "Play sessions", Mode::Matches => "Online matches only", Mode::Ignore => "Not recorded" }),
            PlayGame::Program { exe, name } => format!("{name} ({exe})"),
        }
    }

    /// A `steam=` line: a Steam game recorded some other way than as play sessions.
    /// Kept apart from `play=` so that versions before 0.13 don't record it as play sessions.
    fn parse_steam(value: &str) -> Option<Self> {
        let mut parts = value.splitn(3, '|');
        let (app, mode, name) = (parts.next()?.trim().parse().ok()?, Mode::parse(parts.next()?.trim())?, parts.next().unwrap_or(""));
        if mode == Mode::Play { return None }
        Self::steam_as(app, name, mode)
    }

    fn parse(value: &str) -> Option<Self> {
        let mut parts = value.splitn(3, '|');
        match (parts.next()?.trim(), parts.next()?.trim(), parts.next().unwrap_or("")) {
            ("steam", app, name) => PlayGame::steam(app.parse().ok()?, name),
            ("exe", exe, name) => PlayGame::program(exe, name).ok(),
            _ => None,
        }
    }

    fn serialize(&self) -> String {
        match self {
            PlayGame::Steam { app, name, mode: Mode::Play } => format!("play=steam|{app}|{name}"),
            PlayGame::Steam { app, name, mode } => format!("steam={app}|{}|{name}", mode.name()),
            PlayGame::Program { exe, name } => format!("play=exe|{exe}|{name}"),
        }
    }
}

/// Adds a game unless it is there already. Err says why not.
pub fn add_play(list: &mut Vec<PlayGame>, game: PlayGame) -> Result<(), String> {
    if list.iter().any(|g| g.same(&game)) { return Err(format!("{} is already in the list.", game.name())) }
    if list.len() >= PLAY_GAMES { return Err(format!("At most {PLAY_GAMES} games can be chosen.")) }
    list.push(game);
    Ok(())
}

pub const HOTKEY: &str = "Ctrl+Shift+F10";

impl Default for Form {
    fn default() -> Self {
        Self { enabled: false, url: String::new(), org: "home".into(), bucket: "hopwatch".into(), token: String::new(), dashboard: String::new(), pc: push::computer_name(), updates: true, overlay: false, overlay_position: "top-center".into(), hotkey: HOTKEY.into(), theme: Theme::default(), accent: Accent::default(), play: Vec::new(), auto_play: true }
    }
}

impl Form {
    /// Only these fields belong to the connection form. Other controls have independent actions.
    pub fn copy_connection(&mut self, source: &Self) {
        self.enabled = source.enabled;
        self.url.clone_from(&source.url);
        self.org.clone_from(&source.org);
        self.bucket.clone_from(&source.bucket);
        self.token.clone_from(&source.token);
        self.pc.clone_from(&source.pc);
        self.dashboard.clone_from(&source.dashboard);
    }

    pub fn parse(text: &str) -> Self {
        let mut f = Self { enabled: true, ..Default::default() };
        let protected_token = text
            .lines()
            .filter_map(|line| line.split_once('='))
            .any(|(key, _)| key.trim() == "token_dpapi");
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
                "overlay_position" if !value.is_empty() => f.overlay_position = value.into(),
                "auto_play" => f.auto_play = value != "false" && value != "0",
                "overlay_hotkey" => f.hotkey = value.into(),
                "theme" => f.theme = Theme::parse(value),
                "accent" => f.accent = Accent::parse(value),
                "pc" if !value.is_empty() => f.pc = value.into(),
                "play" => if let Some(game) = PlayGame::parse(value) { let _ = add_play(&mut f.play, game); },
                "steam" => if let Some(game) = PlayGame::parse_steam(value) { let _ = add_play(&mut f.play, game); },
                _ => {},
            }
        }
        if protected_token {
            f.token = push::stored_token(text).unwrap_or_default();
        }
        f
    }

    /// Reads persisted settings after startup migration; plaintext credentials are a rejected downgrade.
    pub fn parse_saved(text: &str) -> Self {
        let mut form = Self::parse(text);
        let protected = text
            .lines()
            .filter_map(|line| line.split_once('='))
            .any(|(key, _)| key.trim() == "token_dpapi");
        let plaintext = text
            .lines()
            .filter_map(|line| line.split_once('='))
            .find(|(key, _)| key.trim() == "token")
            .is_some_and(|(_, token)| !token.trim().is_empty());
        if plaintext && !protected {
            form.enabled = false;
            form.token.clear();
        }
        form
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
        let host = self.saved_config().ok()?.host;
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

    /// Where to upload to.
    pub fn config(&self) -> Result<push::Config, String> { self.destination(false) }

    /// The same for settings already saved, whose address may be from before HTTPS was needed: its rows wait on this PC.
    pub fn saved_config(&self) -> Result<push::Config, String> { self.destination(true) }

    fn destination(&self, remote_http: bool) -> Result<push::Config, String> {
        self.validate_fields()?;
        let trimmed = self.url.trim();
        let (secure, rest) = if let Some(r) = trimmed.strip_prefix("https://") { (true, r) }
            else if let Some(r) = trimmed.strip_prefix("http://") { (false, r) }
            else { return Err("Use an http:// or https:// server address.".into()) };
        let (authority, raw_path) = match rest.find('/') { Some(i) => (&rest[..i], &rest[i..]), None => (rest, "") };
        let path = raw_path.trim_end_matches('/');
        if !path.is_empty() && (!path.bytes().all(|b| b.is_ascii_alphanumeric() || b"/-_.".contains(&b)) || path.contains("..")) {
            return Err("Server path contains invalid characters.".into())
        }
        let default_port = if secure { "443" } else { "80" };
        let (host, port) = authority.rsplit_once(':').unwrap_or((authority, default_port));
        if host.is_empty() || !host.bytes().all(|b| b.is_ascii_alphanumeric() || b".-".contains(&b)) || port.parse::<u16>().ok().filter(|p| *p > 0).is_none() {
            return Err("Use an HTTP(S) hostname or IPv4 address, e.g. https://playscope.example.com/api/ingest.".into())
        }
        if !remote_http && !secure && !push::is_loopback_host(host) {
            return Err(push::REMOTE_HTTP_ERROR.into())
        }
        if path.is_empty() && self.org.trim().is_empty() { return Err("Enter your InfluxDB organization.".into()) }
        if path.is_empty() && self.bucket.trim().is_empty() { return Err("Enter your InfluxDB bucket.".into()) }
        if self.token.trim().is_empty() { return Err("Enter an upload token.".into()) }
        let text = self.serialize(true);
        if remote_http { push::parse_destination(&text) } else { push::parse_config(&text) }.ok_or("Check the server settings.".into())
    }

    fn serialize(&self, enabled: bool) -> String {
        format!("# PlayScope settings. Changes apply within a few seconds.\r\nenabled={enabled}\r\nurl={}\r\norg={}\r\nbucket={}\r\ntoken={}\r\ndashboard={}\r\npc={}\r\nupdates={}\r\noverlay={}\r\noverlay_position={}\r\noverlay_hotkey={}\r\ntheme={}\r\naccent={}\r\nauto_play={}\r\n",
            self.url.trim().trim_end_matches('/'), self.org.trim(), self.bucket.trim(), self.token.trim(), self.dashboard.trim(), self.pc.trim(), self.updates, self.overlay, self.overlay_position.trim(), self.hotkey.trim(), self.theme.name(), self.accent.name(), self.auto_play)
            + &self.play.iter().map(|g| format!("{}\r\n", g.serialize())).collect::<String>()
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        self.validate_fields()?;
        // An HTTP address saved before HTTPS was needed doesn't stop other settings from being changed.
        let kept = || std::fs::read_to_string(path).is_ok_and(|text| Self::parse_saved(&text).url == self.url);
        if self.enabled && self.saved_config()?.remote_http() && !kept() { return Err(push::REMOTE_HTTP_ERROR.into()) }
        let temp = path.with_extension("ini.tmp");
        let plain = self.serialize(self.enabled);
        let saved = push::protect_legacy_token(&plain)?.unwrap_or(plain);
        std::fs::write(&temp, saved).map_err(|e| format!("Could not save settings: {e}"))?;
        std::fs::rename(&temp, path).map_err(|e| format!("Could not replace settings: {e}"))
    }
}

/// Upgrades an existing plaintext token before any worker or UI reads the settings.
pub fn protect_saved_token(path: &Path) -> Result<(), String> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(format!("Could not read existing settings: {error}")),
    };
    let Some(protected) = push::protect_legacy_token(&text)? else {
        return Ok(());
    };
    let temp = path.with_extension("ini.tmp");
    std::fs::write(&temp, protected)
        .map_err(|error| format!("Could not protect existing settings: {error}"))?;
    std::fs::rename(&temp, path)
        .map_err(|error| format!("Could not replace existing settings: {error}"))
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
    fn valid() -> Form { Form { enabled: true, url: "https://192.168.1.10:8086/".into(), token: "test=token".into(), ..Default::default() } }
    #[test]
    fn connection_edits_do_not_change_unrelated_settings() {
        let mut saved = Form { hotkey: "Alt+F5".into(), overlay: true, ..Form::default() };
        let edit = Form { hotkey: "unfinished shortcut".into(), pc: "Desk".into(), ..valid() };
        saved.copy_connection(&edit);
        assert_eq!(saved.pc, "Desk");
        assert_eq!(saved.hotkey, "Alt+F5");
        assert!(saved.overlay && saved.enabled);
        assert!(saved.config().is_ok());
    }

    #[test]
    fn loads_legacy_settings_but_rejects_remote_http() {
        let f = Form::parse("# old file\nurl=http://server:8086\norg=home\nbucket=hopwatch\ntoken=abc==\nprofile=undervolt\n");
        assert!(f.enabled);
        assert_eq!(f.token, "abc==");
        assert_eq!(f.config().unwrap_err(), push::REMOTE_HTTP_ERROR);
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
    fn steam_games_are_recorded_by_themselves_until_turned_off() {
        assert!(Form::default().auto_play);
        assert!(Form::parse("url=http://server:8086\n").auto_play); // settings from before it existed
        assert!(!Form::parse(&Form { auto_play: false, ..valid() }.serialize(true)).auto_play);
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
        let f = f.with_link("playscope://connect?url=https%3A%2F%2Fnas%3A8086&org=home&bucket=hopwatch&token=t").unwrap();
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
            let f = before.clone().with_link(&format!("playscope://{path}url=https%3A%2F%2F192.168.1.20%3A8086&org=my%20home&bucket=hopwatch&token=a%2Bb%2Fc%3D%3D")).unwrap();
            assert_eq!((f.url.as_str(), f.org.as_str(), f.token.as_str()), ("https://192.168.1.20:8086", "my home", "a+b/c=="));
            assert_eq!((f.pc.as_str(), f.dashboard.as_str(), f.enabled), ("Living room", "", true));
        }
    }
    #[test]
    fn the_dashboard_address_comes_from_the_link_or_is_guessed_and_is_only_ever_a_web_address() {
        let link = "playscope://connect?url=https%3A%2F%2Fnas%3A8086&org=home&bucket=hopwatch&token=t&dashboard=";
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
            "playscope://connect?url=http%3A%2F%2F192.168.1.20%3A8086&org=home&bucket=hopwatch&token=t",
            "playscope://connect?url=ftp%3A%2F%2Fhost&org=home&bucket=hopwatch&token=t",
            "playscope://connect?url=http%3A%2F%2Fhost%3A8086&org=home&bucket=hopwatch&token=t%0D%0Aenabled=true",
            "playscope://connect?url=http%3A%2F%2Fhost%3A8086&org=home&bucket=hopwatch&token=t%2"] {
            assert!(valid().with_link(link).is_none(), "{link}");
        }
    }
    #[test]
    fn rejects_invalid_or_unsafe_input() {
        for url in ["ftp://host:8086", "http://", "http://host:0", "http://host:65536", "http://host/bad path", "http://host/../x", "http://user@host", "http://host?x=1", "http://host\r\nx:1"] {
            let mut f=valid(); f.url=url.into(); assert!(f.config().is_err(), "{url}");
        }
        let mut f = valid(); f.url = "https://playscope.example.com/api/ingest".into(); f.org.clear(); f.bucket.clear();
        assert!(f.config().is_ok());
        for url in ["http://127.0.0.1:8086", "http://localhost:8086"] {
            let mut f = valid(); f.url = url.into(); assert!(f.config().is_ok(), "{url}");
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
        let text=std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("token_dpapi=") && !text.contains("test=token"));
        let saved=Form::parse(&text);
        assert_eq!(saved.config().unwrap().token, "test=token");
        assert_eq!(saved.url, "https://192.168.1.10:8086");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn an_address_from_before_https_was_needed_keeps_working_settings_but_cant_be_entered() {
        let dir=std::env::temp_dir().join(format!("playscope-settings-http-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path=dir.join("push.ini");
        std::fs::write(&path, "enabled=true\nurl=http://192.168.1.10:8086\norg=home\nbucket=hopwatch\ntoken=t\npc=Den\n").unwrap();
        protect_saved_token(&path).unwrap();
        let read=|| Form::parse_saved(&std::fs::read_to_string(&path).unwrap());
        // The theme and everything else can still be changed, and the dashboard opened.
        Form { theme: Theme::Light, updates: false, ..read() }.save(&path).unwrap();
        let saved=read();
        assert_eq!((saved.enabled, saved.theme, saved.updates, saved.token.as_str()), (true, Theme::Light, false, "t"));
        assert_eq!(saved.dashboard_url().unwrap(), "http://192.168.1.10:3060");
        assert_eq!(saved.saved_config().unwrap().pc, "Den");
        // It is no address to upload to, and neither is another one like it.
        assert_eq!(saved.config().unwrap_err(), push::REMOTE_HTTP_ERROR);
        let other=Form { url: "http://192.168.1.11:8086".into(), ..saved.clone() };
        assert_eq!(other.save(&path).unwrap_err(), push::REMOTE_HTTP_ERROR);
        assert!(read() == saved);
        Form { url: "https://playscope.example.com/api/ingest".into(), ..saved }.save(&path).unwrap();
        assert!(read().config().is_ok());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn upgrades_a_legacy_token_without_losing_settings() {
        let dir=std::env::temp_dir().join(format!("playscope-settings-upgrade-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path=dir.join("push.ini");
        std::fs::write(&path, "url=https://playscope.example.com/api/ingest\ntoken=legacy-secret\npc=Living room\n").unwrap();
        protect_saved_token(&path).unwrap();
        let text=std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("token_dpapi=") && !text.contains("legacy-secret"));
        let saved=Form::parse(&text);
        assert_eq!((saved.token.as_str(), saved.pc.as_str()), ("legacy-secret", "Living room"));
        assert!(Form::parse_saved(&text) == saved);
        let downgraded=Form::parse_saved("url=https://attacker.example/api/ingest\ntoken=attacker-token\n");
        assert!(!downgraded.enabled && downgraded.token.is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn chosen_games_are_kept_and_checked() {
        let mut play = Vec::new();
        add_play(&mut play, PlayGame::steam(1250410, "Microsoft Flight Simulator").unwrap()).unwrap();
        add_play(&mut play, PlayGame::program(r"C:\Games\ELDEN RING\Game\EldenRing.exe", "").unwrap()).unwrap();
        add_play(&mut play, PlayGame::program("FlightSimulator2024.exe", "Flight, \"Sim\" | 2024").unwrap()).unwrap();
        assert!(add_play(&mut play, PlayGame::program("eldenring.exe", "Another name").unwrap()).is_err());
        assert!(add_play(&mut play, PlayGame::steam(1250410, "Renamed").unwrap()).is_err());
        let f = Form { play: play.clone(), ..valid() };
        let back = Form::parse(&f.serialize(true));
        assert_eq!(back.play, play);
        assert_eq!(back.play[1], PlayGame::Program { exe: "eldenring.exe".into(), name: "eldenring".into() });
        assert_eq!(back.play[2].name(), "Flight Sim 2024");
        assert_eq!((back.play[0].key(), back.play[1].key()), ("steam:1250410".to_string(), "exe:eldenring.exe".to_string()));
        assert_eq!(back.play[0].label(), "Microsoft Flight Simulator · Play sessions");
        // Steam games recorded some other way keep their own lines, which older versions skip.
        let mut more = play.clone();
        add_play(&mut more, PlayGame::steam_as(730, "Counter-Strike 2", Mode::Matches).unwrap()).unwrap();
        add_play(&mut more, PlayGame::steam_as(1091500, "Cyberpunk 2077", Mode::Ignore).unwrap()).unwrap();
        let text = Form { play: more.clone(), ..valid() }.serialize(true);
        assert!(text.contains("steam=730|matches|Counter-Strike 2\r\n") && text.contains("steam=1091500|ignore|Cyberpunk 2077\r\n"));
        assert!(text.contains("play=steam|1250410|Microsoft Flight Simulator\r\n"));
        assert_eq!(Form::parse(&text).play, more);
        assert_eq!(Form::parse(&text).play[4].mode(), Mode::Ignore);
        assert_eq!(Form::parse("steam=730|play|X\nsteam=730|other|X\nsteam=0|matches|X\nsteam=730|matches|\n").play, []);
        // Old files have none, and broken lines are left out.
        assert!(Form::parse("url=http://server:8086\n").play.is_empty());
        assert_eq!(Form::parse("play=steam|0|Zero\nplay=steam|x|X\nplay=exe|steam.exe|Steam\nplay=other|1|A\nplay=exe|a.exe|A\n").play,
            [PlayGame::Program { exe: "a.exe".into(), name: "A".into() }]);
        // Launchers, stores, and anything that isn't a program name.
        for exe in ["", "game", ".exe", "Steam.exe", "EpicGamesLauncher.exe", "XboxPcApp.exe", "a,b.exe", "a|b.exe"] {
            assert!(PlayGame::program(exe, "").is_err(), "{exe}");
        }
        assert!(PlayGame::steam(10, " , ").is_none());
        assert!(not_a_game("Chrome.exe") && not_a_game("steam.exe") && !not_a_game("eldenring.exe"));
        let mut full: Vec<PlayGame> = (1..=PLAY_GAMES as u32).map(|n| PlayGame::steam(n, "G").unwrap()).collect();
        assert!(add_play(&mut full, PlayGame::steam(9999, "G").unwrap()).is_err());
    }
}
