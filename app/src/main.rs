// PlayScope: tray app that identifies game servers and records gaming performance.
// Smooth draws the window. Raven provides the tray, form model and compatibility UI.
#![windows_subsystem = "windows"]
#![cfg_attr(feature = "pictures", allow(dead_code))]
use appearance::{Accent, Look, Theme, Tone};
use ferrisetw::parser::Parser;
use ferrisetw::provider::Provider;
use ferrisetw::schema_locator::SchemaLocator;
use ferrisetw::trace::UserTrace;
use ferrisetw::EventRecord;
use raven::*;
use std::collections::HashMap;
use std::ffi::c_void;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::os::windows::process::CommandExt;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
mod agent;
mod assistant;
mod appearance;
mod benchmarks;
mod autostart;
mod diagnostics;
mod fancontrol;
mod manager;
mod overlay;
mod perf;
mod stability;
mod push;
mod recordings;
mod week;
mod settings;
mod ui;
#[path = "../window/src/theme.rs"] mod theme;
#[path = "../window/src/views.rs"] mod views;
#[path = "../window/src/win.rs"] mod win;
#[cfg(feature = "pictures")]
#[path = "../window/src/sample.rs"] mod sample;
mod fields;
mod editor;
mod regions;
mod ping;
mod steam;
mod system;
mod storage;
mod updates;
mod version;
mod winhttp;
const KERNEL_NETWORK: &str = "7DD42A49-5329-4832-8DFD-43D979153A88";
const SESSION: &str = "Hopwatch";

fn game_for(exe: &str) -> Option<&'static str> {
    let exe = exe.to_lowercase();
    // The Finals ships as Discovery.exe, Discovery-d.exe, Discovery-e.exe... (seen in FinalMon).
    if exe.starts_with("discovery") && exe.ends_with(".exe") { return Some("The Finals") }
    // ponytail: MW4's exe name is assumed from COD HQ (cod.exe); check Task Manager > Details if it never shows.
    if exe == "cod.exe" { return Some("Modern Warfare 4") }
    None
}

// The capture identifies the game; provider hosting locations apply to every captured game.
fn region(_game: &str, ip: IpAddr) -> Option<String> { regions::lookup(ip) }

// Exe name from the system process list, used for the known-game fallbacks.
// Steam detection separately queries the executable path with limited access.
fn process_names() -> HashMap<u32, String> {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE { return HashMap::new() }
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let (mut found, mut parents) = (HashMap::new(), HashMap::new());
        let mut ok = Process32FirstW(snap, &mut e);
        while ok != 0 {
            let len = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
            found.insert(e.th32ProcessID, String::from_utf16_lossy(&e.szExeFile[..len]));
            parents.insert(e.th32ProcessID, e.th32ParentProcessID);
            ok = Process32NextW(snap, &mut e);
        }
        CloseHandle(snap);
        *PARENTS.lock().unwrap() = Some(parents);
        found
    }
}

/// The process that started each one, from the last list of processes. A parent can have exited, and its number reused.
static PARENTS: Mutex<Option<HashMap<u32, u32>>> = Mutex::new(None);

/// The Steam game a process belongs to, and its app id: by the folder it runs from, or else by the game Steam says
/// it is running, when Steam or that game's own folder started the process. That covers a game moved to another
/// drive behind a link, and a program a game's launcher starts from outside its folder.
fn steam_game<'a>(pid: u32, processes: &HashMap<u32, String>, steam: &'a steam::Catalog) -> Option<(&'a str, Option<u32>)> {
    if processes.get(&pid).is_some_and(|exe| benchmarks::is_app(exe) || benchmarks::is_test(exe)) {
        return Some(("3DMark", Some(benchmarks::STEAM_APP)))
    }
    if let Some(found) = steam::process_path(pid).and_then(|path| steam.app_for_path(&path)) { return Some(found) }
    let (name, app) = steam.running()?;
    let exe = processes.get(&pid)?.to_lowercase();
    // Steam's own windows and its overlay are started by Steam too, and a game can open a browser or another app.
    if exe.starts_with("steam") || exe.starts_with("gameoverlay") || steam::is_tool(&exe) || settings::not_a_game(&exe) { return None }
    // Those are installed for everyone or for the user, or are part of Windows; a game Steam moved is not.
    let path = steam::process_path(pid)?.to_string_lossy().to_lowercase();
    let installed = ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432", "WINDIR", "LOCALAPPDATA", "APPDATA"].iter()
        .filter_map(|var| std::env::var(var).ok()).filter(|dir| !dir.is_empty())
        .any(|dir| path.starts_with(&(dir.to_lowercase().trim_end_matches('\\').to_string() + "\\")));
    if installed { return None }
    let parents = PARENTS.lock().unwrap();
    let mut at = pid;
    for _ in 0..4 {
        let parent = *parents.as_ref()?.get(&at)?;
        if parent == 0 || parent == at { return None }
        let by_steam = processes.get(&parent).is_some_and(|e| e.eq_ignore_ascii_case("steam.exe"));
        if by_steam || steam::process_path(parent).and_then(|p| steam.app_for_path(&p)).is_some_and(|(_, a)| a == Some(app)) {
            return Some((name, Some(app)))
        }
        at = parent;
    }
    None
}

/// How the settings say a Steam game is recorded, if they say.
fn steam_mode(app: Option<u32>, choices: &[settings::PlayGame]) -> Option<settings::Mode> {
    let app = app?;
    choices.iter().find(|c| matches!(c, settings::PlayGame::Steam { app: a, .. } if *a == app)).map(|c| c.mode())
}

// ---------- capture (ETW kernel network events) ----------

#[derive(Hash, PartialEq, Eq, Clone, Copy)]
struct Key {
    pid: u32,
    ip: IpAddr,
    port: u16,
    udp: bool,
}
type Counts = Arc<Mutex<HashMap<Key, (u64, u64, u64, u64)>>>; // rx packets, tx packets, longest rx gap, longest tx gap (ms) since last sample
// Kernel timestamp (ns) of the last packet each way (bool = rx) per endpoint; survives the per-second drain.
static LAST_PKT: OnceLock<Mutex<HashMap<(Key, bool), i128>>> = OnceLock::new();

fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(a) => {
            let o = a.octets();
            !(a.is_private() || a.is_loopback() || a.is_link_local() || a.is_multicast()
                || a.is_broadcast() || a.is_unspecified()
                || (o[0] == 100 && (o[1] & 0xC0) == 64)) // CGNAT / Tailscale
        }
        IpAddr::V6(a) => {
            let s = a.segments()[0];
            !(a.is_loopback() || a.is_multicast() || a.is_unspecified()
                || (s & 0xfe00) == 0xfc00 || (s & 0xffc0) == 0xfe80)
        }
    }
}

// Kernel-Network event ids -> (udp?, ipv6?). UDP only: both games play over UDP, and
// FinalMon found TCP 443 (Cloudflare/API) getting mistaken for the game server.
fn kind(id: u16) -> Option<(bool, bool)> {
    match id {
        42 | 43 => Some((true, false)),
        58 | 59 => Some((true, true)),
        _ => None,
    }
}

fn addr(p: &Parser, field: &str, v6: bool) -> Option<IpAddr> {
    if v6 {
        let b: [u8; 16] = p.try_parse::<Vec<u8>>(field).ok()?.try_into().ok()?;
        Some(IpAddr::V6(Ipv6Addr::from(b)))
    } else {
        let v: u32 = p.try_parse(field).ok()?;
        Some(IpAddr::V4(Ipv4Addr::from(v.to_le_bytes()))) // stored in network order
    }
}

fn on_event(counts: &Counts, rec: &EventRecord, loc: &SchemaLocator) {
    let Some((udp, v6)) = kind(rec.event_id()) else { return };
    let Ok(schema) = loc.event_schema(rec) else { return };
    let p = Parser::create(rec, &schema);
    let (Some(d), Some(s)) = (addr(&p, "daddr", v6), addr(&p, "saddr", v6)) else { return };
    let port = |f| p.try_parse::<u16>(f).map(u16::from_be).unwrap_or(0);
    // Whichever end is public is the server (your PC sits behind NAT).
    let (ip, port) = if is_public(d) { (d, port("dport")) } else if is_public(s) { (s, port("sport")) } else { return };
    let pid: u32 = p.try_parse("PID").unwrap_or(0);
    let mut m = counts.lock().unwrap();
    let e = m.entry(Key { pid, ip, port, udp }).or_default();
    // Odd ids (43, 59) are receives, even (42, 58) sends.
    let rx = rec.event_id() % 2 == 1;
    if rx { e.0 += 1 } else { e.1 += 1 }
    // Gap since the previous packet the same way, from the kernel's own timestamps.
    // Server ticks every ~16 ms, so ~32 ms = one lost packet, 100+ ms = a burst or a stall.
    // A tx gap at the same moment as an rx gap means this PC stalled, not the network.
    let now = rec.raw_timestamp() as i128 * 100; // FILETIME, 100 ns units -> ns
    let mut last = LAST_PKT.get_or_init(Default::default).lock().unwrap();
    if let Some(prev) = last.insert((Key { pid, ip, port, udp }, rx), now) {
        let gap = ((now - prev) / 1_000_000) as u64;
        if gap < 10_000 { // ignore idle time between matches
            if rx { e.2 = e.2.max(gap) } else { e.3 = e.3.max(gap) }
        }
    }
}

fn start_trace(counts: Counts) -> Result<UserTrace, String> {
    let start = |c: Counts| {
        let provider = Provider::by_guid(KERNEL_NETWORK)
            .add_callback(move |r: &EventRecord, l: &SchemaLocator| on_event(&c, r, l))
            .build();
        UserTrace::new().named(SESSION.into()).enable(provider).start_and_process()
    };
    start(counts.clone()).or_else(|_| {
        // A leftover session from a crash blocks the name: stop it and retry.
        if let Some(logman) = system::system32_file("logman.exe") {
            let _ = std::process::Command::new(logman).args(["stop", SESSION, "-ets"])
                .creation_flags(0x0800_0000).output(); // CREATE_NO_WINDOW
        }
        start(counts)
    }).map_err(|e| format!("{e:?}"))
}

// ---------- what the UI shows ----------

#[derive(Clone, Default, PartialEq)]
struct Status {
    error: bool,
    game: Option<String>,
    server: Option<(IpAddr, u16, bool)>,
    last_traffic: Option<Instant>,
    recent: Vec<week::Recent>, // the last 7 days, newest first
    live: Option<ui::Live>,    // the match being played
    on_screen: Option<(u32, overlay::Readings)>, // the game the overlay goes over, in a match or not, and its latest second
    push: push::State,
}

impl Status {
    fn ip_text(&self) -> Option<String> {
        self.server.map(|(ip, port, _)| match ip {
            IpAddr::V6(a) => format!("[{a}]:{port}"),
            a => format!("{a}:{port}"),
        })
    }
}

// Logs live in the protected ProgramData\Hopwatch directory, so the exe can sit read-only in Program Files.
static DATA_DIR: OnceLock<std::path::PathBuf> = OnceLock::new();
fn data_dir() -> std::path::PathBuf {
    DATA_DIR
        .get()
        .expect("the protected data directory is initialized before use")
        .clone()
}
fn log_path() -> std::path::PathBuf { data_dir().join("hopwatch-log.txt") }
// Optional helpers (PresentMon.exe, lhm\) sit next to playscope.exe in Program Files, which only admins can write.
fn exe_dir() -> std::path::PathBuf {
    std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_path_buf())).unwrap_or_default()
}
static PUSH: OnceLock<push::Pusher> = OnceLock::new();
fn pusher() -> &'static push::Pusher { PUSH.get_or_init(|| push::Pusher::start(data_dir(), log_line)) }

fn now_str() -> String { chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string() }
fn cutoff() -> String { (chrono::Local::now() - chrono::Duration::days(7)).format("%Y-%m-%d %H:%M:%S").to_string() }

fn append(name: &str, header: &str, line: &str) {
    use std::io::Write;
    let path = data_dir().join(name);
    let new = !path.exists();
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        if new { let _ = writeln!(f, "{header}"); }
        let _ = writeln!(f, "{line}");
    }
}

// One row per second while in a match. The server sends at a steady tick rate, so a dip in
// rx is inbound loss (or a server hitch); tx dips are this PC.
const SECONDS_HEADER: &str = "time,server,rx_pps,tx_pps,max_rx_gap_ms,max_tx_gap_ms,fps,max_frametime_ms,\
    cpu_temp,cpu_power,cpu_load,gpu_temp,gpu_hotspot,gpu_power,gpu_clock,gpu_load,gpu_vram_mb,\
    fps_displayed,dropped_frames,gpu_busy_ms,cpu_busy_ms,display_latency_ms,present_mode,\
    gpu_voltage,gpu_mem_clock,gpu_fan_rpm,cpu_clock,cpu_clock_eff,cpu_vid_max,\
    gpu_fan_pct,gpu_memory_temp,ram_load,sensor_poll_ms,fan_1_rpm,fan_2_rpm,fan_3_rpm,fan_4_rpm,fan_5_rpm,fan_6_rpm,fan_7_rpm,fan_8_rpm";
fn seconds_header() -> String { format!("{SECONDS_HEADER},{},session_kind", perf::STUTTER_COLUMNS) }

// Display-side numbers from PresentMon (column names differ a little between versions, so try each).
const PM_DISPLAY_MS: &[&str] = &["pm_between_display_change_ms"];
const PM_LATENCY: &[&str] = &["pm_display_latency", "pm_display_latency_ms", "pm_until_displayed_ms"];
fn fps_from_ms(ms: Option<f64>) -> Option<f64> { ms.filter(|m| *m > 0.0).map(|m| 1000.0 / m) }
/// A second of network numbers. Play sessions have none.
#[derive(Clone, Copy)]
struct Net { rx: u64, tx: u64, gap: u64, tx_gap: u64, stall: bool, lost: u64, ping: Option<ping::Reply> }

fn pps_row(ip: &str, net: Option<Net>, kind: &str, p: &perf::Second) {
    let network = net.map_or(",,,".into(), |n| format!("{},{},{},{}", n.rx, n.tx, n.gap, n.tx_gap));
    let sensors: Vec<String> = perf::SENSORS.iter().map(|k| perf::fmt1(p.sensors.get(*k).copied())).collect();
    let extra: Vec<String> = perf::SENSORS_EXTRA.iter().map(|k| perf::fmt_sensor(k, p.sensors.get(*k).copied())).collect();
    let pm = &p.pm;
    let has_pm = pm.frames > 0;
    append("hopwatch-seconds.csv", &seconds_header(), &(format!("{},{ip},{network},{},{},{},{},{},{},{},{},{}", now_str(),
        perf::fmt1(p.fps), perf::fmt1(p.max_ms.map(|v| v as f64)), sensors.join(","),
        perf::fmt1(fps_from_ms(pm.mean(PM_DISPLAY_MS))), if has_pm { pm.dropped.to_string() } else { String::new() },
        perf::fmt1(pm.mean(&["pm_gpu_busy_ms"])), perf::fmt1(pm.mean(&["pm_cpu_busy_ms"])), perf::fmt1(pm.mean(PM_LATENCY)),
        pm.text("pm_present_mode").unwrap_or("").replace(',', " ")) + "," + &extra.join(",") + "," + &p.stutters.csv() + "," + kind));
}

// Same second, live to InfluxDB (when push.ini is set up).
// A play session (no network numbers) sends session_kind="play", the "offline" server and no region.
// session_start_unix is the match or play session's start, the timestamp of its hopwatch_match, so a quick restart is a new session.
fn push_second(g: &str, ip: &str, net: Option<Net>, steam_app: Option<u32>, session_start: i64, p: &perf::Second) {
    use push::F::*;
    let region = ip.parse::<std::net::SocketAddr>().ok().and_then(|a| region(g, a.ip())).unwrap_or_default();
    let mut f = vec![("fps", p.fps.map(N)), ("max_frametime_ms", p.max_ms.map(|v| N(v as f64))),
        ("session_kind", net.is_none().then_some(S("play"))), ("steam_appid", steam_app.map(|a| I(a as i64))),
        ("session_start_unix", Some(I(session_start)))];
    if let Some(n) = net {
        f.extend([("rx_pps", Some(I(n.rx as i64))), ("tx_pps", Some(I(n.tx as i64))), ("max_rx_gap_ms", Some(I(n.gap as i64))),
            ("max_tx_gap_ms", Some(I(n.tx_gap as i64))), ("stall", Some(I(n.stall as i64))), ("lost_packets", Some(I(n.lost as i64)))]);
        if let Some(reply) = n.ping {
            f.push(("ping_attempt", Some(I(1))));
            f.push(("ping_ms", reply.ms.map(|ms| N(ms as f64))));
            if reply.estimated { f.push(("ping_estimated", Some(I(1)))) }
        }
    }
    for k in perf::all_sensors() { f.push((k, p.sensors.get(k).map(|v| N(*v)))) }
    // Every PresentMon column: mean as pm_x, worst as pm_x_max, text columns as their most common value.
    let pm = &p.pm;
    let maxes: Vec<String> = pm.num.iter().map(|n| format!("{}_max", n.0)).collect();
    if pm.frames > 0 {
        f.push(("fps_displayed", fps_from_ms(pm.mean(PM_DISPLAY_MS)).map(N)));
        f.push(("pm_frames", Some(I(pm.frames as i64))));
        f.push(("pm_dropped", Some(I(pm.dropped as i64))));
        for (i, (k, mean, max)) in pm.num.iter().enumerate() {
            f.push((k.as_str(), Some(N(*mean))));
            f.push((maxes[i].as_str(), Some(N(*max))));
        }
        for (k, v) in &pm.text { f.push((k.as_str(), Some(S(v.as_str())))) }
    }
    for (k, n) in p.stutters.fields() { f.push((k, Some(I(n as i64)))) }
    f.extend(p.display.iter().map(display_field));
    pusher().send(push::line("hopwatch_second", &[("game", g), ("server", ip), ("region", &region)], &f, chrono::Utc::now().timestamp()));
}

// Matches under a minute are lobbies / matchmaking, not games.
const PERF_HEADER: &str = ",fps_avg,fps_1pct_low,fps_01pct_low,cpu_temp_max,gpu_temp_max,gpu_hotspot_max,gpu_power_avg,gpu_driver,\
    fps_displayed_avg,dropped_pct,gpu_busy_avg_ms,display_latency_avg_ms,present_mode,gpu_settings"; // gpu_settings held a label in versions up to 0.6.0
const NETWORK_HEADER: &str = "start,game,server,rx_packets,estimated_lost_packets,ping_attempts,ping_samples,ping_sum_ms,network_health_samples,network_healthy_samples,network_health_version,ping_estimated";
fn matches_header() -> String { format!("{}{PERF_HEADER},{},session_kind", week::Match::HEADER, perf::STUTTER_COLUMNS) }

/// A display field (see display.rs) as an InfluxDB field.
fn display_field<'a>((k, v): &'a (&'static str, perf::display::V)) -> (&'a str, Option<push::F<'a>>) {
    use perf::display::V;
    (*k, Some(match v { V::I(n) => push::F::I(*n), V::N(n) => push::F::N(*n), V::S(s) => push::F::S(s) }))
}

/// Which version of the game is being played: the one its program file states, and Steam's build of it.
fn note_version(m: &mut week::Match, pid: u32, steam: &steam::Catalog) {
    let Some(exe) = steam::process_path(pid) else { return };
    m.game_version = steam::exe_version(&exe);
    m.steam_build = steam.build_for_path(&exe);
}

fn finish_match(m: week::Match, p: Option<perf::Session>, start_unix: i64) {
    finish_recording(m, p, start_unix, false)
}

fn finish_recording(m: week::Match, p: Option<perf::Session>, start_unix: i64, interrupted: bool) {
    manager::set_live(None);
    let benchmark = m.play && m.steam_app == Some(benchmarks::STEAM_APP);
    let keep = m.secs > 0 && (m.secs >= 60 || interrupted || benchmark);
    stability::finish(start_unix, keep);
    if !keep { return }
    let p = p.as_ref();
    // What the graphics driver was set to. The dashboard works out what it means.
    let diagnostics = p.map(|p| perf::diagnostic_fields(&p.info())).unwrap_or_default();
    let gpu_settings = diagnostics.iter().filter_map(|(k, v)| Some(format!("{}={}", k.strip_prefix("tuning_")?, v.replace([',', '"'], " ")))).collect::<Vec<_>>().join("; ");
    let (fps, low1, low01) = (p.and_then(|p| p.frames.avg_fps()), p.and_then(|p| p.frames.low_fps(1.0)), p.and_then(|p| p.frames.low_fps(0.1)));
    let peak = |k| p.and_then(|p| p.peak(k));
    let gpu_power = p.and_then(|p| p.avg("gpu_power"));
    let driver = p.map(|p| p.driver()).unwrap_or_default().replace(',', " ");
    let avgs = p.map(|p| p.pm_avgs()).unwrap_or_default();
    let avg = |keys: &[&str]| keys.iter().find_map(|k| avgs.iter().find(|a| a.0 == format!("{k}_avg")).map(|a| a.1));
    let fps_shown = fps_from_ms(avg(PM_DISPLAY_MS));
    let (frames, dropped) = p.map_or((0, 0), |p| (p.pm_frames, p.pm_dropped));
    let dropped_pct = (frames > 0).then(|| dropped as f64 * 100.0 / frames as f64);
    let stutters = p.map(|p| p.stutters).unwrap_or_default();
    let mode = p.and_then(|p| p.pm_mode("pm_present_mode")).unwrap_or_default().replace(',', " ");
    let display = p.map(|p| p.display.match_fields()).unwrap_or_default();
    append("matches.csv", &matches_header(), &format!("{},{},{},{},{},{},{},{},{driver},{},{},{},{},{mode},{gpu_settings},{},{}", m.row(), perf::fmt1(fps), perf::fmt1(low1),
        perf::fmt1(low01), perf::fmt1(peak("cpu_temp")), perf::fmt1(peak("gpu_temp")), perf::fmt1(peak("gpu_hotspot")), perf::fmt1(gpu_power),
        perf::fmt1(fps_shown), perf::fmt1(dropped_pct), perf::fmt1(avg(&["pm_gpu_busy_ms"])), perf::fmt1(avg(PM_LATENCY)), stutters.csv(), m.kind()));
    if !m.play { append("network-health.csv", NETWORK_HEADER, &format!("{},{},{},{},{},{},{},{},{},{},1,{}", m.start, m.game, m.server,
        m.rx_packets, m.lost, m.ping_attempts, m.ping_samples, m.ping_sum_ms, m.health_samples, m.healthy_samples, m.ping_estimated as u8)); }
    use push::F::*;
    let region = m.server.parse::<std::net::SocketAddr>().ok().and_then(|a| region(&m.game, a.ip())).unwrap_or_default();
    let gpu = p.map(|p| p.info().get("gpu").cloned().unwrap_or_default()).unwrap_or_default();
    // What Recording Manager names recordings made during it by.
    manager::note_session(&recordings::Session { start: start_unix, end: start_unix + m.secs as i64, game: m.game.clone(), play: m.play, steam_app: m.steam_app,
        version: m.game_version.clone().unwrap_or_default(), build: m.steam_build.map(|b| b.to_string()).unwrap_or_default(), driver: driver.clone(), gpu: gpu.clone(), fps });
    let profile = p.and_then(|p| perf::tuning_label(&p.info()));
    if !benchmark {
        assistant::game(playscope_tuning::Game { time:start_unix, config:p.and_then(|p|playscope_tuning::fingerprint(&p.info())),
            game:m.game.clone(),seconds:m.secs as u64,driver:driver.clone(),fps,power:gpu_power,low:low1 });
    }
    let sensor_avgs: Vec<(String, f64)> = perf::all_sensors()
        .flat_map(|k| [(format!("{k}_avg"), p.and_then(|p| p.avg(k))), (format!("{k}_max"), peak(k))])
        // These fields already appear explicitly below. Scoped uploads reject duplicate keys.
        .filter(|(k, _)| !matches!(k.as_str(), "gpu_power_avg" | "cpu_temp_max" | "gpu_temp_max" | "gpu_hotspot_max"))
        .filter_map(|(k, v)| Some((k, v?))).collect();
    let modes: Vec<(String, String)> = p.map(|p| p.pm_text_keys().into_iter().filter_map(|k| Some((format!("{k}_mode"), p.pm_mode(&k)?))).collect())
        .unwrap_or_default();
    // A play session leaves out every network number. Online matches send them, and no session_kind, as before.
    let network = if m.play { vec![] } else { vec![
        ("stalls", Some(I(m.stalls as i64))), ("worst_stall_ms", Some(I(m.worst_ms as i64))), ("loss_events", Some(I(m.loss_events as i64))),
        ("lost_packets", Some(I(m.lost as i64))), ("rx_packets", Some(I(m.rx_packets as i64))),
        ("ping_attempts", Some(I(m.ping_attempts as i64))), ("ping_samples", Some(I(m.ping_samples as i64))),
        ("ping_sum_ms", Some(I(m.ping_sum_ms as i64))),
        ("ping_estimated", m.ping_estimated.then_some(I(1))),
        ("network_health_samples", Some(I(m.health_samples as i64))),
        ("network_healthy_samples", Some(I(m.healthy_samples as i64))),
        ("network_health_version", Some(I(1))),
    ] };
    let fields = [
        ("server", Some(S(&m.server))), ("minutes", Some(N(m.secs as f64 / 60.0))),
        ("session_kind", m.play.then_some(S("play"))), ("steam_appid", m.steam_app.map(|a| I(a as i64))),
        ("game_version", m.game_version.as_deref().map(S)), ("steam_build", m.steam_build.map(|b| I(b as i64))),
        ("aligned_seconds", p.map(|p| I(p.intervals.aligned_seconds as i64))),
        ("aligned_fps_sum", p.map(|p| N(p.intervals.fps_sum))),
        ("aligned_watts_sum", p.map(|p| N(p.intervals.watts_sum))),
        ("frame_sd_ms", p.and_then(|p| p.intervals.deviation()).map(N)),
        ("fps_avg", fps.map(N)), ("fps_1pct_low", low1.map(N)), ("fps_01pct_low", low01.map(N)),
        ("cpu_temp_max", peak("cpu_temp").map(N)), ("gpu_temp_max", peak("gpu_temp").map(N)), ("gpu_hotspot_max", peak("gpu_hotspot").map(N)),
        ("profile", profile.as_deref().map(S)), ("profile_source", profile.is_some().then_some(S("app"))),
        ("gpu_power_avg", gpu_power.map(N)), ("gpu_driver", (!driver.is_empty()).then_some(S(&driver))), ("gpu", (!gpu.is_empty()).then_some(S(&gpu))),
        ("fps_displayed_avg", fps_shown.map(N)), ("pm_frames", (frames > 0).then_some(I(frames as i64))),
        ("pm_dropped", (frames > 0).then_some(I(dropped as i64))), ("dropped_pct", dropped_pct.map(N)),
        ("end_unix", Some(I(start_unix + m.secs as i64))),
        ("collector_version", Some(S(env!("CARGO_PKG_VERSION")))),
    ].into_iter().chain(network).chain(sensor_avgs.iter().map(|(k, v)| (k.as_str(), Some(N(*v)))))
     .chain(avgs.iter().map(|(k, v)| (k.as_str(), Some(N(*v)))))
     .chain(diagnostics.iter().map(|(k, v)| (k.as_str(), Some(S(v.as_str())))))
     .chain(stutters.fields().into_iter().map(|(k, n)| (k, Some(I(n as i64)))))
     .chain(modes.iter().map(|(k, v)| (k.as_str(), Some(S(v.as_str())))))
     .chain(display.iter().map(display_field))
     .filter(|(_, value)| value.is_some()).collect::<Vec<_>>();
    // Influx merges fields at the same series and timestamp. Respect the scoped upload field cap.
    for chunk in fields.chunks(128) {
        pusher().send(push::line("hopwatch_match", &[("game", m.game.as_str()), ("region", &region)], chunk, start_unix));
    }
}

// ---------- 3DMark results ----------

/// Where 3DMark saves its results: Documents\3DMark, including when OneDrive keeps Documents.
fn benchmark_folders() -> Vec<std::path::PathBuf> {
    let mut folders: Vec<std::path::PathBuf> = ["USERPROFILE", "OneDrive", "OneDriveConsumer", "OneDriveCommercial"].iter()
        .filter_map(|v| std::env::var(v).ok()).filter(|d| !d.is_empty())
        .map(|d| std::path::PathBuf::from(d).join("Documents").join("3DMark")).collect();
    // Ask Windows for redirected and localised Documents folders as well.
    use windows_sys::Win32::UI::Shell::{SHGetFolderPathW, CSIDL_PERSONAL};
    let mut path = [0u16; 260];
    if unsafe { SHGetFolderPathW(std::ptr::null_mut(), CSIDL_PERSONAL as i32, std::ptr::null_mut(), 0, path.as_mut_ptr()) } == 0 {
        if let Some(end) = path.iter().position(|&c| c == 0).filter(|&n| n > 0) {
            folders.push(std::path::PathBuf::from(String::from_utf16_lossy(&path[..end])).join("3DMark"));
        }
    }
    folders.push(data_dir().join("enterprise").join("validated"));
    folders.sort();
    folders.dedup();
    folders
}

/// One file from inside a zip file, using the tar that comes with Windows.
fn zip_entry(file: &std::path::Path, entry: &str) -> Option<String> {
    let tar = system::system32_file("tar.exe")?;
    // Result archives can be synchronised into Documents. Limit expansion and never extract to disk.
    use std::{io::Read, process::Stdio};
    const LIMIT: u64 = 16 * 1024 * 1024;
    let mut child = perf::hidden(std::process::Command::new(tar).arg("-xOf").arg(file).arg(entry))
        .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let stdout = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        stdout.take(LIMIT + 1).read_to_end(&mut bytes).ok()?;
        (!bytes.is_empty() && bytes.len() as u64 <= LIMIT).then_some(bytes)
    });
    let start = Instant::now();
    while matches!(child.try_wait(), Ok(None)) && start.elapsed() < Duration::from_secs(20) {
        std::thread::sleep(Duration::from_millis(50));
    }
    let _ = child.kill();
    if !child.wait().ok()?.success() { return None }
    Some(String::from_utf8_lossy(&reader.join().ok()??).into_owned())
}

/// Looks for new 3DMark results every 30 s and sends them to the dashboard. The first look sends the ones saved before.
fn watch_benchmarks() {
    std::thread::spawn(|| {
        let mut skipped = HashMap::new();
        loop {
            send_new_benchmarks(&mut skipped);
            std::thread::sleep(Duration::from_secs(30));
        }
    });
}

fn send_new_benchmarks(skipped: &mut HashMap<std::path::PathBuf, (std::time::SystemTime, Instant)>) {
    // Results are only marked as sent once there is somewhere to send them.
    let cfg = std::fs::read_to_string(data_dir().join("push.ini")).ok().and_then(|t| push::parse_saved_config(&t));
    let files: Vec<_> = benchmark_folders().iter().filter_map(|d| std::fs::read_dir(d).ok()).flatten().flatten()
        .filter_map(|entry| {
            let path = entry.path();
            if !path.extension()?.eq_ignore_ascii_case("3dmark-result") { return None }
            let meta = entry.metadata().ok()?;
            if !meta.is_file() { return None }
            let modified = meta.modified().ok()?;
            let name = entry.file_name().to_string_lossy().into_owned();
            // A manual save can overwrite result.3dmark-result with a new run.
            let stamp = modified.duration_since(std::time::UNIX_EPOCH).ok()?.as_nanos();
            let key = format!("{stamp}\t{}\t{name}", meta.len());
            Some((path, name, modified, key))
        }).collect();
    skipped.retain(|path, _| files.iter().any(|(p, ..)| p == path));
    if files.is_empty() { return }
    let list = data_dir().join(if cfg.is_some() { "benchmarks-sent.txt" } else { "benchmarks-local.txt" });
    let keys: Vec<String> = files.iter().map(|f| f.3.clone()).collect();
    let saved = std::fs::read_to_string(&list).unwrap_or_default();
    let mut sent = benchmarks::sent_list(&saved, &keys);
    let pruned = sent.len() != saved.lines().filter(|l| !l.trim().is_empty()).count();
    let mut added = 0;
    for (path, name, modified, key) in &files {
        if sent.contains(key) || benchmarks::unscored(name) { continue }
        // 3DMark may still be writing it.
        let modified = *modified;
        if modified.elapsed().is_ok_and(|age| age < Duration::from_secs(10)) { continue }
        if skipped.get(path).is_some_and(|&(stamp, retry)| stamp == modified && Instant::now() < retry) { continue }
        let (Some(result), Some(arielle)) = (zip_entry(path, "[Rr]esult.[Xx][Mm][Ll]"), zip_entry(path, "[Aa]rielle.[Xx][Mm][Ll]")) else {
            if !skipped.contains_key(path) { log_line("3DMark: could not read a result archive. Will retry.") }
            skipped.insert(path.clone(), (modified, Instant::now() + Duration::from_secs(60)));
            continue
        };
        let Some(run) = benchmarks::parse(name, &result, &arielle) else {
            // Unscored tests need no repeated extraction. Recheck changed files immediately.
            if !skipped.contains_key(path) { log_line("3DMark: no supported completed score found in a result.") }
            skipped.insert(path.clone(), (modified, Instant::now() + Duration::from_secs(3600)));
            continue
        };
        let evidence = match assistant::import(&run) {
            Ok(result) => result,
            Err(e) => {
                if e.kind() == std::io::ErrorKind::InvalidData {
                    skipped.insert(path.clone(), (modified, Instant::now() + Duration::from_secs(3600)));
                    log_line("3DMark: conflicting result identity. No tuning attribution.");
                }
                continue
            }
        };
        if let Some(cfg) = cfg.as_ref() {
            let Some(row) = benchmark_row(&run, &evidence) else { continue };
            if let Err(e) = pusher().persist(cfg, row) {
                log_line(&format!("3DMark: could not queue result. Will retry. {e}"));
                break
            }
        }
        skipped.remove(path);
        sent.push(key.clone());
        added += 1;
        log_line(&format!("3DMark {} result queued: {}", run.test, run.score));
    }
    if added > 0 || pruned {
        let entries: String = sent.iter().map(|key| format!("queued\t{key}\n")).collect();
        if let Err(e) = std::fs::write(&list, entries) { log_line(&format!("3DMark: could not save import history. {e}")) }
    }
}

fn text_field(s: &str) -> Option<push::F<'_>> { (!s.is_empty()).then_some(push::F::S(s)) }

fn benchmark_row(run: &benchmarks::Run, evidence: &playscope_tuning::Run) -> Option<String> {
    let info = evidence.snapshot.as_ref().map(|s| &s.info);
    use push::F::*;
    let driver = info.map(perf::driver_version).unwrap_or_default().replace(',', " ");
    let diagnostics = info.map(perf::diagnostic_fields).unwrap_or_default();
    let profile = info.and_then(perf::tuning_label);
    // The card's name as matches have it, so the dashboard can tell the tuning was read from the same card.
    let gpu = info.and_then(|i| i.get("gpu")).filter(|g| !g.is_empty()).unwrap_or(&run.gpu);
    let fields: Vec<(&str, Option<push::F>)> = [
        ("attribution", Some(S(&evidence.outcome))), ("gpu_power_avg",evidence.power.map(N)), ("gpu_power_max",evidence.peak.map(N)),
        ("gpu_temp_avg",evidence.temp.map(N)), ("gpu_hotspot_max",evidence.hotspot.map(N)),
        ("gpu_clock_avg",evidence.clock.map(N)), ("gpu_load_avg",evidence.load.map(N)),
        ("score", Some(N(run.score))), ("graphics_score", run.graphics_score.map(N)), ("cpu_score", run.cpu_score.map(N)),
        ("gpu", text_field(gpu)), ("benchmark_version", text_field(&run.version)), ("run_id", text_field(&run.run_id)),
        ("end_unix", run.end_unix.map(I)), ("gpu_driver", text_field(&driver)),
        ("profile", profile.as_deref().map(S)), ("profile_source", profile.is_some().then_some(S("app"))), ("collector_version", Some(S(env!("CARGO_PKG_VERSION")))),
    ].into_iter()
        .chain(run.test_fps.iter().map(|(k, v)| (k.as_str(), Some(N(*v)))))
        .chain(diagnostics.iter().map(|(k, v)| (k.as_str(), Some(S(v.as_str())))))
        .collect();
    push::line("hopwatch_benchmark", &[("test", run.test.as_str())], &fields, run.start_unix)
}

// Keeps every file to the last 7 days. Runs on the sampler thread, which is the only writer.
fn prune_files() {
    for name in ["hopwatch-log.txt", "hopwatch-seconds.csv", "matches.csv", "network-health.csv"] {
        let p = data_dir().join(name);
        if let Ok(t) = std::fs::read_to_string(&p) {
            let mut t = week::prune(&t, &cutoff());
            // Older files have a shorter header; new columns were only ever added on the right.
            let header = match name { "network-health.csv" => NETWORK_HEADER.into(), "matches.csv" => matches_header(), "hopwatch-seconds.csv" => seconds_header(), _ => String::new() };
            if !header.is_empty() && t.lines().next().is_some_and(|h| !h.starts_with(|c: char| c.is_ascii_digit()) && h != header) {
                t = format!("{header}\n{}", t.split_once('\n').map_or("", |x| x.1));
            }
            let _ = std::fs::write(&p, t);
        }
    }
    manager::prune_context();
}

fn recent_matches() -> Vec<week::Recent> {
    week::recent(&std::fs::read_to_string(data_dir().join("matches.csv")).unwrap_or_default(), &cutoff())
}

fn log_line(line: &str) {
    use std::io::Write;
    let stamp = chrono::Local::now().format("%Y-%m-%d %H:%M:%S");
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(log_path()) {
        let _ = writeln!(f, "{stamp}  {line}");
    }
}

fn game_of(pid: u32, processes: &HashMap<u32, String>, steam: &steam::Catalog) -> Option<String> {
    // Preserve historical names and support non-Steam Finals/COD installations.
    processes.get(&pid).and_then(|exe| game_for(exe)).map(str::to_owned)
        .or_else(|| steam_game(pid, processes, steam).map(|(name, _)| name.to_owned()))
}

fn readings(fps: Option<f64>, sensors: &HashMap<String, f64>) -> overlay::Readings {
    let get = |key: &str| sensors.get(key).copied();
    overlay::Readings { cpu_temp: get("cpu_temp"), cpu_watts: get("cpu_power"), gpu_temp: get("gpu_temp"), gpu_watts: get("gpu_power"), fps, ping_ms: None, loss_pct: None }
}

/// What the overlay shows, whether or not a match is being recorded.
#[derive(Default)]
struct Screen {
    game: Option<(u32, String, String)>, // process, its exe and the game
    session: Option<perf::Session>,      // measures it outside a match
    in_match: bool,
    changed: Option<Instant>,            // when measuring last started again
    latest: overlay::Readings,
}

impl Screen {
    /// The game in front, or the last one that was for as long as it runs. A program chosen for play sessions counts too.
    fn find(&mut self, processes: &HashMap<u32, String>, steam: &steam::Catalog, choices: &[settings::PlayGame]) {
        let front = overlay::front_process();
        let before = self.game.as_ref().map(|g| g.0);
        if self.game.as_ref().is_some_and(|(pid, exe, _)| processes.get(pid) != Some(exe)) { self.game = None }
        if self.game.as_ref().map(|g| g.0) != Some(front) {
            let chosen = || choice_for(front, processes, steam, choices).filter(|(_, tool)| !tool).map(|(p, _)| p.game);
            if let (Some(exe), Some(game)) = (processes.get(&front), game_of(front, processes, steam).or_else(chosen)) { self.game = Some((front, exe.clone(), game)) }
        }
        if self.game.as_ref().map(|g| g.0) != before { self.session = None; self.latest = Default::default() }
    }

    /// `recording` is the match being recorded: its game and its readings.
    fn measure(&mut self, recording: Option<(&str, overlay::Readings)>) -> Option<(u32, overlay::Readings)> {
        let Some((pid, _, game)) = &self.game else { self.session = None; return None };
        let pid = *pid;
        if !OVERLAY_ON.load(Ordering::Relaxed) || OVERLAY_HIDDEN.load(Ordering::Relaxed) {
            self.session = None;
            return Some((pid, Default::default()))
        }
        if recording.is_some() != self.in_match { self.in_match = recording.is_some(); self.changed = Some(Instant::now()) }
        let now = match recording {
            Some((name, r)) => overlay::Readings { fps: r.fps.filter(|_| name == game), ..r },
            None => {
                // Tried again now and then, such as after Fix put PresentMon back.
                let stopped = self.session.as_mut().and_then(|s| s.fps_problem()).is_some_and(|p| p != perf::FpsProblem::NoFrames);
                if stopped && self.changed.map_or(true, |t| t.elapsed() > Duration::from_secs(30)) { self.session = None }
                let session = self.session.get_or_insert_with(|| {
                    self.changed = Some(Instant::now());
                    perf::Session::start(&exe_dir(), &data_dir(), pid, "")
                });
                let (fps, sensors) = session.peek();
                session.second(); // or the frames would pile up
                readings(fps, &sensors)
            }
        };
        self.latest = now.carry(self.latest, self.changed.map_or(u64::MAX, |t| t.elapsed().as_secs()));
        Some((pid, self.latest))
    }
}

/// The games chosen for play sessions, as last read from the settings.
static PLAY_CHOICES: Mutex<Vec<settings::PlayGame>> = Mutex::new(Vec::new());

/// The chosen game a process belongs to, and whether it is one of the tools a game ships beside it (its launcher and so on).
fn choice_for(pid: u32, processes: &HashMap<u32, String>, steam: &steam::Catalog, choices: &[settings::PlayGame]) -> Option<(week::Playing, bool)> {
    let exe = processes.get(&pid)?;
    let lower = exe.to_lowercase();
    for choice in choices {
        if let settings::PlayGame::Program { exe: wanted, name } = choice {
            if *wanted == lower {
                let steam_app = steam_game(pid, processes, steam).and_then(|g| g.1);
                return Some((week::Playing { pid, exe: exe.clone(), game: name.clone(), steam_app, choice: choice.key() }, false))
            }
        }
    }
    if !choices.iter().any(|c| matches!(c, settings::PlayGame::Steam { mode: settings::Mode::Play, .. })) { return None }
    let (game, app) = steam_game(pid, processes, steam)?;
    let choice = choices.iter().find(|c| matches!(c, settings::PlayGame::Steam { app: a, mode: settings::Mode::Play, .. } if Some(*a) == app))?;
    Some((week::Playing { pid, exe: exe.clone(), game: game.into(), steam_app: app, choice: choice.key() }, steam::is_tool(&lower)))
}

/// Steam games are recorded by what Steam says they are, unless turned off in the settings.
static AUTO_PLAY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);
/// How long a game with both single-player and online play is in front without a match before its play session starts,
/// so time in lobbies and matchmaking doesn't make one.
const MIXED_QUIET: Duration = Duration::from_secs(180);
/// A play session of such a game that a match cuts short is kept only if it is at least this long.
const MIXED_SHORTEST: u64 = 120;

/// The Steam game a process is, to be recorded by itself, and what Steam says it is. None for online-only games and tools.
/// A game the settings record some other way isn't.
fn auto_for(pid: u32, processes: &HashMap<u32, String>, steam: &steam::Catalog, choices: &[settings::PlayGame]) -> Option<(week::Playing, steam::Kind)> {
    if !AUTO_PLAY.load(Ordering::Relaxed) { return None }
    let exe = processes.get(&pid)?;
    if steam::is_tool(exe) { return None }
    let (name, app) = steam_game(pid, processes, steam)?;
    if steam_mode(app, choices).is_some() { return None }
    let app = app?;
    let kind = if app == benchmarks::STEAM_APP { steam::Kind::Solo }
        else { steam.kind(app).filter(|k| *k != steam::Kind::Online)? };
    // The name its matches have, so both are the same game on the dashboard.
    let game = game_for(exe).unwrap_or(name).to_string();
    Some((week::Playing { pid, exe: exe.clone(), game, steam_app: Some(app), choice: format!("auto:{app}") }, kind))
}

/// Starts measuring a new match or play session on the game's process.
fn start_recording(m: &week::Match, pid: u32, fps_reported: &mut Option<perf::FpsProblem>, screen: &mut Screen) -> perf::Session {
    let label = format!("{} {}", chrono::Local::now().format("%Y-%m-%d %H%M%S"), m.game);
    RESTART_FPS.store(false, Ordering::Relaxed);
    *fps_reported = None;
    { let mut notice = FPS_NOTICE.lock().unwrap(); if !notice.fixing { notice.text.clear() } }
    screen.session = None; // first: both use the same trace
    perf::Session::start(&exe_dir(), &data_dir(), pid, &label)
}

/// Recording Manager names a recording saved during a match or play session by what is known of it so far.
fn note_live(m: &week::Match, start_unix: i64) {
    manager::set_live(Some(recordings::Session { start: start_unix, end: start_unix, game: m.game.clone(), play: m.play, steam_app: m.steam_app,
        version: m.game_version.clone().unwrap_or_default(), build: m.steam_build.map(|b| b.to_string()).unwrap_or_default(), ..Default::default() }));
}

/// Back to waiting, as after a match.
fn reset_status(s: &mut Status) {
    let (error, push, on_screen) = (s.error, std::mem::take(&mut s.push), s.on_screen);
    *s = Status { error, push, recent: recent_matches(), on_screen, ..Default::default() };
}

// Once a second: a chosen game's play session, or else the busiest public endpoint of a running game.
static STOP_SAMPLER: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static UPDATE_GATE: version::InstallGate = version::InstallGate::new();
fn prepare_update() -> bool {
    if !UPDATE_GATE.prepare(Duration::from_secs(15)) {
        log_line("Update postponed: the recording did not finish saving within 15 seconds");
        return false;
    }
    pusher().park();
    true
}
fn cancel_prepared_update() { UPDATE_GATE.cancel() }
fn update_prepared() -> bool { UPDATE_GATE.requested() }
fn sampler(counts: Counts, status: Arc<Mutex<Status>>) {
    stability::start();
    let mut probe = ping::Probe::new();
    let mut steam = steam::Catalog::default();
    let mut last_logged: Option<(String, IpAddr, u16)> = None;
    let mut streak: (Option<(String, IpAddr, u16)>, u32) = (None, 0);
    let mut current: Option<week::Match> = None; // the match or play session being recorded
    let mut pruned_at: Option<Instant> = None;
    let mut match_seen = Instant::now(); // last second the match server was the busy endpoint
    let mut perf_s: Option<perf::Session> = None; // FPS + sensors for the current match
    let mut start_unix = 0i64;
    let mut fps_reported: Option<perf::FpsProblem> = None;
    let mut screen = Screen::default();
    let mut play = week::PlayTracker::default();
    let mut mixed_quiet: Option<(u32, Instant)> = None; // a game with both in front, and since when it has had no match
    let mut play_online = 0u32; // seconds in a row that a play session's game has had a match's traffic
    let mut fc = fancontrol::Writer::new(&data_dir());
    loop {
        std::thread::sleep(Duration::from_secs(1));
        if STOP_SAMPLER.load(Ordering::Relaxed) {
            if let Some(m) = current.take() { finish_recording(m, perf_s.take(), start_unix, true) }
            fc.clear();
            break;
        }
        if UPDATE_GATE.requested() {
            if let Some(m) = current.take() { finish_recording(m, perf_s.take(), start_unix, true) }
            fc.clear();
            stability::flush();
            perf_s = None;
            screen.session = None;
            play = Default::default();
            (mixed_quiet, play_online) = (None, 0);
            streak = (None, 0);
            last_logged = None;
            probe.stop();
            reset_status(&mut status.lock().unwrap());
            UPDATE_GATE.acknowledge();
            continue;
        }
        if pruned_at.map_or(true, |t| t.elapsed() > Duration::from_secs(3600)) {
            prune_files();
            status.lock().unwrap().recent = recent_matches();
            pruned_at = Some(Instant::now());
        }
        let snap: Vec<_> = counts.lock().unwrap().drain().collect();
        steam.refresh();
        let processes = process_names();
        assistant::processes(&processes);
        let choices = PLAY_CHOICES.lock().unwrap().clone();
        screen.find(&processes, &steam, &choices);
        let front_pid = overlay::front_process();
        let mut front = choice_for(front_pid, &processes, &steam, &choices).filter(|(_, tool)| !tool).map(|(game, _)| game);
        if front.is_none() {
            if let Some((p, kind)) = auto_for(front_pid, &processes, &steam, &choices) {
                let in_match = current.as_ref().is_some_and(|m| !m.play && m.game == p.game);
                if in_match || mixed_quiet.map_or(true, |(pid, _)| pid != p.pid) { mixed_quiet = Some((p.pid, Instant::now())) }
                if kind == steam::Kind::Solo || mixed_quiet.is_some_and(|(_, t)| t.elapsed() >= MIXED_QUIET) { front = Some(p) }
            }
        }
        let benchmark_pid = front.as_mut().filter(|p| p.steam_app == Some(benchmarks::STEAM_APP)).map(|p| {
            let capture = p.pid;
            p.pid = benchmarks::session_pid(capture, &processes);
            p.exe = processes[&p.pid].clone();
            capture
        });
        let auto_on = AUTO_PLAY.load(Ordering::Relaxed);
        let changes = play.step(front, |pid, exe| processes.get(&pid).is_some_and(|e| e == exe),
            // A game whose choice is no longer play sessions ends its session, as does an automatic one the settings now cover.
            |key| choices.iter().any(|c| c.key() == key && c.mode() == settings::Mode::Play)
                || (auto_on && key.strip_prefix("auto:").and_then(|app| app.parse().ok()).is_some_and(|app| steam_mode(Some(app), &choices).is_none())));
        let mut this_second = None;
        // Cache only within this sample: PIDs can be reused after a game exits,
        // and a previously unknown process can become identifiable after a catalog refresh.
        let mut names: HashMap<u32, Option<String>> = HashMap::new();
        let mut best: Option<(String, Key, u64)> = None;
        let mut rxtx: HashMap<Key, (u64, u64, u64, u64)> = HashMap::new();
        for (k, (rx, tx, gap, tx_gap)) in snap {
            rxtx.insert(k, (rx, tx, gap, tx_gap));
            let pkts = rx + tx;
            // Chosen games and single-player ones are recorded as play sessions, so their traffic never makes a match.
            let game = names.entry(k.pid).or_insert_with(|| {
                let solo = || auto_for(k.pid, &processes, &steam, &choices).is_some_and(|(_, kind)| kind == steam::Kind::Solo);
                // A game the settings say not to record makes no match either.
                let ignored = || steam_game(k.pid, &processes, &steam).is_some_and(|(_, app)| steam_mode(app, &choices) == Some(settings::Mode::Ignore));
                if choice_for(k.pid, &processes, &steam, &choices).is_some() || solo() || ignored() { None } else { game_of(k.pid, &processes, &steam) }
            }).clone();
            if let Some(g) = game {
                if best.as_ref().map_or(true, |b| pkts > b.2) { best = Some((g, k, pkts)) }
            }
        }
        // A game's traffic at a match's rate: a match may be starting, so Recording Manager stops before it is confirmed.
        let busy = best.as_ref().is_some_and(|(_, _, pkts)| *pkts >= 20);
        let mut s = status.lock().unwrap();
        s.push = pusher().state.lock().unwrap().clone();
        for change in changes {
            match change {
                week::PlayChange::Ended(p) => {
                    log_line(&format!("{:<17} play session ended", p.game));
                    if let Some(m) = current.take_if(|m| m.play) { finish_match(m, perf_s.take(), start_unix) }
                    reset_status(&mut s);
                }
                week::PlayChange::Started(p) => {
                    log_line(&format!("{:<17} play session", p.game));
                    probe.stop();
                    if let Some(m) = current.take() { finish_match(m, perf_s.take(), start_unix) }
                    let mut m = week::Match::play(now_str(), &p.game);
                    m.steam_app = p.steam_app;
                    note_version(&mut m, p.pid, &steam);
                    perf_s = Some(start_recording(&m, benchmark_pid.unwrap_or(p.pid), &mut fps_reported, &mut screen));
                    start_unix = chrono::Utc::now().timestamp();
                    note_live(&m, start_unix);
                    current = Some(m);
                    (streak, last_logged) = ((None, 0), None);
                    reset_status(&mut s);
                    s.game = Some(p.game);
                    s.live = Some(ui::Live { play: true, ..Default::default() });
                }
            }
        }
        // A game with both starts an online match: its play session ends, and the match is found as usual.
        let online = current.as_ref().filter(|m| m.play).is_some_and(|m| play.now.as_ref().is_some_and(|p| p.choice.starts_with("auto:"))
            && best.as_ref().is_some_and(|(g, _, pkts)| *g == m.game && *pkts >= 20));
        play_online = if online { play_online + 1 } else { 0 };
        if play_online >= 3 {
            play_online = 0;
            if let Some(p) = play.now.take() { log_line(&format!("{:<17} play session ended for an online match", p.game)) }
            if let Some(m) = current.take() { if m.secs >= MIXED_SHORTEST { finish_match(m, perf_s.take(), start_unix) } else { stability::finish(start_unix, false) } }
            manager::set_live(None);
            perf_s = None;
            mixed_quiet = None;
            reset_status(&mut s);
        }
        if let Some(m) = current.as_mut().filter(|m| m.play) {
            if let (Some(pid), Some(p)) = (benchmark_pid, perf_s.as_mut()) {
                if p.follow_process(pid) { fps_reported = None }
            }
            let ps = perf_s.as_mut().map(|p| p.second()).unwrap_or_else(perf::Second::empty);
            if let Some(p) = perf_s.as_mut() { watch_fps(p, &mut fps_reported) }
            if let Some(p) = &perf_s { stability::tick(start_unix, &m.game, p, &ps); }
            if m.steam_app == Some(benchmarks::STEAM_APP) { assistant::sample(&ps); }
            pps_row(week::OFFLINE, None, m.kind(), &ps);
            push_second(&m.game, week::OFFLINE, None, m.steam_app, start_unix, &ps);
            m.add_play();
            this_second = Some(readings(ps.fps, &ps.sensors));
            let live = s.live.get_or_insert_with(Default::default);
            live.play = true;
            live.seconds = m.secs;
            live.fps = ps.fps;
            live.low = perf_s.as_ref().filter(|p| p.frames.n > 500).and_then(|p| p.frames.low_fps(1.0));
            live.gpu_temp = ps.sensors.get("gpu_temp").or(ps.sensors.get("gpu_hotspot")).copied();
            live.cpu_temp = ps.sensors.get("cpu_temp").copied();
            live.chart.push(ps.fps);
            if live.chart.len() > ui::CHART_SECONDS { live.chart.remove(0); }
        } else {
        match best {
            Some((g, k, pkts)) => {
                // Log only once it has been the busy endpoint for 3s straight at 20+ pkt/s, so brief
                // matchmaking/lobby connections stay out (FinalMon needed the same kind of gate).
                let cand = Some((g.clone(), k.ip, k.port));
                streak = if pkts >= 20 && streak.0 == cand { (cand.clone(), streak.1 + 1) } else { (cand.clone(), (pkts >= 20) as u32) };
                if streak.1 >= 3 && last_logged != cand {
                    let ip = Status { server: Some((k.ip, k.port, k.udp)), ..Default::default() }.ip_text().unwrap();
                    log_line(&format!("{g:<17} {ip:<46} UDP  {}", region(&g, k.ip).unwrap_or_default()));
                    last_logged = Some((g.clone(), k.ip, k.port));
                }
                if streak.1 >= 3 {
                    let (rx, tx, gap, tx_gap) = rxtx[&k];
                    let ip = Status { server: Some((k.ip, k.port, k.udp)), ..Default::default() }.ip_text().unwrap();
                    // A new server means a new match.
                    if current.as_ref().map_or(true, |m| m.game != g || m.server != ip) {
                        if let Some(m) = current.take() { finish_match(m, perf_s.take(), start_unix); s.recent = recent_matches(); }
                        let mut m = week::Match::new(now_str(), &g, ip.clone());
                        m.steam_app = steam.app_id(&g);
                        note_version(&mut m, k.pid, &steam);
                        probe.start(k.ip);
                        perf_s = Some(start_recording(&m, k.pid, &mut fps_reported, &mut screen));
                        start_unix = chrono::Utc::now().timestamp();
                        note_live(&m, start_unix);
                        current = Some(m);
                        s.live = Some(ui::Live { event: "No lag spikes or lost packets so far".into(), ..Default::default() });
                    }
                    let ps = perf_s.as_mut().map(|p| p.second()).unwrap_or_else(perf::Second::empty);
                    if let Some(p) = perf_s.as_mut() { watch_fps(p, &mut fps_reported) }
                    match_seen = Instant::now();
                    let m = current.as_mut().unwrap();
                    let (stalls, lost) = (m.stalls, m.lost);
                    m.add(rx, gap);
                    let probe_results = probe.poll();
                    for r in &probe_results { m.add_probe(r.ms, r.estimated); }
                    // ponytail: the loss check judges the second from 2 s ago, so lost_packets lands 2 s late in Grafana.
                    let net = Net { rx, tx, gap, tx_gap, stall: week::is_stall(rx, gap), lost: m.lost - lost, ping: probe_results.last().copied() };
                    if let Some(p) = &perf_s { stability::tick(start_unix, &m.game, p, &ps); }
                    pps_row(&ip, Some(net), m.kind(), &ps);
                    push_second(&g, &ip, Some(net), m.steam_app, start_unix, &ps);
                    let t = chrono::Local::now().format("%H:%M:%S");
                    let mut ov = readings(ps.fps, &ps.sensors);
                    ov.ping_ms = (m.ping_samples > 0).then(|| m.ping_sum_ms as f64 / m.ping_samples as f64);
                    ov.loss_pct = (m.lost > 0).then(|| m.lost as f64 * 100.0 / (m.rx_packets + m.lost) as f64);
                    this_second = Some(ov);
                    let live = s.live.get_or_insert_with(Default::default);
                    live.seconds = m.secs;
                    live.fps = ps.fps;
                    live.low = perf_s.as_ref().filter(|p| p.frames.n > 500).and_then(|p| p.frames.low_fps(1.0));
                    live.gpu_temp = ps.sensors.get("gpu_temp").or(ps.sensors.get("gpu_hotspot")).copied();
                    live.cpu_temp = ps.sensors.get("cpu_temp").copied();
                    live.ping = (m.ping_samples > 0).then(|| m.ping_sum_ms as f64 / m.ping_samples as f64);
                    live.ping_estimated = m.ping_estimated;
                    live.spikes = m.stalls;
                    live.loss_pct = if m.lost > 0 { m.lost as f64 * 100.0 / (m.rx_packets + m.lost) as f64 } else { 0.0 };
                    if m.lost > lost { live.event = format!("Last: {} packets lost at {t}", m.lost - lost) }
                    else if m.stalls > stalls { live.event = format!("Last: {gap} ms lag spike at {t}") }
                    live.chart.push(ps.fps);
                    if live.chart.len() > ui::CHART_SECONDS { live.chart.remove(0); }
                }
                // Back in the lobby: the game still talks to its backend, so "no traffic" never comes.
                if streak.1 < 3 && match_seen.elapsed() > Duration::from_secs(15) {
                    probe.stop();
                    if let Some(m) = current.take() { finish_match(m, perf_s.take(), start_unix); s.recent = recent_matches(); s.live = None; }
                }
                s.game = Some(g);
                s.server = Some((k.ip, k.port, k.udp));
                s.last_traffic = Some(Instant::now());
            }
            None => {
                if s.last_traffic.is_some_and(|t| t.elapsed() > Duration::from_secs(15)) {
                    probe.stop();
                    if let Some(m) = current.take() { finish_match(m, perf_s.take(), start_unix) }
                    reset_status(&mut s); // left the match / closed the game
                    names.clear();
                }
            }
        }
        }
        // Games recorded as play sessions by choice: their traffic isn't looked at, so their matches can't be seen.
        let undetected = play.now.as_ref().filter(|p| !p.choice.starts_with("auto:")).map(|p| p.game.clone());
        manager::set_activity(current.as_ref().is_some_and(|m| !m.play) || busy, s.game.clone().or_else(|| play.now.as_ref().map(|p| p.game.clone())), undetected);
        let gpu = perf_s.as_ref().filter(|_| manager::live_needs_gpu()).map(|p| (p.driver(), p.info().get("gpu").cloned().unwrap_or_default())).filter(|g| !g.0.is_empty());
        manager::update_live(chrono::Utc::now().timestamp(), gpu);
        drop(s); // starting PresentMon takes a moment
        // Between matches the last one stays open for a while, so look without adding to it.
        let recording = perf_s.as_ref().zip(current.as_ref()).map(|(p, m)| (m.game.as_str(), this_second.unwrap_or_else(|| { let (fps, sensors) = p.peek(); readings(fps, &sensors) })));
        let on_screen = screen.measure(recording);
        let fc_game = {
            let mut st = status.lock().unwrap();
            st.on_screen = on_screen;
            current.as_ref().map(|m| m.game.clone()).or_else(|| st.game.clone()).or_else(|| play.now.as_ref().map(|p| p.game.clone()))
        };
        let fc_in_match = current.as_ref().is_some_and(|m| !m.play);
        let fc_in_play = current.as_ref().is_some_and(|m| m.play);
        fc.publish(fancontrol::Snapshot::from_activity(
            fc_game.is_some() || on_screen.is_some(),
            fc_in_match,
            fc_in_play,
            fc_game.as_deref(),
        ));
    }
}

// ---------- window + tray (Raven) ----------

unsafe fn show_window(window: Rid) {
    if !win::show() { Rwindow_focus(window) }
}

unsafe fn is_shown(window: Rid) -> bool {
    if let Some(visible) = win::visible() { return visible }
    let mut native: RNativeWindow = std::mem::zeroed();
    window != R_INVALID_ID && Rwindow_get_native_handle(window, &mut native) != 0
        && windows_sys::Win32::UI::WindowsAndMessaging::IsWindowVisible(native.window as _) != 0
}

/// "2026-12-04 20:41:00" -> "Today 20:41"
fn when(start: &str) -> String {
    let Ok(t) = chrono::NaiveDateTime::parse_from_str(start, "%Y-%m-%d %H:%M:%S") else { return start.into() };
    format!("{} {}", short_day(t), t.format("%H:%M"))
}

fn short_day(t: chrono::NaiveDateTime) -> String {
    match (chrono::Local::now().date_naive() - t.date()).num_days() { 0 => "Today".into(), 1 => "Yesterday".into(), _ => t.format("%a").to_string() }
}

/// The heading a match is listed under: "Today", "Yesterday", "Wednesday 3 December".
fn day(start: &str) -> String {
    let Ok(t) = chrono::NaiveDateTime::parse_from_str(start, "%Y-%m-%d %H:%M:%S") else { return String::new() };
    match (chrono::Local::now().date_naive() - t.date()).num_days() { 0 => "Today".into(), 1 => "Yesterday".into(), _ => t.format("%A %-d %B").to_string() }
}

fn minutes(m: f64) -> String {
    let m = m.round().max(1.0) as u64;
    if m < 60 { format!("{m} min") } else { format!("{} h {} min", m / 60, m % 60) }
}

fn network_text(m: &week::Recent) -> String { if m.play { "Play session".into() } else { spikes(m.stalls) } }
fn spikes(n: u64) -> String { match n { 0 => "No lag spikes".into(), 1 => "1 lag spike".into(), n => format!("{n} lag spikes") } }
fn matches(n: usize) -> String { if n == 1 { "1 match".into() } else { format!("{n} matches") } }
/// "3 matches", "1 play session" or "2 matches, 1 play session".
fn sessions<'a>(list: impl IntoIterator<Item = &'a week::Recent>) -> String {
    let (plays, online) = list.into_iter().fold((0, 0), |(p, o), m| if m.play { (p + 1, o) } else { (p, o + 1) });
    let plays = match plays { 0 => None, 1 => Some("1 play session".to_string()), n => Some(format!("{n} play sessions")) };
    match (online, plays) { (0, Some(p)) => p, (n, None) => matches(n), (n, Some(p)) => format!("{}, {p}", matches(n)) }
}
/// What a count of these is called, under the number.
fn count_label<'a>(list: impl IntoIterator<Item = &'a week::Recent>) -> String {
    let (plays, online) = list.into_iter().fold((0, 0), |(p, o), m| if m.play { (p + 1, o) } else { (p, o + 1) });
    match (online, plays) { (_, 0) => "Matches", (0, _) => "Play sessions", _ => "Matches + plays" }.into()
}

/// Everything the window shows about the last 7 days. Reads Steam's files for the pictures, so only when a match is added.
#[derive(Clone, Default)]
struct History { recap: Option<ui::Recap>, shelf: Vec<ui::Game>, totals: Option<ui::Totals>, rows: Vec<ui::Row> }

fn history_view(recent: &[week::Recent]) -> History {
    let time = |start: &str| chrono::NaiveDateTime::parse_from_str(start, "%Y-%m-%d %H:%M:%S").ok();
    let session = week::session(recent, |start| time(start).map(|t| t.and_utc().timestamp() as f64 / 60.0));
    let total = |list: &mut dyn Iterator<Item = &week::Recent>| minutes(list.map(|m| m.minutes).sum());
    let recap = session.last().map(|first| ui::Recap {
        when: format!("{} · {}", time(&first.start).map(short_day).unwrap_or_default(), total(&mut session.iter())),
        fps: week::average_fps(session),
        // Play sessions have no network to judge.
        spikes: session.iter().filter(|m| !m.play).map(|m| m.stalls).sum(),
        count: session.len(),
        count_label: count_label(session),
        games: week::by_game(session).len(),
        best: session.iter().filter_map(|m| m.fps).reduce(f64::max),
        affected: session.iter().filter(|m| !m.play && m.stalls > 0).count(),
        online: session.iter().filter(|m| !m.play).count(),
        started: time(&first.start).map_or(String::new(), |t| t.format("Started at %H:%M").to_string()),
    });
    let mut steam = steam::Catalog::default();
    steam.refresh();
    let shelf = week::by_game(recent).into_iter().take(ui::GAMES).map(|(game, list)| ui::Game {
        name: game.into(),
        summary: format!("{} · {}", sessions(list.iter().copied()), total(&mut list.iter().copied())),
        fps: week::average_fps(list.iter().copied()),
        art: steam.artwork(game),
        matches: list.iter().take(ui::SQUARES).rev().map(|m| ((!m.play).then_some(m.stalls == 0),
            format!("{} · {}{} · {}", when(&m.start), minutes(m.minutes), m.fps.map_or(String::new(), |f| format!(" · {f:.0} fps")), network_text(m)))).collect(),
    }).collect();
    let totals = (!recent.is_empty()).then(|| ui::Totals {
        count: recent.len(), count_label: count_label(recent), time: total(&mut recent.iter()), fps: week::average_fps(recent),
    });
    let mut thumbnails = HashMap::new();
    let rows = recent.iter().take(ui::ROWS).map(|m| ui::Row {
        day: day(&m.start),
        game: m.game.clone(),
        when: time(&m.start).map_or(String::new(), |t| format!("{} {}", short_day(t), t.format("%H:%M"))),
        duration: minutes(m.minutes),
        detail: if m.play { "Single-player session".into() } else { format!("Online match · {} lost packet{}", m.lost, if m.lost == 1 { "" } else { "s" }) },
        fps: m.fps.map_or("–".into(), |f| format!("{f:.0}")),
        network: network_text(m),
        network_color: if m.stalls > 0 && !m.play { Tone::Warn } else { Tone::Quiet },
        thumbnail: thumbnails.entry(&m.game).or_insert_with(|| steam.thumbnail(&m.game)).clone(),
    }).collect();
    History { recap, shelf, totals, rows }
}

/// Shown while FPS isn't being recorded. Kept after the match, so it can be read and fixed then.
#[derive(Clone, Default, PartialEq)]
struct FpsNotice { text: String, fixing: bool }
static FPS_NOTICE: Mutex<FpsNotice> = Mutex::new(FpsNotice { text: String::new(), fixing: false });
/// PresentMon was fixed during a match.
static RESTART_FPS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Logs and shows why there is no FPS, once each time it changes.
fn watch_fps(session: &mut perf::Session, reported: &mut Option<perf::FpsProblem>) {
    if RESTART_FPS.swap(false, Ordering::Relaxed) {
        session.restart_fps();
        *reported = None;
    }
    let problem = session.fps_problem();
    let mut notice = FPS_NOTICE.lock().unwrap();
    if notice.fixing { return }
    if problem.is_none() && session.has_frames() { notice.text.clear() }
    if problem == *reported { return }
    if let Some(p) = &problem {
        log_line(&format!("No FPS: {p}"));
        notice.text = format!("FPS isn't being recorded. {p}");
    }
    *reported = problem;
}

/// Puts PresentMon back if it is missing or damaged, then starts it again if a match is being played.
fn fix_fps() {
    {
        let mut notice = FPS_NOTICE.lock().unwrap();
        if notice.fixing { return }
        *notice = FpsNotice { text: "Fixing FPS recording…".into(), fixing: true };
    }
    std::thread::spawn(|| {
        let result = system::system32().ok_or_else(|| "Windows system directory is unavailable.".to_string())
            .and_then(|system32| autostart::repair_presentmon(&exe_dir(), &system32));
        log_line(&match &result { Ok(()) => "PresentMon is in place".to_string(), Err(e) => format!("Couldn't fix PresentMon: {e}") });
        let playing = STATUS.get().is_some_and(|s| s.lock().unwrap().live.is_some());
        if result.is_ok() && playing { RESTART_FPS.store(true, Ordering::Relaxed) }
        *FPS_NOTICE.lock().unwrap() = FpsNotice { fixing: false, text: match result {
            Ok(()) if playing => "PresentMon is in place. Starting it again…".into(),
            Ok(()) => "PresentMon is in place. Play a match to check that FPS is recorded.".into(),
            Err(e) => format!("Couldn't fix FPS recording. {e}"),
        } };
    });
}

/// How things are with the dashboard, for the status bar and Settings. `wanted`: uploads are turned on in the saved settings.
fn link(wanted: bool, push: &push::State, heartbeat: bool) -> ui::Link {
    let (tone, text, detail) = match (wanted || push.enabled, push.enabled, push.error.is_empty()) {
        (false, ..) => (Tone::Quiet, "Saved on this PC only", ""),
        // Turned on, and the uploader hasn't tried yet.
        (true, false, _) => (Tone::Warn, "Connecting to the dashboard…", ""),
        _ if push.nearly_full => (Tone::Bad, "Upload queue almost full", "See Settings"),
        _ if push.error.starts_with("Cannot ") => (Tone::Bad, "Check upload storage", "See Settings"),
        (_, _, true) if !heartbeat => (Tone::Warn, "No dashboard reply", "Uploads configured"),
        (_, _, true) => (Tone::Good, "Dashboard connected", ""),
        _ if push.refused() => (Tone::Bad, "Dashboard refused uploads", "See Settings"),
        _ => (Tone::Bad, "Can't reach the dashboard", ""),
    };
    let detail = match push.queued {
        0 => detail.into(),
        1 => "1 row queued".into(),
        n => format!("{n} rows queued"),
    };
    ui::Link { tone, text: text.into(), detail, error: push.error.clone() }
}

/// What the window shows.
fn view(s: &Status, saved: &settings::Form, setup: bool, history: &History, fps: &FpsNotice, dashboard: &(Option<String>, bool)) -> ui::View {
    let idle = !s.error && s.game.is_none();
    let (dot, title, subtitle) = match (s.error, &s.game) {
        (true, _) => (Tone::Bad, "PlayScope can't record".into(), "Close it, then start it again as administrator.".into()),
        (_, Some(g)) => (Tone::Warn, g.clone(), "The game is running. Recording starts with the next match.".into()),
        (_, None) => (Tone::Good, "Ready to record".into(), String::new()),
    };
    let place = match (&s.game, &s.live) {
        (Some(g), Some(l)) if l.play && g == "3DMark" => "Benchmark session".into(),
        (_, Some(l)) if l.play => "Single-player session".into(),
        (Some(g), Some(_)) => s.server.and_then(|(ip, ..)| region(g, ip)).map_or("Online match".into(), |r| format!("Online match · {r}")),
        _ => String::new(),
    };
    let pc = if saved.pc.trim().is_empty() { push::computer_name() } else { saved.pc.trim().to_string() };
    ui::View {
        dot, title, subtitle, place, live: s.live.clone(),
        recap: history.recap.clone(), shelf: history.shelf.clone(), totals: history.totals.clone(), recent: history.rows.clone(),
        link: link(saved.enabled, &s.push, dashboard.1), dashboard: saved.dashboard_url().is_some(),
        fps_notice: (!fps.text.is_empty()).then(|| (fps.text.clone(), !fps.fixing && !fps.text.starts_with("PresentMon is in place"))),
        connected: saved.enabled && dashboard.1 && s.push.error.is_empty(),
        dashboard_notice: dashboard.0.as_ref().map(|v| format!("Your dashboard is out of date. Version {v} is available.")),
        setup, idle, pc,
    }
}

/// None if there are none, or they can't be read.
fn read_settings() -> Option<settings::Form> {
    std::fs::read_to_string(data_dir().join("push.ini")).ok().map(|text| settings::Form::parse_saved(&text))
}
fn saved_settings() -> settings::Form { read_settings().unwrap_or_default() }

fn look(form: &settings::Form) -> Look { Look::new(form.theme, form.accent, appearance::system_dark) }

/// The address the settings page was filled in with, and the dashboard that goes with it.
static FILLED: Mutex<(String, String)> = Mutex::new((String::new(), String::new()));
static SETTINGS_TEST: OnceLock<Mutex<Option<std::sync::mpsc::Receiver<String>>>> = OnceLock::new();
/// The settings page is being filled in from the file: its switches and lists aren't being changed by a person.
static FILLING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// A setting the window shows was saved: read the file again now rather than within the second.
static REREAD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The settings live in the main window.
fn settings_window() -> Rid { WINDOW.load(Ordering::Relaxed) }

fn input_text(name: &str) -> String {
    unsafe {
        let ptr = Rtext_input_get_text(widget_find(settings_window(), name));
        if ptr.is_null() { String::new() } else { std::ffi::CStr::from_ptr(ptr).to_string_lossy().into_owned() }
    }
}
fn checked(name: &str) -> bool { unsafe { Rcheckbox_is_checked(widget_find(settings_window(), name)) != 0 } }
fn chosen<T: Copy + Default>(name: &str, all: &[T]) -> T {
    let index = unsafe { Rcombo_box_get_selected(widget_find(settings_window(), name)) };
    usize::try_from(index).ok().and_then(|i| all.get(i).copied()).unwrap_or_default()
}

fn settings_form() -> settings::Form {
    settings::Form {
        enabled: checked("enabled"), updates: checked("updates"), overlay: checked("overlay"), auto_play: checked("auto_play"),
        overlay_position: chosen("overlay.pos", &overlay::Position::ALL).name().into(),
        hotkey: input_text("hotkey"),
        theme: chosen("theme", &Theme::ALL), accent: chosen("accent", &Accent::ALL),
        url: input_text("url"), org: input_text("org"), bucket: input_text("bucket"), token: input_text("token"), pc: input_text("pc"),
        // Another server has another dashboard.
        dashboard: { let filled = FILLED.lock().unwrap(); if filled.0 == input_text("url") { filled.1.clone() } else { String::new() } },
        // Chosen games are saved as they are added and removed.
        play: PLAY_CHOICES.lock().unwrap().clone(),
    }
}

/// The settings page as it was last filled in or saved, to tell what has been typed since.
static BASELINE: Mutex<Option<settings::Form>> = Mutex::new(None);
fn set_baseline() { *BASELINE.lock().unwrap() = Some(settings_form()) }

/// Something typed into the settings page that waits for Save or Apply: the connection, the name of this PC, the shortcut.
/// Compared with what the page showed, not with the file, so a change saved elsewhere isn't taken for one.
fn settings_draft() -> bool { has_edits(true) }

fn has_edits(include_shortcut: bool) -> bool {
    let Some(base) = BASELINE.lock().unwrap().clone() else { return false };
    let form = settings_form();
    form.enabled != base.enabled || form.url != base.url || form.org != base.org || form.bucket != base.bucket
        || form.token != base.token || form.pc != base.pc || (include_shortcut && form.hotkey != base.hotkey) || form.dashboard != base.dashboard
}

fn settings_message(message: &str) {
    let window = settings_window();
    if window != R_INVALID_ID { ui::set_message(window, message) }
}

fn save_settings() {
    let edited = settings_form();
    // Finish the current batch under the old destination before switching.
    pusher().park();
    match change_saved(|form| { form.copy_connection(&edited); Ok(()) }) {
        Ok(form) => {
            if let Some(base) = BASELINE.lock().unwrap().as_mut() { base.copy_connection(&edited) }
            ui::show_setup(settings_window(), !form.enabled);
            settings_message("Connection saved.");
            if form.enabled { test_settings(true) }
        }
        Err(error) => {
            ui::show_details(settings_window(), true);
            settings_message(&error)
        }
    }
}

fn discard_connection() {
    let shortcut = input_text("hotkey");
    load_settings_page();
    unsafe { Rtext_input_set_text(widget_find(settings_window(), "hotkey"), cstr(&shortcut).as_ptr()) }
}

/// Changes one setting in the saved file, leaving the rest as they were saved: what is typed into the connection details
/// still waits for Save.
fn change_saved(change: impl FnOnce(&mut settings::Form) -> Result<(), String>) -> Result<settings::Form, String> {
    let path = data_dir().join("push.ini");
    let mut form = match std::fs::read_to_string(&path) {
        Ok(text) => settings::Form::parse_saved(&text),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => settings::Form::default(),
        Err(e) => return Err(format!("Could not read settings: {e}")), // saving now would lose them
    };
    change(&mut form)?;
    form.save(&path)?;
    REREAD.store(true, Ordering::Relaxed);
    Ok(form)
}

/// A switch or a list that applies at once. Says so only if it couldn't be saved.
fn apply_setting(change: impl FnOnce(&mut settings::Form)) {
    if FILLING.load(Ordering::Relaxed) { return }
    match change_saved(|form| { change(form); Ok(()) }) {
        Ok(_) => settings_message(""),
        Err(error) => {
            // Back to what is saved, so the switch doesn't show a change that didn't happen. What is typed stays.
            // If the file can't be read, as it was last shown.
            if let Some(saved) = read_settings().or_else(|| BASELINE.lock().unwrap().clone()) { fill_immediate(&saved) }
            settings_message(&error)
        }
    }
}

fn apply_hotkey() {
    let text = input_text("hotkey");
    let saved = saved_settings();
    if settings::hotkey(&text).is_some_and(|k| saved.overlay && settings::hotkey(&saved.hotkey) != Some(k) && !overlay::hotkey_is_free(k)) {
        settings_message(&format!("Another program uses {}, so choose another shortcut.", text.trim()));
        return
    }
    let result = change_saved(|form| { form.hotkey = text.clone(); Ok(()) });
    if result.is_ok() { if let Some(base) = BASELINE.lock().unwrap().as_mut() { base.hotkey = text.clone() } }
    match result {
        Ok(_) if text.trim().is_empty() => settings_message("The overlay has no shortcut now."),
        Ok(_) => settings_message(&format!("{} shows or hides the overlay.", text.trim())),
        Err(error) => settings_message(&error),
    }
}

/// The overlay's switch works at once.
fn switch_overlay(on: bool) {
    match change_saved(|form| { form.overlay = on; Ok(()) }) {
        Ok(form) if on => {
            OVERLAY_HIDDEN.store(false, Ordering::Relaxed);
            let key = form.hotkey.trim();
            settings_message(&format!("The overlay is on, and shows while a game is running.{}", if key.is_empty() { String::new() } else { format!(" {key} shows or hides it.") }))
        }
        Ok(_) => settings_message("The overlay is off."),
        Err(error) => {
            unsafe { Rcheckbox_set_checked(widget_find(settings_window(), "overlay"), !on as i32) }
            settings_message(&error)
        }
    }
}

/// The installed Steam games offered in Settings, in the order shown, with what Steam says each is.
static STEAM_GAMES: Mutex<Vec<(u32, String, Option<steam::Kind>)>> = Mutex::new(Vec::new());
/// The Steam game chosen in Settings.
static STEAM_PICKED: Mutex<Option<u32>> = Mutex::new(None);
/// The Steam games recorded their own way, and the programs of other stores, in the order their lists show them.
static PLAY_SHOWN: Mutex<(Vec<settings::PlayGame>, Vec<settings::PlayGame>)> = Mutex::new((Vec::new(), Vec::new()));

const MODES: [Option<settings::Mode>; 4] = [None, Some(settings::Mode::Play), Some(settings::Mode::Matches), Some(settings::Mode::Ignore)];

fn fill_play(play: &[settings::PlayGame]) {
    let mut steam = steam::Catalog::default();
    steam.refresh();
    let offered: Vec<(u32, String, Option<steam::Kind>)> = steam.installed().into_iter().map(|(app, name)| (app, name, steam.kind(app))).collect();
    let (changed, programs): (Vec<_>, Vec<_>) = play.iter().cloned().partition(|g| matches!(g, settings::PlayGame::Steam { .. }));
    let labels = |list: &[settings::PlayGame]| list.iter().map(|g| g.label()).collect::<Vec<_>>();
    ui::show_play(settings_window(), &offered.iter().map(|g| g.1.clone()).collect::<Vec<_>>(), &labels(&changed), &labels(&programs));
    *STEAM_GAMES.lock().unwrap() = offered;
    *PLAY_SHOWN.lock().unwrap() = (changed, programs);
    show_steam_game(play);
}

/// What Steam says a game is, and so how it is recorded when left to Steam.
fn steam_about(kind: Option<steam::Kind>, auto: bool) -> &'static str {
    match (kind, auto) {
        (None, _) => "Steam doesn't list it as a game, so only its online matches are recorded.",
        (Some(steam::Kind::Online), _) => "Steam lists it as online multiplayer, so its online matches are recorded.",
        (Some(steam::Kind::Solo), true) => "Steam lists it as single-player, so it is recorded as play sessions.",
        (Some(steam::Kind::Solo), false) => "Steam lists it as single-player. With single-player Steam games turned off, only online matches are recorded.",
        (Some(steam::Kind::Mixed), true) => "Steam lists it as both single-player and online, or doesn't say. Online matches are recorded, and a play session after 3 minutes in the game without one.",
        (Some(steam::Kind::Mixed), false) => "Steam lists it as both single-player and online, or doesn't say. With single-player Steam games turned off, only online matches are recorded.",
    }
}

fn steam_said(kind: Option<steam::Kind>) -> &'static str {
    match kind {
        None => "Steam doesn't list it as a game.",
        Some(steam::Kind::Online) => "Steam lists it as online multiplayer.",
        Some(steam::Kind::Solo) => "Steam lists it as single-player.",
        Some(steam::Kind::Mixed) => "Steam lists it as both single-player and online, or doesn't say.",
    }
}

/// The chosen Steam game, how it is recorded, and why.
fn show_steam_game(play: &[settings::PlayGame]) {
    let picked = *STEAM_PICKED.lock().unwrap();
    let games = STEAM_GAMES.lock().unwrap();
    let Some((index, (app, _, kind))) = picked.and_then(|app| games.iter().enumerate().find(|(_, g)| g.0 == app)) else {
        FILLING.store(true, Ordering::Relaxed);
        ui::show_steam_game(settings_window(), None, 0, "");
        FILLING.store(false, Ordering::Relaxed);
        return
    };
    let mode = steam_mode(Some(*app), play);
    let about = match mode {
        None if *app == benchmarks::STEAM_APP => "With automatic play sessions on, PlayScope records 3DMark while it is open. Scores are imported separately.".into(),
        None => steam_about(*kind, AUTO_PLAY.load(Ordering::Relaxed)).to_string(),
        Some(_) => format!("{} Your choice is used instead.", steam_said(*kind)),
    };
    let position = MODES.iter().position(|m| *m == mode).unwrap_or(0) as i32;
    FILLING.store(true, Ordering::Relaxed);
    ui::show_steam_game(settings_window(), Some(index), position, &about);
    FILLING.store(false, Ordering::Relaxed);
}

/// Changing a game works at once, like the overlay's switch.
fn change_play(change: impl FnOnce(&mut Vec<settings::PlayGame>) -> Result<String, String>) -> bool {
    let mut message = String::new();
    let result = change_saved(|form| { message = change(&mut form.play)?; Ok(()) });
    match &result {
        Ok(form) => {
            *PLAY_CHOICES.lock().unwrap() = form.play.clone();
            fill_play(&form.play);
            settings_message(&message);
        }
        Err(error) => {
            // The choice shown goes back to the one saved.
            fill_play(&PLAY_CHOICES.lock().unwrap().clone());
            settings_message(error)
        }
    }
    result.is_ok()
}

fn pick_steam_game() {
    if FILLING.load(Ordering::Relaxed) { return }
    let index = unsafe { Rcombo_box_get_selected(widget_find(settings_window(), "steam.game")) };
    let app = usize::try_from(index).ok().and_then(|i| STEAM_GAMES.lock().unwrap().get(i).map(|g| g.0));
    *STEAM_PICKED.lock().unwrap() = app;
    show_steam_game(&PLAY_CHOICES.lock().unwrap().clone());
}

fn set_steam_mode() {
    if FILLING.load(Ordering::Relaxed) { return }
    let Some(app) = *STEAM_PICKED.lock().unwrap() else { settings_message("Choose a Steam game first."); return };
    let Some(name) = STEAM_GAMES.lock().unwrap().iter().find(|g| g.0 == app).map(|g| g.1.clone()) else { return };
    let index = unsafe { Rcombo_box_get_selected(widget_find(settings_window(), "steam.mode")) };
    let Some(mode) = usize::try_from(index).ok().and_then(|i| MODES.get(i).copied()) else { return };
    let _ = change_play(|list| {
        list.retain(|g| !matches!(g, settings::PlayGame::Steam { app: a, .. } if *a == app));
        let Some(mode) = mode else { return Ok(format!("{name} is recorded the way Steam describes it again.")) };
        let game = settings::PlayGame::steam_as(app, &name, mode).ok_or("That game can't be chosen.")?;
        settings::add_play(list, game)?;
        Ok(match mode {
            settings::Mode::Play => format!("{name} is recorded as play sessions from now on, starting the next time it is in front."),
            settings::Mode::Matches => format!("Only {name}'s online matches are recorded from now on."),
            settings::Mode::Ignore => format!("{name} isn't recorded from now on."),
        })
    });
}

fn reset_steam_game() {
    let index = unsafe { Rlist_view_get_selected(widget_find(settings_window(), "steam.list")) };
    let Some(chosen) = usize::try_from(index).ok().and_then(|i| PLAY_SHOWN.lock().unwrap().0.get(i).cloned()) else { settings_message("Choose a game in the list first."); return };
    // The saved list can have changed since it was shown, so the game is found again by what it is.
    let _ = change_play(|list| {
        let Some(index) = list.iter().position(|g| g.same(&chosen)) else { return Err(format!("{} was already set back.", chosen.name())) };
        let game = list.remove(index);
        Ok(format!("{} is recorded the way Steam describes it again.", game.name()))
    });
}

fn add_play(game: settings::PlayGame) -> bool {
    let name = game.name().to_string();
    change_play(|list| settings::add_play(list, game).map(|_| format!("{name} is recorded as play sessions from now on, starting the next time it is in front.")))
}

fn add_program_game() {
    match settings::PlayGame::program(&input_text("play.exe"), &input_text("play.name")) {
        Ok(game) => if add_play(game) {
            for name in ["play.exe", "play.name"] { unsafe { Rtext_input_set_text(widget_find(settings_window(), name), cstr("").as_ptr()) } }
        },
        Err(error) => settings_message(&error),
    }
}

fn remove_play_game() {
    let index = unsafe { Rlist_view_get_selected(widget_find(settings_window(), "play.list")) };
    let Some(chosen) = usize::try_from(index).ok().and_then(|i| PLAY_SHOWN.lock().unwrap().1.get(i).cloned()) else { settings_message("Choose a game in the list first."); return };
    // The saved list can have changed since it was shown, so the game is found again by what it is.
    let _ = change_play(|list| {
        let Some(index) = list.iter().position(|g| g.same(&chosen)) else { return Err(format!("{} was already removed.", chosen.name())) };
        let game = list.remove(index);
        Ok(format!("{} is no longer recorded as play sessions. A session already running ends now.", game.name()))
    });
}

/// Whether PlayScope starts at sign-in. None for a copy outside Program Files, which can't.
fn autostart_state() -> Option<bool> {
    let (program_files, system32) = (system::program_files()?, system::system32()?);
    autostart::allowed(&exe_dir(), &program_files).then(|| autostart::is_on(&system32))
}

fn save_autostart() -> Result<(), String> {
    let wanted = checked("autostart");
    match autostart_state() {
        Some(now) if now != wanted => {
            let result = system::system32().ok_or_else(|| "Windows system directory is unavailable.".to_string())
                .and_then(|system32| autostart::set(wanted, &exe_dir(), &system32));
            FILLING.store(true, Ordering::Relaxed);
            ui::show_autostart(settings_window(), autostart_state());
            FILLING.store(false, Ordering::Relaxed);
            result
        }
        _ => Ok(()),
    }
}

/// Tries the server with what is in the form, and says how it went.
fn test_settings(saved: bool) {
    let receiver = SETTINGS_TEST.get_or_init(Default::default);
    if receiver.lock().unwrap().is_some() { return }
    let mut form = saved_settings();
    form.copy_connection(&settings_form());
    let config = match form.config() {
        Ok(config) => config,
        Err(error) => { settings_message(&error); return }
    };
    let (tx, rx) = std::sync::mpsc::channel();
    *receiver.lock().unwrap() = Some(rx);
    unsafe { Rwidget_set_enabled(widget_find(settings_window(), "test"), R_FALSE); }
    settings_message("Testing server access…");
    std::thread::spawn(move || {
        let result = match push::test_connection(&config) {
            Ok(()) if saved => "Saved. This PC is connected. Play a match and it appears on your dashboard.".into(),
            Ok(()) => format!("Connection to {} works.", form.url.trim()),
            Err(error) if saved => format!("Saved, but not connected. {error}"),
            Err(error) => error,
        };
        let _ = tx.send(result);
    });
}

static DIAGNOSTICS_EXPORT: OnceLock<Mutex<Option<std::sync::mpsc::Receiver<String>>>> = OnceLock::new();

fn export_diagnostics() {
    let receiver = DIAGNOSTICS_EXPORT.get_or_init(Default::default);
    if receiver.lock().unwrap().is_some() { return }
    let title = cstr("Export PlayScope diagnostics");
    let default_name = cstr(&format!("playscope-diagnostics-{}.txt", chrono::Local::now().format("%Y-%m-%d-%H%M%S")));
    let ext = cstr("txt");
    let filter_name = cstr("Text files");
    let filter_pat = cstr("*.txt");
    let filter = RFileFilter { name: filter_name.as_ptr(), patterns: filter_pat.as_ptr() };
    let desc = RFileDialogDesc {
        parent: settings_window(),
        title: title.as_ptr(),
        directory: std::ptr::null(),
        file_name: default_name.as_ptr(),
        filters: &filter,
        filter_count: 1,
        default_extension: ext.as_ptr(),
        flags: 0,
    };
    let ptr = unsafe { Rfile_dialog_save(&desc) };
    if ptr.is_null() { return }
    let chosen = unsafe { std::ffi::CStr::from_ptr(ptr) }.to_string_lossy().replace('/', "\\");
    if chosen.is_empty() { return }

    let mut snap = diagnostics::AppSnapshot {
        version: env!("CARGO_PKG_VERSION"),
        is_admin: diagnostics::is_elevated(),
        exe_dir: exe_dir(),
        fps_notice: !FPS_NOTICE.lock().unwrap().text.is_empty(),
        ..Default::default()
    };
    if let Some(status) = STATUS.get() {
        let s = status.lock().unwrap();
        snap.etw_ok = !s.error;
        snap.game_active = s.game.is_some();
        snap.upload_enabled = s.push.enabled;
        snap.queued = s.push.queued;
        snap.upload_error = !s.push.error.is_empty();
    }
    if let Some(agent) = AGENT.get() {
        let a = agent.lock().unwrap();
        snap.server_version = a.dashboard_version.clone();
        snap.server_update = a.dashboard_update.clone();
        snap.upload_secs = a.upload_secs;
    }
    let (tx, rx) = std::sync::mpsc::channel();
    *receiver.lock().unwrap() = Some(rx);
    unsafe { Rwidget_set_enabled(widget_find(settings_window(), "diagnostics.export"), R_FALSE); }
    settings_message("Collecting diagnostics…");
    std::thread::spawn(move || {
        let (info, sensors) = perf::inventory_with_sensors(&snap.exe_dir, &data_dir());
        let probe = perf::nvml::probe();
        let mut report = diagnostics::build_report(&snap, &info, &sensors);
        report.push_str(&probe.format());
        let msg = match std::fs::write(&chosen, report) {
            Ok(()) => format!("Saved diagnostics to {chosen}."),
            Err(e) => format!("Could not save diagnostics: {e}"),
        };
        let _ = tx.send(msg);
    });
}

fn poll_diagnostics_export() {
    let mut receiver = DIAGNOSTICS_EXPORT.get_or_init(Default::default).lock().unwrap();
    if let Some(rx) = receiver.as_ref() {
        let result = match rx.try_recv() {
            Ok(message) => Some(message),
            Err(std::sync::mpsc::TryRecvError::Disconnected) => Some("Diagnostics export stopped. Try again.".into()),
            Err(std::sync::mpsc::TryRecvError::Empty) => None,
        };
        if let Some(message) = result {
            settings_message(&message);
            unsafe { Rwidget_set_enabled(widget_find(settings_window(), "diagnostics.export"), R_TRUE); }
            *receiver = None;
        }
    }
}

fn poll_settings_test() {
    let mut receiver = SETTINGS_TEST.get_or_init(Default::default).lock().unwrap();
    if let Some(rx) = receiver.as_ref() {
        let result = match rx.try_recv() {
            Ok(message) => Some(message),
            Err(std::sync::mpsc::TryRecvError::Disconnected) => Some("Connection test stopped. Try again.".into()),
            Err(std::sync::mpsc::TryRecvError::Empty) => None,
        };
        if let Some(message) = result {
            settings_message(&message);
            unsafe { Rwidget_set_enabled(widget_find(settings_window(), "test"), R_TRUE); }
            *receiver = None;
        }
    }
}

fn fill_settings(form: &settings::Form) {
    *FILLED.lock().unwrap() = (form.url.clone(), form.dashboard.clone());
    let window = settings_window();
    FILLING.store(true, Ordering::Relaxed);
    ui::show_setup(window, !form.enabled);
    fill_immediate(form);
    FILLING.store(true, Ordering::Relaxed);
    unsafe {
        Rcheckbox_set_checked(widget_find(window, "enabled"), form.enabled as i32);
        for (name, value) in [("url", &form.url), ("org", &form.org), ("bucket", &form.bucket), ("token", &form.token), ("pc", &form.pc), ("hotkey", &form.hotkey)] {
            Rtext_input_set_text(widget_find(window, name), cstr(value).as_ptr());
        }
    }
    FILLING.store(false, Ordering::Relaxed);
    set_baseline();
}

/// The switches and lists that apply as soon as they change.
fn fill_immediate(form: &settings::Form) {
    let window = settings_window();
    FILLING.store(true, Ordering::Relaxed);
    unsafe {
        Rcheckbox_set_checked(widget_find(window, "updates"), form.updates as i32);
        Rcheckbox_set_checked(widget_find(window, "overlay"), form.overlay as i32);
        Rcheckbox_set_checked(widget_find(window, "auto_play"), form.auto_play as i32);
        Rcombo_box_set_selected(widget_find(window, "theme"), Theme::ALL.iter().position(|t| *t == form.theme).unwrap_or(0) as i32);
        Rcombo_box_set_selected(widget_find(window, "accent"), Accent::ALL.iter().position(|a| *a == form.accent).unwrap_or(0) as i32);
        Rcombo_box_set_selected(widget_find(window, "overlay.pos"), overlay::Position::parse(&form.overlay_position).index() as i32);
    }
    FILLING.store(false, Ordering::Relaxed);
}

/// Fills the settings page from the saved file, replacing anything typed and not saved.
fn load_settings_page() {
    let form = match std::fs::read_to_string(data_dir().join("push.ini")) {
        Ok(text) => settings::Form::parse_saved(&text),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => settings::Form::default(),
        Err(error) => {
            settings_message(&format!("Could not read settings: {error}. Existing values have not been replaced."));
            return;
        }
    };
    fill_settings(&form);
    fill_play(&form.play);
    FILLING.store(true, Ordering::Relaxed);
    ui::show_autostart(settings_window(), autostart_state());
    FILLING.store(false, Ordering::Relaxed);
}

/// Destination of a section shortcut, after Settings is laid out.
static SETTINGS_TARGET: Mutex<Option<&'static str>> = Mutex::new(None);
/// The page asked for, by the sidebar, a shortcut, the tray or a notice. Shown by the main loop. 0: none.
static PAGE_WANTED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
/// The page shown, as an index of ui::Page::ALL.
static PAGE_SHOWN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

fn open_page(page: ui::Page) {
    PAGE_WANTED.store(ui::Page::ALL.iter().position(|p| *p == page).unwrap_or(0) + 1, Ordering::Relaxed);
}
fn page_shown() -> ui::Page { ui::Page::ALL[PAGE_SHOWN.load(Ordering::Relaxed).min(ui::Page::ALL.len() - 1)] }

/// From the tray, or a link from the dashboard: Settings as saved, in front.
fn show_settings() {
    if !SETTINGS_TEST.get_or_init(Default::default).lock().unwrap().is_some() { settings_message("") }
    if !settings_draft() { load_settings_page() }
    open_page(ui::Page::Settings);
    unsafe { show_window(settings_window()) }
}

// ---------- where the window was ----------

fn geometry_path() -> std::path::PathBuf { data_dir().join("window.ini") }

/// x, y, width, height, as saved when the window was last closed.
fn saved_geometry() -> Option<(i32, i32, i32, i32)> {
    let text = std::fs::read_to_string(geometry_path()).ok()?;
    let n: Vec<i32> = text.split_whitespace().filter_map(|n| n.parse().ok()).collect();
    (n.len() == 4).then(|| (n[0], n[1], n[2], n[3]))
}

fn save_geometry(window: Rid) {
    let (mut x, mut y, mut w, mut h) = (0, 0, 0, 0);
    unsafe {
        if !is_shown(window) { return }
        if let Some(g) = win::geometry() { (x, y, w, h) = g }
        else {
            Rwindow_get_position(window, &mut x, &mut y);
            Rwindow_get_size(window, &mut w, &mut h);
        }
    }
    if w > 0 && h > 0 { let _ = std::fs::write(geometry_path(), format!("{x} {y} {w} {h}\n")); }
}

/// On a screen that is still there: a monitor may have been taken away or moved since. The title bar must show.
fn on_screen(x: i32, y: i32) -> bool {
    use windows_sys::Win32::Graphics::Gdi::{MonitorFromPoint, MONITOR_DEFAULTTONULL};
    use windows_sys::Win32::Foundation::POINT;
    [(x + 60, y + 12), (x + 200, y + 12)].iter().all(|&(x, y)| !unsafe { MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONULL) }.is_null())
}

// ---------- one copy at a time ----------
// Starting PlayScope again, or choosing Connect in the dashboard, leaves a note for the copy already running.

fn request_path() -> std::path::PathBuf { data_dir().join("open-request.txt") }

/// False if PlayScope is already running. Windows drops the name when this process ends.
fn first_copy() -> bool {
    use windows_sys::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
    let name: Vec<u16> = "Local\\PlayScope\0".encode_utf16().collect();
    unsafe {
        let mutex = windows_sys::Win32::System::Threading::CreateMutexW(std::ptr::null(), 0, name.as_ptr());
        mutex.is_null() || GetLastError() != ERROR_ALREADY_EXISTS
    }
}

fn leave_request(link: &str) {
    let temp = request_path().with_extension("tmp");
    if std::fs::write(&temp, link).is_ok() { let _ = std::fs::rename(&temp, request_path()); }
}

/// Any web page can open a Connect link, so this only fills in the form. Nothing changes until Save.
fn poll_request() {
    let Ok(link) = std::fs::read_to_string(request_path()) else { return };
    let _ = std::fs::remove_file(request_path());
    if link.is_empty() { unsafe { show_window(WINDOW.load(Ordering::Relaxed)) } return }
    show_settings();
    *SETTINGS_TARGET.lock().unwrap() = Some("enabled");
    if settings_draft() {
        settings_message("You have unsaved changes. Finish them, then choose Connect this PC again.");
        return;
    }
    match saved_settings().with_link(&link) {
        Some(form) => {
            fill_settings(&form);
            // Filled in, not saved: it waits for Save like anything typed.
            *BASELINE.lock().unwrap() = Some(saved_settings());
            if !has_edits(false) {
                settings_message("This dashboard is already configured. Choose Test connection to check it.");
                return;
            }
            settings_message(&format!("Filled in from your dashboard. If {} is your server, check the name of this PC and choose Save.", form.url.trim()));
        }
        None => settings_message("That link was incomplete, so nothing was filled in. Open the dashboard and choose Connect this PC again."),
    }
}

static WINDOW: AtomicU32 = AtomicU32::new(R_INVALID_ID);
static STATUS: OnceLock<Arc<Mutex<Status>>> = OnceLock::new();

fn icon_rgba() -> Vec<u8> {
    let n = 32u32;
    let mut px = vec![0u8; (n * n * 4) as usize];
    for y in 0..n {
        for x in 0..n {
            let d = ((x as f32 - 15.5).powi(2) + (y as f32 - 15.5).powi(2)).sqrt();
            let a = (15.5 - d).clamp(0.0, 1.0); // anti-aliased disc
            let inner = d < 6.0 || (d > 9.0 && d < 11.0); // dot + ring = "target"
            let c = if inner { [0x12, 0x14, 0x19] } else { [0x3d, 0xd6, 0x8c] };
            let i = ((y * n + x) * 4) as usize;
            px[i..i + 4].copy_from_slice(&[c[0], c[1], c[2], (a * 255.0) as u8]);
        }
    }
    px
}

fn copy_ip() {
    if let Some(t) = STATUS.get().and_then(|s| s.lock().unwrap().ip_text()) {
        unsafe { Rclipboard_set_text(cstr(&t).as_ptr()) }
    }
}

unsafe extern "C" fn on_tray(_: Rid, button: RMouseButton, _: *mut c_void) {
    if button == R_MOUSE_LEFT { show_window(WINDOW.load(Ordering::Relaxed)) }
}
unsafe extern "C" fn on_show(_: Rid, _: *mut c_void) { show_window(WINDOW.load(Ordering::Relaxed)) }
unsafe extern "C" fn on_copy(_: Rid, _: *mut c_void) { copy_ip() }
unsafe extern "C" fn on_open_log(_: Rid, _: *mut c_void) {
    if !log_path().exists() { log_line("(no game servers logged yet)") }
    if let Some(notepad) = system::system32_file("notepad.exe") {
        let _ = std::process::Command::new(notepad).arg(log_path()).spawn();
    }
}
unsafe extern "C" fn on_open_folder(_: Rid, _: *mut c_void) {
    if let Some(explorer) = system::windows_file("explorer.exe") {
        let _ = std::process::Command::new(explorer).arg(data_dir()).spawn();
    }
}
unsafe extern "C" fn on_export_diagnostics(_: Rid, _: *mut c_void) {
    show_settings();
    export_diagnostics();
}
unsafe extern "C" fn on_push_settings(_: Rid, _: *mut c_void) { show_settings(); }
static CHECK_FOR_UPDATES: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// This copy can update itself.
static UPDATES: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
unsafe extern "C" fn on_check_updates(_: Rid, _: *mut c_void) { CHECK_FOR_UPDATES.store(true, Ordering::Relaxed) }
unsafe extern "C" fn on_quit(_: Rid, _: *mut c_void) {
    save_geometry(WINDOW.load(Ordering::Relaxed));
    Rquit(0)
}
// The X button hides to tray instead of quitting. Recording goes on.
unsafe extern "C" fn on_close(window: Rid, _: *mut c_void) -> i32 {
    save_geometry(window);
    Rwindow_hide(window);
    R_FALSE
}

const SETUP_GUIDE: &str = "https://github.com/johnwatso/PlayScope/blob/main/docs/dashboard.md";

/// Or the guide to setting one up, if there isn't one.
/// Explorer opens it as the signed-in user, so the browser doesn't run as administrator like PlayScope does.
fn open_dashboard() {
    let url = saved_settings().dashboard_url().unwrap_or(SETUP_GUIDE.into());
    if let Some(explorer) = system::windows_file("explorer.exe") {
        let _ = std::process::Command::new(explorer).arg(url).spawn();
    }
}

/// The dashboard's own settings, where it is updated. Always the dashboard this PC knows, never an address it sent.
fn open_dashboard_settings() {
    if let Some(url) = saved_settings().dashboard_url() {
        if let Some(explorer) = system::windows_file("explorer.exe") {
            let _ = std::process::Command::new(explorer).arg(format!("{url}/#/settings")).spawn();
        }
    }
}

/// Every 5 s, whether the dashboard has this PC's Live page open, and whether it has an update waiting.
static AGENT: OnceLock<Arc<Mutex<agent::State>>> = OnceLock::new();
fn dashboard_status() -> (Option<String>, bool) {
    AGENT.get().map(|a| {
        let agent = a.lock().unwrap();
        (agent.dashboard_update.clone(), agent.connected())
    }).unwrap_or_default()
}
fn start_heartbeat() {
    let _ = AGENT.set(agent::start(|| {
        let form = read_settings()?;
        // The server being played on, only while neither the provider lists nor an earlier answer place it.
        let server = STATUS.get().and_then(|s| s.lock().unwrap().server.map(|(ip, ..)| ip)).filter(|ip| regions::lookup(*ip).is_none());
        Some((form.dashboard_url()?, form.config().ok()?.pc, server))
    }, || {
        let push = PUSH.get()?.state.lock().ok()?;
        push.enabled.then_some((push.queued, push.last_upload))
    }, |state| {
        push::set_upload_every(state.upload_secs);
        if let Some((ip, location)) = &state.location { regions::learn(*ip, location) }
    }));
}

/// Nobody has saved any settings: not connected, and not chosen to do without.
fn needs_setup() -> bool { !data_dir().join("push.ini").exists() }
fn skip_setup() {
    if !needs_setup() { return }
    if let Err(error) = settings::Form::default().save(&data_dir().join("push.ini")) { log_line(&error) }
}

/// The overlay is turned on in Settings.
static OVERLAY_ON: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Where on the screen the overlay sits (index into overlay::Position::ALL).
static OVERLAY_POS: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
/// Hidden with the shortcut, until it is pressed again or PlayScope restarts.
static OVERLAY_HIDDEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Over the game while one is running, if it is turned on. With Settings open, an example while the switch is on.
fn update_overlay(overlay: &mut overlay::Overlay, status: &Mutex<Status>) {
    overlay.set_position(overlay::Position::from_u8(OVERLAY_POS.load(Ordering::Relaxed)));
    let game = status.lock().unwrap().on_screen;
    let on = OVERLAY_ON.load(Ordering::Relaxed);
    // Without a game there is nothing to see it hide, so a press then would only be confusing later.
    if overlay::PRESSED.swap(false, Ordering::Relaxed) && on && game.is_some() { OVERLAY_HIDDEN.fetch_xor(true, Ordering::Relaxed); }
    if on && game.is_some() && OVERLAY_HIDDEN.load(Ordering::Relaxed) { overlay.hide(); return }
    if on && game.is_some_and(|(pid, readings)| overlay.show_over_game(pid, readings)) { return }
    if settings_open() && unsafe { Rcheckbox_is_checked(widget_find(settings_window(), "overlay")) != 0 } { overlay.show_example() } else { overlay.hide() }
}

/// The window is open on Settings.
fn settings_open() -> bool { page_shown() == ui::Page::Settings && unsafe { is_shown(settings_window()) }
}
unsafe extern "C" fn on_dashboard(_: Rid, _: *mut c_void) { open_dashboard() }

fn startup_error(error: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};
    let message: Vec<u16> = format!("PlayScope could not secure its data and did not start.\n\n{error}")
        .encode_utf16()
        .chain(Some(0))
        .collect();
    let title: Vec<u16> = "PlayScope".encode_utf16().chain(Some(0)).collect();
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            message.as_ptr(),
            title.as_ptr(),
            MB_OK | MB_ICONERROR,
        );
    }
}

fn main() {
    #[cfg(feature = "pictures")]
    { win::pictures(); return }
    #[cfg(not(feature = "pictures"))]
    recorder();
}

fn recorder() {
    let data = match storage::prepare() {
        Ok(data) => data,
        Err(error) => {
            startup_error(&error);
            return;
        }
    };
    DATA_DIR.set(data).expect("the data directory is initialized once");
    if let Err(error) = settings::protect_saved_token(&data_dir().join("push.ini")) {
        startup_error(&error);
        return;
    }
    let link = std::env::args().nth(1).filter(|a| a.starts_with("playscope:")).unwrap_or_default();
    if !first_copy() { leave_request(&link); return }
    let _ = std::fs::remove_file(request_path());
    if !link.is_empty() { leave_request(&link) }
    assistant::init();
    regions::start_refresh(&data_dir());
    let counts: Counts = Default::default();
    let status = STATUS.get_or_init(Default::default).clone();
    { let saved = saved_settings(); AUTO_PLAY.store(saved.auto_play, Ordering::Relaxed); *PLAY_CHOICES.lock().unwrap() = saved.play; }
    let trace = start_trace(counts.clone()).ok();
    status.lock().unwrap().error = trace.is_none();
    let sampler_status = status.clone();
    let sampler_thread = std::thread::spawn(move || sampler(counts, sampler_status));
    start_heartbeat();
    watch_benchmarks();
    manager::start();

    unsafe {
        if Rinit(R_BACKEND_VULKAN) == 0 { return } // no Vulkan driver
        // As big as it was last time, where it was if a screen still shows that place.
        let geometry = saved_geometry();
        let size = geometry.map_or(ui::SIZE, |(.., w, h)| (w, h));
        let mut main_window = ui::Main::create(look(&saved_settings()), env!("CARGO_PKG_VERSION"), size);
        let window = main_window.window;
        WINDOW.store(window, Ordering::Relaxed);
        if let Some((x, y, ..)) = geometry.filter(|g| on_screen(g.0, g.1)) { Rwindow_set_position(window, x, y) }
        let icon = icon_rgba();
        Rwindow_set_icon(window, icon.as_ptr(), 32, 32);
        Rwindow_set_close_callback(window, Some(on_close), std::ptr::null_mut());
        Rwindow_hide(window); // start in the tray; click the tray icon to open

        let tray = Rtray_create();
        Rtray_set_icon(tray, icon.as_ptr(), 32, 32);
        Rtray_set_tooltip(tray, cstr("PlayScope").as_ptr());
        let menu = Rwidget_create(R_WIDGET_MENU);
        let item = |text: &str, cb: unsafe extern "C" fn(Rid, *mut c_void)| {
            Rmenu_item_set_clicked_callback(Rmenu_add_item(menu, cstr(text).as_ptr()), Some(cb), std::ptr::null_mut());
        };
        item("Show PlayScope", on_show);
        item("Open dashboard", on_dashboard);
        item("Settings", on_push_settings);
        Rmenu_add_separator(menu);
        item("Copy game server address", on_copy);
        item("Open log", on_open_log);
        item("Open data folder", on_open_folder);
        item("Export diagnostics…", on_export_diagnostics);
        let updater = updates::Updater::start(&exe_dir());
        UPDATES.store(updater.is_some(), Ordering::Relaxed);
        if updater.is_some() { item("Check for updates", on_check_updates) }
        let mut next_update_check = Instant::now() + Duration::from_secs(60);
        Rmenu_add_separator(menu);
        item("Quit", on_quit);
        Rtray_set_menu(tray, menu);
        Rtray_set_clicked_callback(tray, Some(on_tray), std::ptr::null_mut());

        let _ = ui::OVERLAY_SWITCHED.set(switch_overlay);
        assistant::bind(window);
        for page in ui::Page::ALL { action_bind(&page.action(), move |_, _| open_page(page)) }
        action_bind("dashboard.open", |_, _| open_dashboard());
        action_bind("dashboard.settings", |_, _| open_dashboard_settings());
        for (section, control) in [("connection", "enabled"), ("games", "auto_play"), ("appearance", "theme"), ("overlay", "overlay"), ("system", "diagnostics.export")] {
            action_bind(&format!("settings.{section}"), move |_, _| {
                *SETTINGS_TARGET.lock().unwrap() = Some(control);
                open_page(ui::Page::Settings);
            });
        }
        action_bind("settings.discard", |_, _| { settings_message(""); discard_connection() });
        action_bind("settings.save", |_, _| save_settings());
        action_bind("settings.test", |_, _| test_settings(false));
        // Switches and lists that apply at once.
        action_bind("settings.theme", |_, _| { let theme = chosen("theme", &Theme::ALL); apply_setting(|f| f.theme = theme) });
        action_bind("settings.accent", |_, _| { let accent = chosen("accent", &Accent::ALL); apply_setting(|f| f.accent = accent) });
        action_bind("settings.overlay_pos", |_, _| {
            let pos = chosen("overlay.pos", &overlay::Position::ALL);
            OVERLAY_POS.store(pos.index() as u8, Ordering::Relaxed);
            apply_setting(|f| f.overlay_position = pos.name().into());
        });
        action_bind("settings.auto_play", |_, _| {
            let on = checked("auto_play");
            apply_setting(|f| f.auto_play = on);
            AUTO_PLAY.store(checked("auto_play"), Ordering::Relaxed);
            show_steam_game(&PLAY_CHOICES.lock().unwrap().clone());
        });
        action_bind("settings.updates", |_, _| { let on = checked("updates"); apply_setting(|f| f.updates = on) });
        action_bind("settings.hotkey", |_, _| apply_hotkey());
        action_bind("settings.autostart", |_, _| if !FILLING.load(Ordering::Relaxed) {
            match save_autostart() { Ok(()) => settings_message(""), Err(error) => { log_line(&error); settings_message(&error) } }
        });
        action_bind("updates.check", |_, _| CHECK_FOR_UPDATES.store(true, Ordering::Relaxed));
        action_bind("diagnostics.export", |_, _| export_diagnostics());
        action_bind("setup.skip", |_, _| skip_setup());
        action_bind("fps.fix", |_, _| fix_fps());
        action_bind("steam.pick", |_, _| pick_steam_game());
        action_bind("steam.mode", |_, _| set_steam_mode());
        action_bind("steam.reset", |_, _| reset_steam_game());
        action_bind("play.add_program", |_, _| add_program_game());
        action_bind("play.remove", |_, _| remove_play_game());
        manager::bind_actions();
        if !exe_dir().join("PresentMon.exe").exists() {
            FPS_NOTICE.lock().unwrap().text = format!("FPS isn't being recorded. {}", perf::FpsProblem::Missing);
        }
        // The ZIP download has nothing to update itself with.
        if !UPDATES.load(Ordering::Relaxed) { Rwidget_set_visibility(widget_find(window, "check"), R_COLLAPSED) }
        load_settings_page();
        manager::fill_page();
        // Raven keeps the tray, form state and a working fallback for older displays.
        let mut accessibility: RAccessibilitySettings = std::mem::zeroed();
        Raccessibility_get_system_settings(&mut accessibility);
        let compatibility = accessibility.screen_reader != 0 || accessibility.high_contrast != 0
            || std::env::args_os().nth(1).is_some_and(|a| a == "--classic");
        let _queue = if compatibility { None } else {
            win::attach(geometry.filter(|g| on_screen(g.0, g.1)), look(&saved_settings()), None)
                .map_err(|e| log_line(&format!("Glass unavailable, using the standard window: {e}"))).ok()
        };
        if needs_setup() { show_window(window) }

        let mut shown: Option<(Status, bool, FpsNotice, (Option<String>, bool), settings::Form)> = None;
        let mut overlay = overlay::Overlay::new();
        let mut overlay_read: Option<Instant> = None;
        let mut saved = saved_settings();
        let mut hotkey_refused = String::new();
        let mut history: Option<(Vec<week::Recent>, History)> = None;
        let mut tray_text = String::new();
        while Rwait_frame(0.5) != 0 {
            fields::dispatch();
            poll_settings_test();
            poll_diagnostics_export();
            poll_request();
            manager::poll(&mut main_window);
            main_window.adapt();
            if main_window.page() == ui::Page::Settings {
                ui::show(widget_find(window, "connection.draft"), has_edits(false));
                if let Some(control) = SETTINGS_TARGET.lock().unwrap().take() { main_window.jump(control); win::jump(control) }
            }
            let wanted = PAGE_WANTED.swap(0, Ordering::Relaxed);
            if wanted > 0 {
                // Settings as saved, unless something typed there still waits for Save.
                if ui::Page::ALL[wanted - 1] == ui::Page::Settings && main_window.page() != ui::Page::Settings && !settings_draft() { load_settings_page() }
                if ui::Page::ALL[wanted - 1] == ui::Page::Recordings && main_window.page() != ui::Page::Recordings && !manager::draft() { manager::fill_page() }
                if ui::Page::ALL[wanted - 1] == ui::Page::Tuning { assistant::opened(); }
                main_window.go(ui::Page::ALL[wanted - 1]);
                win::go(ui::Page::ALL[wanted - 1]);
                PAGE_SHOWN.store(wanted - 1, Ordering::Relaxed);
            }
            if REREAD.swap(false, Ordering::Relaxed) || overlay_read.map_or(true, |t| t.elapsed() > Duration::from_secs(1)) {
                overlay_read = Some(Instant::now());
                // Missing or unreadable for a moment, as while an editor replaces it, mustn't change anything.
                if let Some(form) = read_settings() { saved = form }
                *PLAY_CHOICES.lock().unwrap() = saved.play.clone();
                OVERLAY_ON.store(saved.overlay, Ordering::Relaxed);
                OVERLAY_POS.store(overlay::Position::parse(&saved.overlay_position).index() as u8, Ordering::Relaxed);
                AUTO_PLAY.store(saved.auto_play, Ordering::Relaxed);
                win::appearance(look(&saved));
                main_window.set_look(look(&saved)); // Windows may have changed as well
                let wanted = if saved.overlay { settings::hotkey(&saved.hotkey) } else { None };
                if overlay.set_hotkey(wanted) { hotkey_refused.clear() }
                else if hotkey_refused != saved.hotkey {
                    log_line(&format!("Another program uses {}, so it doesn't show or hide the overlay", saved.hotkey));
                    hotkey_refused = saved.hotkey.clone();
                }
            }
            update_overlay(&mut overlay, &status);
            let playing = { let s = status.lock().unwrap(); s.game.is_some() || s.on_screen.is_some() };
            updates::PLAYING.store(playing, Ordering::Relaxed);
            assistant::poll(window, playing && status.lock().unwrap().game.as_deref()!=Some("3DMark"));
            if updates::QUIT.load(Ordering::Relaxed) { break }
            if let Some(updater) = &updater {
                if CHECK_FOR_UPDATES.swap(false, Ordering::Relaxed) { updater.check() }
                if !playing && Instant::now() >= next_update_check {
                    next_update_check = Instant::now() + Duration::from_secs(86400);
                    if saved_settings().updates { updates::look_for_update() }
                }
                // Not while someone is filling in the settings, which would be lost.
                if !playing && !updater.manual_active() && !settings_open() && updates::FOUND.load(Ordering::Relaxed) && !settings_draft() && !manager::draft() && updates::FOUND.swap(false, Ordering::Relaxed) {
                    log_line("Installing an update");
                    updater.install()
                }
            }
            let now = (status.lock().unwrap().clone(), needs_setup(), FPS_NOTICE.lock().unwrap().clone(), dashboard_status(), saved.clone());
            win::refresh();
            if shown.as_ref() == Some(&now) { continue }
            // Reads Steam's files, so not again each second of a match.
            if history.as_ref().map_or(true, |(recent, _)| *recent != now.0.recent) { history = Some((now.0.recent.clone(), history_view(&now.0.recent))) }
            let history_now = history.as_ref().map(|h| &h.1).unwrap();
            let view = view(&now.0, &now.4, now.1, history_now, &now.2, &now.3);
            let state = match &view.live {
                Some(l) => format!("Recording {} · {}", if l.play { "play session" } else { "match" }, view.title),
                None if view.idle && view.fps_notice.as_ref().is_some_and(|(_, fix)| *fix) => "FPS unavailable".into(),
                None if view.dot == Tone::Warn => format!("Waiting for match · {}", view.title),
                None => view.title.clone(),
            };
            let tooltip = format!("PlayScope · {state}\n{}", view.link.text);
            if tooltip != tray_text {
                Rtray_set_tooltip(tray, cstr(&tooltip).as_ptr());
                tray_text = tooltip;
            }
            win::tell(&view);
            main_window.update(view);
            shown = Some(now);
        }
        STOP_SAMPLER.store(true, Ordering::Relaxed);
        UPDATE_GATE.cancel();
        let _ = sampler_thread.join(); // finish the active recording before an update or normal quit
        stability::flush();
        perf::stop_pm_session();
        pusher().park(); // rows still waiting for the next upload are sent next time
        drop(updater);
        win::detach();
        Rshutdown();
    }
    drop(trace); // stops the ETW session
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn public_detection() {
        assert!(is_public("203.0.113.9".parse().unwrap()));
        assert!(!is_public("192.168.1.10".parse().unwrap()));
        assert!(!is_public("100.101.1.1".parse().unwrap()));
        assert!(!is_public("fe80::1".parse().unwrap()));
        assert!(is_public("2606:4700::1".parse().unwrap()));
    }
}
