//! Recording Manager: copies gameplay recordings from this PC to a network share, names and sorts them by the game and
//! what PlayScope recorded while they were made, and transfers only outside online matches. Videos go straight from
//! this PC to the share, never to the dashboard. Off until turned on, and it only copies until deleting is chosen.
//!
//! No dependencies, so it tests on any OS: rustc --edition 2021 --test src/recordings.rs -o /tmp/recordings && /tmp/recordings
use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

// ---------- settings ----------

pub const FOLDERS: &str = "{Game}/{Season}";
pub const FILE: &str = "{Date} - {Map} - {Mode} - {Time}";
pub const FALLBACK: &str = "Other recordings/{Original}";
/// Seconds after an online match ends before transfers start again.
pub const COOLDOWN: u64 = 120;
pub const SOURCES: usize = 20;
pub const LABELS: usize = 100;

/// What to do while a game runs whose online matches PlayScope can't see: one added by its program, or a Steam game
/// chosen to be recorded as play sessions. Their network traffic isn't looked at, so a match in them can't be told apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Undetected { #[default] Wait, Transfer }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LabelKind { Season, Version }

/// A season or version of a game, typed in by hand, from a date on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Label { pub game: String, pub kind: LabelKind, pub from: String, pub name: String }

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    pub enabled: bool,
    /// Folders recordings are saved in.
    pub sources: Vec<String>,
    /// The network share, such as \\NAS\Gameplay, or a mapped drive.
    pub destination: String,
    /// Folders under the share, and the file's name without its extension.
    pub folders: String,
    pub file: String,
    /// Folders and name together, for a recording whose game isn't known.
    pub fallback: String,
    /// None: the recordings stay on this PC. Some(days): they are deleted from it that many days after they are archived.
    pub delete_after: Option<u32>,
    pub cooldown_secs: u64,
    pub undetected: Undetected,
    /// Waits while any game runs, not only during online matches.
    pub pause_for_games: bool,
    /// Megabytes a second. 0 for no limit.
    pub limit_mbps: u32,
    pub labels: Vec<Label>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { enabled: false, sources: vec![], destination: String::new(), folders: FOLDERS.into(), file: FILE.into(), fallback: FALLBACK.into(),
            delete_after: None, cooldown_secs: COOLDOWN, undetected: Undetected::Wait, pause_for_games: false, limit_mbps: 0, labels: vec![] }
    }
}

fn single_line(s: &str) -> String { s.chars().filter(|c| !c.is_control()).collect::<String>().trim().to_string() }

impl Settings {
    /// Activating deletion or moving its deadline earlier can affect existing archives.
    pub fn earlier_deletion(&self, saved: &Self) -> Option<u32> {
        self.delete_after.filter(|days| saved.delete_after.is_none_or(|before| *days < before))
    }

    pub fn parse(text: &str) -> Self {
        let mut s = Settings::default();
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else { continue };
            let value = value.trim();
            match key.trim() {
                "enabled" => s.enabled = value == "true",
                "source" if !value.is_empty() && s.sources.len() < SOURCES => s.sources.push(value.into()),
                "destination" => s.destination = value.into(),
                "folders" => s.folders = value.into(),
                "file" if !value.is_empty() => s.file = value.into(),
                "fallback" if !value.is_empty() => s.fallback = value.into(),
                "delete_after" => s.delete_after = value.parse().ok().filter(|d| *d <= 3650),
                "cooldown" => if let Ok(n) = value.parse::<u64>() { s.cooldown_secs = n.min(3600) },
                "undetected" => s.undetected = if value == "transfer" { Undetected::Transfer } else { Undetected::Wait },
                "pause_for_games" => s.pause_for_games = value == "true",
                "limit_mbps" => s.limit_mbps = value.parse().unwrap_or(0),
                "label" => if let Some(l) = Label::parse(value) { if s.labels.len() < LABELS { s.labels.push(l) } },
                _ => {}
            }
        }
        s
    }

    pub fn serialize(&self) -> String {
        let mut out = format!("# PlayScope Recording Manager. Changes apply within a few seconds.\r\nenabled={}\r\ndestination={}\r\nfolders={}\r\nfile={}\r\nfallback={}\r\ndelete_after={}\r\ncooldown={}\r\nundetected={}\r\npause_for_games={}\r\nlimit_mbps={}\r\n",
            self.enabled, single_line(&self.destination), single_line(&self.folders), single_line(&self.file), single_line(&self.fallback),
            self.delete_after.map(|d| d.to_string()).unwrap_or_default(), self.cooldown_secs,
            match self.undetected { Undetected::Wait => "wait", Undetected::Transfer => "transfer" }, self.pause_for_games, self.limit_mbps);
        for s in &self.sources { out += &format!("source={}\r\n", single_line(s)) }
        for l in &self.labels { out += &format!("label={}\r\n", l.serialize()) }
        out
    }

    /// Everything that could make a transfer go wrong, in words to show. Paths are checked as text: whether the
    /// share can be reached is a separate test.
    pub fn check(&self) -> Result<(), String> {
        for (name, t) in [("Folders", &self.folders), ("File name", &self.file), ("Name when the game isn't known", &self.fallback)] {
            check_template(t).map_err(|e| format!("{name}: {e}"))?;
        }
        if self.file.trim().is_empty() || self.fallback.trim().is_empty() { return Err("Enter a file name template, such as {Date} - {Time}.".into()) }
        if !self.destination.trim().is_empty() {
            match path_kind(&self.destination) {
                Some(PathKind::Unc) | Some(PathKind::Drive) => {}
                Some(PathKind::Root) => return Err("Choose a folder on the share, not a whole drive.".into()),
                None => return Err("Enter the share as a network address, such as \\\\NAS\\Gameplay, or a folder on a mapped drive, such as Z:\\Gameplay.".into()),
            }
        }
        let dest = norm(&self.destination);
        for (i, s) in self.sources.iter().enumerate() {
            match path_kind(s) {
                Some(PathKind::Unc) | Some(PathKind::Drive) => {}
                Some(PathKind::Root) => return Err(format!("{s} is a whole drive. Choose the folder your recordings are saved in.")),
                None => return Err(format!("{s} isn't a folder path. Use a full path, such as C:\\Users\\you\\Videos\\Radeon ReLive.")),
            }
            let n = norm(s);
            if !dest.is_empty() && (inside(&n, &dest) || inside(&dest, &n)) {
                return Err(format!("{s} and the network share overlap, so recordings could be copied into themselves. Keep them apart."))
            }
            for other in &self.sources[..i] {
                let o = norm(other);
                if inside(&n, &o) || inside(&o, &n) { return Err(format!("{other} and {s} overlap. Keep only the outer folder.")) }
            }
        }
        if self.enabled {
            if self.sources.is_empty() { return Err("Add a folder your recordings are saved in.".into()) }
            if self.destination.trim().is_empty() { return Err("Enter the network share to copy recordings to.".into()) }
        }
        for l in &self.labels { l.check()? }
        Ok(())
    }

    /// The name a manual label gives a game's recordings made on `date` (YYYY-MM-DD), if one covers it.
    pub fn label(&self, game: &str, kind: LabelKind, date: &str) -> Option<&str> {
        self.labels.iter().filter(|l| l.kind == kind && l.game.eq_ignore_ascii_case(game.trim()) && l.from.as_str() <= date)
            .max_by(|a, b| a.from.cmp(&b.from)).map(|l| l.name.as_str())
    }
}

impl Label {
    pub fn new(game: &str, kind: LabelKind, from: &str, name: &str) -> Result<Self, String> {
        let l = Label { game: single_line(game), kind, from: from.trim().into(), name: single_line(name) };
        l.check()?;
        Ok(l)
    }
    fn check(&self) -> Result<(), String> {
        if self.game.is_empty() || self.name.is_empty() { return Err("Enter the game and the name of the season or version.".into()) }
        if [&self.game, &self.name].iter().any(|t| t.contains('|') || t.chars().count() > 64) { return Err("Names can't contain | and are at most 64 characters.".into()) }
        if !is_date(&self.from) { return Err("Enter the date it started as YYYY-MM-DD, such as 2026-09-01.".into()) }
        Ok(())
    }
    fn parse(value: &str) -> Option<Self> {
        let p: Vec<&str> = value.splitn(4, '|').collect();
        let kind = match *p.first()? { "season" => LabelKind::Season, "version" => LabelKind::Version, _ => return None };
        Label::new(p.get(1)?, kind, p.get(2)?, p.get(3)?).ok()
    }
    fn serialize(&self) -> String {
        format!("{}|{}|{}|{}", match self.kind { LabelKind::Season => "season", LabelKind::Version => "version" }, self.game, self.from, self.name)
    }
    /// How it is listed in the settings.
    pub fn text(&self) -> String {
        format!("{} · {} from {} · {}", self.game, match self.kind { LabelKind::Season => "Season", LabelKind::Version => "Version" }, self.from, self.name)
    }
}

fn is_date(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 10 && b[4] == b'-' && b[7] == b'-' && b.iter().enumerate().all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
        && (1..=12).contains(&s[5..7].parse::<u32>().unwrap_or(0)) && (1..=31).contains(&s[8..10].parse::<u32>().unwrap_or(0))
}

// ---------- paths ----------

#[derive(Debug, PartialEq, Eq)]
pub enum PathKind { Unc, Drive, Root }

/// \\server\share\…, X:\…, or a whole drive. None for anything relative or odd. Elsewhere than Windows, for the
/// tests, an absolute path counts as a drive.
pub fn path_kind(p: &str) -> Option<PathKind> {
    let p = p.trim().replace('/', "\\");
    if p.chars().any(|c| c.is_control() || matches!(c, '<' | '>' | '"' | '|' | '?' | '*')) { return None }
    if let Some(rest) = p.strip_prefix("\\\\") {
        let mut parts = rest.split('\\').filter(|s| !s.is_empty());
        let (server, share) = (parts.next()?, parts.next()?);
        if server == "." || server == "?" || share.contains(':') { return None }
        return Some(PathKind::Unc)
    }
    let b = p.as_bytes();
    if b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':' {
        if b.len() == 2 || (b.len() == 3 && b[2] == b'\\') { return Some(PathKind::Root) }
        if b[2] == b'\\' && !p[2..].contains(':') { return Some(PathKind::Drive) }
        return None
    }
    if !cfg!(windows) && p.starts_with('\\') && p.len() > 1 { return Some(PathKind::Drive) }
    None
}

/// Lower case, backslashes, no trailing backslash: for comparing paths as Windows does.
pub fn norm(p: &str) -> String { p.trim().replace('/', "\\").trim_end_matches('\\').to_lowercase() }

/// `a` is `b` or inside it.
pub fn inside(a: &str, b: &str) -> bool { !b.is_empty() && (a == b || a.starts_with(&format!("{b}\\"))) }

fn path_inside(a: &Path, b: &Path) -> bool { inside(&norm(&a.to_string_lossy()), &norm(&b.to_string_lossy())) }

/// Recording files.
pub const VIDEO: &[&str] = &["mp4", "mkv", "mov", "flv", "ts", "m4v", "webm", "avi"];
/// A file being copied to the share, until it has been checked.
pub const PARTIAL: &str = "playscope-partial";
/// Left at the top of the share once something is archived, so a source that turns out to be the share is never read.
pub const MARKER: &str = ".playscope-archive";

pub fn is_video(p: &Path) -> bool {
    let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    !name.starts_with('.') && !name.starts_with('~')
        && p.extension().map(|e| e.to_string_lossy().to_lowercase()).is_some_and(|e| VIDEO.contains(&e.as_str()))
}

/// Where recording programs save by default, found on this PC: (program, folder). `home` is the user's folder,
/// `appdata` their roaming application data, `relive` the folder AMD Software says ReLive saves to.
/// OBS's own settings say where it records.
pub fn common_sources(home: &Path, appdata: &Path, relive: Option<PathBuf>, exists: impl Fn(&Path) -> bool) -> Vec<(String, PathBuf)> {
    let mut found: Vec<(String, PathBuf)> = Vec::new();
    let mut add = |what: &str, p: PathBuf| {
        if exists(&p) && !found.iter().any(|(_, f)| norm(&f.to_string_lossy()) == norm(&p.to_string_lossy())) { found.push((what.into(), p)) }
    };
    if let Some(p) = relive { add("Radeon ReLive", p) }
    for videos in [home.join("Videos"), home.join("OneDrive").join("Videos")] {
        add("Radeon ReLive", videos.join("Radeon ReLive"));
        add("NVIDIA", videos.join("NVIDIA"));
        add("Xbox Game Bar", videos.join("Captures"));
        add("Discord", videos.join("Discord Clips"));
    }
    if let Ok(profiles) = std::fs::read_dir(appdata.join("obs-studio").join("basic").join("profiles")) {
        for profile in profiles.flatten() {
            if let Ok(text) = std::fs::read_to_string(profile.path().join("basic.ini")) {
                for p in obs_folders(&text) { add("OBS", PathBuf::from(p)) }
            }
        }
    }
    found
}

/// The recording folders in an OBS profile's basic.ini.
pub fn obs_folders(ini: &str) -> Vec<String> {
    let mut section = "";
    let mut out = vec![];
    for line in ini.lines() {
        let line = line.trim();
        if line.starts_with('[') { section = line; continue }
        let Some((k, v)) = line.split_once('=') else { continue };
        if (section == "[SimpleOutput]" && k == "FilePath") || (section == "[AdvOut]" && k == "RecFilePath") {
            let v = v.trim();
            if !v.is_empty() && !out.iter().any(|o: &String| norm(o) == norm(v)) { out.push(v.replace('/', "\\")) }
        }
    }
    out
}

// ---------- names ----------

pub const VARIABLES: &[&str] = &["Game", "Season", "Version", "Build", "Date", "Time", "Map", "Mode", "Driver", "GPU", "PC", "FPS", "Original"];

/// What a recording's name can be made of. Empty when it isn't known.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Meta {
    pub game: String, pub season: String, pub version: String, pub build: String, pub date: String, pub time: String,
    pub map: String, pub mode: String, pub driver: String, pub gpu: String, pub pc: String, pub fps: String, pub original: String,
}

impl Meta {
    fn get(&self, var: &str) -> Option<&str> {
        let v = VARIABLES.iter().find(|v| v.eq_ignore_ascii_case(var))?;
        Some(match *v {
            "Game" => &self.game, "Season" => &self.season, "Version" => &self.version, "Build" => &self.build, "Date" => &self.date,
            "Time" => &self.time, "Map" => &self.map, "Mode" => &self.mode, "Driver" => &self.driver, "GPU" => &self.gpu, "PC" => &self.pc,
            "FPS" => &self.fps, _ => &self.original,
        })
    }

    /// The example the settings preview with when no recording has been found yet.
    pub fn example(pc: &str) -> Meta {
        Meta { game: "The Finals".into(), season: "Season 12".into(), version: "1.0.4".into(), build: "20311245".into(), date: "2026-12-09".into(),
            time: "21-42-08".into(), map: "Monaco".into(), mode: "Ranked".into(), driver: "25.12.1".into(), gpu: "Radeon RX 9070 XT".into(),
            pc: pc.into(), fps: "187".into(), original: "The Finals_replay_2026.12.09-21.42".into() }
    }
}

pub fn check_template(t: &str) -> Result<(), String> {
    if t.chars().any(char::is_control) { return Err("must be a single line".into()) }
    if t.len() > 200 { return Err("is too long".into()) }
    let mut rest = t;
    while let Some(open) = rest.find('{') {
        let close = rest[open..].find('}').ok_or("has a { without a }")? + open;
        let var = &rest[open + 1..close];
        if !VARIABLES.iter().any(|v| v.eq_ignore_ascii_case(var)) { return Err(format!("{{{var}}} isn't one of the names it can use")) }
        rest = &rest[close + 1..];
    }
    if rest.contains('}') { return Err("has a } without a {".into()) }
    Ok(())
}

/// A value without the characters Windows refuses in names.
fn clean_text(s: &str) -> String {
    let s: String = s.chars().map(|c| if c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') { ' ' } else { c }).collect();
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// "(…)" or "[…]" with values in it that are all unknown is left out whole, so "{Date} [{FPS} fps]" is just the date.
fn drop_empty_groups(part: &str, meta: &Meta) -> String {
    let mut out = String::new();
    let mut rest = part;
    while let Some(open) = rest.find(['(', '[']) {
        let close_char = if rest.as_bytes()[open] == b'(' { ')' } else { ']' };
        let Some(close) = rest[open..].find(close_char).map(|c| c + open) else { break };
        let inner = &rest[open + 1..close];
        let mut vars = vec![];
        let mut r = inner;
        while let Some(o) = r.find('{') { let Some(c) = r[o..].find('}').map(|c| c + o) else { break }; vars.push(&r[o + 1..c]); r = &r[c + 1..] }
        let empty = !vars.is_empty() && vars.iter().all(|v| meta.get(v).map_or(true, |x| clean_text(x).is_empty()));
        out += if empty { rest[..open].trim_end() } else { &rest[..=close] };
        rest = &rest[close + 1..];
    }
    out + rest
}

/// One part of a path, safe on Windows: no characters it refuses, no reserved name, not too long.
pub fn clean_part(s: &str) -> String {
    let mut s = clean_text(s);
    s = s.trim_matches(|c: char| c == '.' || c == ' ').to_string();
    if s.chars().count() > 100 { s = s.chars().take(100).collect::<String>().trim_end_matches(['.', ' ']).to_string() }
    let stem = s.split('.').next().unwrap_or("").to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL") || ((stem.starts_with("COM") || stem.starts_with("LPT")) && stem.len() == 4 && stem.as_bytes()[3].is_ascii_digit());
    if reserved { s.insert(0, '_') }
    s
}

/// Fills in a template. What isn't known is left out, with the separators around it, so "{Date} - {Map} - {Time}"
/// without a map is "2026-12-09 - 21-42-08". Folders are separated by / or \, and an empty folder is left out.
pub fn render(template: &str, meta: &Meta) -> Vec<String> {
    template.split(['/', '\\']).filter_map(|part| {
        let part = drop_empty_groups(part, meta);
        let part = part.as_str();
        // Pieces of literal text and values, so a separator next to a missing value can be dropped.
        let mut pieces: Vec<(bool, String)> = vec![]; // (is a value, text)
        let mut rest = part;
        while let Some(open) = rest.find('{') {
            let Some(close) = rest[open..].find('}').map(|c| c + open) else { break };
            pieces.push((false, rest[..open].to_string()));
            pieces.push((true, meta.get(&rest[open + 1..close]).map(clean_text).unwrap_or_default()));
            rest = &rest[close + 1..];
        }
        pieces.push((false, rest.to_string()));
        let mut out = String::new();
        let mut pending = String::new(); // literal text waiting for the next value to show it belongs
        let mut any_value = false;
        for (value, text) in pieces {
            if !value { pending += &text; continue }
            if text.is_empty() {
                // A missing value takes the separator before it, unless that is the start.
                if !any_value { pending = pending.trim_start_matches(is_separator).to_string() } else { pending.clear() }
                continue
            }
            out += &pending;
            out += &text;
            pending.clear();
            any_value = true;
        }
        // Literal text after the last value stays, unless it is only separators.
        if !pending.trim_matches(is_separator).is_empty() { out += &pending }
        let out = clean_part(out.trim_matches(is_separator));
        (!out.is_empty()).then_some(out)
    }).collect()
}

fn is_separator(c: char) -> bool { matches!(c, ' ' | '-' | '_' | '.' | ',' | '·' | '–') }

/// Where a recording goes under the share: folders, then the name with the recording's own extension.
pub fn relative_name(settings: &Settings, meta: &Meta, known: bool, extension: &str) -> PathBuf {
    let (folders, file) = if known { (render(&settings.folders, meta), render(&settings.file, meta)) } else {
        let mut all = render(&settings.fallback, meta);
        let file = all.pop().map(|f| vec![f]).unwrap_or_default();
        (all, file)
    };
    let mut path = PathBuf::new();
    for f in folders { path.push(f) }
    let name = file.join(" ");
    let name = if name.is_empty() { clean_part(&meta.original) } else { name };
    let name = if name.is_empty() { "Recording".to_string() } else { name };
    path.push(format!("{name}.{}", extension.to_lowercase()));
    path
}

// ---------- what was played when ----------

/// A match or play session PlayScope recorded, from recording-context.csv.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Session {
    pub start: i64, pub end: i64, pub game: String, pub play: bool, pub steam_app: Option<u32>,
    pub version: String, pub build: String, pub driver: String, pub gpu: String, pub fps: Option<f64>,
}

pub const CONTEXT_HEADER: &str = "start_unix,end_unix,game,kind,steam_app,game_version,steam_build,gpu_driver,gpu,fps_avg";

impl Session {
    pub fn row(&self) -> String {
        let c = |s: &str| s.replace([',', '\r', '\n', '"'], " ");
        format!("{},{},{},{},{},{},{},{},{},{}", self.start, self.end, c(&self.game), if self.play { "play" } else { "match" },
            self.steam_app.map(|a| a.to_string()).unwrap_or_default(), c(&self.version), c(&self.build), c(&self.driver), c(&self.gpu),
            self.fps.map(|f| format!("{f:.1}")).unwrap_or_default())
    }
    pub fn parse_all(csv: &str) -> Vec<Session> {
        csv.lines().filter_map(|line| {
            let f: Vec<&str> = line.split(',').collect();
            if f.len() < 10 { return None }
            Some(Session { start: f[0].parse().ok()?, end: f[1].parse().ok()?, game: f[2].into(), play: f[3] == "play",
                steam_app: f[4].parse().ok(), version: f[5].into(), build: f[6].into(), driver: f[7].into(), gpu: f[8].into(), fps: f[9].parse().ok() })
        }).collect()
    }
}

/// The session a recording from `start` to `end` (unix seconds) was made in: the one most of it overlaps. A clip saved
/// with instant replay has about the same start and end, so it belongs to the session that time falls in.
pub fn associate(sessions: &[Session], start: i64, end: i64) -> Option<&Session> {
    let (start, end) = (start.min(end), start.max(end));
    let length = (end - start).max(1);
    sessions.iter().filter_map(|s| {
        // A little slack: a recording is often started just before the match is found, and saved just after.
        let (from, to) = (s.start - 30, s.end + 60);
        let overlap = (end.min(to) - start.max(from)).max(0);
        let point = end - start < 5 && start >= from && start <= to;
        (point || overlap * 2 >= length).then_some((overlap.max(point as i64), s))
    }).max_by_key(|(overlap, s)| (*overlap, !s.play)).map(|(_, s)| s)
}

// ---------- when transfers may run ----------

/// What is going on in games, from the recorder.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Activity {
    /// An online match is being played, or a game's traffic looks like one is starting.
    pub match_active: bool,
    /// When the last one ended.
    pub match_ended: Option<Instant>,
    /// A game is running.
    pub game: Option<String>,
    /// A game whose online matches PlayScope can't see is running.
    pub undetected: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Wait { Match, Cooldown(u64), Undetected(String), Game(String) }

/// None: transfers may run.
pub fn decide(a: &Activity, s: &Settings, now: Instant) -> Option<Wait> {
    if a.match_active { return Some(Wait::Match) }
    if let Some(g) = a.undetected.as_ref().filter(|_| s.undetected == Undetected::Wait) { return Some(Wait::Undetected(g.clone())) }
    if let Some(g) = a.game.as_ref().filter(|_| s.pause_for_games) { return Some(Wait::Game(g.clone())) }
    if let Some(ended) = a.match_ended {
        let gone = now.saturating_duration_since(ended).as_secs();
        if gone < s.cooldown_secs { return Some(Wait::Cooldown(s.cooldown_secs - gone)) }
    }
    None
}

impl Wait {
    pub fn text(&self) -> String {
        match self {
            Wait::Match => "Waiting for online match to finish".into(),
            Wait::Cooldown(s) => format!("Transfers resume in {}", if *s >= 60 { format!("{} min", (s + 59) / 60) } else { format!("{s} s") }),
            Wait::Undetected(g) => format!("Waiting for {g} to close"),
            Wait::Game(g) => format!("Waiting for {g} to close"),
        }
    }
    pub fn detail(&self) -> &'static str {
        match self {
            Wait::Match => "Transfers pause during online matches so they can't affect ping or frame rate.",
            Wait::Cooldown(_) => "A short pause after each match, in case another starts straight away.",
            Wait::Undetected(_) => "PlayScope can't tell when this game is in an online match, so it waits until the game closes. This can be changed below.",
            Wait::Game(_) => "Transfers wait while any game runs, as chosen below.",
        }
    }
}

/// Keeps transfers under a number of bytes a second.
pub struct Limiter { per_sec: u64, since: Instant, sent: u64 }

impl Limiter {
    pub fn new(mbps: u32) -> Self { Limiter { per_sec: mbps as u64 * 1_000_000, since: Instant::now(), sent: 0 } }
    /// How long to wait after sending `bytes` more.
    pub fn after(&mut self, bytes: u64, now: Instant) -> Duration {
        if self.per_sec == 0 { return Duration::ZERO }
        if now.duration_since(self.since) > Duration::from_secs(2) { (self.since, self.sent) = (now, 0) }
        self.sent += bytes;
        let due = Duration::from_secs_f64(self.sent as f64 / self.per_sec as f64);
        due.saturating_sub(now.duration_since(self.since))
    }
}

// ---------- the queue ----------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    /// Found, not copied yet.
    Waiting,
    /// Partly copied to its temporary file on the share.
    Copying,
    /// Copied, being compared with the original.
    Verifying,
    /// On the share, checked. The original is still on this PC.
    Archived,
    /// On the share, and deleted from this PC.
    Deleted,
    /// Gave up after several tries. Retry starts it again.
    Failed,
}

impl Stage {
    fn name(self) -> &'static str {
        match self { Stage::Waiting => "waiting", Stage::Copying => "copying", Stage::Verifying => "verifying", Stage::Archived => "archived", Stage::Deleted => "deleted", Stage::Failed => "failed" }
    }
    fn parse(s: &str) -> Option<Self> {
        Some(match s { "waiting" => Stage::Waiting, "copying" => Stage::Copying, "verifying" => Stage::Verifying, "archived" => Stage::Archived, "deleted" => Stage::Deleted, "failed" => Stage::Failed, _ => return None })
    }
    pub fn pending(self) -> bool { matches!(self, Stage::Waiting | Stage::Copying | Stage::Verifying) }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub stage: Stage,
    pub source: PathBuf,
    pub size: u64,
    /// Unix seconds: when the file was last written, and made.
    pub modified: i64,
    pub created: i64,
    pub found: i64,
    /// Where it goes under the share, decided once from what was known when it was made. Empty until then.
    pub name: PathBuf,
    /// Bytes in the temporary file when last saved.
    pub copied: u64,
    pub attempts: u32,
    /// Not before this unix second. For an archived recording with an error, 0 means only Retry can help.
    pub retry_at: i64,
    pub archived_at: i64,
    pub error: String,
    /// When the original was deleted from this PC. 0 while it is still there.
    pub deleted_at: i64,
}

fn esc(s: &str) -> String { s.replace('\\', "\\\\").replace('\t', "\\t").replace('\n', "\\n").replace('\r', "\\r") }
fn unesc(s: &str) -> String {
    let mut out = String::new();
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c != '\\' { out.push(c); continue }
        match chars.next() { Some('t') => out.push('\t'), Some('n') => out.push('\n'), Some('r') => out.push('\r'), Some(o) => out.push(o), None => {} }
    }
    out
}

impl Item {
    pub fn new(source: PathBuf, size: u64, modified: i64, created: i64, now: i64) -> Self {
        Item { stage: Stage::Waiting, source, size, modified, created, found: now, name: PathBuf::new(), copied: 0, attempts: 0, retry_at: 0, archived_at: 0, error: String::new(), deleted_at: 0 }
    }
    fn line(&self) -> String {
        [self.stage.name().to_string(), esc(&self.source.to_string_lossy()), self.size.to_string(), self.modified.to_string(), self.created.to_string(),
         self.found.to_string(), esc(&self.name.to_string_lossy()), self.copied.to_string(), self.attempts.to_string(), self.retry_at.to_string(),
         self.archived_at.to_string(), esc(&self.error), self.deleted_at.to_string()].join("\t")
    }
    fn parse(line: &str) -> Option<Self> {
        let f: Vec<&str> = line.split('\t').collect();
        if f.len() < 12 { return None }
        let n = |i: usize| f[i].parse::<i64>().ok();
        // Queues saved by 0.16.0 and earlier don't say when an original was deleted.
        let (stage, archived_at) = (Stage::parse(f[0])?, n(10)?);
        let deleted_at = f.get(12).and_then(|t| t.parse().ok()).unwrap_or(if stage == Stage::Deleted { archived_at } else { 0 });
        Some(Item { stage, source: PathBuf::from(unesc(f[1])), size: f[2].parse().ok()?, modified: n(3)?, created: n(4)?, found: n(5)?,
            name: PathBuf::from(unesc(f[6])), copied: f[7].parse().ok()?, attempts: f[8].parse().ok()?, retry_at: n(9)?, archived_at, error: unesc(f[11]), deleted_at })
    }
    /// When the last thing happened to it: archived, or deleted from this PC.
    pub fn done_at(&self) -> i64 { self.archived_at.max(self.deleted_at) }
    /// The file at its path is still the recording that was found. Some disks keep local time, so every file on them
    /// seems to move by exactly an hour when the clocks change.
    fn is_same(&self, size: u64, modified: i64) -> bool { self.size == size && matches!((self.modified - modified).abs(), 0 | 3600) }
    /// The temporary file on the share, unique to this recording.
    pub fn partial(&self, root: &Path) -> PathBuf {
        let hash = self.source.to_string_lossy().to_lowercase().bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3));
        let target = root.join(&self.name);
        let file = target.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        target.with_file_name(format!("{file}.{hash:016x}.{PARTIAL}"))
    }
    /// The folder under its source it was saved in, which ReLive and ShadowPlay name after the game.
    pub fn game_folder(&self, sources: &[String]) -> Option<String> {
        let parent = self.source.parent()?;
        let src = sources.iter().find(|s| path_inside(&self.source, Path::new(s)))?;
        if norm(&parent.to_string_lossy()) == norm(src) { return None }
        let rel = norm(&parent.to_string_lossy())[norm(src).len()..].trim_start_matches('\\').to_string();
        let first = rel.split('\\').next()?;
        // The real name, as it is spelled on disk.
        let mut at = PathBuf::from(src);
        for comp in parent.components().skip(Path::new(src).components().count()).take(1) { at.push(comp) }
        let name = at.file_name()?.to_string_lossy().to_string();
        let skip = ["desktop", "unknown", "replays", "screenshots", "clips", "recordings", "replay_cache", "thumb_cache"];
        (!first.is_empty() && !skip.contains(&first)).then_some(name)
    }
}

/// Every recording found, waiting, copied or deleted, saved after every change so a restart carries on.
pub struct Queue {
    pub items: Vec<Item>,
    /// Recordings archived, and bytes freed on this PC, by those no longer listed in `items`.
    past: (usize, u64),
    path: PathBuf,
    /// Runs the save. The app uses it to write as itself while it works on the share as the signed-in user.
    pub save_with: fn(&mut dyn FnMut() -> std::io::Result<()>) -> std::io::Result<()>,
}

fn plain(save: &mut dyn FnMut() -> std::io::Result<()>) -> std::io::Result<()> { save() }

pub const QUEUE_HEADER: &str = "# PlayScope Recording Manager queue v1";
/// Starts with # so versions that don't know it skip it.
const TOTALS: &str = "# totals\t";

impl Queue {
    pub fn load(path: &Path) -> Queue {
        let text = std::fs::read_to_string(path).unwrap_or_default();
        let past = text.lines().find_map(|l| l.strip_prefix(TOTALS)?.split_once('\t'))
            .and_then(|(n, bytes)| Some((n.trim().parse().ok()?, bytes.trim().parse().ok()?))).unwrap_or_default();
        Queue { past, items: text.lines().filter(|l| !l.starts_with('#')).filter_map(Item::parse).collect(), path: path.to_path_buf(), save_with: plain }
    }
    pub fn save(&self) -> std::io::Result<()> {
        let temp = self.path.with_extension("tmp");
        let mut text = format!("{QUEUE_HEADER}\n{TOTALS}{}\t{}\n", self.past.0, self.past.1);
        for i in &self.items { text += &i.line(); text.push('\n') }
        (self.save_with)(&mut || {
            let mut f = std::fs::File::create(&temp)?;
            f.write_all(text.as_bytes())?;
            f.sync_all()?;
            drop(f);
            std::fs::rename(&temp, &self.path)
        })
    }
    pub fn pending(&self) -> (usize, u64) {
        self.items.iter().filter(|i| i.stage.pending()).fold((0, 0), |(n, b), i| (n + 1, b + i.size - i.copied.min(i.size)))
    }
    /// How many recordings have ever been archived, and how much deleting them has freed on this PC.
    pub fn archived(&self) -> usize { self.past.0 + self.items.iter().filter(|i| matches!(i.stage, Stage::Archived | Stage::Deleted)).count() }
    pub fn reclaimed(&self) -> u64 { self.past.1 + self.items.iter().filter(|i| i.stage == Stage::Deleted).map(|i| i.size).sum::<u64>() }
    /// Archived recordings kept on this PC past their time because of a problem.
    pub fn kept(&self) -> impl Iterator<Item = &Item> { self.items.iter().filter(|i| i.stage == Stage::Archived && !i.error.is_empty()) }

    /// Failed recordings start again. So do archived ones whose copy on the share is missing or different: they are
    /// copied again. One that only couldn't be checked is checked again now.
    pub fn retry_failed(&mut self) -> usize {
        let mut n = 0;
        for i in self.items.iter_mut().filter(|i| i.stage == Stage::Failed || i.stage == Stage::Archived && !i.error.is_empty()) {
            n += 1;
            if i.stage == Stage::Archived && i.retry_at > 0 { i.retry_at = 1; continue }
            if i.stage == Stage::Archived { i.copied = 0 }
            (i.stage, i.attempts, i.retry_at) = (Stage::Waiting, 0, 0);
            i.error.clear();
        }
        n
    }

    /// Takes out the items `keep` turns down, and counts the archived ones towards the totals.
    fn forget(&mut self, keep: impl Fn(&Item) -> bool) {
        let past = &mut self.past;
        self.items.retain(|i| {
            if keep(i) { return true }
            if matches!(i.stage, Stage::Archived | Stage::Deleted) { past.0 += 1 }
            if i.stage == Stage::Deleted { past.1 += i.size }
            false
        });
    }

    /// Forgets what is done with and can't come back: deleted recordings after 30 days, and archived ones whose
    /// original is gone. Archived recordings still on this PC stay, so they aren't found again.
    pub fn prune(&mut self, now: i64, exists: impl Fn(&Path) -> bool) {
        self.forget(|i| match i.stage {
            Stage::Deleted => now - i.done_at() < 30 * 86400,
            Stage::Archived => exists(&i.source) || now - i.archived_at < 30 * 86400,
            _ => true,
        });
    }
}

// ---------- the work ----------

/// What a transfer needs from the rest of PlayScope.
pub trait Host {
    /// Transfers may go on. Asked between pieces of a file, so a match pauses one within a moment.
    fn allowed(&mut self) -> bool;
    /// What to name a recording by. None: not yet, as while finals.id hasn't got its round yet.
    fn meta(&mut self, item: &Item) -> Option<(Meta, bool)>;
    /// After each piece: sleeps to keep under a bandwidth limit, and shows progress.
    fn sent(&mut self, item: &Item, done: u64, bytes: u64);
    /// While its copy is compared with it: how much has been checked.
    fn checking(&mut self, _item: &Item, _done: u64) {}
    /// After each piece read back from the share: sleeps to keep under a bandwidth limit.
    fn throttle(&mut self, _bytes: u64) {}
    fn now(&self) -> i64;
}

#[derive(Debug, PartialEq)]
pub enum Outcome {
    /// Nothing to do now.
    Idle,
    /// Stopped for a match; carries on later from where it was.
    Paused,
    /// The share can't be reached. Nothing was lost.
    NoShare(String),
    /// The share has no room left. Everything waits as it is until it has.
    Full(String),
    /// One step done: copied, checked or archived. There may be more.
    Progress,
    /// Waits for what it is to be named by.
    Later,
}

pub const PIECE: usize = 4 << 20;
const TRIES: u32 = 5;

pub fn unix(t: std::io::Result<SystemTime>) -> i64 { t.ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs() as i64) }

/// Size, last written and made, of a file now.
pub fn stat(p: &Path) -> Option<(u64, i64, i64)> {
    let m = std::fs::metadata(p).ok().filter(|m| m.is_file())?;
    let modified = unix(m.modified());
    let created = unix(m.created()).max(0);
    Some((m.len(), modified, if created == 0 { modified } else { created.min(modified) }))
}

/// No program has the file open for writing. On Windows, asking for it without letting others write fails while a
/// recorder still has it open. Elsewhere, only that it has stopped changing is known.
pub fn not_in_use(p: &Path) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        return std::fs::OpenOptions::new().read(true).share_mode(1 /* FILE_SHARE_READ */).open(p).is_ok();
    }
    #[allow(unreachable_code)]
    std::fs::File::open(p).is_ok()
}

/// The share can be reached and written to. Says why not in words to show.
/// The share's folder, made if it doesn't exist yet but the folder it goes in does. A NAS that is off isn't
/// mistaken for a missing folder.
pub fn share_folder(root: &Path) -> std::io::Result<std::fs::Metadata> {
    match std::fs::metadata(root) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && root.parent().is_some_and(|p| p.is_dir()) => {
            std::fs::create_dir(root)?;
            std::fs::metadata(root)
        }
        other => other,
    }
}

pub fn test_share(destination: &str) -> Result<(), String> {
    let root = Path::new(destination.trim());
    match share_folder(root) {
        Ok(m) if m.is_dir() => {}
        Ok(_) => return Err(format!("{} is a file, not a folder.", root.display())),
        Err(e) => return Err(share_error(destination, &e)),
    }
    let probe = root.join(format!(".playscope-test-{}", std::process::id()));
    let result = std::fs::write(&probe, b"PlayScope can write here").and_then(|_| std::fs::read(&probe)).map_err(|e| share_error(destination, &e));
    let _ = std::fs::remove_file(&probe);
    match result { Ok(b) if b == b"PlayScope can write here" => Ok(()), Ok(_) => Err("The share didn't give back what was written to it.".into()), Err(e) => Err(e) }
}

/// The disk or the user's quota on it is full. Windows' own numbers, and Linux's for the tests.
fn is_full(e: &std::io::Error) -> bool {
    matches!(e.raw_os_error(), Some(112) | Some(39) | Some(1295)) || !cfg!(windows) && e.raw_os_error() == Some(28)
}

pub fn share_error(destination: &str, e: &std::io::Error) -> String {
    let dest = destination.trim();
    let drive = path_kind(dest) == Some(PathKind::Drive) && dest.as_bytes().get(1) == Some(&b':');
    match (e.kind(), e.raw_os_error()) {
        (std::io::ErrorKind::PermissionDenied, _) | (_, Some(5)) | (_, Some(1326)) =>
            format!("Windows refused access to {dest}. Check that you can open it in File Explorer on this PC, and if it asks for a password, tick Remember my credentials."),
        (std::io::ErrorKind::NotFound, _) | (_, Some(3)) | (_, Some(53)) | (_, Some(67)) if drive =>
            format!("{dest} can't be found. Check that the drive is connected in File Explorer, or use the share's network address instead, such as \\\\NAS\\Gameplay."),
        (std::io::ErrorKind::NotFound, _) | (_, Some(3)) | (_, Some(53)) | (_, Some(67)) =>
            format!("{dest} can't be found. Check that the NAS is on and the share's name is right."),
        _ if is_full(e) => format!("{dest} is full."),
        _ => format!("Can't use {dest}: {e}"),
    }
}

/// Whether the open copy holds the same bytes as the open original. Starts at `done`, a whole number of pieces, and
/// leaves it at how far it got, so a check stopped by a match can carry on.
fn same_open_contents(fa: &mut std::fs::File, fb: &mut std::fs::File, uncached: bool, host: &mut dyn Host, show: Option<&Item>, done: &mut u64) -> std::io::Result<Option<bool>> {
    if fa.metadata()?.len() != fb.metadata()?.len() { return Ok(Some(false)) }
    let mut ba = vec![0u8; PIECE];
    let mut aligned = Aligned::new(PIECE);
    fa.seek(SeekFrom::Start(*done))?;
    fb.seek(SeekFrom::Start(*done))?;
    loop {
        if !host.allowed() { return Ok(None) }
        let n = read_full(fa, &mut ba)?;
        let bb = aligned.slice();
        let m = if uncached { read_uncached(fb, bb)? } else { read_full(fb, bb)? };
        if n != m || ba[..n] != bb[..m] { return Ok(Some(false)) }
        // A piece shorter than asked for is the end: nothing more is read from where an uncached read can't start.
        if n < PIECE { return Ok(Some(true)) }
        *done += n as u64;
        host.throttle(n as u64);
        if let Some(i) = show { host.checking(i, *done) }
    }
}

/// Whether `b`, the copy, holds the same bytes as `a`. The copy is read back from the share itself: on Windows it is
/// opened past Windows' file cache, which would otherwise answer from what this PC wrote.
fn same_contents(a: &Path, b: &Path, host: &mut dyn Host, show: Option<&Item>, done: &mut u64) -> std::io::Result<Option<bool>> {
    let mut fa = std::fs::File::open(a)?;
    let (mut fb, uncached) = open_uncached(b)?;
    same_open_contents(&mut fa, &mut fb, uncached, host, show, done)
}

/// Opens an original for its final check. On Windows no writer can change it, but this handle still permits PlayScope
/// to delete it after the comparison succeeds.
fn open_retained_source(p: &Path) -> std::io::Result<std::fs::File> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use std::os::windows::fs::MetadataExt;
        use windows_sys::Win32::Storage::FileSystem::*;
        let file = std::fs::OpenOptions::new().access_mode(FILE_GENERIC_READ | DELETE)
            .share_mode(FILE_SHARE_READ).custom_flags(FILE_FLAG_OPEN_REPARSE_POINT).open(p)?;
        if file.metadata()?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(std::io::Error::other("the original is a reparse point"))
        }
        return Ok(file);
    }
    #[allow(unreachable_code)]
    std::fs::File::open(p)
}

/// Opens the archived copy for its final check. The Windows handle prevents writes, deletion and replacement until
/// the original has either been kept or deleted, and opening the reparse point itself keeps links from masquerading
/// as an independent archived file.
fn open_retained_copy(p: &Path) -> std::io::Result<(std::fs::File, bool)> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
        const FILE_SHARE_READ: u32 = 1;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        const FILE_FLAG_NO_BUFFERING: u32 = 0x2000_0000;
        const FILE_FLAG_SEQUENTIAL_SCAN: u32 = 0x0800_0000;
        let open = |flags| std::fs::OpenOptions::new().read(true).share_mode(FILE_SHARE_READ)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | flags).open(p);
        let (file, uncached) = match open(FILE_FLAG_NO_BUFFERING | FILE_FLAG_SEQUENTIAL_SCAN) {
            Ok(file) => (file, true),
            Err(_) => (open(FILE_FLAG_SEQUENTIAL_SCAN)?, false),
        };
        if file.metadata()?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "the archived copy is a reparse point"))
        }
        return Ok((file, uncached));
    }
    #[cfg(not(windows))]
    {
        if std::fs::symlink_metadata(p)?.file_type().is_symlink() {
            return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "the archived copy is a symbolic link"))
        }
        Ok((std::fs::File::open(p)?, false))
    }
}

/// True when both handles name the same underlying file, including through a hard link or a reparse-point parent.
fn same_file(a: &std::fs::File, b: &std::fs::File) -> std::io::Result<bool> {
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Storage::FileSystem::GetFileInformationByHandle;
        let identity = |file: &std::fs::File| {
            let mut info = unsafe { std::mem::zeroed() };
            if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
                return Err(std::io::Error::last_os_error())
            }
            Ok((info.dwVolumeSerialNumber, info.nFileIndexHigh, info.nFileIndexLow))
        };
        Ok(identity(a)? == identity(b)?)
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let (a, b) = (a.metadata()?, b.metadata()?);
        Ok(a.dev() == b.dev() && a.ino() == b.ino())
    }
}

#[cfg(windows)]
fn remove_verified_source(source: &std::fs::File) -> std::io::Result<()> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{SetFileInformationByHandle, FileDispositionInfo, FILE_DISPOSITION_INFO};
    let info = FILE_DISPOSITION_INFO { DeleteFile: 1 };
    let ok = unsafe { SetFileInformationByHandle(source.as_raw_handle(), FileDispositionInfo,
        std::ptr::addr_of!(info).cast(), std::mem::size_of_val(&info) as u32) };
    if ok == 0 { return Err(std::io::Error::last_os_error()) }
    Ok(())
}

/// Unbuffered reads go into memory, and come in sizes, that are whole blocks of the disk.
const BLOCK: usize = 4096;

/// A buffer whose start is a whole number of blocks into memory.
struct Aligned { bytes: Vec<u8>, start: usize, len: usize }

impl Aligned {
    fn new(len: usize) -> Aligned {
        let bytes = vec![0u8; len + BLOCK];
        let start = (BLOCK - bytes.as_ptr() as usize % BLOCK) % BLOCK;
        Aligned { bytes, start, len }
    }
    fn slice(&mut self) -> &mut [u8] { &mut self.bytes[self.start..self.start + self.len] }
}

/// Opens a copy so reads come from where it is stored, not from memory. Says whether that worked: a file system
/// that refuses it is read the ordinary way.
fn open_uncached(p: &Path) -> std::io::Result<(std::fs::File, bool)> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_FLAG_NO_BUFFERING: u32 = 0x2000_0000;
        const FILE_FLAG_SEQUENTIAL_SCAN: u32 = 0x0800_0000;
        if let Ok(f) = std::fs::OpenOptions::new().read(true).custom_flags(FILE_FLAG_NO_BUFFERING | FILE_FLAG_SEQUENTIAL_SCAN).open(p) {
            return Ok((f, true));
        }
    }
    Ok((std::fs::File::open(p)?, false))
}

/// Fills `buf` from a file opened without the cache. Every read asks for whole blocks; a read that ends partway
/// through a block has reached the end of the file, and nothing is asked for after it.
fn read_uncached(f: &mut std::fs::File, buf: &mut [u8]) -> std::io::Result<usize> {
    let mut n = 0;
    while n < buf.len() {
        match f.read(&mut buf[n..]) {
            Ok(0) => break,
            Ok(k) => { n += k; if k % BLOCK != 0 { break } }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(n)
}

fn read_full(f: &mut std::fs::File, buf: &mut [u8]) -> std::io::Result<usize> {
    let mut n = 0;
    while n < buf.len() {
        match f.read(&mut buf[n..]) { Ok(0) => break, Ok(k) => n += k, Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}, Err(e) => return Err(e) }
    }
    Ok(n)
}

/// Puts the checked file at `target`, or the next free name beside it, never over another file. A file already there
/// with the same contents is this recording, archived before. Returns where it went.
fn place(partial: &Path, target: &Path, host: &mut dyn Host) -> std::io::Result<Option<PathBuf>> {
    let stem = target.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let ext = target.extension().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    for n in 1..1000 {
        let candidate = if n == 1 { target.to_path_buf() } else { target.with_file_name(format!("{stem} ({n}).{ext}")) };
        if candidate.exists() {
            match same_contents(partial, &candidate, host, None, &mut 0)? {
                None => return Ok(None),
                Some(true) => { std::fs::remove_file(partial)?; return Ok(Some(candidate)) }
                Some(false) => continue,
            }
        }
        // Claims the name first, so nothing else lands there between looking and moving.
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&candidate) {
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
        if let Err(e) = std::fs::rename(partial, &candidate) { let _ = std::fs::remove_file(&candidate); return Err(e) }
        return Ok(Some(candidate))
    }
    Err(std::io::Error::new(std::io::ErrorKind::AlreadyExists, "too many recordings with this name"))
}

pub struct Engine {
    pub queue: Queue,
    /// Files seen changing: size and last written, and since when they have stayed so.
    seen: HashMap<PathBuf, (u64, i64, i64)>,
    /// A check a match stopped: the temporary file, its size and last written then, and how much of it matched.
    checked: Option<(PathBuf, (u64, i64), u64)>,
}

/// A file must stay the same this long, and be closed by its recorder, before it is copied.
pub const SETTLE: i64 = 60;

impl Engine {
    pub fn new(queue: Queue) -> Self { Engine { queue, seen: HashMap::new(), checked: None } }

    /// Looks for new recordings in the sources. Cheap: it lists folders, and reads no files.
    pub fn scan(&mut self, settings: &Settings, now: i64) {
        let dest = norm(&settings.destination);
        let mut found = vec![];
        for src in &settings.sources {
            if !dest.is_empty() && (inside(&norm(src), &dest) || inside(&dest, &norm(src))) { continue }
            walk(Path::new(src), 0, &dest, &mut found);
        }
        let mut changed = false;
        let mut still_there = std::collections::HashSet::new();
        for path in found {
            still_there.insert(path.clone());
            let Some((size, modified, created)) = stat(&path) else { continue };
            if let Some(item) = self.queue.items.iter_mut().find(|i| i.source == path) {
                if item.is_same(size, modified) { continue }
                // Recorded over, or added to, since it was found. It waits until it settles again. One already archived
                // stays listed until then, and is a new recording after that.
                if !matches!(item.stage, Stage::Archived | Stage::Deleted) {
                    if !matches!(item.stage, Stage::Waiting | Stage::Failed) || item.copied > 0 { continue }
                    self.queue.items.retain(|i| i.source != path);
                    changed = true;
                }
            }
            let entry = self.seen.entry(path.clone()).or_insert((size, modified, now));
            if (entry.0, entry.1) != (size, modified) { *entry = (size, modified, now); continue }
            if now - entry.2 < SETTLE || now - modified < SETTLE / 2 || size == 0 || !not_in_use(&path) { continue }
            self.seen.remove(&path);
            self.queue.forget(|i| i.source != path);
            self.queue.items.push(Item::new(path, size, modified, created, now));
            changed = true;
        }
        self.seen.retain(|p, _| still_there.contains(p));
        // Waiting recordings deleted from the PC before they were copied.
        let before = self.queue.items.len();
        self.queue.items.retain(|i| !(i.stage == Stage::Waiting && i.copied == 0 && !still_there.contains(&i.source) && !i.source.exists()));
        if changed || before != self.queue.items.len() { let _ = self.queue.save(); }
    }

    /// The next recording to work on: one partly done first, then the oldest.
    fn next(&self, now: i64, skip: &[PathBuf]) -> Option<usize> {
        let ready = |i: &Item| i.stage.pending() && i.retry_at <= now && !skip.contains(&i.source);
        self.queue.items.iter().position(|i| ready(i) && matches!(i.stage, Stage::Copying | Stage::Verifying))
            .or_else(|| self.queue.items.iter().enumerate().filter(|(_, i)| ready(i)).min_by_key(|(_, i)| i.created).map(|(n, _)| n))
    }

    /// Does the next piece of work: copies, checks or archives one recording, or deletes originals that are due.
    /// Returns as soon as the host says to stop.
    pub fn step(&mut self, settings: &Settings, host: &mut dyn Host) -> Outcome {
        let root = PathBuf::from(settings.destination.trim());
        if settings.destination.trim().is_empty() { return Outcome::Idle }
        if !host.allowed() { return Outcome::Paused }
        if let Some(o) = self.delete_due(settings, &root, host) { return o }
        let mut later = vec![];
        loop {
            let Some(n) = self.next(host.now(), &later) else { return if later.is_empty() { Outcome::Idle } else { Outcome::Later } };
            match self.work(n, settings, &root, host) {
                Outcome::Later => later.push(self.queue.items[n].source.clone()),
                other => return other,
            }
        }
    }

    fn fail(&mut self, n: usize, error: String, now: i64) -> Outcome {
        let item = &mut self.queue.items[n];
        item.attempts += 1;
        item.error = error;
        if item.attempts >= TRIES { item.stage = Stage::Failed } else { item.retry_at = now + 60 * 5i64.pow(item.attempts.min(3) - 1) }
        let _ = self.queue.save();
        Outcome::Progress
    }

    /// What to do about an error while using the share: wait if the share is gone or full, as nothing is wrong with the
    /// recording, and otherwise try this recording again later.
    fn trouble(&mut self, n: usize, e: std::io::Error, settings: &Settings, root: &Path, now: i64) -> Outcome {
        let why = share_error(&settings.destination, &e);
        if is_full(&e) { return Outcome::Full(why) }
        if std::fs::metadata(root).is_err() { return Outcome::NoShare(why) }
        self.fail(n, why, now)
    }

    /// An original that is due stays on this PC. `again`: what stopped it may pass, such as a program having the video
    /// open, so it is checked again in 10 minutes, then an hour, then every 6 hours.
    fn keep(&mut self, n: usize, error: String, again: bool, now: i64) -> Option<Outcome> {
        let item = &mut self.queue.items[n];
        item.error = error;
        item.attempts += 1;
        item.retry_at = if again { now + 600 * 6i64.pow(item.attempts.clamp(1, 3) - 1) } else { 0 };
        let _ = self.queue.save();
        Some(Outcome::Progress)
    }

    fn work(&mut self, n: usize, settings: &Settings, root: &Path, host: &mut dyn Host) -> Outcome {
        let now = host.now();
        let item = self.queue.items[n].clone();
        // The original must be just as it was found.
        match stat(&item.source) {
            None => {
                if let Some(i) = self.queue.items.get(n) { if i.copied > 0 { let _ = std::fs::remove_file(i.partial(root)); } }
                self.queue.items.remove(n);
                let _ = self.queue.save();
                return Outcome::Progress
            }
            Some((size, modified, _)) if size != item.size || modified != item.modified => {
                if !item.name.as_os_str().is_empty() { let _ = std::fs::remove_file(item.partial(root)); }
                self.queue.items.remove(n); // found again once it settles
                let _ = self.queue.save();
                return Outcome::Progress
            }
            _ => {}
        }
        if let Err(e) = share_folder(root).and_then(|m| if m.is_dir() { Ok(()) } else { Err(std::io::Error::new(std::io::ErrorKind::NotFound, "not a folder")) }) {
            return Outcome::NoShare(share_error(&settings.destination, &e))
        }
        if root.join(MARKER).exists() && item.source.ancestors().any(|a| a.join(MARKER).exists()) {
            return self.fail(n, "This recording is inside the archive, so it isn't copied again.".into(), now)
        }
        if item.name.as_os_str().is_empty() {
            let Some((meta, known)) = host.meta(&item) else { return Outcome::Later };
            let ext = item.source.extension().map(|e| e.to_string_lossy().to_string()).unwrap_or_else(|| "mp4".into());
            self.queue.items[n].name = relative_name(settings, &meta, known, &ext);
            let _ = self.queue.save();
        }
        let item = self.queue.items[n].clone();
        let partial = item.partial(root);
        if matches!(item.stage, Stage::Waiting | Stage::Copying) {
            match copy_piecewise(&item, &partial, host, |copied| { self.queue.items[n].copied = copied; self.queue.items[n].stage = Stage::Copying; let _ = self.queue.save(); }) {
                Ok(true) => {}
                Ok(false) => return Outcome::Paused,
                Err(e) => return self.trouble(n, e, settings, root, now),
            }
            let it = &mut self.queue.items[n];
            (it.stage, it.copied) = (Stage::Verifying, it.size);
            self.checked = None;
            let _ = self.queue.save();
            return Outcome::Progress
        }
        // Verifying: every byte on the share is compared with the original before anything is called archived.
        // After a match it carries on from what already matched, or a long recording might never be done between matches.
        // The original was found unchanged above, and the temporary file must be as it was too.
        let written = stat(&partial).map(|(size, modified, _)| (size, modified));
        let mut done = self.checked.take().filter(|(p, w, _)| *p == partial && Some(*w) == written).map_or(0, |c| c.2);
        match same_contents(&item.source, &partial, host, Some(&item), &mut done) {
            Ok(None) => {
                self.checked = written.map(|w| (partial, w, done));
                return Outcome::Paused
            }
            Ok(Some(false)) => {
                let _ = std::fs::remove_file(&partial);
                let it = &mut self.queue.items[n];
                (it.stage, it.copied) = (Stage::Waiting, 0);
                return self.fail(n, "The copy on the share didn't match the recording, so it is being copied again.".into(), now)
            }
            Ok(Some(true)) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound && std::fs::metadata(root).is_ok() => {
                let it = &mut self.queue.items[n];
                (it.stage, it.copied) = (Stage::Waiting, 0); // the temporary file went missing: start over
                let _ = self.queue.save();
                return Outcome::Progress
            }
            Err(e) => return self.trouble(n, e, settings, root, now),
        }
        let target = root.join(&item.name);
        match place(&partial, &target, host) {
            Ok(None) => return Outcome::Paused,
            Ok(Some(at)) => {
                let _ = std::fs::OpenOptions::new().write(true).create_new(true).open(root.join(MARKER));
                let it = &mut self.queue.items[n];
                it.name = at.strip_prefix(root).map(Path::to_path_buf).unwrap_or(at);
                (it.stage, it.archived_at, it.error, it.attempts, it.retry_at) = (Stage::Archived, now, String::new(), 0, 0);
                let _ = self.queue.save();
            }
            Err(e) => return self.trouble(n, e, settings, root, now),
        }
        Outcome::Progress
    }

    /// Deletes originals from this PC once they are due, if deleting is chosen: only those archived and checked,
    /// still unchanged, whose complete copy is locked and checked again immediately before deletion.
    fn delete_due(&mut self, settings: &Settings, root: &Path, host: &mut dyn Host) -> Option<Outcome> {
        let days = settings.delete_after?;
        let now = host.now();
        let due = self.queue.items.iter().position(|i| i.stage == Stage::Archived && now - i.archived_at >= days as i64 * 86400
            && (i.error.is_empty() || i.retry_at > 0 && i.retry_at <= now))?;
        let item = self.queue.items[due].clone();
        let unchecked = |e: std::io::Error| format!("Couldn't check whether it changed, so it was kept on this PC: {e}");
        let mut source = match open_retained_source(&item.source) {
            Ok(source) => source,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return self.deleted(due, now), // by someone else
            Err(e) => return self.keep(due, unchecked(e), true, now),
        };
        let source_meta = match source.metadata() {
            Ok(meta) => meta,
            Err(e) => return self.keep(due, unchecked(e), true, now),
        };
        if !source_meta.is_file() || source_meta.len() != item.size || unix(source_meta.modified()) != item.modified {
            return self.keep(due, "It changed after it was archived, so it was kept on this PC.".into(), false, now)
        }
        let unverified = |e: std::io::Error| format!("Couldn't verify its copy on the share, so it was kept on this PC: {e}");
        let copy_path = root.join(&item.name);
        let (mut copy, uncached) = match open_retained_copy(&copy_path) {
            Ok(copy) => copy,
            Err(e) if std::fs::metadata(root).is_err() => return Some(Outcome::NoShare(share_error(&settings.destination, &e))),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound =>
                return self.keep(due, "Its copy on the share is missing, so it was kept on this PC.".into(), false, now),
            // A link in place of the copy stays one until someone changes it.
            Err(e) => { let again = e.kind() != std::io::ErrorKind::InvalidData; return self.keep(due, unverified(e), again, now) }
        };
        if !matches!(same_file(&source, &copy), Ok(false)) {
            return self.keep(due, "Could not confirm an independent archive copy, so the original was kept on this PC.".into(), false, now)
        }
        match same_open_contents(&mut source, &mut copy, uncached, host, Some(&item), &mut 0) {
            Ok(None) => Some(Outcome::Paused),
            Ok(Some(false)) => self.keep(due, "Its copy on the share changed after it was archived, so it was kept on this PC.".into(), false, now),
            Ok(Some(true)) => {
                #[cfg(windows)]
                let removed = remove_verified_source(&source);
                #[cfg(not(windows))]
                let removed = std::fs::remove_file(&item.source);
                // Keep both restrictive handles alive until after the delete attempt.
                drop((source, copy));
                match removed {
                    Ok(()) => self.deleted(due, now),
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => self.deleted(due, now),
                    Err(e) => self.keep(due, format!("Couldn't delete it from this PC: {e}"), true, now),
                }
            }
            Err(e) if std::fs::metadata(root).is_err() => Some(Outcome::NoShare(share_error(&settings.destination, &e))),
            Err(e) => self.keep(due, unverified(e), true, now),
        }
    }

    fn deleted(&mut self, n: usize, now: i64) -> Option<Outcome> {
        let item = &mut self.queue.items[n];
        (item.stage, item.deleted_at, item.error) = (Stage::Deleted, now, String::new());
        let _ = self.queue.save();
        Some(Outcome::Progress)
    }
}

/// Copies what isn't on the share yet into the temporary file, a piece at a time. Ok(false) if told to stop: what is
/// copied stays, and the next time carries on from there. `save` hears how far it has got.
fn copy_piecewise(item: &Item, partial: &Path, host: &mut dyn Host, mut save: impl FnMut(u64)) -> std::io::Result<bool> {
    if let Some(dir) = partial.parent() { std::fs::create_dir_all(dir)? }
    let mut out = std::fs::OpenOptions::new().create(true).write(true).truncate(false).open(partial)?;
    // Only what was saved as copied counts: after a crash, more may be in the file without having reached the disk.
    let mut have = out.metadata()?.len().min(item.copied);
    if have > item.size { have = 0 }
    out.set_len(have)?;
    out.seek(SeekFrom::Start(have))?;
    let mut src = open_source(&item.source)?;
    src.seek(SeekFrom::Start(have))?;
    let mut buf = vec![0u8; PIECE];
    let mut since_save = 0u64;
    while have < item.size {
        if !host.allowed() { out.flush()?; out.sync_data()?; save(have); return Ok(false) }
        let want = ((item.size - have) as usize).min(PIECE);
        let n = read_full(&mut src, &mut buf[..want])?;
        if n == 0 { return Err(std::io::Error::new(std::io::ErrorKind::UnexpectedEof, "the recording got shorter while it was copied")) }
        if let Err(e) = out.write_all(&buf[..n]) {
            // A full share is tried again every minute: from here, not from the last save.
            if out.sync_data().is_ok() { save(have) }
            return Err(e)
        }
        have += n as u64;
        since_save += n as u64;
        host.sent(item, have, n as u64);
        if since_save >= 256 << 20 { out.sync_data()?; save(have); since_save = 0 }
    }
    out.sync_all()?;
    Ok(true)
}

fn open_source(p: &Path) -> std::io::Result<std::fs::File> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        return std::fs::OpenOptions::new().read(true).custom_flags(0x0800_0000 /* FILE_FLAG_SEQUENTIAL_SCAN */).open(p);
    }
    #[allow(unreachable_code)]
    std::fs::File::open(p)
}

/// Folders recording programs keep for themselves: ReLive's instant replay buffer and its thumbnails.
const CACHES: &[&str] = &["replay_cache", "thumb_cache"];

/// The way a game is already spelled elsewhere, for a folder named after it: ReLive names folders
/// "THE FINALS", and sometimes with two spaces in a row. The folder's own name when nothing matches.
pub fn spelled_like(folder: &str, known: &[&str]) -> String {
    let squash = |t: &str| t.split_whitespace().collect::<Vec<_>>().join(" ");
    let wanted = squash(folder).to_lowercase();
    known.iter().find(|k| squash(k).to_lowercase() == wanted).map(|k| k.trim().to_string()).unwrap_or_else(|| squash(folder))
}

/// Recordings under a source folder, a few folders deep. Never the share, never a temporary file,
/// never a recording program's own cache.
fn walk(dir: &Path, depth: u32, dest: &str, found: &mut Vec<PathBuf>) {
    if depth > 4 || found.len() > 20_000 { return }
    if !dest.is_empty() && inside(&norm(&dir.to_string_lossy()), dest) { return }
    if dir.join(MARKER).exists() { return }
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let p = e.path();
        let Ok(t) = e.file_type() else { continue };
        if t.is_symlink() { continue }
        if t.is_dir() {
            if !CACHES.contains(&e.file_name().to_string_lossy().to_lowercase().as_str()) { walk(&p, depth + 1, dest, found) }
        } else if t.is_file() && is_video(&p) && !p.to_string_lossy().ends_with(PARTIAL) { found.push(p) }
    }
}

/// "1.4 GB"
pub fn size_text(bytes: u64) -> String {
    let b = bytes as f64;
    if b >= 1e12 { format!("{:.2} TB", b / 1e12) } else if b >= 1e9 { format!("{:.1} GB", b / 1e9) } else if b >= 1e6 { format!("{:.0} MB", b / 1e6) } else if bytes > 0 { format!("{:.0} KB", (b / 1e3).max(1.0)) } else { "0 MB".into() }
}

/// "3 min left", rounded up, at `per_sec` bytes a second. None until there is a speed to go by.
pub fn time_left(bytes: u64, per_sec: f64) -> Option<String> {
    if bytes == 0 || !(per_sec >= 1.0) { return None }
    let mins = (bytes as f64 / per_sec / 60.0).ceil() as u64;
    Some(match mins {
        0 | 1 => "1 min left".into(),
        2..=59 => format!("{mins} min left"),
        _ if mins % 60 == 0 => format!("{} h left", mins / 60),
        _ => format!("{} h {} min left", mins / 60, mins % 60),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("playscope-rec-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// Lets through a number of pieces, then says stop, as a match starting would.
    struct Test { pieces: Option<Cell<u32>>, now: i64, meta: Option<(Meta, bool)>, asked: u32 }
    impl Test {
        fn open() -> Self { Test { pieces: None, now: 1_000_000, meta: Some((Meta { game: "The Finals".into(), date: "2026-12-09".into(), time: "21-42-08".into(), original: "clip".into(), ..Default::default() }, true)), asked: 0 } }
        fn stop_after(n: u32) -> Self { Test { pieces: Some(Cell::new(n)), ..Test::open() } }
    }
    impl Host for Test {
        fn allowed(&mut self) -> bool {
            match &self.pieces { None => true, Some(c) => { let n = c.get(); if n == 0 { false } else { c.set(n - 1); true } } }
        }
        fn meta(&mut self, _: &Item) -> Option<(Meta, bool)> { self.asked += 1; self.meta.clone() }
        fn sent(&mut self, _: &Item, _: u64, _: u64) {}
        fn now(&self) -> i64 { self.now }
    }

    fn recording(dir: &Path, name: &str, len: usize) -> (PathBuf, Vec<u8>) {
        let p = dir.join(name);
        let data: Vec<u8> = (0..len).map(|i| (i * 7 % 251) as u8).collect();
        std::fs::write(&p, &data).unwrap();
        (p, data)
    }

    fn engine_with(dir: &Path, files: &[&PathBuf]) -> Engine {
        let mut q = Queue::load(&dir.join("queue.tsv"));
        for f in files { let (s, m, c) = stat(f).unwrap(); q.items.push(Item::new((*f).clone(), s, m, c, 0)) }
        Engine::new(q)
    }

    fn settings(src: &Path, dest: &Path) -> Settings {
        Settings { enabled: true, sources: vec![src.to_string_lossy().into()], destination: dest.to_string_lossy().into(), ..Default::default() }
    }

    fn run(e: &mut Engine, s: &Settings, host: &mut dyn Host) {
        for _ in 0..100 { if matches!(e.step(s, host), Outcome::Idle) { return } }
        panic!("never finished");
    }

    #[test]
    fn only_new_or_shorter_deletion_rules_need_confirmation() {
        let keep = Settings::default();
        let week = Settings { delete_after: Some(7), ..keep.clone() };
        let now = Settings { delete_after: Some(0), ..keep.clone() };
        assert_eq!(week.earlier_deletion(&keep), Some(7));
        assert_eq!(now.earlier_deletion(&week), Some(0));
        assert_eq!(now.earlier_deletion(&keep), Some(0));
        assert_eq!(week.earlier_deletion(&week), None);
        assert_eq!(week.earlier_deletion(&now), None);
        assert_eq!(keep.earlier_deletion(&week), None);
    }

    #[test]
    fn copies_checks_and_names_a_recording_without_touching_the_original() {
        let d = temp("copy");
        let (src, dest) = (d.join("src"), d.join("share"));
        std::fs::create_dir_all(&src).unwrap();
        std::fs::create_dir_all(&dest).unwrap();
        let (file, data) = recording(&src, "raw.MP4", 3 * PIECE + 123);
        let s = settings(&src, &dest);
        let mut e = engine_with(&d, &[&file]);
        run(&mut e, &s, &mut Test::open());
        let out = dest.join("The Finals").join("2026-12-09 - 21-42-08.mp4");
        assert_eq!(std::fs::read(&out).unwrap(), data);
        assert!(file.exists(), "copy only, until deleting is chosen");
        assert_eq!(e.queue.items[0].stage, Stage::Archived);
        assert!(dest.join(MARKER).exists());
        // No temporary files left behind.
        assert!(std::fs::read_dir(dest.join("The Finals")).unwrap().all(|f| !f.unwrap().path().to_string_lossy().ends_with(PARTIAL)));
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn a_match_pauses_a_transfer_which_resumes_where_it_stopped_even_after_a_restart() {
        let d = temp("resume");
        let (src, dest) = (d.join("src"), d.join("share"));
        std::fs::create_dir_all(&src).unwrap();
        std::fs::create_dir_all(&dest).unwrap();
        let (file, data) = recording(&src, "long.mkv", 5 * PIECE + 9);
        let s = settings(&src, &dest);
        let mut e = engine_with(&d, &[&file]);
        // Two pieces, then a match starts.
        assert_eq!(e.step(&s, &mut Test::stop_after(3)), Outcome::Paused);
        let copied = e.queue.items[0].copied;
        assert_eq!(copied, 2 * PIECE as u64);
        assert_eq!(e.queue.items[0].stage, Stage::Copying);
        assert!(!dest.join("The Finals").join("2026-12-09 - 21-42-08.mkv").exists(), "nothing appears under its name until checked");
        // PlayScope restarts: the queue is read back and the copy carries on from the same place.
        let mut e = Engine::new(Queue::load(&d.join("queue.tsv")));
        assert_eq!(e.queue.items[0].copied, copied);
        struct Counting(Test, u64);
        impl Host for Counting {
            fn allowed(&mut self) -> bool { self.0.allowed() }
            fn meta(&mut self, i: &Item) -> Option<(Meta, bool)> { self.0.meta(i) }
            fn sent(&mut self, _: &Item, _: u64, b: u64) { self.1 += b }
            fn now(&self) -> i64 { self.0.now }
        }
        let mut host = Counting(Test::open(), 0);
        run(&mut e, &s, &mut host);
        assert_eq!(host.1, data.len() as u64 - copied, "only the rest is sent");
        assert_eq!(std::fs::read(dest.join("The Finals").join("2026-12-09 - 21-42-08.mkv")).unwrap(), data);
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn after_a_crash_only_what_was_saved_as_copied_is_trusted() {
        let d = temp("crash");
        let (src, dest) = (d.join("src"), d.join("share"));
        std::fs::create_dir_all(&src).unwrap();
        std::fs::create_dir_all(&dest).unwrap();
        let (a, data) = recording(&src, "a.mp4", 3 * PIECE);
        let s = settings(&src, &dest);
        let mut e = engine_with(&d, &[&a]);
        assert_eq!(e.step(&s, &mut Test::stop_after(2)), Outcome::Paused);
        // The power went: the file has more in it than was saved, and not what it should be.
        let partial = e.queue.items[0].partial(&dest);
        std::fs::OpenOptions::new().append(true).open(&partial).unwrap().write_all(&vec![0u8; 1000]).unwrap();
        run(&mut e, &s, &mut Test::open());
        assert_eq!(e.queue.items[0].stage, Stage::Archived);
        assert_eq!(e.queue.items[0].attempts, 0, "no bad copy to throw away");
        assert_eq!(std::fs::read(dest.join(&e.queue.items[0].name)).unwrap(), data);
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn a_bad_copy_is_never_archived_and_the_original_is_never_deleted_for_it() {
        let d = temp("verify");
        let (src, dest) = (d.join("src"), d.join("share"));
        std::fs::create_dir_all(&src).unwrap();
        std::fs::create_dir_all(&dest).unwrap();
        let (file, data) = recording(&src, "a.mp4", PIECE + 5);
        let s = Settings { delete_after: Some(0), ..settings(&src, &dest) };
        let mut e = engine_with(&d, &[&file]);
        let mut host = Test::open();
        assert_eq!(e.step(&s, &mut host), Outcome::Progress); // copied
        assert_eq!(e.queue.items[0].stage, Stage::Verifying);
        // The share corrupts a byte.
        let partial = e.queue.items[0].partial(&dest);
        let mut bad = std::fs::read(&partial).unwrap();
        bad[10] ^= 0xFF;
        std::fs::write(&partial, bad).unwrap();
        assert_eq!(e.step(&s, &mut host), Outcome::Progress);
        assert_eq!(e.queue.items[0].stage, Stage::Waiting);
        assert!(e.queue.items[0].error.contains("didn't match"));
        assert!(file.exists() && !partial.exists());
        // Tried again later, it works, and only then is the original deleted.
        host.now += 3600;
        run(&mut e, &s, &mut host);
        assert_eq!(e.queue.items[0].stage, Stage::Deleted);
        assert!(!file.exists());
        assert_eq!(std::fs::read(dest.join(&e.queue.items[0].name)).unwrap(), data);
        assert_eq!(e.queue.reclaimed(), data.len() as u64);
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn originals_are_kept_until_retention_is_over_and_only_if_their_copy_still_matches() {
        let d = temp("retain");
        let (src, dest) = (d.join("src"), d.join("share"));
        std::fs::create_dir_all(&src).unwrap();
        std::fs::create_dir_all(&dest).unwrap();
        let (a, _) = recording(&src, "a.mp4", 1000);
        let (b, _) = recording(&src, "b.mp4", 2000);
        let (c, c_data) = recording(&src, "c.mp4", 3000);
        let s = Settings { delete_after: Some(7), ..settings(&src, &dest) };
        let mut e = engine_with(&d, &[&a, &b, &c]);
        let mut host = Test::open();
        host.meta = Some((Meta { original: "x".into(), ..Default::default() }, false));
        run(&mut e, &s, &mut host);
        assert!(a.exists() && b.exists() && c.exists(), "kept for 7 days");
        // Someone tidies the share and removes b's copy.
        std::fs::remove_file(dest.join(&e.queue.items[1].name)).unwrap();
        // An equal-length replacement must not pass the final content check.
        let mut replacement = c_data.clone();
        replacement[0] ^= 0xff;
        std::fs::write(dest.join(&e.queue.items[2].name), replacement).unwrap();
        host.now += 7 * 86400;
        run(&mut e, &s, &mut host);
        assert!(!a.exists() && b.exists() && c.exists());
        assert_eq!(e.queue.items[0].stage, Stage::Deleted);
        assert_eq!(e.queue.items[1].stage, Stage::Archived);
        assert!(e.queue.items[1].error.contains("missing"));
        assert_eq!(e.queue.items[2].stage, Stage::Archived);
        assert!(e.queue.items[2].error.contains("changed"));
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn a_check_stopped_by_a_match_carries_on_where_it_stopped() {
        struct Checks(Test, u64, u64);
        impl Host for Checks {
            fn allowed(&mut self) -> bool { self.0.allowed() }
            fn meta(&mut self, i: &Item) -> Option<(Meta, bool)> { self.0.meta(i) }
            fn sent(&mut self, _: &Item, _: u64, _: u64) {}
            fn checking(&mut self, _: &Item, done: u64) { self.1 = done }
            fn throttle(&mut self, bytes: u64) { self.2 += bytes }
            fn now(&self) -> i64 { self.0.now }
        }
        let d = temp("recheck");
        let (src, dest) = (d.join("src"), d.join("share"));
        std::fs::create_dir_all(&src).unwrap();
        std::fs::create_dir_all(&dest).unwrap();
        let (a, _) = recording(&src, "a.mp4", 5 * PIECE);
        let s = settings(&src, &dest);
        let mut e = engine_with(&d, &[&a]);
        assert_eq!(e.step(&s, &mut Test::open()), Outcome::Progress);
        // One look before starting, then three pieces.
        let mut host = Checks(Test::stop_after(4), 0, 0);
        assert_eq!(e.step(&s, &mut host), Outcome::Paused);
        assert_eq!(host.1, 3 * PIECE as u64);
        // Two pieces are left, and only those are read back.
        let mut rest = Checks(Test::open(), 0, 0);
        assert_eq!(e.step(&s, &mut rest), Outcome::Progress);
        assert_eq!((rest.1, rest.2), (5 * PIECE as u64, 2 * PIECE as u64));
        assert_eq!(e.queue.items[0].stage, Stage::Archived);
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn a_check_starts_over_if_the_copy_changed_while_it_was_stopped() {
        let d = temp("recheck-changed");
        let (src, dest) = (d.join("src"), d.join("share"));
        std::fs::create_dir_all(&src).unwrap();
        std::fs::create_dir_all(&dest).unwrap();
        let (a, data) = recording(&src, "a.mp4", 4 * PIECE);
        let s = settings(&src, &dest);
        let mut e = engine_with(&d, &[&a]);
        e.step(&s, &mut Test::open());
        assert_eq!(e.step(&s, &mut Test::stop_after(4)), Outcome::Paused);
        // The part that already matched is damaged meanwhile.
        let partial = e.queue.items[0].partial(&dest);
        let mut bad = data.clone();
        bad[0] ^= 0xff;
        std::fs::write(&partial, bad).unwrap();
        let later = SystemTime::now() + Duration::from_secs(5);
        std::fs::File::options().write(true).open(&partial).unwrap().set_modified(later).unwrap();
        assert_eq!(e.step(&s, &mut Test::open()), Outcome::Progress);
        assert_eq!(e.queue.items[0].stage, Stage::Waiting);
        assert!(e.queue.items[0].error.contains("didn't match"));
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn a_full_share_waits_and_uses_up_no_tries() {
        let d = temp("full");
        let dest = d.join("share");
        std::fs::create_dir_all(&dest).unwrap();
        let (a, _) = recording(&d, "a.mp4", 100);
        let s = settings(&d, &dest);
        let mut e = engine_with(&d, &[&a]);
        for code in if cfg!(windows) { [112, 39, 1295] } else { [112, 1295, 28] } {
            let error = std::io::Error::from_raw_os_error(code);
            assert!(matches!(e.trouble(0, error, &s, &dest, 0), Outcome::Full(why) if why.ends_with("is full.")), "{code}");
        }
        assert_eq!((e.queue.items[0].stage, e.queue.items[0].attempts), (Stage::Waiting, 0));
        // Anything else counts against the recording.
        assert_eq!(e.trouble(0, std::io::Error::other("odd"), &s, &dest, 0), Outcome::Progress);
        assert_eq!(e.queue.items[0].attempts, 1);
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn an_original_that_couldnt_be_checked_is_tried_again_and_a_missing_copy_waits_for_retry() {
        let d = temp("keep");
        let (src, dest) = (d.join("src"), d.join("share"));
        std::fs::create_dir_all(&src).unwrap();
        std::fs::create_dir_all(&dest).unwrap();
        let (a, _) = recording(&src, "a.mp4", 1000);
        let (b, b_data) = recording(&src, "b.mp4", 2000);
        let s = settings(&src, &dest);
        let mut e = engine_with(&d, &[&a, &b]);
        let mut host = Test::open();
        run(&mut e, &s, &mut host);
        let s = Settings { delete_after: Some(0), ..s };
        // As if a had been open in a video player when it was due.
        e.keep(0, "in use".into(), true, host.now);
        let b_copy = dest.join(&e.queue.items[1].name);
        std::fs::remove_file(&b_copy).unwrap();
        run(&mut e, &s, &mut host);
        assert!(a.exists() && b.exists(), "a isn't due again yet, and b has no copy");
        assert_eq!(e.queue.kept().count(), 2);
        host.now += 601;
        run(&mut e, &s, &mut host);
        assert!(!a.exists() && b.exists(), "a is deleted once it can be checked");
        assert_eq!((e.queue.items[0].stage, e.queue.items[0].error.as_str()), (Stage::Deleted, ""));
        host.now += 30 * 86400;
        run(&mut e, &s, &mut host);
        assert!(b.exists() && !b_copy.exists(), "b is never copied again unasked");
        assert_eq!(e.queue.retry_failed(), 1);
        run(&mut e, &Settings { delete_after: None, ..s }, &mut host);
        assert_eq!(std::fs::read(&b_copy).unwrap(), b_data);
        assert_eq!(e.queue.kept().count(), 0);
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn a_recording_saved_over_an_archived_one_is_archived_too() {
        let d = temp("over");
        let (src, dest) = (d.join("src"), d.join("share"));
        std::fs::create_dir_all(&src).unwrap();
        std::fs::create_dir_all(&dest).unwrap();
        let (a, first) = recording(&src, "replay.mp4", 1000);
        let s = settings(&src, &dest);
        let mut e = engine_with(&d, &[&a]);
        run(&mut e, &s, &mut Test::open());
        let old = dest.join(&e.queue.items[0].name);
        let t = unix(Ok(SystemTime::now()));
        // The clocks changing doesn't make it a new recording.
        e.queue.items[0].modified -= 3600;
        e.scan(&s, t);
        e.scan(&s, t + SETTLE);
        assert_eq!(e.queue.items[0].stage, Stage::Archived);
        let (_, second) = recording(&src, "replay.mp4", 1500);
        e.scan(&s, t);
        assert_eq!(e.queue.items[0].stage, Stage::Archived, "still listed until the new one settles");
        e.scan(&s, t + SETTLE);
        assert_eq!((e.queue.items.len(), e.queue.items[0].stage, e.queue.items[0].size), (1, Stage::Waiting, 1500));
        run(&mut e, &s, &mut Test::open());
        assert_eq!(std::fs::read(&old).unwrap(), first, "the first copy is left alone");
        assert_eq!(std::fs::read(dest.join(&e.queue.items[0].name)).unwrap(), second);
        assert_eq!(e.queue.archived(), 2);
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn totals_outlive_the_recordings_they_count() {
        let d = temp("totals");
        let path = d.join("queue.tsv");
        let mut q = Queue::load(&path);
        let day = 86400;
        for (name, archived_at, deleted_at) in [("old.mp4", day, 61 * day), ("new.mp4", 50 * day, 90 * day)] {
            q.items.push(Item { stage: Stage::Deleted, archived_at, deleted_at, ..Item::new(d.join(name), 500, 1, 1, 1) });
        }
        // Kept for 60 days, then deleted: it stays listed for 30 days from then.
        q.prune(61 * day, |_| false);
        assert_eq!(q.items.len(), 2);
        q.prune(91 * day, |_| false);
        assert_eq!((q.items.len(), q.archived(), q.reclaimed()), (1, 2, 1000));
        q.save().unwrap();
        let q = Queue::load(&path);
        assert_eq!((q.items.len(), q.archived(), q.reclaimed()), (1, 2, 1000));
        // A queue from before this had neither the totals nor when an original was deleted.
        std::fs::write(&path, format!("{QUEUE_HEADER}\ndeleted\ta.mp4\t500\t1\t1\t1\ta.mp4\t500\t0\t0\t77\t\n")).unwrap();
        let q = Queue::load(&path);
        assert_eq!((q.items[0].deleted_at, q.archived(), q.reclaimed()), (77, 1, 500));
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn says_how_long_is_left() {
        assert_eq!(time_left(1_000_000, 0.0), None);
        assert_eq!(time_left(0, 1e6), None);
        assert_eq!(time_left(30_000_000, 1e6).unwrap(), "1 min left");
        assert_eq!(time_left(170_000_000, 1e6).unwrap(), "3 min left");
        assert_eq!(time_left(3_600_000_000, 1e6).unwrap(), "1 h left");
        assert_eq!(time_left(3_900_000_000, 1e6).unwrap(), "1 h 5 min left");
    }

    #[cfg(unix)]
    #[test]
    fn a_link_to_the_original_is_not_an_archived_copy() {
        let d = temp("retain-link");
        let (src, dest) = (d.join("src"), d.join("share"));
        std::fs::create_dir_all(&src).unwrap();
        std::fs::create_dir_all(&dest).unwrap();
        let (file, _) = recording(&src, "a.mp4", 1000);
        let s = Settings { delete_after: Some(0), ..settings(&src, &dest) };
        let mut e = engine_with(&d, &[&file]);
        let mut host = Test::open();
        run(&mut e, &Settings { delete_after: None, ..s.clone() }, &mut host);
        let archived = dest.join(&e.queue.items[0].name);
        std::fs::remove_file(&archived).unwrap();
        std::os::unix::fs::symlink(&file, &archived).unwrap();
        assert_eq!(e.step(&s, &mut host), Outcome::Progress);
        assert!(file.exists());
        assert_eq!(e.queue.items[0].stage, Stage::Archived);
        assert!(e.queue.items[0].error.contains("kept on this PC"));
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn a_name_already_taken_gets_a_number_and_nothing_is_overwritten() {
        let d = temp("collide");
        let (src, dest) = (d.join("src"), d.join("share"));
        std::fs::create_dir_all(&src).unwrap();
        std::fs::create_dir_all(dest.join("The Finals")).unwrap();
        let existing = dest.join("The Finals").join("2026-12-09 - 21-42-08.mp4");
        std::fs::write(&existing, b"someone else's video").unwrap();
        let (a, da) = recording(&src, "a.mp4", 3000);
        let (b, db) = recording(&src, "b.mp4", 4000);
        let s = settings(&src, &dest);
        let mut e = engine_with(&d, &[&a, &b]);
        run(&mut e, &s, &mut Test::open());
        assert_eq!(std::fs::read(&existing).unwrap(), b"someone else's video");
        assert_eq!(std::fs::read(dest.join("The Finals").join("2026-12-09 - 21-42-08 (2).mp4")).unwrap(), da);
        assert_eq!(std::fs::read(dest.join("The Finals").join("2026-12-09 - 21-42-08 (3).mp4")).unwrap(), db);
        // The same recording found again, as after its history is forgotten, isn't copied twice.
        let mut again = engine_with(&d, &[&a]);
        again.queue.items.truncate(0);
        let (sz, m, c) = stat(&a).unwrap();
        again.queue.items.push(Item::new(a.clone(), sz, m, c, 0));
        run(&mut again, &s, &mut Test::open());
        assert_eq!(again.queue.items[0].name, Path::new("The Finals").join("2026-12-09 - 21-42-08 (2).mp4"));
        assert_eq!(std::fs::read_dir(dest.join("The Finals")).unwrap().count(), 3);
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn an_unreachable_share_waits_and_loses_nothing() {
        let d = temp("noshare");
        let src = d.join("src");
        std::fs::create_dir_all(&src).unwrap();
        let (a, _) = recording(&src, "a.mp4", 100);
        // The folder above it isn't there either, as when the NAS is off: nothing is made.
        let off = d.join("nas-off").join("Gameplay");
        let s = settings(&src, &off);
        let mut e = engine_with(&d, &[&a]);
        assert!(matches!(e.step(&s, &mut Test::open()), Outcome::NoShare(_)));
        assert_eq!(e.queue.items[0].stage, Stage::Waiting);
        assert_eq!(e.queue.items[0].attempts, 0);
        assert!(a.exists() && !d.join("nas-off").exists());
        assert!(test_share(&off.to_string_lossy()).is_err());
        assert!(test_share(&src.to_string_lossy()).is_ok());
        // A new folder on a share that is there is made, by the test and by copying.
        assert!(test_share(&d.join("tested").to_string_lossy()).is_ok() && d.join("tested").is_dir());
        let s = settings(&src, &d.join("new"));
        while e.step(&s, &mut Test::open()) == Outcome::Progress {}
        assert_eq!(e.queue.items[0].stage, Stage::Archived);
        assert!(d.join("new").join(&e.queue.items[0].name).exists());
        // Saving goes through the app's hook.
        static SAVED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        e.queue.save_with = |save| { SAVED.fetch_add(1, std::sync::atomic::Ordering::Relaxed); save() };
        e.queue.save().unwrap();
        assert_eq!(SAVED.load(std::sync::atomic::Ordering::Relaxed), 1);
        assert_eq!(Queue::load(&d.join("queue.tsv")).items.len(), 1);
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn a_recording_changed_or_removed_before_it_is_copied_is_dropped_not_half_copied() {
        let d = temp("changed");
        let (src, dest) = (d.join("src"), d.join("share"));
        std::fs::create_dir_all(&src).unwrap();
        std::fs::create_dir_all(&dest).unwrap();
        let (a, _) = recording(&src, "a.mp4", 2 * PIECE);
        let s = settings(&src, &dest);
        let mut e = engine_with(&d, &[&a]);
        assert_eq!(e.step(&s, &mut Test::stop_after(2)), Outcome::Paused);
        let partial = e.queue.items[0].partial(&dest);
        assert!(partial.exists());
        std::fs::OpenOptions::new().append(true).open(&a).unwrap().write_all(b"more").unwrap();
        // Same size check fails: forgotten until it is found and settles again.
        e.queue.items[0].modified -= 1;
        assert_eq!(e.step(&s, &mut Test::open()), Outcome::Progress);
        assert!(e.queue.items.is_empty() && !partial.exists());
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn finds_recordings_only_once_they_settle_and_skips_the_share_and_temporary_files() {
        let d = temp("scan");
        let (src, dest) = (d.join("src"), d.join("src-share"));
        std::fs::create_dir_all(src.join("The Finals")).unwrap();
        std::fs::create_dir_all(&dest).unwrap();
        recording(&src.join("The Finals"), "clip.mp4", 10);
        recording(&src, "notes.txt", 10);
        recording(&src, ".hidden.mp4", 10);
        recording(&src, "x.mp4.abc.playscope-partial", 10);
        // ReLive's instant replay buffer is written all the time, and is never a recording to keep.
        std::fs::create_dir_all(src.join("replay_cache")).unwrap();
        recording(&src.join("replay_cache"), "replay_0.mp4", 10);
        let s = settings(&src, &dest);
        let mut e = Engine::new(Queue::load(&d.join("q.tsv")));
        let t = unix(Ok(SystemTime::now()));
        e.scan(&s, t);
        assert!(e.queue.items.is_empty(), "not settled yet");
        e.scan(&s, t + SETTLE);
        assert_eq!(e.queue.items.len(), 1);
        assert_eq!(e.queue.items[0].game_folder(&s.sources).as_deref(), Some("The Finals"));
        e.scan(&s, t + 2 * SETTLE);
        assert_eq!(e.queue.items.len(), 1, "not found twice");
        // A source that is the archive is never read.
        std::fs::write(src.join(MARKER), b"").unwrap();
        let mut e2 = Engine::new(Queue::load(&d.join("q2.tsv")));
        e2.scan(&s, t);
        e2.scan(&s, t + SETTLE);
        assert!(e2.queue.items.is_empty());
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn the_queue_survives_a_restart_with_odd_names() {
        let d = temp("queue");
        let mut q = Queue::load(&d.join("q.tsv"));
        let mut i = Item::new(PathBuf::from("C:\\Videos\\tab\there\\new\nline.mp4"), 5, 6, 7, 8);
        (i.stage, i.copied, i.error, i.name) = (Stage::Copying, 3, "it\\failed\tthere".into(), PathBuf::from("The Finals\\a.mp4"));
        q.items.push(i.clone());
        q.save().unwrap();
        assert_eq!(Queue::load(&d.join("q.tsv")).items, vec![i]);
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn transfers_wait_for_matches_a_cooldown_and_games_it_cant_see_into() {
        let s = Settings::default();
        let now = Instant::now();
        assert_eq!(decide(&Activity::default(), &s, now), None);
        // A game in its menus or lobby is fine.
        assert_eq!(decide(&Activity { game: Some("The Finals".into()), ..Default::default() }, &s, now), None);
        assert_eq!(decide(&Activity { match_active: true, game: Some("The Finals".into()), ..Default::default() }, &s, now), Some(Wait::Match));
        let ended = Activity { match_ended: Some(now), ..Default::default() };
        assert_eq!(decide(&ended, &s, now + Duration::from_secs(30)), Some(Wait::Cooldown(90)));
        assert_eq!(decide(&ended, &s, now + Duration::from_secs(COOLDOWN)), None);
        assert_eq!(decide(&ended, &Settings { cooldown_secs: 0, ..s.clone() }, now), None);
        let unsure = Activity { undetected: Some("Elden Ring".into()), game: Some("Elden Ring".into()), ..Default::default() };
        assert_eq!(decide(&unsure, &s, now), Some(Wait::Undetected("Elden Ring".into())));
        assert_eq!(decide(&unsure, &Settings { undetected: Undetected::Transfer, ..s.clone() }, now), None);
        assert_eq!(decide(&Activity { game: Some("Hades".into()), ..Default::default() }, &Settings { pause_for_games: true, ..s.clone() }, now), Some(Wait::Game("Hades".into())));
        assert_eq!(Wait::Match.text(), "Waiting for online match to finish");
        assert_eq!(Wait::Cooldown(90).text(), "Transfers resume in 2 min");
    }

    #[test]
    fn hashing_and_checking_stop_during_a_match_too() {
        let d = temp("verifypause");
        let (src, dest) = (d.join("src"), d.join("share"));
        std::fs::create_dir_all(&src).unwrap();
        std::fs::create_dir_all(&dest).unwrap();
        let (a, _) = recording(&src, "a.mp4", 3 * PIECE);
        let s = settings(&src, &dest);
        let mut e = engine_with(&d, &[&a]);
        assert_eq!(e.step(&s, &mut Test::open()), Outcome::Progress);
        assert_eq!(e.queue.items[0].stage, Stage::Verifying);
        assert_eq!(e.step(&s, &mut Test::stop_after(2)), Outcome::Paused);
        assert_eq!(e.queue.items[0].stage, Stage::Verifying);
        // And nothing at all starts while one is on.
        assert_eq!(e.step(&s, &mut Test::stop_after(0)), Outcome::Paused);
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn waits_for_a_recordings_details_without_holding_up_the_others() {
        let d = temp("later");
        let (src, dest) = (d.join("src"), d.join("share"));
        std::fs::create_dir_all(&src).unwrap();
        std::fs::create_dir_all(&dest).unwrap();
        let (a, _) = recording(&src, "a.mp4", 10);
        let s = settings(&src, &dest);
        let mut e = engine_with(&d, &[&a]);
        let mut host = Test { meta: None, ..Test::open() };
        assert_eq!(e.step(&s, &mut host), Outcome::Later);
        assert_eq!(e.queue.items[0].stage, Stage::Waiting);
        assert!(e.queue.items[0].name.as_os_str().is_empty());
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn limits_bandwidth() {
        let t = Instant::now();
        let mut l = Limiter::new(10);
        assert_eq!(l.after(5_000_000, t).as_millis(), 500);
        assert_eq!(l.after(5_000_000, t + Duration::from_millis(500)).as_millis(), 500);
        assert_eq!(Limiter::new(0).after(u64::MAX / 2, t), Duration::ZERO);
    }

    fn meta() -> Meta {
        Meta { game: "The Finals".into(), season: "Season 12".into(), date: "2026-12-09".into(), time: "21-42-08".into(), map: "Monaco".into(),
            mode: "Ranked".into(), original: "Replay 2026.12.09".into(), pc: "LUMI".into(), ..Default::default() }
    }

    #[test]
    fn names_recordings_from_templates() {
        let s = Settings::default();
        assert_eq!(relative_name(&s, &meta(), true, "MP4"), Path::new("The Finals").join("Season 12").join("2026-12-09 - Monaco - Ranked - 21-42-08.mp4"));
        // Missing details are left out with their separators, and an empty folder is skipped.
        let less = Meta { season: String::new(), map: String::new(), ..meta() };
        assert_eq!(relative_name(&s, &less, true, "mkv"), Path::new("The Finals").join("2026-12-09 - Ranked - 21-42-08.mkv"));
        let none = Meta { season: String::new(), map: String::new(), mode: String::new(), ..meta() };
        assert_eq!(relative_name(&s, &none, true, "mp4"), Path::new("The Finals").join("2026-12-09 - 21-42-08.mp4"));
        let first_missing = Settings { file: "{Map} - {Mode} - {Date}".into(), ..s.clone() };
        assert_eq!(relative_name(&first_missing, &less, true, "mp4"), Path::new("The Finals").join("Ranked - 2026-12-09.mp4"));
        let brackets = Settings { file: "{Date} [{FPS} fps]".into(), ..s.clone() };
        assert_eq!(relative_name(&brackets, &Meta { fps: "187".into(), ..meta() }, true, "mp4").file_name().unwrap(), "2026-12-09 [187 fps].mp4");
        assert_eq!(render("{Date} [{FPS} fps]", &meta()), vec!["2026-12-09"]);
        // Unknown game: the fallback, which keeps the original name.
        assert_eq!(relative_name(&s, &meta(), false, "mp4"), Path::new("Other recordings").join("Replay 2026.12.09.mp4"));
        // Lower or other case in the names works too.
        assert_eq!(render("{game}/{SEASON}", &meta()), vec!["The Finals", "Season 12"]);
    }

    #[test]
    fn names_are_safe_on_windows() {
        let bad = Meta { game: "Halo: Reach / MCC?".into(), map: "CON".into(), mode: "a\\b|c*".into(), date: "2026-12-09".into(), ..Default::default() };
        let s = Settings { file: "{Map} {Mode} {Date}".into(), ..Default::default() };
        let p = relative_name(&s, &bad, true, "mp4");
        assert_eq!(p, Path::new("Halo Reach MCC").join("CON a b c 2026-12-09.mp4"));
        assert_eq!(relative_name(&Settings { file: "{Map}".into(), ..Default::default() }, &bad, true, "mp4"), Path::new("Halo Reach MCC").join("_CON.mp4"));
        assert_eq!(clean_part("..trailing dots.. "), "trailing dots");
        assert_eq!(clean_part("lpt1.txt"), "_lpt1.txt");
        assert_eq!(clean_part(&"x".repeat(300)).len(), 100);
        assert_eq!(relative_name(&Settings { folders: "../{Game}/..".into(), ..s }, &bad, true, "mp4").components().count(), 2);
    }

    #[test]
    fn checks_templates() {
        assert!(check_template(FOLDERS).is_ok() && check_template(FILE).is_ok() && check_template(FALLBACK).is_ok());
        assert!(check_template("{Date} - {Gmae}").unwrap_err().contains("{Gmae}"));
        assert!(check_template("{Date").is_err());
        assert!(check_template("Date}").is_err());
        assert!(Settings { file: "".into(), ..Default::default() }.check().is_err());
    }

    #[test]
    fn refuses_paths_that_could_copy_recordings_into_themselves() {
        let ok = Settings { enabled: true, sources: vec![r"C:\Users\me\Videos\Radeon ReLive".into(), r"D:\OBS".into()], destination: r"\\NAS\Gameplay".into(), ..Default::default() };
        assert_eq!(ok.check(), Ok(()));
        assert!(Settings { destination: r"Z:\Gameplay".into(), ..ok.clone() }.check().is_ok());
        let err = |s: Settings| s.check().unwrap_err();
        assert!(err(Settings { destination: r"C:\Users\me\Videos\Radeon ReLive\Archive".into(), ..ok.clone() }).contains("overlap"));
        assert!(err(Settings { destination: r"c:/users/ME/videos".into(), ..ok.clone() }).contains("overlap"));
        assert!(err(Settings { sources: vec![r"C:\Users\me\Videos".into(), r"C:\Users\me\Videos\NVIDIA".into()], ..ok.clone() }).contains("overlap"));
        assert!(err(Settings { sources: vec![r"C:\".into()], ..ok.clone() }).contains("whole drive"));
        assert!(err(Settings { destination: r"Z:".into(), ..ok.clone() }).contains("whole drive"));
        assert!(err(Settings { destination: "Gameplay".into(), ..ok.clone() }).contains("network address"));
        assert!(err(Settings { destination: r"\\NAS".into(), ..ok.clone() }).contains("network address"));
        assert!(err(Settings { destination: r"\\?\C:\x".into(), ..ok.clone() }).contains("network address"));
        assert!(err(Settings { sources: vec![], ..ok.clone() }).contains("Add a folder"));
        assert!(err(Settings { destination: String::new(), ..ok.clone() }).contains("network share"));
        // Off, it can be saved half filled in.
        assert!(Settings { enabled: false, sources: vec![], destination: String::new(), ..ok }.check().is_ok());
    }

    #[test]
    fn settings_are_off_and_copy_only_by_default_and_survive_a_save() {
        let d = Settings::default();
        assert!(!d.enabled && d.delete_after.is_none() && d.undetected == Undetected::Wait);
        let s = Settings { enabled: true, sources: vec![r"C:\A".into(), r"D:\B".into()], destination: r"\\NAS\G".into(), delete_after: Some(14),
            cooldown_secs: 300, undetected: Undetected::Transfer, pause_for_games: true, limit_mbps: 40, file: "{Date}".into(),
            labels: vec![Label::new("The Finals", LabelKind::Season, "2026-09-01", "Season 12").unwrap()], ..Default::default() };
        assert_eq!(Settings::parse(&s.serialize()), s);
        assert_eq!(Settings::parse("delete_after=\n").delete_after, None);
        assert_eq!(Settings::parse(""), Settings::default());
        // A line break typed into a field can't add a setting.
        let sneaky = Settings { destination: "\\\\NAS\\G\nenabled=true".into(), ..Default::default() };
        assert!(!Settings::parse(&sneaky.serialize()).enabled);
    }

    #[test]
    fn manual_seasons_and_versions_cover_the_dates_they_start_from() {
        let s = Settings { labels: vec![
            Label::new("The Finals", LabelKind::Season, "2026-06-11", "Season 11").unwrap(),
            Label::new("The Finals", LabelKind::Season, "2026-09-10", "Season 12").unwrap(),
            Label::new("The Finals", LabelKind::Version, "2026-09-10", "12.0").unwrap(),
        ], ..Default::default() };
        assert_eq!(s.label("the finals", LabelKind::Season, "2026-12-09"), Some("Season 12"));
        assert_eq!(s.label("The Finals", LabelKind::Season, "2026-07-01"), Some("Season 11"));
        assert_eq!(s.label("The Finals", LabelKind::Season, "2026-01-01"), None);
        assert_eq!(s.label("ARC Raiders", LabelKind::Season, "2026-12-09"), None);
        assert_eq!(s.label("The Finals", LabelKind::Version, "2026-12-09"), Some("12.0"));
        for bad in [("", "2026-01-01", "x"), ("G", "2026-1-1", "x"), ("G", "2026-13-01", "x"), ("G", "2026-01-01", ""), ("G|H", "2026-01-01", "x")] {
            assert!(Label::new(bad.0, LabelKind::Season, bad.1, bad.2).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn recordings_belong_to_the_session_they_were_made_in() {
        let s = |start, end, game: &str, play| Session { start, end, game: game.into(), play, ..Default::default() };
        let sessions = vec![s(1000, 2000, "The Finals", false), s(2100, 3000, "The Finals", false), s(5000, 9000, "Elden Ring", true)];
        assert_eq!(associate(&sessions, 1100, 1900).unwrap().start, 1000);
        // Started a little early, saved a little late.
        assert_eq!(associate(&sessions, 980, 2040).unwrap().start, 1000);
        // Mostly in the second.
        assert_eq!(associate(&sessions, 1800, 2900).unwrap().start, 2100);
        // A replay clip saved at one moment.
        assert_eq!(associate(&sessions, 6000, 6001).unwrap().game, "Elden Ring");
        // Long before anything was recorded: not known.
        assert!(associate(&sessions, 100, 400).is_none());
        // Only a little of it overlaps: not known either.
        assert!(associate(&sessions, 3000, 4900).is_none());
        let row = Session { start: 1, end: 2, game: "A, B".into(), play: true, steam_app: Some(7), version: "1.2".into(), build: "33".into(), driver: "25.1".into(), gpu: "RX".into(), fps: Some(144.04) };
        let back = Session::parse_all(&format!("{CONTEXT_HEADER}\n{}\n", row.row()));
        assert_eq!(back, vec![Session { game: "A  B".into(), fps: Some(144.0), ..row }]);
    }

    #[test]
    fn finds_recording_folders_and_the_game_folder_a_recording_is_in() {
        let d = temp("found");
        let home = d.join("me");
        std::fs::create_dir_all(home.join("Videos").join("Radeon ReLive")).unwrap();
        let profile = d.join("appdata").join("obs-studio").join("basic").join("profiles").join("Untitled");
        std::fs::create_dir_all(&profile).unwrap();
        std::fs::write(profile.join("basic.ini"), "[SimpleOutput]\nFilePath=D:/OBS\n[AdvOut]\nRecFilePath=D:\\OBS\n").unwrap();
        let found = common_sources(&home, &d.join("appdata"), None, |p| p.exists() || p.to_string_lossy().starts_with("D:"));
        assert_eq!(found.iter().map(|f| f.0.as_str()).collect::<Vec<_>>(), ["Radeon ReLive", "OBS"]);
        assert_eq!(found[1].1, PathBuf::from("D:\\OBS"));
        // Where AMD Software says ReLive saves comes first, and the default folder isn't listed twice.
        let moved = d.join("E").join("Clips");
        std::fs::create_dir_all(&moved).unwrap();
        let found = common_sources(&home, &d.join("appdata"), Some(moved.clone()), |p| p.exists());
        assert_eq!(found.iter().map(|f| f.1.clone()).collect::<Vec<_>>(), [moved, home.join("Videos").join("Radeon ReLive")]);
        assert_eq!(common_sources(&home, &d.join("appdata"), Some(home.join("Videos").join("Radeon ReLive")), |p| p.exists()).len(), 1);
        let item = |p: &str| Item::new(PathBuf::from(p), 1, 1, 1, 1);
        let sources = vec!["/v/Radeon ReLive".to_string()];
        assert_eq!(item("/v/Radeon ReLive/THE FINALS/a.mp4").game_folder(&sources).as_deref(), Some("THE FINALS"));
        assert_eq!(item("/v/Radeon ReLive/a.mp4").game_folder(&sources), None);
        assert_eq!(item("/v/Radeon ReLive/Desktop/a.mp4").game_folder(&sources), None);
        assert_eq!(item("/v/Radeon ReLive/replay_cache/a.mp4").game_folder(&sources), None);
        // ReLive's spelling of a game gives way to the one PlayScope already knows.
        let known = ["The Finals", "Call of Duty Black Ops 7 Warzone 2.0"];
        assert_eq!(spelled_like("THE FINALS", &known), "The Finals");
        assert_eq!(spelled_like("Call of Duty Black Ops 7  Warzone 2.0", &known), "Call of Duty Black Ops 7 Warzone 2.0");
        assert_eq!(spelled_like("ARC  Raiders", &known), "ARC Raiders");
        assert!(is_video(Path::new("a.MKV")) && !is_video(Path::new("a.png")) && !is_video(Path::new("~a.mp4")));
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn reads_a_copy_back_in_whole_blocks_into_aligned_memory() {
        let d = temp("uncached");
        let mut aligned = Aligned::new(3 * BLOCK);
        assert_eq!(aligned.slice().as_ptr() as usize % BLOCK, 0);
        assert_eq!(aligned.slice().len(), 3 * BLOCK);
        // Ends partway through a block: the first read fills the buffer, the second stops at the end.
        let (p, data) = recording(&d, "a.mp4", 4 * BLOCK + 100);
        let (mut f, _) = open_uncached(&p).unwrap();
        assert_eq!(read_uncached(&mut f, aligned.slice()).unwrap(), 3 * BLOCK);
        assert_eq!(aligned.slice()[..], data[..3 * BLOCK]);
        assert_eq!(read_uncached(&mut f, aligned.slice()).unwrap(), BLOCK + 100);
        assert_eq!(aligned.slice()[..BLOCK + 100], data[3 * BLOCK..]);
        // Copies of every shape compare as the same, and a difference in the last bytes is found.
        for len in [0, 100, BLOCK, PIECE, PIECE + 1, 2 * PIECE + 5 * BLOCK] {
            let (a, data) = recording(&d, "x.mp4", len);
            let b = d.join("y.mp4");
            std::fs::write(&b, &data).unwrap();
            assert_eq!(same_contents(&a, &b, &mut Test::open(), None, &mut 0).unwrap(), Some(true), "{len}");
            if len > 0 {
                let mut changed = data.clone();
                *changed.last_mut().unwrap() ^= 1;
                std::fs::write(&b, &changed).unwrap();
                assert_eq!(same_contents(&a, &b, &mut Test::open(), None, &mut 0).unwrap(), Some(false), "{len}");
            }
        }
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn says_sizes() {
        assert_eq!(size_text(1_400_000_000), "1.4 GB");
        assert_eq!(size_text(52_000_000), "52 MB");
        assert_eq!(size_text(0), "0 MB");
    }
}
