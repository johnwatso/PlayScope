//! Non-Steam game auto-detection from local store install metadata (no online lookups).
//! Supports Epic Games Launcher manifests, GOG goggame-*.info files, and Xbox / Game Pass MicrosoftGame.config.
//! Pure logic tests run on any OS: rustc --edition 2021 --test app/src/stores.rs -o /tmp/stores && /tmp/stores
#![allow(dead_code)]

use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstalledGame {
    pub store: &'static str,
    pub name: String,
    pub install_dir: String,
    pub executable: String,
}

fn norm(path: &str) -> String {
    let mut s = path.trim().replace('/', "\\");
    while s.ends_with('\\') && s.len() > 3 {
        s.pop();
    }
    s.to_ascii_lowercase()
}

/// Extracts a simple JSON string field value (handles standard escapes like \" and \\).
fn json_str(text: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\"");
    let mut i = text.find(&needle)? + needle.len();
    let bytes = text.as_bytes();
    while i < bytes.len() && bytes[i].is_ascii_whitespace() { i += 1; }
    if i >= bytes.len() || bytes[i] != b':' { return None; }
    i += 1;
    while i < bytes.len() && bytes[i].is_ascii_whitespace() { i += 1; }
    if i >= bytes.len() || bytes[i] != b'"' { return None; }
    i += 1;
    let mut out = String::new();
    let mut chars = text[i..].chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => return Some(out),
            '\\' => match chars.next()? {
                '"' => out.push('"'),
                '\\' => out.push('\\'),
                '/' => out.push('/'),
                'n' => out.push('\n'),
                'r' => out.push('\r'),
                't' => out.push('\t'),
                other => out.push(other),
            },
            other => out.push(other),
        }
    }
    None
}

/// Parses an Epic Games Launcher `.item` manifest JSON.
pub fn parse_epic_manifest(text: &str) -> Option<InstalledGame> {
    let name = json_str(text, "DisplayName")?.trim().to_string();
    let dir = json_str(text, "InstallLocation")?.trim().to_string();
    if name.is_empty() || dir.is_empty() { return None; }
    let exe = json_str(text, "LaunchExecutable").unwrap_or_default().trim().to_string();
    Some(InstalledGame { store: "Epic", name, install_dir: dir, executable: exe })
}

/// Parses a GOG `goggame-*.info` JSON file.
pub fn parse_gog_info(text: &str, install_dir: &Path) -> Option<InstalledGame> {
    let name = json_str(text, "name")?.trim().to_string();
    let dir = install_dir.to_string_lossy().trim().to_string();
    if name.is_empty() || dir.is_empty() { return None; }
    let exe = json_str(text, "path").unwrap_or_default().trim().to_string();
    Some(InstalledGame { store: "GOG", name, install_dir: dir, executable: exe })
}

/// Extracts an XML attribute value like `Name="Foo"` or `DisplayName="Bar"`.
fn xml_attr(text: &str, attr: &str) -> Option<String> {
    let needle = format!("{attr}=\"");
    let start = text.find(&needle)? + needle.len();
    let end = text[start..].find('"')?;
    Some(text[start..start + end].trim().to_string())
}

/// Parses an Xbox / Game Pass `MicrosoftGame.config` XML file.
pub fn parse_xbox_config(text: &str, install_dir: &Path) -> Option<InstalledGame> {
    let name = xml_attr(text, "DefaultDisplayName")
        .or_else(|| xml_attr(text, "DisplayName"))
        .filter(|s| !s.is_empty() && !s.starts_with("ms-resource:"))?;
    let exe = xml_attr(text, "Executable").or_else(|| xml_attr(text, "Name")).unwrap_or_default();
    let dir = install_dir.to_string_lossy().trim().to_string();
    if dir.is_empty() { return None; }
    Some(InstalledGame { store: "Xbox", name, install_dir: dir, executable: exe })
}

/// Scans a directory of Epic `.item` manifests.
pub fn scan_epic_dir(dir: &Path) -> Vec<InstalledGame> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let p = entry.path();
        if p.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("item")) {
            if let Ok(text) = std::fs::read_to_string(&p) {
                if let Some(g) = parse_epic_manifest(&text) {
                    out.push(g);
                }
            }
        }
    }
    out
}

/// Scans an XboxGames root folder (e.g. `C:\XboxGames`) for `<Game>\Content\MicrosoftGame.config`.
pub fn scan_xbox_root(root: &Path) -> Vec<InstalledGame> {
    let Ok(entries) = std::fs::read_dir(root) else { return Vec::new() };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let content = entry.path().join("Content");
        let cfg = content.join("MicrosoftGame.config");
        if let Ok(text) = std::fs::read_to_string(&cfg) {
            if let Some(g) = parse_xbox_config(&text, &content) {
                out.push(g);
            }
        }
    }
    out
}

/// Scans a GOG Games root folder (e.g. `C:\Program Files (x86)\GOG Galaxy\Games`) for `goggame-*.info`.
pub fn scan_gog_root(root: &Path) -> Vec<InstalledGame> {
    let Ok(entries) = std::fs::read_dir(root) else { return Vec::new() };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let game_dir = entry.path();
        let Ok(files) = std::fs::read_dir(&game_dir) else { continue };
        for f in files.flatten() {
            let name = f.file_name().to_string_lossy().to_ascii_lowercase();
            if name.starts_with("goggame-") && name.ends_with(".info") {
                if let Ok(text) = std::fs::read_to_string(f.path()) {
                    if let Some(g) = parse_gog_info(&text, &game_dir) {
                        out.push(g);
                        break;
                    }
                }
            }
        }
    }
    out
}

/// Looks up a running process path against discovered non-Steam store games.
pub fn match_process<'a>(games: &'a [InstalledGame], exe_path: &str) -> Option<&'a InstalledGame> {
    let target = norm(exe_path);
    games.iter().find(|g| {
        let prefix = norm(&g.install_dir);
        !prefix.is_empty() && (target == prefix || target.starts_with(&format!("{prefix}\\")))
    })
}

/// Discovers non-Steam games from standard Windows install locations.
pub fn discover_default() -> Vec<InstalledGame> {
    let mut out = Vec::new();
    let program_data = std::env::var("ProgramData").unwrap_or_else(|_| r"C:\ProgramData".into());
    out.extend(scan_epic_dir(&PathBuf::from(program_data).join(r"Epic\EpicGamesLauncher\Data\Manifests")));
    for root in [r"C:\XboxGames", r"D:\XboxGames", r"E:\XboxGames"] {
        out.extend(scan_xbox_root(Path::new(root)));
    }
    for root in [r"C:\Program Files (x86)\GOG Galaxy\Games", r"C:\GOG Games", r"D:\GOG Games"] {
        out.extend(scan_gog_root(Path::new(root)));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_epic_gog_and_xbox_metadata() {
        let epic = parse_epic_manifest(r#"{
            "DisplayName": "Alan Wake 2",
            "InstallLocation": "D:\\Games\\Epic\\AlanWake2",
            "LaunchExecutable": "AlanWake2.exe"
        }"#).unwrap();
        assert_eq!(epic.store, "Epic");
        assert_eq!(epic.name, "Alan Wake 2");
        assert_eq!(epic.install_dir, r"D:\Games\Epic\AlanWake2");

        let gog = parse_gog_info(
            r#"{"name": "Cyberpunk 2077", "playTasks": [{"path": "bin\\x64\\Cyberpunk2077.exe"}]}"#,
            Path::new(r"C:\GOG Games\Cyberpunk 2077"),
        ).unwrap();
        assert_eq!(gog.store, "GOG");
        assert_eq!(gog.name, "Cyberpunk 2077");

        let xbox = parse_xbox_config(
            r#"<Game configVersion="1"><ShellVisuals DefaultDisplayName="Forza Horizon 5" /><ExecutableList><Executable Name="ForzaHorizon5.exe" /></ExecutableList></Game>"#,
            Path::new(r"C:\XboxGames\Forza Horizon 5\Content"),
        ).unwrap();
        assert_eq!(xbox.store, "Xbox");
        assert_eq!(xbox.name, "Forza Horizon 5");

        let all = vec![epic, gog, xbox];
        assert_eq!(match_process(&all, r"d:\games\epic\alanwake2\AlanWake2.exe").unwrap().name, "Alan Wake 2");
        assert_eq!(match_process(&all, r"C:\XboxGames\Forza Horizon 5\Content\ForzaHorizon5.exe").unwrap().name, "Forza Horizon 5");
        assert!(match_process(&all, r"C:\Windows\System32\notepad.exe").is_none());
    }
}
