// Local Steam manifests identify installs; the network process identifies which one is active.
// No Steam API, credentials, process memory reads, or game injection.
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, Instant};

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
struct Game { directory: String, name: String, app: String }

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
    Some(Game { app, directory: normalized(&library.join("steamapps").join("common").join(install)), name })
}

#[derive(Default)]
pub struct Catalog {
    games: Vec<Game>,
    roots: Vec<PathBuf>,
    refreshed: Option<Instant>,
}

impl Catalog {
    pub fn refresh(&mut self) {
        if self.refreshed.is_some_and(|t| t.elapsed() < Duration::from_secs(30)) { return }
        self.load(&steam_roots());
        self.refreshed = Some(Instant::now());
    }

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

    /// The game's Steam app id, by the name PlayScope records it under. Never 0.
    pub fn app_id(&self, game: &str) -> Option<u32> {
        match game {
            // PlayScope's own names for these.
            "The Finals" => Some(2073850),
            "Modern Warfare 4" => Some(1938090), // the Call of Duty app, which starts it
            _ => app_number(&self.games.iter().find(|g| g.name == game)?.app),
        }
    }

    /// Every installed game with an app id, by name, to choose from.
    pub fn installed(&self) -> Vec<(u32, String)> {
        let mut list: Vec<(u32, String)> = self.games.iter().filter_map(|g| Some((app_number(&g.app)?, g.name.clone()))).collect();
        list.sort_by(|a, b| a.1.to_lowercase().cmp(&b.1.to_lowercase()).then(a.0.cmp(&b.0)));
        list.dedup_by_key(|g| g.0);
        list
    }

    /// The tall picture Steam keeps of a game for its library, if it has one. Nothing is downloaded.
    pub fn artwork(&self, game: &str) -> Option<PathBuf> {
        let app = self.app_id(game)?.to_string();
        self.roots.iter().find_map(|root| {
            let cache = root.join("appcache/librarycache");
            let folder = cache.join(&app);
            let inside = std::fs::read_dir(&folder).into_iter().flatten().flatten().map(|f| f.path()).filter(|p| p.is_dir());
            // Steam has moved and renamed these over the years.
            std::iter::once(folder.clone()).chain(inside)
                .flat_map(|dir| [dir.join("library_capsule.jpg"), dir.join("library_600x900.jpg")])
                .chain(Some(cache.join(format!("{app}_library_600x900.jpg"))))
                .find(|file| file.is_file())
        })
    }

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
        let game = |name: &str, app: &str| Game { directory: String::new(), name: name.into(), app: app.into() };
        let catalog = Catalog { games: vec![game("Counter-Strike 2", "730"), game("Old", "10"), game("Bad", "../730")], roots: vec![root.clone()], refreshed: None };
        assert_eq!(catalog.artwork("The Finals"), None);
        for (name, file) in [("The Finals", "2073850/bde08/library_capsule.jpg"), ("Counter-Strike 2", "730/library_600x900.jpg"), ("Old", "10_library_600x900.jpg")] {
            std::fs::write(cache.join(file), "x").unwrap();
            assert_eq!(catalog.artwork(name), Some(cache.join(file)));
        }
        assert_eq!((catalog.artwork("Bad"), catalog.artwork("Not installed")), (None, None));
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
        let game = |name: &str, app: &str, dir: &str| Game { directory: dir.into(), name: name.into(), app: app.into() };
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
