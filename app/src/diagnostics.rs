// Export only known fields. Settings, logs, paths, arbitrary names and error messages
// can all contain secrets, even when they don't look like URLs or credentials.
use std::collections::HashMap;
use std::fmt::Write;
use std::path::PathBuf;

#[derive(Default)]
pub struct AppSnapshot {
    pub version: &'static str,
    pub server_version: Option<String>,
    pub server_update: Option<String>,
    pub upload_secs: u64,
    pub upload_enabled: bool,
    pub queued: u64,
    pub upload_error: bool,
    pub is_admin: Option<bool>,
    pub exe_dir: PathBuf, // Only for checking the presence of known helpers.
    pub etw_ok: bool,
    pub fps_notice: bool,
    pub game_active: bool,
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
pub fn is_elevated() -> Option<bool> {
    None
}

/// Dashboard builds can supply arbitrary version labels. Accept only release numbers.
fn release_version(value: &str) -> Option<&str> {
    let valid = value.split('.').count() == 3
        && value
            .split('.')
            .all(|part| (1..=5).contains(&part.len()) && part.bytes().all(|c| c.is_ascii_digit()));
    valid.then_some(value)
}

/// Windows driver versions have four parts. Avoid emitting IPv4 addresses.
fn driver_version(value: &str) -> bool {
    let mut large_component = false;
    if value.split('.').count() != 4 {
        return false;
    }
    for part in value.split('.') {
        if part.is_empty() || !part.bytes().all(|c| c.is_ascii_digit()) {
            return false;
        }
        let Ok(n) = part.parse::<u16>() else { return false };
        if n.to_string() != part {
            return false;
        }
        large_component |= n > 255;
    }
    large_component
}

pub fn build_report(
    snap: &AppSnapshot,
    info: &HashMap<String, String>,
    sensors: &HashMap<String, f64>,
) -> String {
    let mut out = String::from("=== PlayScope Diagnostics ===\n");
    let server = snap.server_version.as_deref().and_then(release_version).unwrap_or("unknown");
    writeln!(out, "app_version: {}", snap.version).unwrap();
    writeln!(out, "server_version: {server}").unwrap();
    if let Some(update) = snap.server_update.as_deref().and_then(release_version) {
        writeln!(out, "server_update_available: {update}").unwrap();
    }
    writeln!(out, "os_arch: {}/{}", std::env::consts::OS, std::env::consts::ARCH).unwrap();
    let admin = snap.is_admin.map(|v| v.to_string()).unwrap_or_else(|| "unknown".into());
    writeln!(out, "running_as_admin: {admin}").unwrap();

    out.push_str("\n=== Installed Helpers ===\n");
    for helper in [
        "PresentMon.exe",
        "sensors.ps1",
        r"lhm\LibreHardwareMonitorLib.dll",
        "playscope-amd.exe",
        "WinSparkle.dll",
    ] {
        let state = if snap.exe_dir.join(helper).is_file() { "present" } else { "missing" };
        writeln!(out, "{helper}: {state}").unwrap();
    }

    out.push_str("\n=== Runtime Status ===\n");
    writeln!(out, "etw_ok: {}", snap.etw_ok).unwrap();
    writeln!(out, "game_active: {}", snap.game_active).unwrap();
    writeln!(out, "fps_notice: {}", snap.fps_notice).unwrap();
    writeln!(out, "upload_enabled: {}", snap.upload_enabled).unwrap();
    writeln!(out, "upload_interval_s: {}", snap.upload_secs).unwrap();
    writeln!(out, "queued: {}", snap.queued).unwrap();
    writeln!(out, "upload_error: {}", snap.upload_error).unwrap();

    out.push_str("\n=== Hardware and LibreHardwareMonitor ===\n");
    if let Some(driver) = info.get("driver").filter(|v| driver_version(v)) {
        writeln!(out, "driver: {driver}").unwrap();
    }
    for key in ["cpu_cores", "cpu_threads"] {
        if let Some(n) = info.get(key).and_then(|v| v.parse::<u16>().ok()) {
            writeln!(out, "{key}: {n}").unwrap();
        }
    }
    let status = match info.get("sensors_status").map(String::as_str) {
        Some("available") => "available",
        Some("unavailable") => "unavailable",
        Some("LibreHardwareMonitor library not installed") => "not installed",
        _ => "unknown",
    };
    writeln!(out, "sensors_status: {status}").unwrap();
    for key in [
        "cpu_temp",
        "cpu_power",
        "cpu_load",
        "gpu_temp",
        "gpu_hotspot",
        "gpu_memory_temp",
        "gpu_power",
        "gpu_clock",
        "gpu_load",
        "gpu_fan_rpm",
        "gpu_fan_pct",
        "sensor_poll_ms",
    ] {
        if let Some(value) = sensors.get(key).filter(|v| v.is_finite()) {
            writeln!(out, "{key}: {value}").unwrap();
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retains_versions_runtime_and_distinct_temperature_readings() {
        let snap = AppSnapshot {
            version: "0.16.0",
            server_version: Some("0.15.0".into()),
            server_update: Some("0.16.0".into()),
            is_admin: Some(true),
            upload_error: true,
            queued: 17,
            ..Default::default()
        };
        let info = HashMap::from([
            ("driver".into(), "32.0.15.6636".into()),
            ("sensors_status".into(), "available".into()),
        ]);
        let sensors = HashMap::from([("gpu_temp".into(), 61.5), ("gpu_hotspot".into(), 99.0)]);
        let report = build_report(&snap, &info, &sensors);
        for line in [
            "app_version: 0.16.0",
            "server_version: 0.15.0",
            "server_update_available: 0.16.0",
            "running_as_admin: true",
            "upload_error: true",
            "queued: 17",
            "driver: 32.0.15.6636",
            "sensors_status: available",
            "gpu_temp: 61.5",
            "gpu_hotspot: 99",
        ] {
            assert!(report.lines().any(|l| l == line), "missing {line}");
        }
    }

    #[test]
    fn reports_are_independent_of_private_files_and_install_path() {
        let dir = std::env::temp_dir().join(format!("private-秘密-🎮-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let snap = AppSnapshot { exe_dir: dir.clone(), ..Default::default() };
        let report = || build_report(&snap, &HashMap::new(), &HashMap::new());
        let before = report();
        assert!(!before.contains("private"));
        assert!(before.contains("sensors_status: unknown"));
        let files = [
            ("push.ini", "url=https://me:pass@private.example/tenant?token=secret#key\ntoken=abc"),
            ("recordings.ini", r"destination=\\nas\share\Jane Doe\clips"),
            ("hopwatch-log.txt", "Failed at private.example:443 — Authorization: Bearer secret"),
            ("sensors-found.txt", "GpuNvidia | Jane-PC | Temperature | GPU Core | 62"),
            ("diagnostics-latest.json", r#"{"name":"Jane","path":"C:\\Users\\Jane Doe"}"#),
            ("matches.csv", "server,game\n203.0.113.45,ゲーム"),
            ("hopwatch-seconds.csv", "address\n[2001:db8::1]:7777"),
        ];
        for (file, contents) in files {
            std::fs::write(dir.join(file), contents).unwrap();
        }
        let after = report();
        std::fs::remove_dir_all(dir).unwrap();
        assert_eq!(before, after);
    }

    #[test]
    fn rejects_free_text_even_in_known_fields() {
        let snap = AppSnapshot {
            server_version: Some("private.example".into()),
            server_update: Some("192.168.1.1".into()),
            ..Default::default()
        };
        let info = HashMap::from([
            ("driver".into(), "203.0.113.45".into()),
            ("cpu_cores".into(), "8\nsecret".into()),
            ("sensors_status".into(), "available\nprivate.example".into()),
            ("sensors_error".into(), r"C:\Users\Jane Doe\private".into()),
            ("power_plan".into(), "Jane-PC".into()),
            ("fan_1_name".into(), r"\\private\share\path".into()),
            ("unknown".into(), "HTTPS://private.example?auth=secret".into()),
        ]);
        let sensors = HashMap::from([("secret".into(), 8.), ("gpu_temp".into(), f64::NAN)]);
        let empty = HashMap::new();
        assert_eq!(
            build_report(&snap, &info, &sensors),
            build_report(&AppSnapshot::default(), &empty, &HashMap::new())
        );
    }

    #[test]
    fn missing_sensors_and_unicode_at_any_byte_offset_do_not_panic() {
        for n in 0..12 {
            let text = format!("{}— Ålice 私 🎮", "x".repeat(n));
            let snap = AppSnapshot { server_version: Some(text.clone()), ..Default::default() };
            let info = HashMap::from([("driver".into(), text.clone()), ("sensors_error".into(), text)]);
            let report = build_report(&snap, &info, &HashMap::new());
            assert!(report.is_ascii());
            assert!(report.contains("server_version: unknown"));
            assert!(report.contains("sensors_status: unknown"));
        }
    }
}
