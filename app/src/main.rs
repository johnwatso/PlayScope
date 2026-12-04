// PlayScope: tray app that identifies game servers and records gaming performance.
// UI: Raven (https://github.com/oscar-soirey/Raven), linked statically.
#![windows_subsystem = "windows"]
use ferrisetw::parser::Parser;
use ferrisetw::provider::Provider;
use ferrisetw::schema_locator::SchemaLocator;
use ferrisetw::trace::UserTrace;
use ferrisetw::EventRecord;
use raven::*;
use std::cell::Cell;
use std::collections::HashMap;
use std::ffi::c_void;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::os::windows::process::CommandExt;
use std::rc::Rc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
mod perf;
mod push;
mod week;
mod settings;
mod tuning;
mod regions;
mod ping;
mod steam;
mod updates;
mod version;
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
        let mut found = HashMap::new();
        let mut ok = Process32FirstW(snap, &mut e);
        while ok != 0 {
            let len = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
            found.insert(e.th32ProcessID, String::from_utf16_lossy(&e.szExeFile[..len]));
            ok = Process32NextW(snap, &mut e);
        }
        CloseHandle(snap);
        found
    }
}

// ---------- capture (ETW kernel network events) ----------

#[derive(Hash, PartialEq, Eq, Clone, Copy)]
struct Key {
    pid: u32,
    ip: IpAddr,
    port: u16,
    udp: bool,
}
type Counts = Arc<Mutex<HashMap<Key, (u64, u64, u64, u64, u64)>>>; // rx packets, tx packets, bytes, longest rx gap, longest tx gap (ms) since last sample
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
    let size: u32 = p.try_parse("size").unwrap_or(0);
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
            if rx { e.3 = e.3.max(gap) } else { e.4 = e.4.max(gap) }
        }
    }
    e.2 += size as u64;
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
        let _ = std::process::Command::new("logman").args(["stop", SESSION, "-ets"])
            .creation_flags(0x0800_0000).output(); // CREATE_NO_WINDOW
        start(counts)
    }).map_err(|e| format!("{e:?}"))
}

// ---------- what the UI shows ----------

#[derive(Clone, Default, PartialEq)]
struct Status {
    error: bool,
    game: Option<String>,
    server: Option<(IpAddr, u16, bool)>,
    pps: u64,
    kbps: u64, // tenths of KB/s, so Status stays PartialEq-friendly
    #[allow(dead_code)]
    last_traffic: Option<Instant>,
    week: String, // 7-day summary from matches.csv
    m: Option<(u64, u64, u64)>, // this match: seconds, stalls, lost packets
    last_event: String,         // e.g. "143 ms lag spike at 20:54:27"
    perf: String,               // e.g. "240 fps · 1% low 180 · GPU hotspot 78°" (when PresentMon / sensors are installed)
    push: String,               // live push state, empty when push.ini isn't set up
}

impl Status {
    fn ip_text(&self) -> Option<String> {
        self.server.map(|(ip, port, _)| match ip {
            IpAddr::V6(a) => format!("[{a}]:{port}"),
            a => format!("{a}:{port}"),
        })
    }
}

// Logs live in C:\ProgramData\Hopwatch, so the exe can sit read-only in Program Files.
fn data_dir() -> std::path::PathBuf {
    let d = std::path::PathBuf::from(std::env::var("ProgramData").unwrap_or_else(|_| r"C:\ProgramData".into())).join("Hopwatch");
    let _ = std::fs::create_dir_all(&d);
    d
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

/// The tuning profile from push.ini ("profile=uv-1050mV"), tagged on every match so the UI can compare
/// stock vs undervolt etc. Read when a match starts. Auto/empty uses AMD driver detection.
fn current_profile() -> String {
    std::fs::read_to_string(data_dir().join("push.ini")).unwrap_or_default().lines()
        .filter_map(|l| l.split_once('=')).find(|(k, _)| k.trim() == "profile")
        .map(|(_, v)| v.trim().replace([',', '"'], " ")).unwrap_or_else(|| "auto".into())
}
// Display-side numbers from PresentMon (column names differ a little between versions, so try each).
const PM_DISPLAY_MS: &[&str] = &["pm_between_display_change_ms"];
const PM_LATENCY: &[&str] = &["pm_display_latency", "pm_display_latency_ms", "pm_until_displayed_ms"];
fn fps_from_ms(ms: Option<f64>) -> Option<f64> { ms.filter(|m| *m > 0.0).map(|m| 1000.0 / m) }
fn pps_row(ip: &str, rx: u64, tx: u64, gap: u64, tx_gap: u64, p: &perf::Second) {
    let sensors: Vec<String> = perf::SENSORS.iter().map(|k| perf::fmt1(p.sensors.get(*k).copied())).collect();
    let extra: Vec<String> = perf::SENSORS_EXTRA.iter().map(|k| perf::fmt_sensor(k, p.sensors.get(*k).copied())).collect();
    let pm = &p.pm;
    let has_pm = pm.frames > 0;
    append("hopwatch-seconds.csv", SECONDS_HEADER, &(format!("{},{ip},{rx},{tx},{gap},{tx_gap},{},{},{},{},{},{},{},{},{}", now_str(),
        perf::fmt1(p.fps), perf::fmt1(p.max_ms.map(|v| v as f64)), sensors.join(","),
        perf::fmt1(fps_from_ms(pm.mean(PM_DISPLAY_MS))), if has_pm { pm.dropped.to_string() } else { String::new() },
        perf::fmt1(pm.mean(&["pm_gpu_busy_ms"])), perf::fmt1(pm.mean(&["pm_cpu_busy_ms"])), perf::fmt1(pm.mean(PM_LATENCY)),
        pm.text("pm_present_mode").unwrap_or("").replace(',', " ")) + "," + &extra.join(",")));
}

// Same second, live to InfluxDB (when push.ini is set up).
fn push_second(g: &str, ip: &str, rx: u64, tx: u64, gap: u64, tx_gap: u64, stall: bool, lost: u64, p: &perf::Second, profile: &str, ping: Option<Option<u32>>) {
    use push::F::*;
    let region = ip.parse::<std::net::SocketAddr>().ok().and_then(|a| region(g, a.ip())).unwrap_or_default();
    let mut f = vec![("rx_pps", Some(I(rx as i64))), ("tx_pps", Some(I(tx as i64))), ("max_rx_gap_ms", Some(I(gap as i64))),
        ("max_tx_gap_ms", Some(I(tx_gap as i64))), ("stall", Some(I(stall as i64))), ("lost_packets", Some(I(lost as i64))),
        ("fps", p.fps.map(N)), ("max_frametime_ms", p.max_ms.map(|v| N(v as f64)))];
    if let Some(result) = ping {
        f.push(("ping_attempt", Some(I(1))));
        f.push(("ping_ms", result.map(|ms| N(ms as f64))));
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
    pusher().send(push::line("hopwatch_second", &[("game", g), ("server", ip), ("region", &region), ("profile", profile)], &f, chrono::Utc::now().timestamp()));
}

// Matches under a minute are lobbies / matchmaking, not games.
const PERF_HEADER: &str = ",fps_avg,fps_1pct_low,fps_01pct_low,cpu_temp_max,gpu_temp_max,gpu_hotspot_max,gpu_power_avg,gpu_driver,\
    fps_displayed_avg,dropped_pct,gpu_busy_avg_ms,display_latency_avg_ms,present_mode,profile";
const NETWORK_HEADER: &str = "start,game,server,rx_packets,estimated_lost_packets,ping_attempts,ping_samples,ping_sum_ms,network_health_samples,network_healthy_samples,network_health_version";
fn matches_header() -> String { format!("{}{PERF_HEADER}", week::Match::HEADER) }

fn finish_match(m: week::Match, p: Option<perf::Session>, start_unix: i64, profile: &str) {
    if m.secs < 60 { return }
    let p = p.as_ref();
    let configured_profile = profile;
    let profile = tuning::profile(profile, &p.map(|p| p.info()).unwrap_or_default());
    let profile = profile.as_str();
    let (fps, low1, low01) = (p.and_then(|p| p.frames.avg_fps()), p.and_then(|p| p.frames.low_fps(1.0)), p.and_then(|p| p.frames.low_fps(0.1)));
    let peak = |k| p.and_then(|p| p.peak(k));
    let gpu_power = p.and_then(|p| p.avg("gpu_power"));
    let driver = p.map(|p| p.driver()).unwrap_or_default().replace(',', " ");
    let avgs = p.map(|p| p.pm_avgs()).unwrap_or_default();
    let avg = |keys: &[&str]| keys.iter().find_map(|k| avgs.iter().find(|a| a.0 == format!("{k}_avg")).map(|a| a.1));
    let fps_shown = fps_from_ms(avg(PM_DISPLAY_MS));
    let (frames, dropped) = p.map_or((0, 0), |p| (p.pm_frames, p.pm_dropped));
    let dropped_pct = (frames > 0).then(|| dropped as f64 * 100.0 / frames as f64);
    let mode = p.and_then(|p| p.pm_mode("pm_present_mode")).unwrap_or_default().replace(',', " ");
    append("matches.csv", &matches_header(), &format!("{},{},{},{},{},{},{},{},{driver},{},{},{},{},{mode},{profile}", m.row(), perf::fmt1(fps), perf::fmt1(low1),
        perf::fmt1(low01), perf::fmt1(peak("cpu_temp")), perf::fmt1(peak("gpu_temp")), perf::fmt1(peak("gpu_hotspot")), perf::fmt1(gpu_power),
        perf::fmt1(fps_shown), perf::fmt1(dropped_pct), perf::fmt1(avg(&["pm_gpu_busy_ms"])), perf::fmt1(avg(PM_LATENCY))));
    append("network-health.csv", NETWORK_HEADER, &format!("{},{},{},{},{},{},{},{},{},{},1", m.start, m.game, m.server,
        m.rx_packets, m.lost, m.ping_attempts, m.ping_samples, m.ping_sum_ms, m.health_samples, m.healthy_samples));
    use push::F::*;
    let region = m.server.parse::<std::net::SocketAddr>().ok().and_then(|a| region(&m.game, a.ip())).unwrap_or_default();
    let gpu = p.map(|p| p.info().get("gpu").cloned().unwrap_or_default()).unwrap_or_default();
    let mut diagnostics = p.map(|p| perf::diagnostic_fields(&p.info())).unwrap_or_default();
    diagnostics.push(("tuning_source".into(), if configured_profile.is_empty() || configured_profile.eq_ignore_ascii_case("auto") { "AMD ADLX" } else { "manual" }.into()));
    let sensor_avgs: Vec<(String, f64)> = perf::all_sensors()
        .flat_map(|k| [(format!("{k}_avg"), p.and_then(|p| p.avg(k))), (format!("{k}_max"), peak(k))])
        .filter_map(|(k, v)| Some((k, v?))).collect();
    let modes: Vec<(String, String)> = p.map(|p| p.pm_text_keys().into_iter().filter_map(|k| Some((format!("{k}_mode"), p.pm_mode(&k)?))).collect())
        .unwrap_or_default();
    pusher().send(push::line("hopwatch_match", &[("game", m.game.as_str()), ("region", &region), ("profile", profile)], &[
        ("server", Some(S(&m.server))), ("minutes", Some(N(m.secs as f64 / 60.0))), ("stalls", Some(I(m.stalls as i64))),
        ("worst_stall_ms", Some(I(m.worst_ms as i64))), ("loss_events", Some(I(m.loss_events as i64))), ("lost_packets", Some(I(m.lost as i64))),
        ("fps_avg", fps.map(N)), ("fps_1pct_low", low1.map(N)), ("fps_01pct_low", low01.map(N)),
        ("cpu_temp_max", peak("cpu_temp").map(N)), ("gpu_temp_max", peak("gpu_temp").map(N)), ("gpu_hotspot_max", peak("gpu_hotspot").map(N)),
        ("gpu_power_avg", gpu_power.map(N)), ("gpu_driver", (!driver.is_empty()).then_some(S(&driver))), ("gpu", (!gpu.is_empty()).then_some(S(&gpu))),
        ("fps_displayed_avg", fps_shown.map(N)), ("pm_frames", (frames > 0).then_some(I(frames as i64))),
        ("pm_dropped", (frames > 0).then_some(I(dropped as i64))), ("dropped_pct", dropped_pct.map(N)),
        ("end_unix", Some(I(start_unix + m.secs as i64))),
        ("collector_version", Some(S(env!("CARGO_PKG_VERSION")))),
        ("rx_packets", Some(I(m.rx_packets as i64))),
        ("ping_attempts", Some(I(m.ping_attempts as i64))), ("ping_samples", Some(I(m.ping_samples as i64))),
        ("ping_sum_ms", Some(I(m.ping_sum_ms as i64))),
        ("network_health_samples", Some(I(m.health_samples as i64))),
        ("network_healthy_samples", Some(I(m.healthy_samples as i64))),
        ("network_health_version", Some(I(1))),
    ].into_iter().chain(sensor_avgs.iter().map(|(k, v)| (k.as_str(), Some(N(*v)))))
     .chain(avgs.iter().map(|(k, v)| (k.as_str(), Some(N(*v)))))
     .chain(diagnostics.iter().map(|(k, v)| (k.as_str(), Some(S(v.as_str())))))
     .chain(modes.iter().map(|(k, v)| (k.as_str(), Some(S(v.as_str())))))
     .collect::<Vec<_>>(), start_unix));
}

// Keeps every file to the last 7 days. Runs on the sampler thread, which is the only writer.
fn prune_files() {
    for name in ["hopwatch-log.txt", "hopwatch-seconds.csv", "matches.csv", "network-health.csv"] {
        let p = data_dir().join(name);
        if let Ok(t) = std::fs::read_to_string(&p) {
            let mut t = week::prune(&t, &cutoff());
            // Older files have a shorter header; new columns were only ever added on the right.
            let header = match name { "network-health.csv" => NETWORK_HEADER.into(), "matches.csv" => matches_header(), "hopwatch-seconds.csv" => SECONDS_HEADER.into(), _ => String::new() };
            if !header.is_empty() && t.lines().next().is_some_and(|h| !h.starts_with(|c: char| c.is_ascii_digit()) && h != header) {
                t = format!("{header}\n{}", t.split_once('\n').map_or("", |x| x.1));
            }
            let _ = std::fs::write(&p, t);
        }
    }
}

fn week_text() -> String {
    week::summary(&std::fs::read_to_string(data_dir().join("matches.csv")).unwrap_or_default(), &cutoff())
}

fn log_line(line: &str) {
    use std::io::Write;
    let stamp = chrono::Local::now().format("%Y-%m-%d %H:%M:%S");
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(log_path()) {
        let _ = writeln!(f, "{stamp}  {line}");
    }
}

// Once a second: pick the busiest public endpoint of a running game.
fn sampler(counts: Counts, status: Arc<Mutex<Status>>) {
    let mut probe = ping::Probe::new();
    let mut steam = steam::Catalog::default();
    let mut last_logged: Option<(String, IpAddr, u16)> = None;
    let mut streak: (Option<(String, IpAddr, u16)>, u32) = (None, 0);
    let mut current: Option<week::Match> = None;
    let mut pruned_at: Option<Instant> = None;
    let mut match_seen = Instant::now(); // last second the match server was the busy endpoint
    let mut perf_s: Option<perf::Session> = None; // FPS + sensors for the current match
    let mut start_unix = 0i64;
    let mut profile = String::new(); // tuning profile for the current match
    loop {
        std::thread::sleep(Duration::from_secs(1));
        if pruned_at.map_or(true, |t| t.elapsed() > Duration::from_secs(3600)) {
            prune_files();
            status.lock().unwrap().week = week_text();
            pruned_at = Some(Instant::now());
        }
        let snap: Vec<_> = counts.lock().unwrap().drain().collect();
        steam.refresh();
        let processes = process_names();
        // Cache only within this sample: PIDs can be reused after a game exits,
        // and a previously unknown process can become identifiable after a catalog refresh.
        let mut names: HashMap<u32, Option<String>> = HashMap::new();
        let mut best: Option<(String, Key, u64, u64)> = None;
        let mut rxtx: HashMap<Key, (u64, u64, u64, u64)> = HashMap::new();
        for (k, (rx, tx, bytes, gap, tx_gap)) in snap {
            rxtx.insert(k, (rx, tx, gap, tx_gap));
            let pkts = rx + tx;
            let game = names.entry(k.pid).or_insert_with(|| {
                // Preserve historical names and support non-Steam Finals/COD installations.
                processes.get(&k.pid).and_then(|exe| game_for(exe)).map(str::to_owned)
                    .or_else(|| steam::process_path(k.pid).as_deref()
                        .and_then(|path| steam.game_for_path(path)).map(str::to_owned))
            }).clone();
            if let Some(g) = game {
                if best.as_ref().map_or(true, |b| pkts > b.2) { best = Some((g, k, pkts, bytes)) }
            }
        }
        let mut s = status.lock().unwrap();
        let ps = pusher().state.lock().unwrap().clone();
        s.push = match (ps.enabled, ps.queued, ps.error.is_empty()) {
            (false, _, _) => String::new(),
            (true, 0, true) => match current_profile() { p if p.is_empty() => "Live push: on".into(), p => format!("Live push: on · profile {p}") },
            (true, q, true) => format!("Live push: sending {q} queued rows"),
            (true, q, false) => format!("Live push: can't reach server, {q} rows queued"),
        };
        match best {
            Some((g, k, pkts, bytes)) => {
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
                        if let Some(m) = current.take() { finish_match(m, perf_s.take(), start_unix, &profile); s.week = week_text(); }
                        current = Some(week::Match::new(now_str(), &g, ip.clone()));
                        probe.start(k.ip);
                        let label = format!("{} {g}", chrono::Local::now().format("%Y-%m-%d %H%M%S"));
                        perf_s = Some(perf::Session::start(&exe_dir(), &data_dir(), k.pid, &label));
                        start_unix = chrono::Utc::now().timestamp();
                        profile = current_profile();
                        s.last_event.clear();
                    }
                    let ps = perf_s.as_mut().map(|p| p.second()).unwrap_or_else(perf::Second::empty);
                    pps_row(&ip, rx, tx, gap, tx_gap, &ps);
                    match_seen = Instant::now();
                    let m = current.as_mut().unwrap();
                    let (stalls, lost) = (m.stalls, m.lost);
                    m.add(rx, gap);
                    let probe_results = probe.poll();
                    for result in &probe_results { m.add_probe(*result); }
                    // ponytail: the loss check judges the second from 2 s ago, so lost_packets lands 2 s late in Grafana.
                    let effective_profile = tuning::profile(&profile, &perf_s.as_ref().map(|p| p.info()).unwrap_or_default());
                    push_second(&g, &ip, rx, tx, gap, tx_gap, week::is_stall(rx, gap), m.lost - lost, &ps, &effective_profile, probe_results.last().copied());
                    s.push = if s.push.is_empty() { format!("GPU tuning: {effective_profile}") } else { format!("{} · GPU tuning: {effective_profile}", s.push) };
                    s.perf = perf_s.as_ref().filter(|p| p.active()).map(|p| {
                        let mut parts = vec![];
                        if let Some(f) = ps.fps { parts.push(format!("{f:.0} fps")) }
                        if let Some(l) = p.frames.low_fps(1.0).filter(|_| p.frames.n > 500) { parts.push(format!("1% low {l:.0}")) }
                        if let Some(t) = ps.sensors.get("gpu_hotspot").or(ps.sensors.get("gpu_temp")) { parts.push(format!("GPU {t:.0}°")) }
                        if let Some(t) = ps.sensors.get("cpu_temp") { parts.push(format!("CPU {t:.0}°")) }
                        parts.join(" · ")
                    }).unwrap_or_default();
                    if m.ping_attempts > 0 {
                        let ping_text = if m.ping_samples > 0 { format!("Ping {:.0} ms avg (ICMP)", m.ping_sum_ms as f64 / m.ping_samples as f64) } else { "Ping unavailable".into() };
                        if !s.perf.is_empty() { s.perf.push_str(" · "); }
                        s.perf.push_str(&ping_text);
                    }
                    let t = chrono::Local::now().format("%H:%M:%S");
                    if m.lost > lost { s.last_event = format!("{} packets lost at {t}", m.lost - lost) }
                    else if m.stalls > stalls { s.last_event = format!("{gap} ms lag spike at {t}") }
                    s.m = Some((m.secs, m.stalls, m.lost));
                }
                // Back in the lobby: the game still talks to its backend, so "no traffic" never comes.
                if streak.1 < 3 && match_seen.elapsed() > Duration::from_secs(15) {
                    probe.stop();
                    if let Some(m) = current.take() { finish_match(m, perf_s.take(), start_unix, &profile); s.week = week_text(); s.m = None; s.last_event.clear(); s.perf.clear(); }
                }
                s.game = Some(g);
                s.server = Some((k.ip, k.port, k.udp));
                s.pps = pkts;
                s.kbps = bytes * 10 / 1024;
                s.last_traffic = Some(Instant::now());
            }
            None => {
                s.pps = 0;
                s.kbps = 0;
                if s.last_traffic.is_some_and(|t| t.elapsed() > Duration::from_secs(15)) {
                    probe.stop();
                    if let Some(m) = current.take() { finish_match(m, perf_s.take(), start_unix, &profile) }
                    let (error, push) = (s.error, std::mem::take(&mut s.push));
                    *s = Status { error, push, week: week_text(), ..Default::default() }; // left the match / closed the game
                    names.clear();
                }
            }
        }
    }
}

// ---------- window + tray (Raven) ----------

const WINDOW_XML: &str = r##"
<Window Title="PlayScope" Width="420" Height="540" Resizable="false" Theme="WindowsDark" Backdrop="Mica">
  <VBox Spacing="12" Slot.Padding="18">
    <HBox Spacing="8">
      <Border Name="dot" CornerRadius="4" Background="#8A909C" Slot.VAlign="Center"><Spacer Width="8" Height="8"/></Border>
      <Label Name="title" Text="Waiting for game traffic" TextSize="14"/>
    </HBox>
    <Border CornerRadius="12" Background="#FFFFFF12" Padding="16">
      <VBox Spacing="4">
        <Label Text="SERVER" TextSize="11" Color="#8A909C"/>
        <HBox Spacing="8">
          <Label Name="ip" Text="-" TextSize="22" Font="C:/Windows/Fonts/consola.ttf" Selectable="true" Slot.VAlign="Center"/>
          <Spacer Slot.Fill="1"/>
          <Button Name="copy" Text="Copy IP" OnClicked="copy"/>
        </HBox>
        <Label Name="detail" Text="Join a match and the server shows up here" TextSize="12" Color="#8A909C"/>
      </VBox>
    </Border>
    <Border CornerRadius="12" Background="#FFFFFF12" Padding="16">
      <VBox Spacing="6">
        <Label Text="THIS MATCH" TextSize="11" Color="#8A909C"/>
        <HBox Spacing="8">
          <VBox Spacing="0" Slot.Fill="1">
            <Label Name="mtime" Text="-" TextSize="22"/>
            <Label Text="time" TextSize="11" Color="#8A909C"/>
          </VBox>
          <VBox Spacing="0" Slot.Fill="1">
            <Label Name="mstalls" Text="-" TextSize="22"/>
            <Label Text="lag spikes" TextSize="11" Color="#8A909C"/>
          </VBox>
          <VBox Spacing="0" Slot.Fill="1">
            <Label Name="mlost" Text="-" TextSize="22"/>
            <Label Text="packets lost" TextSize="11" Color="#8A909C"/>
          </VBox>
        </HBox>
        <Label Name="mlast" Text=" " TextSize="12" Color="#8A909C"/>
        <Label Name="mperf" Text=" " TextSize="12" Color="#8A909C"/>
      </VBox>
    </Border>
    <VBox Spacing="4">
      <Label Text="LAST 7 DAYS" TextSize="11" Color="#8A909C"/>
      <Label Name="week" Text="No matches in the last 7 days" TextSize="12"/>
    </VBox>
    <Label Name="push" Text=" " TextSize="11" Color="#8A909C"/>
    <Button Text="Server settings" OnClicked="settings.open"/>
  </VBox>
</Window>"##;

const SETTINGS_XML: &str = r##"
<Window Title="PlayScope · Server settings" Width="540" Height="856" Resizable="false" Theme="WindowsDark" Backdrop="Mica">
  <VBox Spacing="10" Slot.Padding="24">
    <Label Text="Connect your dashboard" TextSize="22"/>
    <Label Text="Use your InfluxDB server address and a write-only API token." Wrap="true" TextSize="12" Color="#A6ADB9"/>
    <Checkbox Name="enabled" Text="Upload gaming and network performance"/>
    <Label Text="PC name (how this PC appears in the dashboard)" TextSize="12"/>
    <TextInput Name="pc" Placeholder="Windows computer name" MaxLength="64" Height="34"/>
    <Label Text="InfluxDB server URL" TextSize="12"/>
    <TextInput Name="url" Placeholder="http://192.168.1.10:8086" MaxLength="256" Height="34"/>
    <Label Text="HTTP on your LAN or VPN. Use port 8086, not the dashboard port." Wrap="true" TextSize="11" Color="#A6ADB9"/>
    <Label Text="Organization" TextSize="12"/>
    <TextInput Name="org" MaxLength="256" Height="34"/>
    <Label Text="Bucket" TextSize="12"/>
    <TextInput Name="bucket" MaxLength="256" Height="34"/>
    <Label Text="Write-only API token" TextSize="12"/>
    <TextInput Name="token" Password="true" MaxLength="4096" Height="34"/>
    <Label Text="GPU tuning label (auto detects AMD settings)" TextSize="12"/>
    <TextInput Name="profile" Placeholder="auto, stock, undervolt, overclock or a custom tag" MaxLength="128" Height="34"/>
    <HBox Spacing="6">
      <Button Text="Auto" OnClicked="tag.auto"/>
      <Button Text="Stock" OnClicked="tag.stock"/>
      <Button Text="Undervolt" OnClicked="tag.undervolt"/>
      <Button Text="Overclock" OnClicked="tag.overclock"/>
      <Button Text="OC + UV" OnClicked="tag.combined"/>
    </HBox>
    <Label Text="Auto needs the AMD part of the installer and an AMD card. Otherwise it records unknown." Wrap="true" TextSize="11" Color="#A6ADB9"/>
    <Checkbox Name="updates" Text="Install updates automatically, when no game is running"/>
    <Label Name="message" Text="No server? Leave uploads off and use PlayScope on its own." Wrap="true" TextSize="12" Slot.Fill="1"/>
    <Label Text="Test connection writes one diagnostic point to your bucket." Wrap="true" TextSize="11" Color="#A6ADB9"/>
    <HBox Spacing="8">
      <Button Name="test" Text="Test connection" OnClicked="settings.test"/>
      <Spacer Slot.Fill="1"/>
      <Button Text="Close" OnClicked="settings.close"/>
      <Button Text="Save settings" Style="Primary" OnClicked="settings.save"/>
    </HBox>
  </VBox>
</Window>"##;

unsafe fn is_shown(window: Rid) -> bool {
    let mut native: RNativeWindow = std::mem::zeroed();
    window != R_INVALID_ID && Rwindow_get_native_handle(window, &mut native) != 0
        && windows_sys::Win32::UI::WindowsAndMessaging::IsWindowVisible(native.window as _) != 0
}

static SETTINGS_WINDOW: AtomicU32 = AtomicU32::new(R_INVALID_ID);
static SETTINGS_TEST: OnceLock<Mutex<Option<std::sync::mpsc::Receiver<String>>>> = OnceLock::new();

fn settings_form() -> settings::Form {
    let window = SETTINGS_WINDOW.load(Ordering::Relaxed);
    let text = |name| unsafe {
        let ptr = Rtext_input_get_text(widget_find(window, name));
        if ptr.is_null() { String::new() } else { std::ffi::CStr::from_ptr(ptr).to_string_lossy().into_owned() }
    };
    settings::Form {
        enabled: unsafe { Rcheckbox_is_checked(widget_find(window, "enabled")) != 0 },
        updates: unsafe { Rcheckbox_is_checked(widget_find(window, "updates")) != 0 },
        url: text("url"), org: text("org"), bucket: text("bucket"), token: text("token"), profile: text("profile"), pc: text("pc"),
    }
}

fn settings_message(message: &str) {
    let window = SETTINGS_WINDOW.load(Ordering::Relaxed);
    if window != R_INVALID_ID { set_label(widget_find(window, "message"), message); }
}

fn save_settings() {
    match settings_form().save(&data_dir().join("push.ini")) {
        Ok(()) => settings_message("Saved. Upload settings apply within seconds; profile changes apply to the next match."),
        Err(error) => settings_message(&error),
    }
}

fn test_settings() {
    let receiver = SETTINGS_TEST.get_or_init(Default::default);
    if receiver.lock().unwrap().is_some() { return }
    let form = settings_form();
    let config = match form.config() {
        Ok(config) => config,
        Err(error) => { settings_message(&error); return }
    };
    let (tx, rx) = std::sync::mpsc::channel();
    *receiver.lock().unwrap() = Some(rx);
    unsafe { Rwidget_set_enabled(widget_find(SETTINGS_WINDOW.load(Ordering::Relaxed), "test"), R_FALSE); }
    settings_message("Testing server access…");
    std::thread::spawn(move || {
        let result = match push::test_connection(&config) {
            Ok(()) => format!("Connected to {}. Write access confirmed. Save settings to apply this configuration.", form.url.trim()),
            Err(error) => error,
        };
        let _ = tx.send(result);
    });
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
            unsafe { Rwidget_set_enabled(widget_find(SETTINGS_WINDOW.load(Ordering::Relaxed), "test"), R_TRUE); }
            *receiver = None;
        }
    }
}

fn fill_settings(form: &settings::Form) {
    let window = SETTINGS_WINDOW.load(Ordering::Relaxed);
    unsafe {
        Rcheckbox_set_checked(widget_find(window, "enabled"), form.enabled as i32);
        Rcheckbox_set_checked(widget_find(window, "updates"), form.updates as i32);
        for (name, value) in [("url", &form.url), ("org", &form.org), ("bucket", &form.bucket), ("token", &form.token), ("profile", &form.profile), ("pc", &form.pc)] {
            Rtext_input_set_text(widget_find(window, name), cstr(value).as_ptr());
        }
    }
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
    if link.is_empty() { unsafe { Rwindow_show(WINDOW.load(Ordering::Relaxed)) } return }
    show_settings();
    let saved = std::fs::read_to_string(data_dir().join("push.ini")).map(|t| settings::Form::parse(&t)).unwrap_or_default();
    match saved.with_link(&link) {
        Some(form) => {
            fill_settings(&form);
            settings_message(&format!("Filled in from your dashboard. If {} is your server, check the PC name and choose Save settings.", form.url.trim()));
        }
        None => settings_message("That link was incomplete, so nothing was filled in. Open the dashboard and choose Connect this PC again."),
    }
}

fn show_settings() {
    unsafe {
        let mut window = SETTINGS_WINDOW.load(Ordering::Relaxed);
        if window == R_INVALID_ID {
            window = window_from_xml(SETTINGS_XML);
            SETTINGS_WINDOW.store(window, Ordering::Relaxed);
            let icon = icon_rgba();
            Rwindow_set_icon(window, icon.as_ptr(), 32, 32);
            Rwindow_set_close_callback(window, Some(on_close), std::ptr::null_mut());
        }
        let form = match std::fs::read_to_string(data_dir().join("push.ini")) {
            Ok(text) => settings::Form::parse(&text),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => settings::Form::default(),
            Err(error) => {
                settings_message(&format!("Could not read settings: {error}. Existing values have not been replaced."));
                Rwindow_show(window);
                return;
            }
        };
        fill_settings(&form);
        if SETTINGS_TEST.get_or_init(Default::default).lock().unwrap().is_none() {
            settings_message("No server? Leave uploads off and use PlayScope on its own.");
        }
        Rwindow_show(window);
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
    if button == R_MOUSE_LEFT { Rwindow_show(WINDOW.load(Ordering::Relaxed)) }
}
unsafe extern "C" fn on_show(_: Rid, _: *mut c_void) { Rwindow_show(WINDOW.load(Ordering::Relaxed)) }
unsafe extern "C" fn on_copy(_: Rid, _: *mut c_void) { copy_ip() }
unsafe extern "C" fn on_open_log(_: Rid, _: *mut c_void) {
    if !log_path().exists() { log_line("(no game servers logged yet)") }
    let _ = std::process::Command::new("notepad.exe").arg(log_path()).spawn();
}
unsafe extern "C" fn on_open_folder(_: Rid, _: *mut c_void) {
    let _ = std::process::Command::new("explorer.exe").arg(data_dir()).spawn();
}
unsafe extern "C" fn on_push_settings(_: Rid, _: *mut c_void) { show_settings(); }
static CHECK_FOR_UPDATES: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
unsafe extern "C" fn on_check_updates(_: Rid, _: *mut c_void) { CHECK_FOR_UPDATES.store(true, Ordering::Relaxed) }
unsafe extern "C" fn on_quit(_: Rid, _: *mut c_void) {
    perf::stop_pm_session(); // PresentMon exits when its trace stops
    Rquit(0)
}
// The X button hides to tray instead of quitting.
unsafe extern "C" fn on_close(window: Rid, _: *mut c_void) -> i32 {
    Rwindow_hide(window);
    R_FALSE
}

fn set_label(w: Rid, s: &str) { unsafe { Rlabel_set_text(w, cstr(s).as_ptr()) } }

fn main() {
    let link = std::env::args().nth(1).filter(|a| a.starts_with("playscope:")).unwrap_or_default();
    if !first_copy() { leave_request(&link); return }
    let _ = std::fs::remove_file(request_path());
    if !link.is_empty() { leave_request(&link) }
    regions::start_refresh(&data_dir());
    let counts: Counts = Default::default();
    let status = STATUS.get_or_init(Default::default).clone();
    let trace = start_trace(counts.clone()).ok();
    status.lock().unwrap().error = trace.is_none();
    { let s = status.clone(); std::thread::spawn(move || sampler(counts, s)); }

    unsafe {
        if Rinit(R_BACKEND_VULKAN) == 0 { return } // no Vulkan driver
        let window = window_from_xml(WINDOW_XML);
        WINDOW.store(window, Ordering::Relaxed);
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
        item("Show", on_show);
        item("Copy server IP", on_copy);
        item("Open log", on_open_log);
        item("Open log folder", on_open_folder);
        item("Server settings", on_push_settings);
        let updater = updates::Updater::start(&exe_dir());
        if updater.is_some() { item("Check for updates", on_check_updates) }
        let mut next_update_check = Instant::now() + Duration::from_secs(60);
        Rmenu_add_separator(menu);
        item("Quit", on_quit);
        Rtray_set_menu(tray, menu);
        Rtray_set_clicked_callback(tray, Some(on_tray), std::ptr::null_mut());

        let (dot, title, ip, detail, copy, week_lbl) = (
            widget_find(window, "dot"), widget_find(window, "title"), widget_find(window, "ip"),
            widget_find(window, "detail"), widget_find(window, "copy"), widget_find(window, "week"),
        );
        let (mtime, mstalls, mlost, mlast) = (
            widget_find(window, "mtime"), widget_find(window, "mstalls"), widget_find(window, "mlost"), widget_find(window, "mlast"),
        );
        let (mperf, push_lbl) = (widget_find(window, "mperf"), widget_find(window, "push"));
        let copied_at: Rc<Cell<Option<Instant>>> = Default::default();
        { let c = copied_at.clone(); action_bind("copy", move |_, _| { copy_ip(); c.set(Some(Instant::now())) }); }

        action_bind("settings.open", |_, _| show_settings());
        action_bind("settings.save", |_, _| save_settings());
        for (action, tag) in [("tag.auto", "auto"), ("tag.stock", "stock"), ("tag.undervolt", "undervolt"), ("tag.overclock", "overclock"), ("tag.combined", "overclock + undervolt")] {
            action_bind(action, move |_, _| {
                Rtext_input_set_text(widget_find(SETTINGS_WINDOW.load(Ordering::Relaxed), "profile"), cstr(tag).as_ptr());
                settings_message("Tag selected. Save settings to apply it to future matches.");
            });
        }
        action_bind("settings.test", |_, _| test_settings());
        action_bind("settings.close", |_, _| { Rwindow_hide(SETTINGS_WINDOW.load(Ordering::Relaxed)); });
        if !data_dir().join("push.ini").exists() {
            Rwindow_show(window);
            show_settings();
        }

        let mut shown: Option<Status> = None;
        let mut copied_shown = false;
        while Rwait_frame(0.5) != 0 {
            poll_settings_test();
            poll_request();
            let playing = status.lock().unwrap().game.is_some();
            updates::PLAYING.store(playing, Ordering::Relaxed);
            if updates::QUIT.load(Ordering::Relaxed) { perf::stop_pm_session(); break }
            if let Some(updater) = &updater {
                if CHECK_FOR_UPDATES.swap(false, Ordering::Relaxed) { updater.check() }
                if !playing && Instant::now() >= next_update_check {
                    next_update_check = Instant::now() + Duration::from_secs(86400);
                    if std::fs::read_to_string(data_dir().join("push.ini")).map_or(true, |t| settings::Form::parse(&t).updates) { updates::look_for_update() }
                }
                // Not while someone is filling in the settings, which would be lost.
                if !playing && !is_shown(SETTINGS_WINDOW.load(Ordering::Relaxed)) && updates::FOUND.swap(false, Ordering::Relaxed) {
                    log_line("Installing an update");
                    updater.install()
                }
            }
            let copied = copied_at.get().is_some_and(|t| t.elapsed() < Duration::from_millis(1500));
            if copied != copied_shown {
                Rbutton_set_text(copy, cstr(if copied { "Copied" } else { "Copy IP" }).as_ptr());
                copied_shown = copied;
            }
            let s = status.lock().unwrap().clone();
            if shown.as_ref() == Some(&s) { continue }

            let (rgb, t) = match (s.error, s.game.as_deref()) {
                (true, _) => ((0.94, 0.36, 0.36), "Not running as administrator".to_string()),
                (false, Some(g)) if s.pps > 0 => ((0.24, 0.84, 0.55), g.to_string()),
                (false, Some(g)) => ((0.91, 0.70, 0.23), format!("{g} - idle")),
                (false, None) => ((0.54, 0.56, 0.61), "Waiting for game traffic".to_string()),
            };
            Rborder_set_background(dot, rgb.0, rgb.1, rgb.2, 1.0);
            set_label(title, &t);
            set_label(ip, s.ip_text().as_deref().unwrap_or("-"));
            set_label(detail, &match (s.error, s.server) {
                (true, _) => "Close this and restart it as administrator".to_string(),
                (false, Some((addr, _, _))) => {
                    let r = s.game.as_deref().and_then(|g| region(g, addr)).map(|r| format!("{r} · ")).unwrap_or_default();
                    format!("{r}UDP · {} pkt/s · {:.1} KB/s", s.pps, s.kbps as f64 / 10.0)
                }
                (false, None) => "Join a match and the server shows up here".to_string(),
            });
            Rwidget_set_enabled(copy, s.server.is_some() as i32);
            if !s.week.is_empty() { set_label(week_lbl, &s.week) }
            // Grey when clean, amber for late packets, red for packets that never arrived.
            let tint = |w: Rid, n: Option<u64>, (r, g, b): (f32, f32, f32)| {
                set_label(w, &n.map_or("-".into(), |n| n.to_string()));
                let (r, g, b) = if n.unwrap_or(0) > 0 { (r, g, b) } else { (0.92, 0.93, 0.95) };
                Rlabel_set_color(w, r, g, b, 1.0);
            };
            set_label(mtime, &s.m.map_or("-".into(), |(t, _, _)| format!("{}:{:02}", t / 60, t % 60)));
            tint(mstalls, s.m.map(|m| m.1), (0.91, 0.70, 0.23));
            tint(mlost, s.m.map(|m| m.2), (0.94, 0.36, 0.36));
            set_label(mperf, if s.perf.is_empty() { " " } else { &s.perf });
            set_label(push_lbl, if s.push.is_empty() { " " } else { &s.push });
            set_label(mlast, if s.last_event.is_empty() { if s.m.is_some() { "Clean so far" } else { " " } } else { &s.last_event });
            shown = Some(s);
        }
        drop(updater);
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
