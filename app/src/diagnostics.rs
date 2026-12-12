// Collects a self-contained, anonymized plain-text diagnostic report to help troubleshoot
// GPU, sensor, PresentMon, ETW and dashboard issues without leaking personal data
// (tokens, WAN/LAN IPs, server hostnames, PC names, Windows usernames or share paths).
// Pure logic tests run on any OS: rustc --edition 2021 --test app/src/diagnostics.rs -o /tmp/diagnostics && /tmp/diagnostics
use std::collections::HashMap;
use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};

/// Runtime snapshot passed from the UI thread before background collection begins.
#[derive(Clone, Debug, Default)]
pub struct AppSnapshot {
    pub version: String,
    pub server_version: Option<String>,
    pub server_update: Option<String>,
    pub upload_secs: u64,
    pub upload_mode: String,
    pub is_admin: Option<bool>,
    pub generated_at: String,
    pub exe_dir: PathBuf,
    pub data_dir: PathBuf,
    pub etw_ok: bool,
    pub fps_notice: String,
    pub push_state: String,
    pub active_game: Option<String>,
    /// Private names to scrub from the report (configured PC name, Windows COMPUTERNAME, USERNAME).
    pub pc_names: Vec<String>,
    pub user_names: Vec<String>,
}

/// Checks whether the current process is running elevated (as Administrator) on Windows.
#[cfg(windows)]
pub fn is_elevated() -> Option<bool> {
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    unsafe {
        let mut token: HANDLE = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return None;
        }
        let mut elev = TOKEN_ELEVATION { TokenIsElevated: 0 };
        let mut size = std::mem::size_of::<TOKEN_ELEVATION>() as u32;
        let ok = GetTokenInformation(token, TokenElevation, &mut elev as *mut _ as *mut _, size, &mut size);
        CloseHandle(token);
        (ok != 0).then_some(elev.TokenIsElevated != 0)
    }
}

#[cfg(not(windows))]
pub fn is_elevated() -> Option<bool> { None }

/// Summarises the configured upload endpoint without revealing any hostname or IP.
pub fn describe_upload(enabled: bool, url: &str) -> String {
    if !enabled { return "disabled".into() }
    let u = url.trim();
    if u.is_empty() { return "enabled (no URL set)".into() }
    let scheme = if u.starts_with("https://") { "https" } else if u.starts_with("http://") { "http" } else { "other" };
    let rest = u.split_once("://").map_or(u, |(_, r)| r);
    let path = rest.find('/').map_or("", |i| &rest[i..]);
    if path.starts_with("/api/ingest") {
        format!("{scheme} proxy (/api/ingest)")
    } else if !path.is_empty() && path != "/" {
        format!("{scheme} custom path ({path})")
    } else {
        format!("{scheme} direct InfluxDB")
    }
}

/// Anonymizes the host in an http:// or https:// URL while keeping scheme, port and path.
pub fn anonymize_urls(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(pos) = rest.find("http://").into_iter().chain(rest.find("https://")).min() {
        out.push_str(&rest[..pos]);
        let after = &rest[pos..];
        let scheme_len = if after.starts_with("https://") { 8 } else { 7 };
        out.push_str(&after[..scheme_len]);
        let body = &after[scheme_len..];
        let end = body
            .find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | ',' | ';' | ')' | ']' | '>' | '`'))
            .unwrap_or(body.len());
        let url_body = &body[..end];
        let (authority, path) = match url_body.find(['/', '?', '#']) {
            Some(i) => (&url_body[..i], &url_body[i..]),
            None => (url_body, ""),
        };
        // Strip any userinfo and preserve an explicit :port if present.
        let host_port = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
        let port = if let Some(b) = host_port.strip_prefix('[') {
            b.split_once("]:").map(|(_, p)| p)
        } else {
            host_port.rsplit_once(':').map(|(_, p)| p)
        };
        out.push_str("<host>");
        if let Some(p) = port.filter(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit())) {
            out.push(':');
            out.push_str(p);
        }
        out.push_str(path);
        rest = &body[end..];
    }
    out.push_str(rest);
    out
}

/// Anonymizes UNC share paths (\\server\share\... -> \\<host>\<share>\...).
pub fn anonymize_unc(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(pos) = rest.find(r"\\") {
        out.push_str(&rest[..pos]);
        let after = &rest[pos + 2..];
        // Ignore escaped backslashes in JSON strings (e.g. C:\\ProgramData) where preceded by a path char.
        let prev = rest[..pos].chars().last();
        if prev.is_some_and(|c| c.is_alphanumeric() || matches!(c, ':' | '.' | '_' | '-')) {
            out.push_str(r"\\");
            rest = after;
            continue;
        }
        let end = after.find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | ',' | ';' | ')')).unwrap_or(after.len());
        let seg = &after[..end];
        let mut parts = seg.splitn(3, '\\');
        match (parts.next(), parts.next(), parts.next()) {
            (Some(h), Some(s), tail) if !h.is_empty() && !s.is_empty() => {
                out.push_str(r"\\<host>\<share>");
                if let Some(t) = tail {
                    out.push('\\');
                    out.push_str(t);
                }
            }
            (Some(h), None, _) if !h.is_empty() => {
                out.push_str(r"\\<host>");
            }
            _ => {
                out.push_str(r"\\");
                out.push_str(seg);
            }
        }
        rest = &after[end..];
    }
    out.push_str(rest);
    out
}

/// Anonymizes Windows user profile paths (C:\Users\Alice\... -> C:\Users\<user>\...).
pub fn anonymize_user_paths(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let rem = &text[i..];
        let matched = if rem.len() >= 7 && rem[..7].eq_ignore_ascii_case(r"\users\") {
            Some((7, '\\'))
        } else if rem.len() >= 7 && rem[..7].eq_ignore_ascii_case("/users/") {
            Some((7, '/'))
        } else {
            None
        };
        if let Some((prefix_len, sep)) = matched {
            out.push_str(&rem[..prefix_len]);
            let after = &rem[prefix_len..];
            let end = after
                .find(|c: char| c == sep || c == '/' || c == '\\' || c.is_whitespace() || matches!(c, '"' | '\'' | ',' | ';' | ')'))
                .unwrap_or(after.len());
            if end > 0 {
                out.push_str("<user>");
                i += prefix_len + end;
                continue;
            }
        }
        let ch = rem.chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn is_private_v4(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_multicast()
        || ip.is_broadcast()
        || ip.is_unspecified()
        || (o[0] == 100 && (o[1] & 0xC0) == 64) // CGNAT / Tailscale
}

/// Replaces IPv4 addresses with <lan-ip> or <wan-ip> and IPv6 addresses with <ipv6>,
/// while avoiding 4-part driver versions such as 32.0.15.6636 (octet > 255).
pub fn anonymize_ips(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    let b = text.as_bytes();
    while i < b.len() {
        // Bracketed IPv6: [2606:4700::1]
        if b[i] == b'[' {
            if let Some(close) = text[i + 1..].find(']') {
                let inner = &text[i + 1..i + 1 + close];
                if inner.contains(':') && inner.parse::<std::net::Ipv6Addr>().is_ok() {
                    out.push_str("[<ipv6>]");
                    i += close + 2;
                    continue;
                }
            }
        }
        // Potential IPv4 or bare IPv6 starting at a word boundary.
        let prev_ok = i == 0 || !(b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'.' || b[i - 1] == b':');
        if prev_ok && b[i].is_ascii_hexdigit() {
            // Try IPv4 first (digits and dots).
            if b[i].is_ascii_digit() {
                let mut j = i;
                while j < b.len() && (b[j].is_ascii_digit() || b[j] == b'.') { j += 1; }
                let tok = &text[i..j];
                let next_ok = j == b.len() || !(b[j].is_ascii_alphanumeric() || b[j] == b'.');
                if next_ok && tok.bytes().filter(|&c| c == b'.').count() == 3 {
                    if let Ok(ip) = tok.parse::<Ipv4Addr>() {
                        // Skip leading-zero version-like tokens (e.g. 0.14.0.1).
                        if ip.octets()[0] != 0 {
                            out.push_str(if is_private_v4(ip) { "<lan-ip>" } else { "<wan-ip>" });
                            i = j;
                            continue;
                        }
                    }
                }
            }
            // Try bare IPv6 (hex digits and at least two colons).
            let mut j = i;
            while j < b.len() && (b[j].is_ascii_hexdigit() || b[j] == b':') { j += 1; }
            let tok = &text[i..j];
            let next_ok = j == b.len() || !b[j].is_ascii_alphanumeric();
            if next_ok && tok.bytes().filter(|&c| c == b':').count() >= 2 && tok.parse::<std::net::Ipv6Addr>().is_ok() {
                out.push_str("<ipv6>");
                i = j;
                continue;
            }
        }
        let ch = text[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

/// Replaces case-insensitive whole-token occurrences of `needle` (len >= 3) with `replacement`.
fn scrub_name(text: &str, needle: &str, replacement: &str) -> String {
    let needle = needle.trim();
    if needle.len() < 3 { return text.to_string() }
    let low_text = text.to_ascii_lowercase();
    let low_needle = needle.to_ascii_lowercase();
    let mut out = String::with_capacity(text.len());
    let mut pos = 0;
    let bytes = text.as_bytes();
    while let Some(rel) = low_text[pos..].find(&low_needle) {
        let start = pos + rel;
        let end = start + low_needle.len();
        let left_ok = start == 0 || !bytes[start - 1].is_ascii_alphanumeric();
        let right_ok = end == bytes.len() || !bytes[end].is_ascii_alphanumeric();
        if left_ok && right_ok {
            out.push_str(&text[pos..start]);
            out.push_str(replacement);
            pos = end;
        } else {
            out.push_str(&text[pos..end]);
            pos = end;
        }
    }
    out.push_str(&text[pos..]);
    out
}

/// Applies all anonymization passes to arbitrary diagnostic text.
pub fn anonymize_text(text: &str, pc_names: &[String], user_names: &[String]) -> String {
    let mut s = anonymize_urls(text);
    s = anonymize_unc(&s);
    s = anonymize_user_paths(&s);
    s = anonymize_ips(&s);
    for name in pc_names {
        s = scrub_name(&s, name, "<pc>");
    }
    for name in user_names {
        s = scrub_name(&s, name, "<user>");
    }
    s
}

/// Redacts sensitive keys and anonymizes hostnames/paths in an INI file while keeping structure readable.
pub fn redact_ini(text: &str) -> String {
    text.lines()
        .map(|line| {
            let trimmed = line.trim_start();
            if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with(';') || trimmed.starts_with('[') {
                return line.to_string();
            }
            if let Some((k, v)) = line.split_once('=') {
                let key = k.trim().to_ascii_lowercase();
                let val = v.trim();
                if val.is_empty() {
                    return line.to_string();
                }
                let secret = key != "hotkey"
                    && (["token", "pass", "secret", "auth", "key", "org", "bucket"]
                        .iter()
                        .any(|needle| key.contains(needle)));
                if secret {
                    return format!("{} = <redacted>", k.trim_end());
                }
                if key == "pc" || key == "computer" || key == "hostname" {
                    return format!("{} = <pc>", k.trim_end());
                }
                if key == "url" || key == "dashboard" {
                    return format!("{} = {}", k.trim_end(), anonymize_urls(val));
                }
                if key == "destination" || key == "share" {
                    return format!("{} = {}", k.trim_end(), anonymize_user_paths(&anonymize_unc(val)));
                }
            }
            line.to_string()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Returns the last `max` lines of `text`, with a note if earlier lines were omitted.
pub fn tail_lines(text: &str, max: usize) -> String {
    let lines: Vec<&str> = text.lines().collect();
    if lines.len() <= max {
        return lines.join("\n");
    }
    let omitted = lines.len() - max;
    format!("... ({omitted} earlier lines omitted)\n{}", lines[omitted..].join("\n"))
}

/// Returns the CSV header plus the last `max_rows` data rows.
pub fn csv_tail(text: &str, max_rows: usize) -> String {
    let mut lines = text.lines();
    let Some(header) = lines.next() else { return String::new() };
    let rest: Vec<&str> = lines.collect();
    if rest.len() <= max_rows {
        if rest.is_empty() { return header.to_string() }
        return format!("{header}\n{}", rest.join("\n"));
    }
    let omitted = rest.len() - max_rows;
    format!("{header}\n... ({omitted} earlier rows omitted)\n{}", rest[omitted..].join("\n"))
}

fn read_opt(path: &Path) -> Option<String> {
    std::fs::read_to_string(path).ok().filter(|s| !s.trim().is_empty())
}

fn helper_line(dir: &Path, rel: &str) -> String {
    let p = dir.join(rel);
    match std::fs::metadata(&p) {
        Ok(m) => format!("{rel}: present ({} bytes)", m.len()),
        Err(_) => format!("{rel}: missing"),
    }
}

fn section(out: &mut String, title: &str, body: &str) {
    out.push_str(&format!("\n=== {title} ===\n"));
    let body = body.trim_end();
    if body.is_empty() {
        out.push_str("(none)\n");
    } else {
        out.push_str(body);
        out.push('\n');
    }
}

/// Builds the full anonymized plain-text diagnostic report.
pub fn build_report(snap: &AppSnapshot, nvml_report: &str, inventory: &HashMap<String, String>) -> String {
    let mut out = String::new();
    out.push_str("=== PlayScope Diagnostics (anonymized) ===\n");
    out.push_str(&format!("generated_at: {}\n", snap.generated_at));
    out.push_str(&format!("app_version: {}\n", snap.version));
    out.push_str(&format!(
        "server_version: {}\n",
        snap.server_version.as_deref().unwrap_or("(unknown / not connected)")
    ));
    if let Some(up) = &snap.server_update {
        out.push_str(&format!("server_update_available: {up}\n"));
    }
    out.push_str(&format!("upload_mode: {}\n", if snap.upload_mode.is_empty() { "(unknown)" } else { &snap.upload_mode }));
    out.push_str(&format!("upload_interval_s: {}\n", snap.upload_secs));
    out.push_str(&format!(
        "running_as_admin: {}\n",
        snap.is_admin.map_or("unknown", |b| if b { "true" } else { "false" })
    ));
    out.push_str(&format!("os_arch: {}/{}\n", std::env::consts::OS, std::env::consts::ARCH));
    out.push_str(&format!("exe_dir: {}\n", snap.exe_dir.display()));
    out.push_str(&format!("data_dir: {}\n", snap.data_dir.display()));

    let helpers = [
        "PresentMon.exe",
        "sensors.ps1",
        r"lhm\LibreHardwareMonitorLib.dll",
        "playscope-amd.exe",
        "WinSparkle.dll",
    ]
    .iter()
    .map(|rel| helper_line(&snap.exe_dir, rel))
    .collect::<Vec<_>>()
    .join("\n");
    section(&mut out, "Installed Helpers", &helpers);

    let runtime = format!(
        "etw_trace: {}\nactive_game: {}\nfps_notice: {}\npush_state: {}",
        if snap.etw_ok { "ok" } else { "error (not started)" },
        snap.active_game.as_deref().unwrap_or("(none)"),
        if snap.fps_notice.is_empty() { "(none)" } else { &snap.fps_notice },
        if snap.push_state.is_empty() { "(none)" } else { &snap.push_state },
    );
    section(&mut out, "Runtime Status", &runtime);

    section(&mut out, "NVIDIA NVML Probe", nvml_report);

    let mut keys: Vec<&String> = inventory.keys().collect();
    keys.sort();
    let inv_text = keys
        .into_iter()
        .map(|k| format!("{k}={}", inventory[k]))
        .collect::<Vec<_>>()
        .join("\n");
    section(&mut out, "Hardware & Sensor Inventory", &inv_text);

    if let Some(json) = read_opt(&snap.data_dir.join("diagnostics-latest.json")) {
        section(&mut out, "diagnostics-latest.json", &json);
    }

    let sensors_found = read_opt(&snap.data_dir.join("sensors-found.txt"))
        .unwrap_or_else(|| "(sensors-found.txt not found — LibreHardwareMonitor has not run or failed to initialize)".into());
    section(&mut out, "LibreHardwareMonitor Sensors (sensors-found.txt)", &sensors_found);

    if let Some(ini) = read_opt(&snap.data_dir.join("push.ini")) {
        section(&mut out, "Settings (push.ini, anonymized)", &redact_ini(&ini));
    }
    if let Some(ini) = read_opt(&snap.data_dir.join("recordings.ini")) {
        section(&mut out, "Recordings Settings (recordings.ini, anonymized)", &redact_ini(&ini));
    }
    if let Some(log) = read_opt(&snap.data_dir.join("hopwatch-log.txt")) {
        section(&mut out, "Recent Log (hopwatch-log.txt)", &tail_lines(&log, 100));
    }
    if let Some(csv) = read_opt(&snap.data_dir.join("matches.csv")) {
        section(&mut out, "Recent Matches (matches.csv)", &csv_tail(&csv, 15));
    }
    if let Some(csv) = read_opt(&snap.data_dir.join("hopwatch-seconds.csv")) {
        section(&mut out, "Recent Seconds (hopwatch-seconds.csv)", &csv_tail(&csv, 20));
    }

    anonymize_text(&out, &snap.pc_names, &snap.user_names)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_tokens_servers_and_pc_but_keeps_structure() {
        let ini = "enabled = true\nurl = https://playscope.example.com:8443/api/ingest\ndashboard = https://playscope.example.com\npc = Johns-PC\norg = home\nbucket = hopwatch\ntoken = super-secret-token\npassword = hunter2\nhotkey = Ctrl+Shift+F10\n";
        let out = redact_ini(ini);
        assert!(!out.contains("super-secret-token"));
        assert!(!out.contains("hunter2"));
        assert!(!out.contains("playscope.example.com"));
        assert!(!out.contains("Johns-PC"));
        assert!(out.contains("url = https://<host>:8443/api/ingest"));
        assert!(out.contains("dashboard = https://<host>"));
        assert!(out.contains("pc = <pc>"));
        assert!(out.contains("org = <redacted>"));
        assert!(out.contains("bucket = <redacted>"));
        assert!(out.contains("token = <redacted>"));
        assert!(out.contains("hotkey = Ctrl+Shift+F10"));
    }

    #[test]
    fn anonymizes_ips_without_breaking_driver_versions() {
        let s = "server=203.0.113.45:7777 lan=192.168.1.10:8086 v6=[2606:4700::1]:7777 driver=32.0.15.6636";
        let out = anonymize_ips(s);
        assert_eq!(out, "server=<wan-ip>:7777 lan=<lan-ip>:8086 v6=[<ipv6>]:7777 driver=32.0.15.6636");
    }

    #[test]
    fn anonymizes_user_paths_and_unc_shares() {
        assert_eq!(
            anonymize_user_paths(r"C:\Users\Alice\Videos\NVIDIA"),
            r"C:\Users\<user>\Videos\NVIDIA"
        );
        assert_eq!(
            anonymize_unc(r"destination = \\my-nas\Media\Clips"),
            r"destination = \\<host>\<share>\Clips"
        );
    }

    #[test]
    fn describe_upload_hides_host() {
        assert_eq!(describe_upload(false, "https://secret.example/api/ingest"), "disabled");
        assert_eq!(describe_upload(true, "https://secret.example/api/ingest"), "https proxy (/api/ingest)");
        assert_eq!(describe_upload(true, "http://192.168.1.10:8086"), "http direct InfluxDB");
    }

    #[test]
    fn report_includes_versions_and_anonymizes_everything() {
        let tmp = std::env::temp_dir().join(format!("playscope-diag-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        std::fs::write(tmp.join("push.ini"), "url = https://my-server.example.org/api/ingest\ntoken = secret123\npc = GamingRig\n").unwrap();
        std::fs::write(tmp.join("hopwatch-log.txt"), "2026-12-13 The Finals 203.0.113.9:7777 UDP Sydney\nFailed to reach https://my-server.example.org\n").unwrap();
        std::fs::write(tmp.join("sensors-found.txt"), "GpuNvidia | RTX 4080 | Temperature | GPU Core | 52\n").unwrap();
        let snap = AppSnapshot {
            version: "0.14.0".into(),
            server_version: Some("0.14.0".into()),
            server_update: None,
            upload_secs: 2,
            upload_mode: "https proxy (/api/ingest)".into(),
            is_admin: Some(true),
            generated_at: "2026-12-13 12:00:00".into(),
            exe_dir: PathBuf::from(r"C:\Users\Alice\AppData\Local\PlayScope"),
            data_dir: tmp.clone(),
            etw_ok: true,
            fps_notice: String::new(),
            push_state: "enabled=true, queued=0, error=connect https://my-server.example.org: timeout".into(),
            active_game: None,
            pc_names: vec!["GamingRig".into()],
            user_names: vec!["Alice".into()],
        };
        let inv = HashMap::from([
            ("gpu".into(), "NVIDIA GeForce RTX 4080".into()),
            ("driver".into(), "32.0.15.6636".into()),
        ]);
        let report = build_report(&snap, "available: true\ndriver: 566.36\n", &inv);
        let _ = std::fs::remove_dir_all(&tmp);
        assert!(report.contains("app_version: 0.14.0"));
        assert!(report.contains("server_version: 0.14.0"));
        assert!(report.contains("running_as_admin: true"));
        assert!(report.contains("driver=32.0.15.6636"));
        assert!(report.contains("<wan-ip>:7777"));
        assert!(report.contains(r"C:\Users\<user>\AppData\Local\PlayScope"));
        assert!(!report.contains("secret123"));
        assert!(!report.contains("my-server.example.org"));
        assert!(!report.contains("203.0.113.9"));
        assert!(!report.contains("GamingRig"));
        assert!(!report.contains("Alice"));
    }
}
