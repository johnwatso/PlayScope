// Local Steam manifests identify installs; the network process identifies which one is active.
// Steam's own app cache says which games are single-player. No Steam API, credentials, process memory reads, or game injection.
use std::collections::{HashMap, HashSet};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

#[derive(Debug)]
enum Value { Text(String), Object(Vec<(String, Value)>) }

// Steam's text KeyValues format (libraryfolders.vdf and appmanifest_*.acf).
fn parse(text: &str) -> Option<Vec<(String, Value)>> {
    fn token(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) -> Option<String> {
        loop {
            while chars.peek().is_some_and(|c| c.is_whitespace() || *c == '\u{feff}') { chars.next(); }
            if chars.peek() != Some(&'/') { break }
            chars.next();
            if chars.next()? != '/' { return None }
            for c in chars.by_ref() { if c == '\n' { break } }
        }
        let first = chars.next()?;
        if first == '{' || first == '}' { return Some(first.to_string()) }
        let mut out = String::new();
        if first == '"' {
            while let Some(c) = chars.next() {
                match c {
                    '"' => return Some(out),
                    '\\' => {
                        let next = chars.next()?;
                        if next != '\\' && next != '"' { out.push('\\'); }
                        out.push(next);
                    }
                    _ => out.push(c),
                }
            }
            return None;
        }
        out.push(first);
        while chars.peek().is_some_and(|c| !c.is_whitespace() && *c != '{' && *c != '}') {
            out.push(chars.next()?);
        }
        Some(out)
    }
    fn object(tokens: &[String], pos: &mut usize, depth: usize) -> Option<Vec<(String, Value)>> {
        if depth > 32 { return None }
        let mut entries = Vec::new();
        while let Some(key) = tokens.get(*pos) {
            *pos += 1;
            if key == "}" { return (depth > 0).then_some(entries) }
            if key == "{" { return None }
            let value = tokens.get(*pos)?;
            *pos += 1;
            let value = match value.as_str() {
                "{" => Value::Object(object(tokens, pos, depth + 1)?),
                "}" => return None,
                _ => Value::Text(value.clone()),
            };
            entries.push((key.clone(), value));
        }
        (depth == 0).then_some(entries)
    }
    let mut chars = text.chars().peekable();
    let mut tokens = Vec::new();
    while chars.peek().is_some() {
        // Permit whitespace/comments at EOF, but reject incomplete quoted strings.
        while chars.peek().is_some_and(|c| c.is_whitespace() || *c == '\u{feff}') { chars.next(); }
        if chars.peek().is_none() { break }
        if chars.peek() == Some(&'/') {
            chars.next();
            if chars.next()? != '/' { return None }
            for c in chars.by_ref() { if c == '\n' { break } }
            continue;
        }
        tokens.push(token(&mut chars)?);
    }
    object(&tokens, &mut 0, 0)
}

fn get<'a>(entries: &'a [(String, Value)], key: &str) -> Option<&'a Value> {
    entries.iter().find(|(k, _)| k.eq_ignore_ascii_case(key)).map(|(_, v)| v)
}
fn text(entries: &[(String, Value)], key: &str) -> Option<String> {
    match get(entries, key)? { Value::Text(s) => Some(s.clone()), _ => None }
}

fn libraries(root: &Path, contents: &str) -> Vec<PathBuf> {
    let mut paths = vec![root.to_path_buf()];
    if let Some(entries) = parse(contents) {
        if let Some(Value::Object(folders)) = get(&entries, "libraryfolders") {
            for (key, value) in folders {
                if key.parse::<u32>().is_err() { continue }
                let path = match value {
                    Value::Text(s) => Some(s.clone()), // Older Steam clients.
                    Value::Object(entries) => text(entries, "path"),
                };
                if let Some(path) = path.filter(|p| !p.is_empty()) { paths.push(PathBuf::from(path)); }
            }
        }
    }
    paths.sort();
    paths.dedup();
    paths
}

#[derive(Debug)]
struct Game { directory: String, name: String, app: String, build: Option<u64> }

fn normalized(path: &Path) -> String {
    path.to_string_lossy().replace('/', "\\").trim_start_matches(r"\\?\").trim_end_matches('\\').to_lowercase()
}

fn manifest(library: &Path, contents: &str) -> Option<Game> {
    let entries = parse(contents)?;
    let Value::Object(state) = get(&entries, "AppState")? else { return None };
    let install = text(state, "installdir")?;
    // An invalid manifest must never turn an entire drive/library into a game directory.
    if install.is_empty() || install.contains(['/', '\\', ':'])
        || !Path::new(&install).components().all(|c| matches!(c, Component::Normal(_))) { return None }
    let name = text(state, "name")?;
    // The existing CSV readers use comma-separated fields without quoting.
    let name = name.replace([',', '"', '\r', '\n'], " ").trim().to_string();
    if name.is_empty() { return None }
    let app = text(state, "appid").unwrap_or_default();
    // Steam's number for the build installed; it changes with every update.
    let build = text(state, "buildid").and_then(|b| b.parse::<u64>().ok()).filter(|b| *b > 0);
    Some(Game { app, build, directory: normalized(&library.join("steamapps").join("common").join(install)), name })
}

/// What Steam's store categories say a game is played as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Single-player, with no online multiplayer: always a play session.
    Solo,
    /// Online multiplayer only: always matches.
    Online,
    /// Both, or neither listed: online matches, and play sessions outside them.
    Mixed,
}

impl Kind {
    /// From Steam's category numbers: 2 Single-player; 1 Multi-player, 9 Co-op and 49 PvP of any sort;
    /// 20 MMO, 27 Cross-platform multiplayer, 36 Online PvP and 38 Online co-op; 24, 37 and 39 split screen; 47 and 48 LAN.
    fn from_categories(categories: &[u32]) -> Kind {
        let has = |list: &[u32]| list.iter().any(|c| categories.contains(c));
        // Older games only say Multi-player, which is online unless only split screen or LAN is listed.
        let online = has(&[20, 27, 36, 38]) || (has(&[1, 9, 49]) && !has(&[24, 37, 39, 47, 48]));
        match (has(&[2]), online) { (true, false) => Kind::Solo, (false, true) => Kind::Online, _ => Kind::Mixed }
    }
}

#[derive(Default)]
pub struct Catalog {
    games: Vec<Game>,
    roots: Vec<PathBuf>,
    refreshed: Option<Instant>,
    kinds: HashMap<u32, Option<Kind>>, // None: Steam says it isn't a game
    kinds_read: Option<(Instant, Option<SystemTime>)>, // when Steam's app cache was last read, and its time then
    running: Option<u32>, // the game Steam says it is running
}

impl Catalog {
    pub fn refresh(&mut self) {
        self.running = running_app();
        if self.refreshed.is_some_and(|t| t.elapsed() < Duration::from_secs(30)) { return }
        self.load(&steam_roots());
        self.refreshed = Some(Instant::now());
        self.read_kinds();
    }

    /// Steam rewrites its app cache often and it can be large, so it is read again at most every 10 minutes, once it has changed.
    /// Since November 2026 Steam keeps it in 256 shard files; before that in one.
    fn read_kinds(&mut self) {
        let Some(root) = self.roots.iter().find(|r| r.join("appcache/appinfo").is_dir() || r.join("appcache/appinfo.vdf").is_file()) else { return };
        let (single, shards) = (root.join("appcache/appinfo.vdf"), root.join("appcache/appinfo"));
        let modified = [&single, &shards].iter().filter_map(|p| std::fs::metadata(p).and_then(|m| m.modified()).ok()).max();
        if self.kinds_read.is_some_and(|(at, time)| time == modified || at.elapsed() < Duration::from_secs(600)) { return }
        self.kinds_read = Some((Instant::now(), modified));
        let wanted: HashSet<u32> = self.games.iter().filter_map(|g| app_number(&g.app)).collect();
        let kinds = if shards.is_dir() { kinds_from_shards(&shards, &wanted) } else {
            std::fs::File::open(&single).ok().and_then(|f| kinds_from(std::io::BufReader::with_capacity(1 << 16, f), &wanted))
        };
        // Kept as they were if Steam is writing the files right now.
        if let Some(kinds) = kinds { self.kinds = kinds }
    }

    /// Whether Steam lists the game as single-player, online or both. None for apps that aren't games.
    /// A game Steam hasn't described, or whose cache couldn't be read, is taken to have both.
    pub fn kind(&self, app: u32) -> Option<Kind> { self.kinds.get(&app).copied().unwrap_or(Some(Kind::Mixed)) }

    fn load(&mut self, roots: &[PathBuf]) {
        let mut games = Vec::new();
        for root in roots {
            let contents = std::fs::read_to_string(root.join("steamapps/libraryfolders.vdf")).unwrap_or_default();
            for library in libraries(root, &contents) {
                let Ok(files) = std::fs::read_dir(library.join("steamapps")) else { continue };
                for file in files.flatten() {
                    let name = file.file_name().to_string_lossy().to_lowercase();
                    if !name.starts_with("appmanifest_") || !name.ends_with(".acf") { continue }
                    if let Ok(contents) = std::fs::read_to_string(file.path()) {
                        if let Some(game) = manifest(&library, &contents) { games.push(game); }
                    }
                }
            }
        }
        // Prefer the most specific directory in case installs are nested.
        games.sort_by_key(|g| std::cmp::Reverse(g.directory.len()));
        self.games = games;
        self.roots = roots.to_vec();
    }

    /// The game Steam says it is running, if it is installed: its name and app id.
    pub fn running(&self) -> Option<(&str, u32)> {
        let app = self.running?;
        self.games.iter().find(|g| app_number(&g.app) == Some(app)).map(|g| (g.name.as_str(), app))
    }

    /// The game's Steam app id, by the name PlayScope records it under. Never 0.
    pub fn app_id(&self, game: &str) -> Option<u32> {
        match game {
            // PlayScope's own names for these.
            "The Finals" => Some(2073850),
            "Modern Warfare 4" => Some(1938090), // the Call of Duty app, which starts it
            _ => app_number(&self.games.iter().find(|g| g.name == game)?.app),
        }
    }

    /// The Steam build of the game installed in the folder the program runs from, as Steam last wrote it.
    pub fn build_for_path(&self, exe: &Path) -> Option<u64> { self.install_for_path(exe)?.build }

    /// Every installed game with an app id, by name, to choose from.
    pub fn installed(&self) -> Vec<(u32, String)> {
        let mut list: Vec<(u32, String)> = self.games.iter().filter_map(|g| Some((app_number(&g.app)?, g.name.clone()))).collect();
        list.sort_by(|a, b| a.1.to_lowercase().cmp(&b.1.to_lowercase()).then(a.0.cmp(&b.0)));
        list.dedup_by_key(|g| g.0);
        list
    }

    /// Steam's square app icon lives directly under the app id. Ignore the posters, logos and
    /// headers alongside it and in subfolders. New icons can coexist with older cached copies.
    pub fn thumbnail(&self, game: &str) -> Option<PathBuf> {
        let app = self.app_id(game)?.to_string();
        self.roots.iter().filter_map(|root| {
            std::fs::read_dir(root.join("appcache/librarycache").join(&app)).ok()
        }).flatten().flatten().filter_map(|entry| {
            let path = entry.path();
            let stem = path.file_stem()?.to_str()?;
            if !path.extension()?.eq_ignore_ascii_case("jpg") || stem.len() != 40
                || !stem.bytes().all(|b| b.is_ascii_hexdigit()) { return None }
            let meta = entry.metadata().ok()?;
            (meta.is_file() && meta.len() > 0).then(|| (meta.modified().ok(), path))
        }).max().map(|(_, path)| path)
    }

    /// A picture Steam keeps of a game for its library, if it has one: the tall one, or else its wide banner or
    /// background, which is cut to fit. Steam saves them as the library shows each game. Nothing is downloaded.
    pub fn artwork(&self, game: &str) -> Option<PathBuf> {
        let app = self.app_id(game)?.to_string();
        let folders: Vec<(PathBuf, Vec<PathBuf>)> = self.roots.iter().map(|root| {
            let cache = root.join("appcache/librarycache");
            let folder = cache.join(&app);
            let inside = std::fs::read_dir(&folder).into_iter().flatten().flatten().map(|f| f.path()).filter(|p| p.is_dir());
            let dirs = std::iter::once(folder.clone()).chain(inside).collect();
            (cache, dirs)
        }).collect();
        // Steam has moved and renamed these over the years.
        let kinds: [(&[&str], &str); 3] = [(&["library_capsule.jpg", "library_600x900.jpg"], "library_600x900.jpg"),
            (&["header.jpg"], "header.jpg"), (&["library_hero.jpg"], "library_hero.jpg")];
        kinds.iter().find_map(|(names, old)| folders.iter().find_map(|(cache, dirs)| {
            dirs.iter().flat_map(|dir| names.iter().map(move |n| dir.join(n)))
                .chain(Some(cache.join(format!("{app}_{old}"))))
                .find(|file| file.is_file())
        }))
    }

    #[cfg(test)]
    pub fn game_for_path(&self, exe: &Path) -> Option<&str> {
        self.install_for_path(exe).map(|g| g.name.as_str())
    }

    /// The installed game a program belongs to, and its app id, if it has one.
    pub fn app_for_path(&self, exe: &Path) -> Option<(&str, Option<u32>)> {
        self.install_for_path(exe).map(|g| (g.name.as_str(), app_number(&g.app)))
    }

    fn install_for_path(&self, exe: &Path) -> Option<&Game> {
        let exe = normalized(exe);
        self.games.iter().find(|g| exe.strip_prefix(&g.directory).is_some_and(|s| s.starts_with('\\')))
    }
}

fn app_number(app: &str) -> Option<u32> {
    app.parse::<u32>().ok().filter(|n| *n > 0 && app.bytes().all(|b| b.is_ascii_digit()))
}

fn read_u32(r: &mut impl Read) -> Option<u32> { let mut b = [0; 4]; r.read_exact(&mut b).ok()?; Some(u32::from_le_bytes(b)) }
fn read_u64(r: &mut impl Read) -> Option<u64> { let mut b = [0; 8]; r.read_exact(&mut b).ok()?; Some(u64::from_le_bytes(b)) }

/// The kinds of the wanted apps, from Steam's binary app cache (appcache/appinfo.vdf, versions 27 to 29).
/// Other apps are skipped over without being read.
fn kinds_from<R: Read + Seek>(mut r: R, wanted: &HashSet<u32>) -> Option<HashMap<u32, Option<Kind>>> {
    let (hashes, table) = match read_u32(&mut r)? { 0x0756_4427 => (false, false), 0x0756_4428 => (true, false), 0x0756_4429 => (true, true), _ => return None };
    read_u32(&mut r)?; // universe
    let (mut strings, mut end) = (None, u64::MAX);
    if table {
        // Version 29 names keys by their place in a table at the end of the file.
        let offset = read_u64(&mut r)?;
        let here = r.stream_position().ok()?;
        r.seek(SeekFrom::Start(offset)).ok()?;
        let count = read_u32(&mut r)? as usize;
        let mut rest = Vec::new();
        (&mut r).take(64 << 20).read_to_end(&mut rest).ok()?;
        let list: Vec<String> = rest.split(|b| *b == 0).take(count).map(|s| String::from_utf8_lossy(s).into_owned()).collect();
        if list.len() < count { return None }
        (strings, end) = (Some(list), offset);
        r.seek(SeekFrom::Start(here)).ok()?;
    }
    // State, last update, token, SHA-1, change number, and from version 28 the SHA-1 of the binary data.
    let header = 4 + 4 + 8 + 20 + 4 + if hashes { 20 } else { 0 };
    let mut kinds = HashMap::new();
    while kinds.len() < wanted.len() && r.stream_position().ok()? < end {
        let app = read_u32(&mut r)?;
        if app == 0 { break }
        let size = read_u32(&mut r)? as usize;
        if size < header || size > 64 << 20 { return None }
        if !wanted.contains(&app) { r.seek(SeekFrom::Current(size as i64)).ok()?; continue }
        let mut data = vec![0; size];
        r.read_exact(&mut data).ok()?;
        if let Some(entries) = binary(&data[header..], &mut 0, strings.as_deref(), 0) { kinds.insert(app, kind_of(&entries)); }
    }
    Some(kinds)
}

/// The shard file Steam keeps an app in: the low byte of MurmurHash3's finalizer of its id.
fn shard(app: u32) -> u32 {
    let mut h = app;
    h ^= h >> 16;
    h = h.wrapping_mul(0x85EB_CA6B);
    h ^= h >> 13;
    h = h.wrapping_mul(0xC2B2_AE35);
    h ^= h >> 16;
    h & 0xFF
}

fn kinds_from_shards(folder: &Path, wanted: &HashSet<u32>) -> Option<HashMap<u32, Option<Kind>>> {
    let mut by_shard: HashMap<u32, HashSet<u32>> = HashMap::new();
    for app in wanted { by_shard.entry(shard(*app)).or_default().insert(*app); }
    let mut kinds = HashMap::new();
    for (index, apps) in by_shard {
        // A game installed a moment ago may not be in Steam's cache yet.
        let Some(data) = [format!("appinfo_{index:02x}.vdf"), format!("appinfo_{index:02X}.vdf")].iter().find_map(|name| std::fs::read(folder.join(name)).ok()) else { continue };
        kinds.extend(kinds_from_shard(&data, &apps)?);
    }
    Some(kinds)
}

/// One shard file (version 42): a header of 11 numbers, then an index of the apps, the string table and their data.
fn kinds_from_shard(data: &[u8], wanted: &HashSet<u32>) -> Option<HashMap<u32, Option<Kind>>> {
    let at = |i: usize| -> Option<u32> { Some(u32::from_le_bytes(data.get(i..i.checked_add(4)?)?.try_into().ok()?)) };
    if at(0)? != 0x0756_442A { return None }
    let (apps, index_size, string_count, table_size) = (at(16)?, at(20)? as usize, at(24)? as usize, at(28)? as usize);
    let table_start = 44usize.checked_add(index_size)?;
    let data_start = table_start.checked_add(table_size)?;
    let strings: Vec<String> = data.get(table_start..data_start)?.split(|b| *b == 0).take(string_count).map(|s| String::from_utf8_lossy(s).into_owned()).collect();
    if strings.len() < string_count { return None }
    let (mut pos, mut kinds) = (44usize, HashMap::new());
    for _ in 0..apps {
        // Id, where its data is and how long, then a summary of it that isn't needed here.
        let (app, offset, size, summary) = (at(pos)?, at(pos + 4)? as usize, at(pos + 8)? as usize, at(pos + 12)? as usize);
        pos = pos.checked_add(16 + summary).filter(|p| *p <= table_start)?;
        if !wanted.contains(&app) { continue }
        let start = data_start.checked_add(offset)?;
        // Each starts with the SHA-1 of its binary data.
        let kv = data.get(start..start.checked_add(size)?)?.get(20..)?;
        if let Some(entries) = binary(kv, &mut 0, Some(&strings), 0) { kinds.insert(app, kind_of(&entries)); }
    }
    Some(kinds)
}

/// Steam's binary KeyValues, as text and objects. Numbers become text.
fn binary(data: &[u8], pos: &mut usize, strings: Option<&[String]>, depth: usize) -> Option<Vec<(String, Value)>> {
    fn take<'a>(data: &'a [u8], pos: &mut usize, n: usize) -> Option<&'a [u8]> { let s = data.get(*pos..pos.checked_add(n)?)?; *pos += n; Some(s) }
    fn cstr(data: &[u8], pos: &mut usize) -> Option<String> {
        let len = data.get(*pos..)?.iter().position(|b| *b == 0)?;
        let s = String::from_utf8_lossy(&data[*pos..*pos + len]).into_owned();
        *pos += len + 1;
        Some(s)
    }
    if depth > 32 { return None }
    let mut entries = Vec::new();
    loop {
        let kind = *take(data, pos, 1)?.first()?;
        if kind == 0x08 || kind == 0x0B { return Some(entries) }
        let key = match strings {
            Some(table) => table.get(u32::from_le_bytes(take(data, pos, 4)?.try_into().ok()?) as usize)?.clone(),
            None => cstr(data, pos)?,
        };
        let value = match kind {
            0x00 => Value::Object(binary(data, pos, strings, depth + 1)?),
            0x01 => Value::Text(cstr(data, pos)?),
            0x02 | 0x04 | 0x06 => Value::Text(i32::from_le_bytes(take(data, pos, 4)?.try_into().ok()?).to_string()),
            0x03 => Value::Text(f32::from_le_bytes(take(data, pos, 4)?.try_into().ok()?).to_string()),
            0x07 | 0x0A => Value::Text(u64::from_le_bytes(take(data, pos, 8)?.try_into().ok()?).to_string()),
            0x05 => {
                // Steam writes its length in UTF-16 units first.
                let len = u32::from_le_bytes(take(data, pos, 4)?.try_into().ok()?) as usize;
                let units: Vec<u16> = take(data, pos, len.checked_mul(2)?)?.chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|u| *u != 0).collect();
                Value::Text(String::from_utf16_lossy(&units))
            }
            0x09 => { let len = u32::from_le_bytes(take(data, pos, 4)?.try_into().ok()?) as usize; take(data, pos, len)?; Value::Text(String::new()) }
            _ => return None,
        };
        entries.push((key, value));
    }
}

/// appinfo → common: only games, by their categories.
fn kind_of(entries: &[(String, Value)]) -> Option<Kind> {
    let Value::Object(app) = get(entries, "appinfo")? else { return None };
    let Value::Object(common) = get(app, "common")? else { return None };
    if !text(common, "type")?.eq_ignore_ascii_case("game") { return None }
    let categories: Vec<u32> = match get(common, "category") {
        Some(Value::Object(list)) => list.iter().filter_map(|(k, _)| k.to_ascii_lowercase().strip_prefix("category_")?.parse().ok()).collect(),
        _ => Vec::new(),
    };
    Some(Kind::from_categories(&categories))
}

/// Launchers, crash reporters, installers and anti-cheat services that games ship beside their own program.
/// A play session only starts for the game itself.
pub fn is_tool(exe: &str) -> bool {
    let exe = exe.to_lowercase();
    let exe = exe.rsplit(['\\', '/']).next().unwrap_or_default();
    ["launcher", "crash", "setup", "redist", "uninst", "install", "updater", "patcher", "anticheat", "easyanticheat", "beservice",
     "battleye", "prereq", "dxwebsetup", "vcredist", "vc_redist", "dotnet", "bugreport", "errorreport", "report", "cefprocess", "webhelper"]
        .iter().any(|word| exe.contains(word))
}

#[cfg(windows)]
fn steam_roots() -> Vec<PathBuf> {
    use windows_sys::Win32::System::Registry::*;
    fn read(key: HKEY, subkey: &str, value: &str, flags: u32) -> Option<PathBuf> {
        let subkey: Vec<u16> = subkey.encode_utf16().chain(Some(0)).collect();
        let value: Vec<u16> = value.encode_utf16().chain(Some(0)).collect();
        let mut buffer = vec![0u16; 32768];
        let mut size = (buffer.len() * 2) as u32;
        let result = unsafe {
            RegGetValueW(key, subkey.as_ptr(), value.as_ptr(), RRF_RT_REG_SZ | flags,
                std::ptr::null_mut(), buffer.as_mut_ptr().cast(), &mut size)
        };
        if result != 0 { return None }
        let len = buffer.iter().position(|&c| c == 0)?;
        (len > 0).then(|| PathBuf::from(String::from_utf16_lossy(&buffer[..len])))
    }
    let mut roots = Vec::new();
    if let Some(path) = read(HKEY_CURRENT_USER, r"Software\Valve\Steam", "SteamPath", 0) { roots.push(path); }
    for view in [RRF_SUBKEY_WOW6432KEY, RRF_SUBKEY_WOW6464KEY] {
        if let Some(path) = read(HKEY_LOCAL_MACHINE, r"Software\Valve\Steam", "InstallPath", view) { roots.push(path); }
    }
    for var in ["ProgramFiles(x86)", "ProgramFiles"] {
        if let Some(path) = std::env::var_os(var) { roots.push(PathBuf::from(path).join("Steam")); }
    }
    roots.sort();
    roots.dedup();
    roots
}

#[cfg(not(windows))]
fn steam_roots() -> Vec<PathBuf> { Vec::new() }

/// The game Steam says it is running: Steam writes its app id while a game it started runs, and 0 otherwise.
#[cfg(windows)]
fn running_app() -> Option<u32> {
    use windows_sys::Win32::System::Registry::*;
    let subkey: Vec<u16> = r"Software\Valve\Steam".encode_utf16().chain(Some(0)).collect();
    let value: Vec<u16> = "RunningAppID".encode_utf16().chain(Some(0)).collect();
    let (mut app, mut size) = (0u32, 4u32);
    let result = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, subkey.as_ptr(), value.as_ptr(), RRF_RT_REG_DWORD, std::ptr::null_mut(), (&mut app as *mut u32).cast(), &mut size)
    };
    (result == 0 && app > 0).then_some(app)
}

#[cfg(not(windows))]
fn running_app() -> Option<u32> { None }

/// A version as a program's file states it, tidied: "1, 2, 0, 5" becomes "1.2.0.5". None if it is empty or all zeros.
pub fn clean_version(text: &str) -> Option<String> {
    let text = text.trim_matches(|c: char| c.is_whitespace() || c == '\0');
    let text = if text.contains(',') { text.split(',').map(str::trim).collect::<Vec<_>>().join(".") } else { text.to_string() };
    let text: String = text.chars().filter(|c| !c.is_control() && *c != '"').take(40).collect();
    let text = text.trim().to_string();
    (!text.is_empty() && text.chars().any(|c| c.is_ascii_alphanumeric() && c != '0')).then_some(text)
}

/// The version written into a program's file: its product version, else its file version. Read from the file, never the running game.
#[cfg(windows)]
pub fn exe_version(exe: &Path) -> Option<String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::*;
    let path: Vec<u16> = exe.as_os_str().encode_wide().chain(Some(0)).collect();
    unsafe {
        let size = GetFileVersionInfoSizeW(path.as_ptr(), std::ptr::null_mut());
        if size == 0 { return None }
        let mut data = vec![0u8; size as usize];
        if GetFileVersionInfoW(path.as_ptr(), 0, size, data.as_mut_ptr().cast()) == 0 { return None }
        let query = |name: &str| -> Option<(*const u8, u32)> {
            let name: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
            let (mut ptr, mut len) = (std::ptr::null_mut(), 0u32);
            (VerQueryValueW(data.as_ptr().cast(), name.as_ptr(), &mut ptr, &mut len) != 0 && !ptr.is_null() && len > 0).then_some((ptr as *const u8, len))
        };
        // The text versions, in each language the file lists, then English (US) in Unicode.
        let mut languages: Vec<String> = query(r"\VarFileInfo\Translation").map(|(ptr, len)| {
            std::slice::from_raw_parts(ptr.cast::<u16>(), (len / 2) as usize).chunks(2).filter(|p| p.len() == 2).map(|p| format!("{:04x}{:04x}", p[0], p[1])).collect()
        }).unwrap_or_default();
        languages.push("040904b0".into());
        for key in ["ProductVersion", "FileVersion"] {
            for language in &languages {
                if let Some((ptr, len)) = query(&format!(r"\StringFileInfo\{language}\{key}")) {
                    let text = String::from_utf16_lossy(std::slice::from_raw_parts(ptr.cast::<u16>(), len as usize));
                    if let Some(version) = clean_version(&text) { return Some(version) }
                }
            }
        }
        let (ptr, len) = query(r"\")?;
        if (len as usize) < std::mem::size_of::<VS_FIXEDFILEINFO>() { return None }
        let fixed = &*(ptr as *const VS_FIXEDFILEINFO);
        let (ms, ls) = (fixed.dwProductVersionMS, fixed.dwProductVersionLS);
        clean_version(&format!("{}.{}.{}.{}", ms >> 16, ms & 0xffff, ls >> 16, ls & 0xffff))
    }
}

#[cfg(not(windows))]
pub fn exe_version(_exe: &Path) -> Option<String> { None }

/// Limited-information query only; never requests VM_READ or reads game memory.
#[cfg(windows)]
pub fn process_path(pid: u32) -> Option<PathBuf> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::*;
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() { return None }
        let mut buffer = vec![0u16; 32768];
        let mut size = buffer.len() as u32;
        let ok = QueryFullProcessImageNameW(handle, 0, buffer.as_mut_ptr(), &mut size);
        CloseHandle(handle);
        (ok != 0).then(|| PathBuf::from(String::from_utf16_lossy(&buffer[..size as usize])))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One app entry of appinfo.vdf: `keys` turns a key into its bytes (a table index or a string).
    fn entry(app: u32, hashes: bool, kv: &[u8]) -> Vec<u8> {
        let header = 4 + 4 + 8 + 20 + 4 + if hashes { 20 } else { 0 };
        let mut out = app.to_le_bytes().to_vec();
        out.extend(((header + kv.len()) as u32).to_le_bytes());
        out.extend(vec![0; header]);
        out.extend(kv);
        out
    }

    fn app_kv(key: &dyn Fn(&str) -> Vec<u8>, kind: &str, categories: &[u32]) -> Vec<u8> {
        let mut kv = vec![0];
        kv.extend(key("appinfo"));
        kv.push(0x02); kv.extend(key("appid")); kv.extend(7i32.to_le_bytes());
        kv.push(0); kv.extend(key("common"));
        kv.push(1); kv.extend(key("type")); kv.extend(kind.as_bytes()); kv.push(0);
        kv.push(0); kv.extend(key("category"));
        for c in categories { kv.push(1); kv.extend(key(&format!("category_{c}"))); kv.extend(b"1\0"); }
        kv.extend([8, 8, 8, 8]); // category, common, appinfo, and the entry
        kv
    }

    #[test]
    fn kinds_from_store_categories() {
        assert_eq!(Kind::from_categories(&[2, 22, 23]), Kind::Solo);
        assert_eq!(Kind::from_categories(&[2, 1, 24, 39]), Kind::Solo); // couch co-op is still played alone online
        assert_eq!(Kind::from_categories(&[1, 36, 27]), Kind::Online);
        assert_eq!(Kind::from_categories(&[1]), Kind::Online);
        assert_eq!(Kind::from_categories(&[2, 1, 36, 38]), Kind::Mixed);
        assert_eq!(Kind::from_categories(&[]), Kind::Mixed);
    }

    #[test]
    fn reads_appinfo_with_a_string_table_and_skips_other_apps() {
        let names = ["appinfo", "appid", "common", "type", "category", "category_2", "category_36", "category_1"];
        let key = |k: &str| (names.iter().position(|n| *n == k).unwrap() as u32).to_le_bytes().to_vec();
        let mut body = Vec::new();
        body.extend(entry(10, true, &app_kv(&key, "Game", &[2])));
        body.extend(entry(20, true, &[0xFF; 30])); // not wanted, so never parsed
        body.extend(entry(30, true, &app_kv(&key, "game", &[1, 36])));
        body.extend(entry(40, true, &app_kv(&key, "Tool", &[2])));
        body.extend(0u32.to_le_bytes());
        let offset = 16 + body.len() as u64;
        let mut file = 0x0756_4429u32.to_le_bytes().to_vec();
        file.extend(1u32.to_le_bytes());
        file.extend(offset.to_le_bytes());
        file.extend(body);
        file.extend((names.len() as u32).to_le_bytes());
        for n in names { file.extend(n.as_bytes()); file.push(0) }
        let wanted: HashSet<u32> = [10, 30, 40, 50].into();
        let kinds = kinds_from(std::io::Cursor::new(&file), &wanted).unwrap();
        assert_eq!(kinds, HashMap::from([(10, Some(Kind::Solo)), (30, Some(Kind::Online)), (40, None)]));
        assert!(kinds_from(std::io::Cursor::new(&file[..40]), &wanted).is_none());
        assert!(kinds_from(std::io::Cursor::new(b"nope nope nope nope"), &wanted).is_none());
    }

    #[test]
    fn reads_steams_shard_files() {
        assert_eq!((shard(0), shard(730) < 256), (0, true));
        let names = ["appinfo", "appid", "common", "type", "category", "category_2", "category_36", "category_1"];
        let key = |k: &str| (names.iter().position(|n| *n == k).unwrap() as u32).to_le_bytes().to_vec();
        let blobs = [(10u32, app_kv(&key, "Game", &[2])), (30, app_kv(&key, "Game", &[1, 36])), (40, app_kv(&key, "Game", &[2, 36]))];
        let (mut index, mut body) = (Vec::new(), Vec::new());
        for (app, kv) in &blobs {
            let mut blob = vec![0; 20];
            blob.extend(kv);
            for n in [*app, body.len() as u32, blob.len() as u32, 9] { index.extend(n.to_le_bytes()) }
            index.extend([7; 9]); // the summary, skipped
            body.extend(blob);
        }
        let table: Vec<u8> = names.iter().flat_map(|n| n.bytes().chain([0])).collect();
        let mut file = Vec::new();
        for n in [0x0756_442A, 1, 5, 256, blobs.len() as u32, index.len() as u32, names.len() as u32, table.len() as u32, body.len() as u32, 0, 0] { file.extend((n as u32).to_le_bytes()) }
        file.extend(index);
        file.extend(table);
        file.extend(body);
        let kinds = kinds_from_shard(&file, &[10, 40, 99].into()).unwrap();
        assert_eq!(kinds, HashMap::from([(10, Some(Kind::Solo)), (40, Some(Kind::Mixed))]));
        assert!(kinds_from_shard(&file[..60], &[10].into()).is_none());

        // On disk, by shard, and every game counts as both until Steam's cache can be read.
        let root = std::env::temp_dir().join(format!("playscope-shards-{}", std::process::id()));
        let folder = root.join("appcache/appinfo");
        std::fs::create_dir_all(&folder).unwrap();
        let mut catalog = Catalog { roots: vec![root.clone()], games: vec![Game { directory: String::new(), name: "Solo".into(), app: "10".into(), build: None }], ..Default::default() };
        assert_eq!(catalog.kind(10), Some(Kind::Mixed));
        catalog.read_kinds();
        assert_eq!(catalog.kind(10), Some(Kind::Mixed)); // read, but no shard for it yet
        std::fs::write(folder.join(format!("appinfo_{:02x}.vdf", shard(10))), &file).unwrap();
        catalog.kinds_read = None;
        catalog.read_kinds();
        assert_eq!(catalog.kind(10), Some(Kind::Solo));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn reads_older_appinfo_with_key_strings() {
        let key = |k: &str| { let mut v = k.as_bytes().to_vec(); v.push(0); v };
        for (magic, hashes) in [(0x0756_4428u32, true), (0x0756_4427, false)] {
            let mut file = magic.to_le_bytes().to_vec();
            file.extend(1u32.to_le_bytes());
            file.extend(entry(5, hashes, &app_kv(&key, "Game", &[2, 1, 36])));
            file.extend(0u32.to_le_bytes());
            assert_eq!(kinds_from(std::io::Cursor::new(&file), &[5].into()), Some(HashMap::from([(5, Some(Kind::Mixed))])));
        }
    }

    #[test]
    fn modern_and_legacy_libraries() {
        let paths = libraries(Path::new("C:/Steam"), r#"
            // A library on another drive, with nested app IDs.
            "libraryfolders" { "0" { "path" "C:/Steam" "apps" { "730" "123" } }
                "1" { "path" "D:\\SteamLibrary" } "2" "E:/OldLibrary" }
        "#);
        assert_eq!(paths.len(), 3);
        assert!(paths.contains(&PathBuf::from(r"D:\SteamLibrary")));
        assert!(paths.contains(&PathBuf::from("E:/OldLibrary")));
    }

    #[test]
    fn reads_the_installed_steam_build() {
        let game = manifest(Path::new("D:/SteamLibrary"),
            r#""AppState" { "appid" "1091500" "name" "Cyberpunk 2077" "installdir" "Cyberpunk 2077" "buildid" "16438211" }"#).unwrap();
        let catalog = Catalog { games: vec![game], ..Default::default() };
        assert_eq!(catalog.build_for_path(Path::new(r"D:\SteamLibrary\steamapps\common\Cyberpunk 2077\bin\x64\Cyberpunk2077.exe")), Some(16438211));
        let old = manifest(Path::new("C:/Steam"), r#""AppState" { "appid" "1" "name" "Old" "installdir" "Old" "buildid" "0" }"#).unwrap();
        assert_eq!(old.build, None);
    }

    #[test]
    fn tidies_versions_from_program_files() {
        assert_eq!(clean_version("2.21").as_deref(), Some("2.21"));
        assert_eq!(clean_version(" 1, 2, 0, 5 \0").as_deref(), Some("1.2.0.5"));
        assert_eq!(clean_version("3.0.79.30591").as_deref(), Some("3.0.79.30591"));
        assert_eq!(clean_version("0.0.0.0"), None);
        assert_eq!(clean_version(""), None);
        assert_eq!(clean_version("++UE5+Release-5.4-CL-33043543").as_deref(), Some("++UE5+Release-5.4-CL-33043543"));
    }

    #[test]
    fn matches_full_directory_case_and_separators() {
        let game = manifest(Path::new("D:/SteamLibrary"),
            r#""AppState" { "appid" "730" "name" "Counter-Strike 2" "installdir" "Counter-Strike Global Offensive" }"#).unwrap();
        let catalog = Catalog { games: vec![game], ..Default::default() };
        assert_eq!(catalog.game_for_path(Path::new(r"D:\STEAMLIBRARY\steamapps\common\Counter-Strike Global Offensive\game\bin\win64\cs2.exe")), Some("Counter-Strike 2"));
        assert_eq!(catalog.game_for_path(Path::new(r"\\?\D:\SteamLibrary\steamapps\common\Counter-Strike Global Offensive\cs2.exe")), Some("Counter-Strike 2"));
        assert_eq!(catalog.game_for_path(Path::new("D:/SteamLibrary/steamapps/common/Counter-Strike Global Offensive Copy/cs2.exe")), None);
        assert_eq!(catalog.game_for_path(Path::new("C:/Other/cs2.exe")), None);
        assert_eq!(catalog.game_for_path(Path::new("D:/SteamLibrary/steam.exe")), None);
    }

    #[test]
    fn rejects_broken_manifests_and_unsafe_directories() {
        for value in ["", ".", "..", "../Other", r"..\Other", "C:/", "/"] {
            let content = format!(r#""AppState" {{ "name" "Test" "installdir" "{value}" }}"#);
            assert!(manifest(Path::new("C:/Steam"), &content).is_none(), "{value}");
        }
        for content in [r#""AppState" { "name" "Test" "installdir" "Test""#, r#""AppState" { "name" "unfinished"#, "}", "{"] {
            assert!(manifest(Path::new("C:/Steam"), content).is_none());
        }
        assert_eq!(libraries(Path::new("C:/Steam"), "bad"), vec![PathBuf::from("C:/Steam")]);
    }

    #[test]
    fn unicode_names_and_csv_safety() {
        let game = manifest(Path::new("C:/Steam"),
            "\"appstate\" { \"Name\" \"遊戲, \\\"Deluxe\\\"\nEdition\" \"InstallDir\" \"遊戲\" }").unwrap();
        assert_eq!(game.name, "遊戲   Deluxe  Edition");
        assert_eq!(parse("// comment at EOF").unwrap().len(), 0);
    }

    #[test]
    fn finds_artwork_where_steam_keeps_it() {
        let root = std::env::temp_dir().join(format!("playscope-art-{}", std::process::id()));
        let cache = root.join("appcache/librarycache");
        std::fs::create_dir_all(cache.join("2073850/bde08")).unwrap();
        std::fs::create_dir_all(cache.join("730")).unwrap();
        let game = |name: &str, app: &str| Game { directory: String::new(), name: name.into(), app: app.into(), build: None };
        let catalog = Catalog { games: vec![game("Counter-Strike 2", "730"), game("Old", "10"), game("Bad", "../730")], roots: vec![root.clone()], ..Default::default() };
        assert_eq!(catalog.artwork("The Finals"), None);
        for (name, file) in [("The Finals", "2073850/bde08/library_capsule.jpg"), ("Counter-Strike 2", "730/library_600x900.jpg"), ("Old", "10_library_600x900.jpg")] {
            std::fs::write(cache.join(file), "x").unwrap();
            assert_eq!(catalog.artwork(name), Some(cache.join(file)));
        }
        assert_eq!((catalog.artwork("Bad"), catalog.artwork("Not installed")), (None, None));
        // Square slots must never crop a poster, or pick up another game's icon.
        let hash = "9532db560dca3b4982f4af3f5981b6b2ce2a6909";
        for file in ["header.jpg", "logo.png", "abcdef.jpg", &format!("bde08/{hash}.jpg"), &format!("{hash}.png")] {
            std::fs::write(cache.join("2073850").join(file), "x").unwrap();
        }
        let icon = cache.join(format!("2073850/{hash}.jpg"));
        std::fs::write(&icon, "").unwrap();
        assert_eq!(catalog.thumbnail("The Finals"), None);
        std::fs::write(&icon, "x").unwrap();
        assert_eq!(catalog.thumbnail("The Finals"), Some(icon));
        assert_eq!(catalog.artwork("The Finals"), Some(cache.join("2073850/bde08/library_capsule.jpg")));
        assert_eq!(catalog.thumbnail("Counter-Strike 2"), None);
        assert_eq!(catalog.thumbnail("Bad"), None);
        // Without a tall picture, the banner, then the background, wherever each is.
        std::fs::create_dir_all(cache.join("20/a1")).unwrap();
        let game20 = Catalog { games: vec![game("Banner", "20")], roots: vec![root.clone()], ..Default::default() };
        std::fs::write(cache.join("20/a1/library_hero.jpg"), "x").unwrap();
        assert_eq!(game20.artwork("Banner"), Some(cache.join("20/a1/library_hero.jpg")));
        std::fs::write(cache.join("20_header.jpg"), "x").unwrap();
        assert_eq!(game20.artwork("Banner"), Some(cache.join("20_header.jpg")));
        std::fs::write(cache.join("20/library_600x900.jpg"), "x").unwrap();
        assert_eq!(game20.artwork("Banner"), Some(cache.join("20/library_600x900.jpg")));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn discovers_refreshes_and_removes_installs() {
        let root = std::env::temp_dir().join(format!("playscope-steam-{}", std::process::id()));
        let other = root.join("other-library");
        std::fs::create_dir_all(root.join("steamapps")).unwrap();
        std::fs::create_dir_all(other.join("steamapps")).unwrap();
        let path = other.to_string_lossy().replace('\\', "\\\\");
        std::fs::write(root.join("steamapps/libraryfolders.vdf"), format!(r#""libraryfolders" {{ "1" {{ "path" "{path}" }} }}"#)).unwrap();
        let file = other.join("steamapps/appmanifest_123.acf");
        std::fs::write(&file, r#""AppState" { "name" "Another Game" "installdir" "Game" }"#).unwrap();
        let mut catalog = Catalog::default();
        catalog.load(&[root.clone()]);
        let exe = other.join("steamapps/common/Game/bin/game.exe");
        assert_eq!(catalog.game_for_path(&exe), Some("Another Game"));
        std::fs::remove_file(file).unwrap();
        catalog.load(&[root.clone()]);
        assert_eq!(catalog.game_for_path(&exe), None);
        catalog.load(&[root.join("missing")]);
        assert!(catalog.games.is_empty());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn app_ids_choices_and_tools() {
        let game = |name: &str, app: &str, dir: &str| Game { directory: dir.into(), name: name.into(), app: app.into(), build: None };
        let catalog = Catalog { games: vec![game("Zeta", "20", r"c:\s\common\zeta"), game("alpha", "10", r"c:\s\common\alpha"),
            game("Broken", "x1", r"c:\s\common\broken"), game("Zero", "0", r"c:\s\common\zero")], ..Default::default() };
        assert_eq!(catalog.installed(), [(10, "alpha".to_string()), (20, "Zeta".to_string())]);
        assert_eq!((catalog.app_id("Zeta"), catalog.app_id("Broken"), catalog.app_id("Zero"), catalog.app_id("The Finals")), (Some(20), None, None, Some(2073850)));
        assert_eq!(catalog.app_for_path(Path::new(r"C:\s\common\Zeta\bin\zeta.exe")), Some(("Zeta", Some(20))));
        assert_eq!(catalog.app_for_path(Path::new(r"C:\s\common\Broken\b.exe")), Some(("Broken", None)));
        for tool in ["Launcher.exe", r"C:\g\UnityCrashHandler64.exe", "EasyAntiCheat_EOS_Setup.exe", "BEService_x64.exe", "vc_redist.x64.exe", "CrashReportClient.exe"] {
            assert!(is_tool(tool), "{tool}");
        }
        for game in ["eldenring.exe", "Cyberpunk2077.exe", "FlightSimulator.exe", "start_protected_game.exe"] { assert!(!is_tool(game), "{game}") }
    }
}
