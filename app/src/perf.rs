// FPS (PresentMon) and hardware sensors (LibreHardwareMonitor) during a match. Both are optional.
// Inventory runs once per match even without the sensor DLL. Optional helpers sit next to playscope.exe:
//   PresentMon.exe                    -> every PresentMon metric (FPS, lows, CPU/GPU busy, display and input latency,
//                                        dropped frames, present mode...). Reads Windows' own ETW present events, never
//                                        touches the game. The raw per-frame CSV is kept in frames\ for recent matches.
//   lhm\LibreHardwareMonitorLib.dll   -> CPU / GPU temps, power, clocks, load, plus the GPU driver version
// Pure logic tests run on any OS: rustc --edition 2021 --test src/perf.rs -o /tmp/perf && /tmp/perf
use std::collections::{HashMap, VecDeque};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[path = "display.rs"]
pub mod display;
#[path = "nvml.rs"]
pub mod nvml;

const PM_SESSION: &str = "HopwatchFPS";
const FRAMES_CAP: u64 = 2 << 30; // raw per-frame CSVs kept until frames\ passes 2 GB (oldest go first)

/// Every capture option that works without extra hardware ("all of PresentMon's data").
const PM_ARGS: &[&str] = &["--output_stdout", "--no_console_stats", "--terminate_on_proc_exit", "--stop_existing_session",
    "--track_gpu_video", "--track_frame_type", "--track_app_timing", "--track_pc_latency", "--track_hybrid_present",
    "--write_display_metadata"];

/// PresentMon columns that are ids or timestamps rather than per-frame measurements.
const PM_SKIP: &[&str] = &["Application", "ProcessID", "SwapChainAddress", "PresentFlags", "CPUStartTime", "CPUStartQPC",
    "CPUStartQPCTime", "CPUStartDateTime", "CPUStartTimeInMs", "AnimationTime", "VidPnSourceId", "LayerIndex", "PresentId",
    "TimeInSeconds", "TimeInMs"];

/// Sensor keys, in CSV column order. The PowerShell side maps LibreHardwareMonitor names onto these.
pub const SENSORS: [&str; 9] =
    ["cpu_temp", "cpu_power", "cpu_load", "gpu_temp", "gpu_hotspot", "gpu_power", "gpu_clock", "gpu_load", "gpu_vram_mb"];
/// Added later (for checking undervolts); their CSV columns sit at the end of each row.
pub const SENSORS_EXTRA: [&str; 18] = ["gpu_voltage", "gpu_mem_clock", "gpu_fan_rpm", "cpu_clock", "cpu_clock_eff", "cpu_vid_max",
    "gpu_fan_pct", "gpu_memory_temp", "ram_load", "sensor_poll_ms",
    "fan_1_rpm", "fan_2_rpm", "fan_3_rpm", "fan_4_rpm", "fan_5_rpm", "fan_6_rpm", "fan_7_rpm", "fan_8_rpm"];
/// Bounded, non-identifying metadata: never upload a complete process list or registry inventory.
pub fn diagnostic_fields(info: &HashMap<String, String>) -> Vec<(String, String)> {
    let allowed = ["cpu", "cpu_cores", "cpu_threads", "ram_gb", "windows", "power_plan", "tools_installed", "tools_running",
        "tuning_status", "tuning_gpu", "tuning_factory", "tuning_auto_uv", "tuning_auto_oc", "tuning_auto_vram_oc", "tuning_preset",
        "tuning_voltage_mv", "tuning_default_voltage_mv", "tuning_max_frequency_mhz", "tuning_default_max_frequency_mhz",
        "tuning_min_frequency_mhz", "tuning_vram_max_mhz", "tuning_default_vram_max_mhz", "tuning_memory_timing",
        "tuning_power_limit_pct", "tuning_default_power_limit_pct", "tuning_device_id", "tuning_subsystem_id",
        "tuning_default_min_frequency_mhz", "tuning_zero_rpm", "tuning_fan_curve", "tuning_target_fan", "tuning_min_fan",
        "tuning_acoustic_limit", "tuning_power_limit_mw", "tuning_default_power_limit_mw", "tuning_mixed", "tuning_incomplete", "tuning_checks",
        "diagnostics_status", "sensors_status", "sensors_error", "nvml_status", "fan_1_name", "fan_2_name", "fan_3_name", "fan_4_name", "fan_5_name", "fan_6_name", "fan_7_name", "fan_8_name"];
    allowed.iter().filter_map(|k| {
        let value: String = info.get(*k)?.chars().filter(|c| !c.is_control()).take(1024).collect();
        (!value.is_empty()).then(|| (k.to_string(), value))
    }).collect()
}
/// How the graphics card is tuned, from the driver settings read when a match starts: "Stock", "OC", "UV" or
/// "OC + UV", or for anything else changed "Preset: rage", "Lower power limit" or "Custom". None when the
/// driver settings weren't read, or were read from another card. On NVIDIA cards only the power limit is known.
/// Live voltage and installed tuning tools are never used to guess.
pub fn tuning_label(i: &HashMap<String, String>) -> Option<String> {
    if i.get("tuning_status").map(String::as_str) != Some("available") { return None }
    let text = |k: &str| i.get(k).map(|v| v.trim()).filter(|v| !v.is_empty());
    if let (Some(gpu), Some(tuned)) = (text("gpu"), text("tuning_gpu")) { if !gpu.eq_ignore_ascii_case(tuned) { return None } }
    let flag = |k: &str| text(k).is_some_and(|v| v.eq_ignore_ascii_case("true"));
    // Factory settings win: the driver can still report saved values that aren't in use.
    if flag("tuning_factory") { return Some("Stock".into()) }
    let num = |k: String| text(&k).and_then(|v| v.parse::<f64>().ok());
    let change = |k: &str| match (num(format!("tuning_{k}")), num(format!("tuning_default_{k}"))) { (Some(now), Some(default)) => now - default, _ => 0.0 };
    let uv = flag("tuning_auto_uv") || change("voltage_mv") < 0.0;
    let oc = flag("tuning_auto_oc") || flag("tuning_auto_vram_oc") || change("max_frequency_mhz") > 0.0 || change("vram_max_mhz") > 0.0
        || change("power_limit_pct") > 0.0;
    Some(match (oc, uv) {
        (true, true) => "OC + UV".into(),
        (true, false) => "OC".into(),
        (false, true) => "UV".into(),
        _ if text("tuning_preset").is_some() => format!("Preset: {}", text("tuning_preset")?),
        _ if change("power_limit_pct") < 0.0 => "Lower power limit".into(),
        _ if text("tuning_factory").is_some_and(|v| v.eq_ignore_ascii_case("false")) => "Custom".into(),
        _ => return None,
    })
}
/// Adrenalin version on an AMD card, NVIDIA's version (566.36) on an NVIDIA card, else the Windows driver version.
pub fn driver_version(i: &HashMap<String, String>) -> String {
    ["adrenalin", "nvidia", "driver"].iter().find_map(|k| i.get(*k).filter(|s| !s.is_empty())).cloned().unwrap_or_default()
}
pub fn all_sensors() -> impl Iterator<Item = &'static str> { SENSORS.iter().chain(SENSORS_EXTRA.iter()).copied() }
/// Voltages need 3 decimals; everything else 1.
pub fn fmt_sensor(key: &str, v: Option<f64>) -> String {
    if key.contains("volt") || key.contains("vid") { v.map(|v| format!("{v:.3}")).unwrap_or_default() } else { fmt1(v) }
}

// ---------- frame times ----------

/// Frame-time histogram in 0.1 ms bins up to 250 ms, so a long match at 480 fps costs 10 KB, not megabytes.
pub struct Frames { bins: Vec<u32>, pub n: u64, total_ms: f64 }

impl Frames {
    pub fn new() -> Self { Frames { bins: vec![0; 2501], n: 0, total_ms: 0.0 } }
    pub fn add(&mut self, ms: f32) {
        if !(ms > 0.0) { return }
        self.bins[((ms * 10.0) as usize).min(2500)] += 1;
        self.n += 1;
        self.total_ms += ms as f64;
    }
    /// Frames presented / time spent presenting them.
    pub fn avg_fps(&self) -> Option<f64> { (self.n > 0).then(|| self.n as f64 * 1000.0 / self.total_ms) }
    /// "1% low" = FPS at the 99th-percentile frame time (pct = 1.0); 0.1% low with pct = 0.1.
    pub fn low_fps(&self, pct: f64) -> Option<f64> {
        if self.n == 0 { return None }
        let want = (self.n as f64 * (1.0 - pct / 100.0)).ceil().max(1.0) as u64;
        let mut seen = 0u64;
        for (i, &c) in self.bins.iter().enumerate() {
            seen += c as u64;
            if seen >= want { return Some(1000.0 / ((i as f64 + 0.5) / 10.0)) }
        }
        None
    }
}

// ---------- stutter ----------

/// The rule version. Change it whenever what counts as a stutter changes, so old and new counts aren't compared.
const STUTTER_VERSION: u64 = 1;
/// Upload fields and CSV columns, in the order of `Stutters::values`.
pub const STUTTER_COLUMNS: &str = "stutter_version,stutter_count,stutter_gpu,stutter_cpu,stutter_unclear,stutter_observed_frames,stutter_observed_seconds,stutter_observed_ms";
const STUTTER_HISTORY: usize = 120; // frames a new one is compared with
const STUTTER_WARMUP: usize = 30;   // frames needed before judging any

/// One frame's times from PresentMon, in ms. Missing or impossible values are None.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Timing { pub frame: Option<f64>, pub gpu: Option<f64>, pub cpu: Option<f64> }

/// Stutters among the frames that could be judged. `count` is always `gpu + cpu + unclear`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stutters { pub count: u64, pub gpu: u64, pub cpu: u64, pub unclear: u64, pub frames: u64, pub seconds: u64, pub ms: u64 }

impl Stutters {
    fn add(&mut self, o: &Stutters) {
        self.count += o.count;
        self.gpu += o.gpu;
        self.cpu += o.cpu;
        self.unclear += o.unclear;
        self.frames += o.frames;
        self.seconds += o.seconds;
        self.ms += o.ms;
    }
    /// None when no frame was judged: "not measured" must never look like "no stutters".
    fn values(&self) -> Option<[u64; 8]> {
        (self.frames > 0).then_some([STUTTER_VERSION, self.count, self.gpu, self.cpu, self.unclear, self.frames, self.seconds, self.ms])
    }
    /// Every column in `STUTTER_COLUMNS`, or nothing at all.
    pub fn fields(&self) -> Vec<(&'static str, u64)> { self.values().map(|v| STUTTER_COLUMNS.split(',').zip(v).collect()).unwrap_or_default() }
    /// The same as CSV cells, blank when not measured.
    pub fn csv(&self) -> String {
        self.values().map_or_else(|| ",".repeat(7), |v| v.map(|n| n.to_string()).join(","))
    }
}

/// Finds frames that took far longer than the ones just before them. Each slow frame counts by itself, so a hitch
/// spread over three frames is three stutters, and a sudden lasting drop in FPS counts until the median catches up.
#[derive(Default)]
struct StutterDetector { chain: String, recent: VecDeque<Timing> }

impl StutterDetector {
    /// The next frames of `chain`, oldest first. Keeps its history between calls, but not across swap chains.
    fn add(&mut self, chain: &str, timings: &[Timing]) -> Stutters {
        let mut out = Stutters::default();
        if timings.is_empty() { return out }
        if self.chain != chain {
            self.chain = chain.to_string();
            self.recent.clear();
        }
        let mut observed_ms = 0.0;
        for t in timings {
            let Some(ms) = t.frame else { continue };
            if self.recent.len() >= STUTTER_WARMUP {
                out.frames += 1;
                observed_ms += ms.min(1000.0); // the seconds inside a longer freeze had no frames
                if self.is_stutter(ms) {
                    out.count += 1;
                    match (self.busier(t.gpu, |r| r.gpu), self.busier(t.cpu, |r| r.cpu)) {
                        (Some(true), Some(false)) => out.gpu += 1,
                        (Some(false), Some(true)) => out.cpu += 1,
                        _ => out.unclear += 1, // both, neither, or one of them wasn't measured
                    }
                }
            }
            if self.recent.len() == STUTTER_HISTORY { self.recent.pop_front(); }
            self.recent.push_back(*t);
        }
        // Time covered by judged frames. Usually about 1 s; one call can also bring a backlog, after a pause in the
        // match's traffic. Rates should use ms: whole seconds round each call (kept for coverage and older readers).
        if out.frames > 0 {
            out.ms = observed_ms.round().max(1.0) as u64;
            out.seconds = (observed_ms / 1000.0).round().max(1.0) as u64;
        }
        out
    }

    fn is_stutter(&self, ms: f64) -> bool {
        // 20 ms first: hardly any frame gets past it, so the median is rarely needed.
        ms > 20.0 && self.median(|r| r.frame).is_some_and(|m| ms > m * 2.5 && ms > m + 8.0)
    }
    /// Whether this frame kept the GPU or CPU much busier than usual. None = can't tell.
    fn busier(&self, ms: Option<f64>, of: fn(&Timing) -> Option<f64>) -> Option<bool> {
        let (ms, m) = (ms?, self.median(of)?);
        Some(ms > m * 1.5 && ms > m + 4.0)
    }
    fn median(&self, of: fn(&Timing) -> Option<f64>) -> Option<f64> {
        let mut v: Vec<f64> = self.recent.iter().filter_map(of).collect();
        if v.len() < STUTTER_WARMUP { return None }
        v.sort_by(f64::total_cmp);
        Some((v[(v.len() - 1) / 2] + v[v.len() / 2]) / 2.0)
    }
}

/// PresentMon CSV: finds the columns by name, so v1 and v2 output (and new columns) all work.
pub struct PmCsv { pub names: Vec<String>, swap: usize, ms: usize, shown: Option<usize>, gpu: Option<usize>, cpu: Option<usize>, sync: Option<usize> }

impl PmCsv {
    pub fn header(line: &str) -> Option<Self> {
        let names: Vec<String> = line.trim().split(',').map(|c| c.trim().to_string()).collect();
        let at = |n: &str| names.iter().position(|c| c.eq_ignore_ascii_case(n));
        // A frame that never reached the screen has "NA" in its display columns.
        let shown = at("DisplayedTime").or(at("MsUntilDisplayed")).or(at("DisplayLatency"));
        Some(PmCsv { swap: at("SwapChainAddress")?, ms: at("MsBetweenPresents")?, shown,
            gpu: at("MsGPUBusy").or(at("GPUBusy")), cpu: at("MsCPUBusy").or(at("CPUBusy")), sync: at("SyncInterval"), names })
    }
    /// (swap chain, all fields)
    pub fn row(&self, line: &str) -> Option<(String, Vec<String>)> {
        let f: Vec<String> = line.trim().split(',').map(str::to_string).collect();
        if f.len() < self.names.len().min(self.ms + 1) { return None }
        Some((f.get(self.swap)?.clone(), f))
    }
    fn timing(&self, row: &[String]) -> Timing {
        let ms = |i: usize| row.get(i)?.trim().parse::<f64>().ok().filter(|v| v.is_finite() && *v >= 0.0);
        Timing { frame: ms(self.ms).filter(|v| *v > 0.0), gpu: self.gpu.and_then(ms), cpu: self.cpu.and_then(ms) }
    }
}

/// "MsGPUBusy" -> "pm_gpu_busy_ms", "PresentMode" -> "pm_present_mode".
pub fn pm_key(col: &str) -> String {
    let (base, ms) = match col.strip_prefix("Ms") { Some(r) if r.starts_with(|c: char| c.is_ascii_uppercase()) => (r, true), _ => (col, false) };
    let c: Vec<char> = base.chars().collect();
    let mut out = String::from("pm_");
    for (i, &ch) in c.iter().enumerate() {
        let prev_lower = i > 0 && (c[i - 1].is_ascii_lowercase() || c[i - 1].is_ascii_digit());
        let next_lower = c.get(i + 1).is_some_and(|n| n.is_ascii_lowercase());
        if ch.is_ascii_uppercase() && i > 0 && (prev_lower || (c[i - 1].is_ascii_uppercase() && next_lower)) { out.push('_') }
        out.push(ch.to_ascii_lowercase());
    }
    if ms { out.push_str("_ms") }
    out
}

/// One second of one swap chain, every column summarised.
#[derive(Default)]
pub struct PmSecond {
    pub frame_ms: Vec<f32>,                 // MsBetweenPresents per frame
    pub num: Vec<(String, f64, f64)>,       // (key, mean, max) for every numeric column
    pub text: Vec<(String, String)>,        // (key, most common value) for text columns (present mode, runtime...)
    pub frames: usize,
    pub dropped: usize,                     // frames that never reached the screen
    pub sync_interval: Option<i64>,         // most common SyncInterval: the V-Sync the game asked for (-1 = PresentMon couldn't tell)
    chain: String,                          // the swap chain these are from
    timings: Vec<Timing>,                   // one per frame, oldest first
}

impl PmSecond {
    pub fn mean(&self, keys: &[&str]) -> Option<f64> {
        keys.iter().find_map(|k| self.num.iter().find(|n| n.0 == *k).map(|n| n.1))
    }
    pub fn text(&self, key: &str) -> Option<&str> { self.text.iter().find(|t| t.0 == key).map(|t| t.1.as_str()) }
}

/// The busiest swap chain is the game (overlays and launchers present too); summarise its frames.
pub fn summarise(csv: &PmCsv, rows: &[(String, Vec<String>)]) -> PmSecond {
    let mut count: HashMap<&str, usize> = HashMap::new();
    for (s, _) in rows { *count.entry(s).or_default() += 1 }
    let Some(top) = count.into_iter().max_by(|a, b| a.1.cmp(&b.1).then(b.0.cmp(a.0))).map(|c| c.0.to_string()) else { return PmSecond::default() };
    let rows: Vec<&Vec<String>> = rows.iter().filter(|r| r.0 == top).map(|r| &r.1).collect();
    let mut out = PmSecond { frames: rows.len(), timings: rows.iter().map(|r| csv.timing(r)).collect(), chain: top, ..Default::default() };
    for r in &rows {
        if let Some(ms) = r.get(csv.ms).and_then(|v| v.parse().ok()) { out.frame_ms.push(ms) }
        if csv.shown.is_some_and(|i| r.get(i).is_some_and(|v| v == "NA")) { out.dropped += 1 }
    }
    if let Some(i) = csv.sync {
        let mut c: HashMap<i64, usize> = HashMap::new();
        for v in rows.iter().filter_map(|r| r.get(i)?.trim().parse::<i64>().ok()) { *c.entry(v).or_default() += 1 }
        out.sync_interval = c.into_iter().max_by(|a, b| a.1.cmp(&b.1).then(b.0.cmp(&a.0))).map(|c| c.0);
    }
    for (i, name) in csv.names.iter().enumerate() {
        if PM_SKIP.iter().any(|s| s.eq_ignore_ascii_case(name)) { continue }
        let vals: Vec<&str> = rows.iter().filter_map(|r| r.get(i).map(|v| v.as_str())).filter(|v| !v.is_empty() && *v != "NA").collect();
        if vals.is_empty() { continue }
        let nums: Vec<f64> = vals.iter().filter_map(|v| v.parse().ok()).collect();
        if nums.len() == vals.len() {
            let mean = nums.iter().sum::<f64>() / nums.len() as f64;
            out.num.push((pm_key(name), mean, nums.iter().cloned().fold(f64::MIN, f64::max)));
        } else {
            let mut c: HashMap<&str, usize> = HashMap::new();
            for v in &vals { *c.entry(v).or_default() += 1 }
            let mode = c.into_iter().max_by(|a, b| a.1.cmp(&b.1).then(b.0.cmp(a.0))).unwrap().0;
            out.text.push((pm_key(name), mode.to_string()));
        }
    }
    out
}

/// "k=v\tk=v" -> map (the sensor helper's output format).
pub fn kv(line: &str) -> HashMap<String, String> {
    line.split('\t').filter_map(|p| p.split_once('=')).map(|(k, v)| (k.trim().into(), v.trim().into())).collect()
}

// ---------- child processes ----------

pub fn hidden(cmd: &mut Command) -> &mut Command {
    #[cfg(windows)] { use std::os::windows::process::CommandExt; cmd.creation_flags(0x0800_0000); } // CREATE_NO_WINDOW
    cmd
}

#[cfg(windows)]
fn system_command(relative: &str) -> Option<Command> { crate::system::system32_file(relative).map(Command::new) }
#[cfg(not(windows))]
fn system_command(_: &str) -> Option<Command> { None }

#[cfg(windows)]
fn sensors_command(script: &Path, lhm: &Path, data: &Path) -> Option<Command> {
    let mut command = system_command("WindowsPowerShell/v1.0/powershell.exe")?;
    let system32 = crate::system::system32()?;
    let program_files = crate::system::program_files().unwrap_or_default();
    command.args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File"])
        .arg(script).arg("-Dir").arg(lhm).arg("-Data").arg(data).arg("-Parent").arg(std::process::id().to_string())
        .arg("-System32").arg(system32).arg("-ProgramFiles").arg(program_files);
    Some(command)
}
#[cfg(not(windows))]
fn sensors_command(_: &Path, _: &Path, _: &Path) -> Option<Command> { None }

/// Keep the one-shot LibreHardwareMonitor sample separate from the hardware inventory.
/// Diagnostics can compare it with NVML without exporting raw sensor names or files.
pub fn inventory_with_sensors(dir: &Path, data: &Path) -> (HashMap<String, String>, HashMap<String, f64>) {
    inventory_probe(dir, data, false)
}
pub fn benchmark_settings(dir: &Path, data: &Path) -> HashMap<String,String> {
    inventory_probe(dir, data, true).0
}
fn inventory_probe(dir:&Path,data:&Path,tuning_only:bool) -> (HashMap<String,String>,HashMap<String,f64>) {
    let shared: Arc<Mutex<Shared>> = Default::default();
    let script = dir.join(SENSOR_SCRIPT);
    let sensors = script.is_file().then(|| {
        let sh = shared.clone();
        let mut command = sensors_command(&script, &dir.join("lhm"), data)?;
        if tuning_only { command.arg("-TuningOnly"); }
        spawn_lines(&mut command, move |line| sensor_line(&mut sh.lock().unwrap(), line))
    }).flatten();
    let amd_exe = dir.join("playscope-amd.exe");
    let amd_info: Arc<Mutex<Shared>> = Default::default();
    let amd = amd_exe.exists().then(|| { let sh = amd_info.clone(); spawn_lines(&mut Command::new(&amd_exe), move |line| amd_line(&mut sh.lock().unwrap(), line)) }).flatten();
    let started = Instant::now();
    let (mut sensors, mut amd) = (sensors, amd);
    loop {
        let sensors_done = sensors.as_mut().is_none_or(|c| !matches!(c.try_wait(), Ok(None)))
            || shared.lock().unwrap().sensors_at.is_some() || started.elapsed() > Duration::from_secs(if tuning_only { 9 } else { 45 });
        if sensors_done { if let Some(mut c) = sensors.take() { let _ = c.kill(); let _ = c.wait(); } }
        let amd_done = match amd.as_mut() { None => true, Some(c) => !matches!(c.try_wait(), Ok(None)) || started.elapsed() > Duration::from_secs(10) };
        if amd_done { if let Some(mut c) = amd.take() { let _ = c.kill(); let _ = c.wait(); } }
        if sensors.is_none() && amd.is_none() { break }
        std::thread::sleep(Duration::from_millis(250));
    }
    std::thread::sleep(Duration::from_millis(250)); // the reader threads hand over their last lines
    let (mut info, readings) = {
        let sample = shared.lock().unwrap();
        (sample.info.clone(), sample.sensors.clone())
    };
    if !info.get("gpu").is_some_and(|g| g.to_lowercase().contains("nvidia")) {
        info.extend(amd_info.lock().unwrap().info.clone());
    }
    if let Some(nv) = nvml::Session::open().filter(|_| info.get("gpu").is_some_and(|g| {
        let name = g.to_ascii_lowercase();
        name.contains("nvidia") || name.contains("geforce") || name.contains("quadro")
    })) {
        info.retain(|k, _| !k.starts_with("tuning_"));
        info.extend(nv.info());
    }
    (info, readings)
}

pub fn stop_pm_session() {
    if let Some(mut command) = system_command("logman.exe") {
        let _ = hidden(command.args(["stop", PM_SESSION, "-ets"])).output();
    }
}

/// Runs a child and feeds each stdout line to `f` on its own thread.
fn spawn_lines(cmd: &mut Command, f: impl FnMut(&str) + Send + 'static) -> Option<Child> {
    let mut child = hidden(cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null())).spawn().ok()?;
    let out = child.stdout.take()?;
    read_lines(out, f);
    Some(child)
}

fn read_lines(out: std::process::ChildStdout, mut f: impl FnMut(&str) + Send + 'static) {
    std::thread::spawn(move || for line in BufReader::new(out).lines().map_while(Result::ok) { f(&line) });
}

// LibreHardwareMonitor via Windows PowerShell 5.1 (.NET Framework, so the net472 build of the library).
// sensors.ps1, installed beside playscope.exe and run as a file: antivirus software treats encoded PowerShell as malware.
// Prints "info\t..." once, then "s\tkey=value..." every 2 s. Exits by itself if PlayScope goes away.
const SENSOR_SCRIPT: &str = "sensors.ps1";

/// How long an LHM sensor sample stays valid before being treated as stale (if sensors.ps1 hangs or exits).
const LHM_STALE: Duration = Duration::from_secs(10);

#[derive(Default)]
struct Shared {
    csv: Option<Arc<PmCsv>>,
    frames: Vec<(String, Vec<String>)>,
    peeked: usize, // how many of them peek() has used
    sensors: HashMap<String, f64>,
    sensors_at: Option<Instant>,
    info: HashMap<String, String>,
    amd_displays: Option<(String, Vec<HashMap<String, String>>)>, // the helper's "displays" status and its "display" lines
}

fn sensor_line(s: &mut Shared, line: &str) {
    if let Some(rest) = line.strip_prefix("info\t") { s.info.extend(kv(rest)); }
    else if let Some(rest) = line.strip_prefix("s\t") {
        s.sensors = kv(rest).into_iter().filter_map(|(k, v)| Some((k, v.parse().ok()?))).collect();
        s.sensors_at = Some(Instant::now());
    }
}

/// The helper's "info", "displays" and "display" lines. At most 8 displays are kept.
fn amd_line(s: &mut Shared, line: &str) {
    if let Some(rest) = line.strip_prefix("info\t") { s.info.extend(kv(rest)) }
    else if let Some(rest) = line.strip_prefix("displays\t") { s.amd_displays = Some((kv(rest).remove("status").unwrap_or_default(), vec![])) }
    else if let Some(rest) = line.strip_prefix("display\t") {
        if let Some((_, list)) = s.amd_displays.as_mut().filter(|d| d.1.len() < 8) { list.push(kv(rest)) }
    }
}

/// How long PresentMon may go without seeing a frame before something is wrong.
const NO_FRAMES: Duration = Duration::from_secs(15);
/// PresentMon also exits when the game does, so give the match time to end first.
const EXITED: Duration = Duration::from_secs(3);

/// Why there is no FPS.
#[derive(Clone, Debug, PartialEq)]
pub enum FpsProblem { Missing, WontStart(String), Stopped(String), NoFrames }

impl std::fmt::Display for FpsProblem {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Missing => write!(f, "PresentMon, the part that measures it, is missing."),
            Self::WontStart(why) => write!(f, "PresentMon didn't start: {why}"),
            Self::Stopped(why) => write!(f, "PresentMon stopped: {why}"),
            Self::NoFrames => write!(f, "PresentMon is running but sees no frames from the game."),
        }
    }
}

/// The last thing PresentMon complained about, short enough to show.
fn complaint(stderr: &str, code: Option<i32>) -> String {
    let line = stderr.lines().map(str::trim).filter(|l| !l.is_empty()).last().unwrap_or_default();
    if line.is_empty() { code.map_or("no reason given".into(), |c| format!("exit code {c}")) } else { line.chars().filter(|c| !c.is_control()).take(160).collect() }
}

/// One run of PresentMon.
struct Capture { child: Option<Child>, problem: Option<FpsProblem>, errors: Arc<Mutex<String>>, started: Instant, exited: Option<(Instant, Option<i32>)>, frames: u64 }

impl Capture {
    fn start(dir: &Path, data: &Path, pid: u32, label: &str, run: u32, shared: &Arc<Mutex<Shared>>) -> Capture {
        let errors: Arc<Mutex<String>> = Default::default();
        let pm_exe = dir.join("PresentMon.exe");
        let child = if pm_exe.exists() { start_presentmon(&pm_exe, data, pid, label, run, shared, &errors).map_err(|e| FpsProblem::WontStart(e.to_string())) }
            else { Err(FpsProblem::Missing) };
        let (child, problem) = match child { Ok(c) => (Some(c), None), Err(p) => (None, Some(p)) };
        Capture { child, problem, errors, started: Instant::now(), exited: None, frames: 0 }
    }

    fn problem(&mut self) -> Option<FpsProblem> {
        if self.problem.is_some() { return self.problem.clone() }
        if self.exited.is_none() {
            if let Some(Ok(Some(status))) = self.child.as_mut().map(|c| c.try_wait()) { self.exited = Some((Instant::now(), status.code())) }
        }
        match self.exited {
            Some((at, code)) => (at.elapsed() >= EXITED).then(|| FpsProblem::Stopped(complaint(&self.errors.lock().unwrap(), code))),
            None => (self.frames == 0 && self.started.elapsed() >= NO_FRAMES).then_some(FpsProblem::NoFrames),
        }
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        if let Some(mut c) = self.child.take() { let _ = c.kill(); let _ = c.wait(); stop_pm_session(); }
    }
}

/// The game keeps its swap chain when PresentMon restarts, but frames in between are missing. Adding the run makes
/// it a new chain, even for frames from the old run that arrive late.
fn chain_id(run: u32, swap: &str) -> String { format!("{run}:{swap}") }

fn start_presentmon(pm_exe: &Path, data: &Path, pid: u32, label: &str, run: u32, shared: &Arc<Mutex<Shared>>, errors: &Arc<Mutex<String>>) -> std::io::Result<Child> {
    stop_pm_session(); // leftover from a crash
    let frames_dir = data.join("frames");
    let keep = !label.is_empty();
    if keep {
        let _ = std::fs::create_dir_all(&frames_dir);
        prune_frames(&frames_dir);
    }
    // Steam titles can contain Windows filename characters (e.g. "Game: Part II").
    let label = label.replace(|c: char| c.is_control() || r#"<>:"/\|?*"#.contains(c), "_");
    let raw_path = frames_dir.join(format!("{label}.csv"));
    let mut raw: Option<std::io::BufWriter<std::fs::File>> = None; // created on the first frame, so no empty files
    let sh = shared.clone();
    let mut csv: Option<Arc<PmCsv>> = None;
    let mut raw_header: Option<String> = None;
    let mut child = hidden(Command::new(pm_exe).args(["--process_id", &pid.to_string(), "--session_name", PM_SESSION]).args(PM_ARGS)
        .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped())).spawn()?;
    if let Some(mut err) = child.stderr.take() {
        let errors = errors.clone();
        // Read to the end, or a full pipe would stop PresentMon.
        std::thread::spawn(move || {
            let mut buf = [0u8; 1024];
            while let Ok(n @ 1..) = err.read(&mut buf) {
                let mut e = errors.lock().unwrap();
                if e.len() > 8192 { e.clear() }
                e.push_str(&String::from_utf8_lossy(&buf[..n]));
            }
        });
    }
    if let Some(out) = child.stdout.take() {
        read_lines(out, move |line| match &csv {
            None => if let Some(c) = PmCsv::header(line) {
                raw_header = Some(line.to_string());
                let c = Arc::new(c);
                sh.lock().unwrap().csv = Some(c.clone());
                csv = Some(c);
            },
            Some(c) => if let Some((swap, fields)) = c.row(line) {
                if keep && raw.is_none() {
                    raw = std::fs::File::create(&raw_path).ok().map(std::io::BufWriter::new);
                    if let (Some(w), Some(h)) = (raw.as_mut(), raw_header.take()) { let _ = writeln!(w, "{h}"); }
                }
                if let Some(w) = raw.as_mut() { let _ = writeln!(w, "{line}"); }
                sh.lock().unwrap().frames.push((chain_id(run, &swap), fields))
            },
        });
    }
    Ok(child)
}

/// Keep the original snapshot intact. Lost capabilities are different from a confirmed change.
fn recheck(first: &mut HashMap<String, String>, next: &HashMap<String, String>) {
    let keys = |k: &&String| k.starts_with("tuning_") && !matches!(k.as_str(), "tuning_mixed" | "tuning_incomplete" | "tuning_checks" | "tuning_status");
    let changed = first.keys().filter(keys).any(|k| next.get(k).is_some_and(|v| first[k] != *v));
    if changed { first.insert("tuning_mixed".into(), "true".into()); }
    if next.get("tuning_status").map(String::as_str) != Some("available") ||
       first.keys().filter(keys).any(|k| !next.contains_key(k)) || next.keys().filter(keys).any(|k| !first.contains_key(k)) {
        first.insert("tuning_incomplete".into(), "true".into());
    }
}

#[derive(Default)]
pub struct Intervals {
    pub aligned_seconds: u32,
    pub fps_sum: f64,
    pub watts_sum: f64,
    n: u64, sum: f64, squares: f64,
}
impl Intervals {
    fn add(&mut self, frames: &[f32], watts: Option<f64>) {
        let total = frames.iter().map(|v| *v as f64).sum::<f64>();
        for &ms in frames {
            self.n += 1;
            self.sum += ms as f64;
            self.squares += (ms as f64).powi(2);
        }
        // Reject partial seconds and gaps. Both sides use exactly the same one-second bins.
        if let Some(w) = watts.filter(|w| w.is_finite() && *w > 0.0 && (800.0..=1200.0).contains(&total)) {
            self.aligned_seconds += 1;
            self.fps_sum += frames.len() as f64 * 1000.0 / total;
            self.watts_sum += w;
        }
    }
    pub fn deviation(&self) -> Option<f64> {
        let n = self.n as f64;
        (n > 1.0).then(|| (self.squares / n - (self.sum / n).powi(2)).max(0.0).sqrt())
    }
}

/// FPS + sensors for one match. Dropping it stops both helpers.
pub struct Session {
    pm: Capture,
    restart: Box<dyn Fn(u32, u32) -> Capture + Send>,
    restarts: u32,
    lhm: Option<Child>,
    nvml: Option<nvml::Session>,
    amd: Option<Child>,
    amd_started: std::time::Instant,
    amd_path: std::path::PathBuf,
    checks: u32,
    pub intervals: Intervals,
    amd_installed: bool,
    amd_timed_out: bool,
    amd_exited: bool,
    pub(crate) pid: u32,
    recording: bool, // a match or play session, not the overlay
    probe: display::Probe,
    pub display: display::Tracker,
    shared: Arc<Mutex<Shared>>,
    pub frames: Frames,
    peak: HashMap<String, f64>,
    sum: HashMap<String, (f64, u32)>,
    pm_text: HashMap<String, HashMap<String, u32>>,
    pub pm_frames: u64,
    pub pm_dropped: u64,
    detector: StutterDetector,
    pub stutters: Stutters, // the match so far: the sum of every second()
}

pub struct Second { pub fps: Option<f64>, pub max_ms: Option<f32>, pub sensors: HashMap<String, f64>, pub pm: PmSecond, pub stutters: Stutters, pub display: display::Fields }

impl Second {
    pub fn empty() -> Self { Second { fps: None, max_ms: None, sensors: HashMap::new(), pm: PmSecond::default(), stutters: Stutters::default(), display: vec![] } }
}

/// Keeps frames\ under FRAMES_CAP by deleting the oldest files (names start with the match time).
fn prune_frames(dir: &Path) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut files: Vec<(String, std::path::PathBuf, u64)> = rd.filter_map(|e| e.ok())
        .filter_map(|e| Some((e.file_name().to_string_lossy().to_string(), e.path(), e.metadata().ok()?.len()))).collect();
    files.sort();
    let mut total: u64 = files.iter().map(|f| f.2).sum();
    for (_, p, len) in files {
        if total <= FRAMES_CAP { break }
        let _ = std::fs::remove_file(p);
        total -= len;
    }
}

impl Session {
    /// `dir` = folder of playscope.exe, `data` = C:\ProgramData\Hopwatch, `pid` = the game,
    /// `label` = file name for this match's raw frames, e.g. "2026-11-28 153231 Modern Warfare 4".
    /// Empty outside a match, for the overlay only: nothing is kept.
    pub fn start(dir: &Path, data: &Path, pid: u32, label: &str) -> Session {
        let shared: Arc<Mutex<Shared>> = Default::default();
        let restart: Box<dyn Fn(u32, u32) -> Capture + Send> = {
            let (dir, data, label, sh) = (dir.to_path_buf(), data.to_path_buf(), label.to_string(), shared.clone());
            // Its own file each time, so a restart keeps the frames from before.
            Box::new(move |pid, n| Capture::start(&dir, &data, pid, &if n == 0 { label.clone() } else { format!("{label} {}", n + 1) }, n, &sh))
        };
        let pm = restart(pid, 0);
        let lhm_dir = dir.join("lhm");
        let lhm = {
            let script = dir.join(SENSOR_SCRIPT);
            let sh = shared.clone();
            if !script.is_file() {
                shared.lock().unwrap().info.insert("sensors_status".into(), "sensor script not installed".into());
                None
            } else {
                sensors_command(&script, &lhm_dir, data)
                    .and_then(|mut command| spawn_lines(&mut command, move |line| sensor_line(&mut sh.lock().unwrap(), line)))
            }
        };
        let nvml = nvml::Session::open();
        if let Some(nv) = &nvml {
            shared.lock().unwrap().info.extend(nv.info());
        }
        let sh = shared.clone();
        let amd_exe = dir.join("playscope-amd.exe"); // optional: see amd/
        let amd_installed = !label.is_empty() && amd_exe.exists();
        let amd = amd_installed.then(|| spawn_lines(&mut Command::new(&amd_exe), move |line| amd_line(&mut sh.lock().unwrap(), line))).flatten();
        Session { pm, restart, restarts: 0, lhm, nvml, amd, amd_started: Instant::now(), amd_path: amd_exe, checks: 0, intervals: Default::default(), amd_installed, amd_timed_out: false, amd_exited: false,
            pid, recording: !label.is_empty(), probe: Default::default(), display: Default::default(),
            shared, frames: Frames::new(), peak: HashMap::new(), sum: HashMap::new(), pm_text: HashMap::new(),
            pm_frames: 0, pm_dropped: 0, detector: Default::default(), stutters: Default::default() }
    }

    /// Why there is no FPS, if there should be by now.
    pub fn fps_problem(&mut self) -> Option<FpsProblem> { self.pm.problem() }
    /// This run of PresentMon has seen frames.
    pub fn has_frames(&self) -> bool { self.pm.frames > 0 }
    /// A benchmark can launch a different process for each workload. Keep the session and sensors running.
    pub fn follow_process(&mut self, pid: u32) -> bool {
        if pid == self.pid { return false }
        self.pid = pid;
        self.restart_fps();
        true
    }
    /// Starts PresentMon again, after it was fixed.
    pub fn restart_fps(&mut self) {
        // Stop the old one first: both use the same trace.
        self.pm = Capture { child: None, problem: None, errors: Default::default(), started: Instant::now(), exited: None, frames: 0 };
        self.restarts += 1;
        self.pm = (self.restart)(self.pid, self.restarts);
    }

    /// FPS since the last call and the latest sensor readings, without counting them towards the match.
    pub fn peek(&self) -> (Option<f64>, HashMap<String, f64>) {
        let (ms, lhm) = {
            let mut s = self.shared.lock().unwrap();
            let from = s.peeked;
            s.peeked = s.frames.len();
            let ms = s.csv.as_ref().map(|c| summarise(c, &s.frames[from..]).frame_ms).unwrap_or_default();
            let fresh = s.sensors_at.is_some_and(|t| t.elapsed() <= LHM_STALE);
            (ms, if fresh { s.sensors.clone() } else { HashMap::new() })
        };
        let nv = self.nvml.as_ref().map(|n| n.sample()).unwrap_or_default();
        (fps(&ms), nvml::merge_sensors(&lhm, &nv))
    }

    /// Call once a second: this second's FPS plus the latest sensor readings.
    pub fn second(&mut self) -> Second {
        if self.amd_started.elapsed() > std::time::Duration::from_secs(10) {
            if let Some(mut child) = self.amd.take() {
                if matches!(child.try_wait(), Ok(None)) {
                    let _ = child.kill();
                    self.shared.lock().unwrap().info.insert("tuning_status".into(), "AMD query timed out".into());
                    self.amd_timed_out = true;
                }
                let _ = child.wait();
                self.amd_exited = true;
            }
        }
        if self.recording && self.amd_started.elapsed() >= Duration::from_secs(60) {
            self.amd_started = Instant::now();
            self.checks += 1;
            if let Some(nv) = &self.nvml {
                let flag = match nv.limit_changed() { Some(true) => Some("tuning_mixed"), None => Some("tuning_incomplete"), _ => None };
                if let Some(key) = flag { self.shared.lock().unwrap().info.insert(key.into(), "true".into()); }
            } else if self.amd_installed && self.shared.lock().unwrap().info.get("tuning_status").is_some_and(|v| v == "available") {
                let sh = self.shared.clone();
                self.amd = spawn_lines(&mut Command::new(&self.amd_path), move |line| {
                    if let Some(rest) = line.strip_prefix("info\t") {
                        recheck(&mut sh.lock().unwrap().info, &kv(rest));
                    }
                });
                if self.amd.is_none() { self.shared.lock().unwrap().info.insert("tuning_incomplete".into(), "true".into()); }
            }
        }
        let (raw, lhm_sensors, csv) = {
            let mut s = self.shared.lock().unwrap();
            s.peeked = 0;
            let fresh = s.sensors_at.is_some_and(|t| t.elapsed() <= LHM_STALE);
            (std::mem::take(&mut s.frames), if fresh { s.sensors.clone() } else { HashMap::new() }, s.csv.clone())
        };
        let nv = self.nvml.as_ref().map(|n| n.sample()).unwrap_or_default();
        let sensors = nvml::merge_sensors(&lhm_sensors, &nv);
        let pm = csv.map(|c| summarise(&c, &raw)).unwrap_or_default();
        let stutters = self.detector.add(&pm.chain, &pm.timings); // only here: peek() sees the same frames
        self.stutters.add(&stutters);
        let ft = &pm.frame_ms;
        for &ms in ft { self.frames.add(ms) }
        self.intervals.add(ft, sensors.get("gpu_power").copied());
        self.pm_frames += pm.frames as u64;
        self.pm.frames += pm.frames as u64;
        self.pm_dropped += pm.dropped as u64;
        // Per-match averages of every PresentMon column (each second counts once).
        let means: Vec<(String, f64)> = pm.num.iter().map(|n| (n.0.clone(), n.1)).collect();
        for (k, v) in &means {
            let a = self.sum.entry(k.clone()).or_default();
            a.0 += v;
            a.1 += 1;
        }
        for (k, v) in &pm.text { *self.pm_text.entry(k.clone()).or_default().entry(v.clone()).or_default() += 1 }
        for (k, &v) in &sensors {
            let p = self.peak.entry(k.clone()).or_insert(v);
            *p = p.max(v);
            let a = self.sum.entry(k.clone()).or_default();
            a.0 += v;
            a.1 += 1;
        }
        let display = if self.recording {
            let reading = self.probe.read(self.pid);
            self.display.second(&reading, &self.helper(), &pm.frame_ms, pm.sync_interval)
        } else { vec![] };
        Second {
            fps: fps(ft),
            max_ms: ft.iter().cloned().reduce(f32::max),
            sensors,
            pm,
            stutters,
            display,
        }
    }

    /// What playscope-amd.exe said about the displays so far.
    fn helper(&self) -> display::Helper {
        use display::Helper::*;
        if !self.amd_installed { return NoHelper }
        match &self.shared.lock().unwrap().amd_displays {
            Some((status, list)) if status == "ok" => Listed(list.iter().map(display::AmdDisplay::from_kv).collect()),
            Some(_) => Unavailable,
            None if self.amd_timed_out => TimedOut,
            None if self.amd_exited => Unavailable, // it ended without a word: an older helper, or a crash
            None => Pending,
        }
    }

    /// Every PresentMon column's match average, as (key + "_avg", value).
    pub fn pm_avgs(&self) -> Vec<(String, f64)> {
        let mut v: Vec<(String, f64)> = self.sum.iter().filter(|(k, _)| k.starts_with("pm_"))
            .map(|(k, (s, n))| (format!("{k}_avg"), s / *n as f64)).collect();
        v.sort_by(|a, b| a.0.cmp(&b.0));
        v
    }
    /// Most common value of a PresentMon text column over the match (e.g. present mode).
    pub fn pm_mode(&self, key: &str) -> Option<String> {
        self.pm_text.get(key)?.iter().max_by_key(|e| e.1).map(|e| e.0.clone())
    }
    pub fn pm_text_keys(&self) -> Vec<String> { let mut k: Vec<String> = self.pm_text.keys().cloned().collect(); k.sort(); k }

    pub fn info(&self) -> HashMap<String, String> {
        let mut info = self.shared.lock().unwrap().info.clone();
        if let Some(nv) = &self.nvml {
            info.retain(|k, _| !k.starts_with("tuning_") || matches!(k.as_str(), "tuning_mixed" | "tuning_incomplete"));
            info.extend(nv.info());
        }
        info.insert("tuning_checks".into(), self.checks.to_string());
        info
    }
    pub fn peak(&self, k: &str) -> Option<f64> { self.peak.get(k).copied() }
    pub fn avg(&self, k: &str) -> Option<f64> { self.sum.get(k).map(|(s, n)| s / *n as f64) }
    pub fn driver(&self) -> String { driver_version(&self.info()) }
}

impl Drop for Session {
    fn drop(&mut self) {
        if let Some(mut c) = self.amd.take() { let _ = c.kill(); let _ = c.wait(); }
        if let Some(mut c) = self.lhm.take() { let _ = c.kill(); let _ = c.wait(); }
    }
}

fn fps(frame_ms: &[f32]) -> Option<f64> {
    let total: f32 = frame_ms.iter().sum();
    (total > 0.0).then(|| frame_ms.len() as f64 * 1000.0 / total as f64)
}

pub fn fmt1(v: Option<f64>) -> String { v.map(|v| format!("{v:.1}")).unwrap_or_default() }

#[cfg(test)]
mod tests {
    #[test]
    fn sensor_sample_keeps_info_separate_from_numeric_readings() {
        let mut state = super::Shared::default();
        super::sensor_line(&mut state, "info\tsensors_status=available\tgpu=Private");
        assert!(state.sensors_at.is_none());
        super::sensor_line(&mut state, "s\tgpu_temp=61.500\tgpu_hotspot=99\tinvalid=private");
        assert!(state.sensors_at.is_some());
        assert_eq!(state.info["sensors_status"], "available");
        assert_eq!(state.sensors.len(), 2);
        assert_eq!(state.sensors["gpu_temp"], 61.5);
        assert_eq!(state.sensors["gpu_hotspot"], 99.);
    }

    #[test]
    fn changes_and_coverage() {
        let mut first = kv("tuning_status=available\ttuning_voltage_mv=-70");
        recheck(&mut first, &kv("tuning_status=available"));
        assert!(!first.contains_key("tuning_mixed"));
        assert!(first.contains_key("tuning_incomplete"));
        recheck(&mut first, &kv("tuning_status=available\ttuning_voltage_mv=-75"));
        assert_eq!(first["tuning_mixed"], "true");
        let mut bins = Intervals::default();
        bins.add(&[5.0; 200], Some(250.0));
        bins.add(&[10.0; 100], None);
        bins.add(&[5.0; 5], Some(20.0));
        assert_eq!(bins.aligned_seconds, 1);
        assert_eq!(bins.fps_sum / bins.watts_sum, 0.8);
    }
    #[test]
    fn tuning_labels() {
        let label = |pairs: &[(&str, &str)]| {
            let mut i: HashMap<String, String> = pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
            i.entry("tuning_status".into()).or_insert("available".into());
            tuning_label(&i)
        };
        let cases: &[(Option<&str>, &[(&str, &str)])] = &[
            (Some("Stock"), &[("tuning_factory", "true"), ("tuning_voltage_mv", "-80"), ("tuning_default_voltage_mv", "0")]),
            (Some("UV"), &[("tuning_auto_uv", "true")]),
            (Some("UV"), &[("tuning_voltage_mv", "1050"), ("tuning_default_voltage_mv", "1150")]),
            (Some("OC"), &[("tuning_auto_vram_oc", "true")]),
            // John's RX 9070 XT: -70 mV and memory raised from 2518 to 2714 MHz
            (Some("OC + UV"), &[("tuning_factory", "false"), ("tuning_voltage_mv", "-70"), ("tuning_default_voltage_mv", "0"),
                ("tuning_max_frequency_mhz", "0"), ("tuning_default_max_frequency_mhz", "0"), ("tuning_vram_max_mhz", "2714"), ("tuning_default_vram_max_mhz", "2518")]),
            (Some("Preset: rage"), &[("tuning_factory", "false"), ("tuning_preset", "rage")]),
            (Some("Custom"), &[("tuning_factory", "false"), ("tuning_max_frequency_mhz", "2500"), ("tuning_default_max_frequency_mhz", "2900")]),
            (None, &[("tuning_voltage_mv", "900")]),
            (None, &[("tuning_status", "AMD query timed out"), ("tuning_auto_oc", "true")]),
            (None, &[("gpu", "GeForce"), ("tuning_gpu", "Radeon"), ("tuning_auto_oc", "true")]),
            // NVIDIA: only the power limit is known
            (Some("OC"), &[("gpu", "NVIDIA GeForce RTX 4080"), ("tuning_gpu", "NVIDIA GeForce RTX 4080"), ("tuning_power_limit_pct", "10"), ("tuning_default_power_limit_pct", "0")]),
            (Some("Lower power limit"), &[("tuning_power_limit_pct", "-20"), ("tuning_default_power_limit_pct", "0")]),
            (None, &[("tuning_power_limit_pct", "0"), ("tuning_default_power_limit_pct", "0")]),
        ];
        for (want, pairs) in cases { assert_eq!(label(pairs).as_deref(), *want, "{pairs:?}") }
    }

    use super::*;

    #[test]
    fn diagnostic_metadata_is_bounded_and_allowlisted() {
        let info = HashMap::from([
            ("tools_installed".into(), "MSI Afterburner\t4.6\n".into()),
            ("cpu".into(), "é".repeat(2048)),
            ("fan_1_name".into(), "Mainboard / CPU fan".into()),
            ("tuning_voltage_mv".into(), "-80".into()),
            ("tuning_default_voltage_mv".into(), "0".into()),
            ("username".into(), "private".into()),
            ("process_list".into(), "private".into()),
        ]);
        let fields: HashMap<_, _> = diagnostic_fields(&info).into_iter().collect();
        assert_eq!(fields["tools_installed"], "MSI Afterburner4.6");
        assert_eq!(fields["cpu"].chars().count(), 1024);
        assert_eq!(fields["fan_1_name"], "Mainboard / CPU fan");
        assert_eq!(fields["tuning_voltage_mv"], "-80");
        assert_eq!(fields["tuning_default_voltage_mv"], "0");
        assert!(!fields.contains_key("username"));
        assert!(!fields.contains_key("process_list"));
        let keys: Vec<_> = all_sensors().collect();
        let unique: std::collections::HashSet<_> = keys.iter().collect();
        assert_eq!(keys.len(), unique.len());
        assert!(keys.contains(&"fan_8_rpm"));
    }

    #[test]
    fn lows_from_histogram() {
        let mut f = Frames::new();
        for _ in 0..990 { f.add(4.0) } // 250 fps
        for _ in 0..10 { f.add(20.0) } // 1% of frames at 50 fps
        assert!((f.avg_fps().unwrap() - 1000.0 * 1000.0 / (990.0 * 4.0 + 200.0)).abs() < 0.01);
        assert!((f.low_fps(1.0).unwrap() - 1000.0 / 4.05).abs() < 0.5); // 99th pct is still a 4 ms frame
        assert!((f.low_fps(0.1).unwrap() - 1000.0 / 20.05).abs() < 0.5);
        assert_eq!(Frames::new().avg_fps(), None);
    }

    #[test]
    fn presentmon_columns() {
        let h = "Application,ProcessID,SwapChainAddress,PresentRuntime,SyncInterval,PresentFlags,AllowsTearing,PresentMode,CPUStartTime,MsBetweenSimulationStart,MsBetweenPresents,MsBetweenDisplayChange";
        let c = PmCsv::header(h).unwrap();
        let row = |l: &str| c.row(l).unwrap();
        let rows = vec![
            row("cod.exe,1234,0xA,DXGI,0,512,1,Hardware: Independent Flip,12.5,2.1,2.0,2.10"),
            row("cod.exe,1234,0xA,DXGI,0,512,1,Hardware: Independent Flip,14.5,2.1,4.0,NA"),
            row("overlay.exe,99,0xB,DXGI,1,0,0,Composed: Flip,13.0,16,16.6,16.6"),
        ];
        let s = summarise(&c, &rows);
        assert_eq!((s.frames, s.frame_ms.clone()), (2, vec![2.0, 4.0]));
        assert_eq!(s.mean(&["pm_between_presents_ms"]), Some(3.0));
        assert_eq!(s.mean(&["pm_between_display_change_ms"]), Some(2.1)); // NA skipped
        assert_eq!(s.text("pm_present_mode"), Some("Hardware: Independent Flip"));
        assert!(s.mean(&["pm_cpu_start_time"]).is_none()); // timestamps skipped
        assert!(PmCsv::header("Application,ProcessID").is_none());
        let d = PmCsv::header("SwapChainAddress,MsBetweenPresents,DisplayedTime").unwrap();
        assert_eq!(summarise(&d, &[d.row("0xA,2.0,NA").unwrap(), d.row("0xA,2.0,1.9").unwrap()]).dropped, 1);
    }

    #[test]
    fn real_presentmon_2_6_row() {
        // Captured on Lumi (dwm.exe) with every tracking option on.
        let h = "Application,ProcessID,SwapChainAddress,PresentRuntime,SyncInterval,PresentFlags,VidPnSourceId,LayerIndex,AllowsTearing,PresentMode,FrameType,HybridPresent,TimeInMs,MsBetweenSimulationStart,MsBetweenPresents,MsBetweenDisplayChange,MsInPresentAPI,MsRenderPresentLatency,MsUntilDisplayed,MsPCLatency,CPUStartTimeInMs,MsBetweenAppStart,MsCPUBusy,MsCPUWait,MsGPULatency,MsGPUTime,MsGPUBusy,MsGPUWait,MsVideoBusy,MsAnimationError,AnimationTime,MsFlipDelay,MsAllInputToPhotonLatency,MsClickToPhotonLatency,MsInstrumentedLatency,PresentId";
        let r = "dwm.exe,1916,0x0,Other,-1,0,0,0,0,Hardware: Legacy Flip,Application,0,13.4298,NA,4.43960000000000,4.04760000000000,0.00000000000000,0.43520000000000,3.1275,NA,8.9902,4.4396,4.4396,0.0000,0.2904,4.5844,0.5317,4.0527,0.0000,-0.0889,8.9902,NA,NA,NA,NA,1167";
        let c = PmCsv::header(h).unwrap();
        let s = summarise(&c, &[c.row(r).unwrap()]);
        assert_eq!(s.frame_ms, vec![4.4396]);
        assert_eq!(s.mean(&["pm_until_displayed_ms"]), Some(3.1275));
        assert_eq!(s.mean(&["pm_gpu_busy_ms"]), Some(0.5317));
        assert_eq!(s.text("pm_present_mode"), Some("Hardware: Legacy Flip"));
        assert_eq!(s.text("pm_frame_type"), Some("Application"));
        assert!(s.mean(&["pm_time_in_ms"]).is_none() && s.mean(&["pm_cpu_start_time_in_ms"]).is_none() && s.mean(&["pm_present_id"]).is_none());
        assert_eq!(s.dropped, 0);
    }

    fn t(frame: f64, gpu: f64, cpu: f64) -> Timing { Timing { frame: Some(frame), gpu: Some(gpu), cpu: Some(cpu) } }
    /// Judges `last` after `n` ordinary frames.
    fn after(n: usize, usual: Timing, last: Timing) -> Stutters {
        let mut d = StutterDetector::default();
        d.add("a", &vec![usual; n]);
        d.add("a", &[last])
    }

    #[test]
    fn stutter_needs_all_three_limits() {
        let count = |usual: f64, ms: f64| after(120, t(usual, 1.0, 1.0), t(ms, 1.0, 1.0)).count;
        assert_eq!((count(4.0, 20.0), count(4.0, 20.01)), (0, 1));   // 20 ms
        assert_eq!((count(10.0, 25.0), count(10.0, 25.01)), (0, 1)); // 2.5x
        assert_eq!((count(16.0, 39.0), count(16.0, 40.01)), (0, 1));
        // +8 ms never decides by itself: it is only above 2.5x under a 5.3 ms median, where 20 ms is higher still.
        assert_eq!(count(5.0, 13.5), 0);
        assert_eq!(count(33.3, 50.0), 0); // steady 30 fps
    }

    #[test]
    fn stutter_warms_up_first() {
        let (usual, slow) = (t(5.0, 3.0, 3.0), t(50.0, 3.0, 3.0));
        assert_eq!(after(29, usual, slow), Stutters::default());
        assert_eq!(after(30, usual, slow), Stutters { count: 1, unclear: 1, frames: 1, seconds: 1, ms: 50, ..Default::default() });
        // The slow frames of a loading screen are what's usual, not stutters.
        assert_eq!(StutterDetector::default().add("a", &vec![slow; 200]).count, 0);
    }

    #[test]
    fn stutter_cause_must_stand_out_alone() {
        let cause = |gpu, cpu| { let s = after(60, t(10.0, 8.0, 6.0), Timing { frame: Some(40.0), gpu, cpu }); assert_eq!(s.count, 1); (s.gpu, s.cpu, s.unclear) };
        assert_eq!(cause(Some(30.0), Some(6.0)), (1, 0, 0));
        assert_eq!(cause(Some(8.0), Some(30.0)), (0, 1, 0));
        assert_eq!(cause(Some(30.0), Some(30.0)), (0, 0, 1)); // both
        assert_eq!(cause(Some(8.0), Some(6.0)), (0, 0, 1));   // neither
        assert_eq!(cause(Some(12.0), Some(6.0)), (0, 0, 1));  // exactly 1.5x and +4 ms
        assert_eq!(cause(Some(12.01), Some(6.0)), (1, 0, 0));
        assert_eq!(cause(Some(8.0), Some(10.0)), (0, 0, 1));  // 1.5x, but exactly +4 ms
        assert_eq!(cause(Some(30.0), None), (0, 0, 1));       // the CPU may have been busy too
        // 1.5x on its own isn't reached: +4 ms over 20 ms.
        assert_eq!(after(60, t(22.0, 20.0, 2.0), t(60.0, 29.0, 2.0)).unclear, 1);
        // Busy times that only just started arriving have no usual value yet.
        let mut d = StutterDetector::default();
        d.add("a", &vec![Timing { frame: Some(10.0), gpu: None, cpu: None }; 60]);
        d.add("a", &vec![t(10.0, 8.0, 6.0); 29]);
        assert_eq!(d.add("a", &[t(40.0, 30.0, 6.0)]).unclear, 1);
        assert_eq!(d.add("a", &[t(40.0, 30.0, 6.0)]).gpu, 1);
    }

    #[test]
    fn stutter_history_is_bounded_and_spans_seconds() {
        let mut d = StutterDetector::default();
        for _ in 0..10 { d.add("a", &vec![t(5.0, 1.0, 1.0); 100]); }
        assert_eq!(d.recent.len(), STUTTER_HISTORY);
        assert_eq!(d.add("a", &[]), Stutters::default()); // a second without frames keeps the history
        assert_eq!(d.add("a", &[t(30.0, 1.0, 1.0); 3]).count, 3); // each slow frame counts
        // A lasting drop counts until half of the last 120 frames are slow; then it is what's usual.
        let mut d = StutterDetector::default();
        d.add("a", &vec![t(5.0, 1.0, 1.0); 120]);
        let drop = d.add("a", &vec![t(30.0, 1.0, 1.0); 300]);
        assert_eq!((drop.count, drop.frames), (60, 300));
    }

    #[test]
    fn stutter_starts_over_on_another_chain_or_run() {
        let (usual, slow) = (t(5.0, 1.0, 1.0), t(50.0, 1.0, 1.0));
        for other in [chain_id(0, "0xB"), chain_id(1, "0xA")] {
            let mut d = StutterDetector::default();
            d.add(&chain_id(0, "0xA"), &vec![usual; 120]);
            assert_eq!(d.add(&other, &[slow]), Stutters::default());
            d.add(&other, &vec![usual; 29]);
            assert_eq!(d.add(&other, &[slow]).count, 1);
            assert_eq!(d.add(&chain_id(0, "0xA"), &[slow]), Stutters::default()); // going back starts over too
        }
    }

    #[test]
    fn stutter_ignores_impossible_values() {
        let c = PmCsv::header("SwapChainAddress,MsBetweenPresents,MsGPUBusy,MsCPUBusy").unwrap();
        let timing = |l: &str| c.timing(&c.row(l).unwrap().1);
        for bad in ["NA", "", "0", "-5", "inf", "NaN", "1e999"] {
            assert_eq!(timing(&format!("0xA,{bad},{bad},1")).frame, None, "{bad}");
            if bad != "0" { assert_eq!(timing(&format!("0xA,5,{bad},1")).gpu, None, "{bad}") }
        }
        assert_eq!(timing("0xA,5,0,1"), t(5.0, 0.0, 1.0)); // an idle GPU is a measurement
        let bad = Timing { frame: None, gpu: Some(1.0), cpu: Some(1.0) };
        assert_eq!(after(30, bad, t(50.0, 1.0, 1.0)), Stutters::default()); // they don't warm it up
        assert_eq!(after(30, t(5.0, 1.0, 1.0), bad), Stutters::default()); // and aren't judged
        // Older PresentMon names, and none at all.
        let c = PmCsv::header("SwapChainAddress,MsBetweenPresents,GPUBusy,CPUBusy").unwrap();
        assert_eq!(c.timing(&c.row("0xA,5,2,3").unwrap().1), t(5.0, 2.0, 3.0));
        let c = PmCsv::header("SwapChainAddress,MsBetweenPresents").unwrap();
        assert_eq!(c.timing(&c.row("0xA,5").unwrap().1), Timing { frame: Some(5.0), gpu: None, cpu: None });
    }

    #[test]
    fn stutter_coverage() {
        assert!(Stutters::default().fields().is_empty());
        assert_eq!(Stutters::default().csv(), ",,,,,,,");
        assert_eq!(Stutters::default().csv().split(',').count(), STUTTER_COLUMNS.split(',').count());
        let mut d = StutterDetector::default();
        let first = d.add("a", &vec![t(10.0, 1.0, 1.0); 100]);
        assert_eq!((first.frames, first.seconds, first.ms), (70, 1, 700)); // part of a second is one second, but 700 ms
        assert_eq!(first.csv(), "1,0,0,0,0,70,1,700"); // a measured zero
        assert_eq!(first.fields()[0], ("stutter_version", 1));
        assert_eq!(first.fields()[6], ("stutter_observed_seconds", 1));
        assert_eq!(first.fields()[7], ("stutter_observed_ms", 700));
        let long = d.add("a", &vec![t(10.0, 1.0, 1.0); 104]); // a slightly long second
        assert_eq!((long.seconds, long.ms), (1, 1040));
        let backlog = d.add("a", &vec![t(10.0, 1.0, 1.0); 1400]); // a backlog after a pause
        assert_eq!((backlog.seconds, backlog.ms), (14, 14_000));
        let frozen = d.add("a", &[t(600_000.0, 1.0, 1.0)]); // ten minutes minimised
        assert_eq!((frozen.seconds, frozen.ms), (1, 1000));
        // Rounded once per call, to the nearest ms, and never 0 once a frame was judged.
        assert_eq!(d.add("a", &[t(0.2, 1.0, 1.0)]).ms, 1);
        assert_eq!(d.add("a", &[t(1.4, 1.0, 1.0), t(1.4, 1.0, 1.0)]).ms, 3);
        assert_eq!(d.add("a", &[t(4.4, 1.0, 1.0)]).ms, 4);
        // Calls a little over a second each round to 1 s but add up exactly in ms.
        let mut total = Stutters::default();
        for _ in 0..10 { total.add(&d.add("a", &vec![t(11.0, 1.0, 1.0); 100])) }
        assert_eq!((total.seconds, total.ms), (10, 11_000));
    }

    fn session() -> Session {
        let none = || Capture { child: None, problem: None, errors: Default::default(), started: Instant::now(), exited: None, frames: 0 };
        let shared: Arc<Mutex<Shared>> = Default::default();
        shared.lock().unwrap().csv = PmCsv::header("SwapChainAddress,MsBetweenPresents,MsGPUBusy,MsCPUBusy").map(Arc::new);
        Session { pm: none(), restart: Box::new(move |_, _| none()), restarts: 0, lhm: None, nvml: None, amd: None, amd_started: Instant::now(), amd_path: Default::default(), checks: 0, intervals: Default::default(), amd_installed: false,
            amd_timed_out: false, amd_exited: false, pid: 0, recording: false, probe: Default::default(), display: Default::default(), shared, frames: Frames::new(),
            peak: HashMap::new(), sum: HashMap::new(), pm_text: HashMap::new(), pm_frames: 0, pm_dropped: 0, detector: Default::default(), stutters: Default::default() }
    }
    fn feed(s: &Session, run: u32, n: usize, l: &str) {
        let mut sh = s.shared.lock().unwrap();
        let (swap, fields) = sh.csv.as_ref().unwrap().row(l).unwrap();
        for _ in 0..n { sh.frames.push((chain_id(run, &swap), fields.clone())) }
    }

    #[test]
    fn peeking_never_counts_stutters() {
        let mut s = session();
        feed(&s, 0, 100, "0xA,10,8,6");
        s.peek();
        assert_eq!(s.second().stutters.frames, 70);
        feed(&s, 0, 1, "0xA,60,50,6");
        for _ in 0..3 { s.peek(); }
        assert_eq!(s.stutters.count, 0);
        let second = s.second().stutters;
        assert_eq!((second.count, second.gpu, second.frames), (1, 1, 1));
        s.peek();
        assert_eq!(s.second().stutters, Stutters::default()); // no new frames
        assert_eq!((s.stutters.count, s.stutters.gpu, s.stutters.frames, s.stutters.seconds, s.stutters.ms), (1, 1, 71, 2, 760)); // the seconds added up
    }

    #[test]
    fn changing_benchmark_process_keeps_the_session() {
        let mut s = session();
        feed(&s, 0, 100, "0xA,10,8,6");
        s.second();
        assert!(s.follow_process(25));
        assert!(!s.follow_process(25));
        assert_eq!((s.pid, s.restarts, s.stutters.frames), (25, 1, 70));
    }

    #[test]
    fn a_restarted_capture_warms_up_again() {
        let mut s = session();
        feed(&s, 0, 100, "0xA,10,8,6");
        s.second();
        s.restart_fps();
        feed(&s, 0, 2, "0xA,10,8,6"); // left over from the old run
        feed(&s, 1, 20, "0xA,60,8,6");
        assert_eq!(s.second().stutters, Stutters::default());
        feed(&s, 1, 100, "0xA,10,8,6");
        assert_eq!(s.second().stutters.frames, 90);
        assert_eq!(s.stutters.frames, 70 + 90); // the match keeps what it had
    }

    #[test]
    fn column_keys() {
        assert_eq!(pm_key("MsGPUBusy"), "pm_gpu_busy_ms");
        assert_eq!(pm_key("MsClickToPhotonLatency"), "pm_click_to_photon_latency_ms");
        assert_eq!(pm_key("PresentMode"), "pm_present_mode");
        assert_eq!(pm_key("DisplayLatency"), "pm_display_latency");
        assert_eq!(pm_key("MsPCLatency"), "pm_pc_latency_ms");
        assert_eq!(pm_key("Msx"), "pm_msx");
    }

    #[test]
    fn says_why_there_is_no_fps() {
        let capture = |problem, ago, exited: Option<(u64, i32)>, frames, errors: &str| Capture { child: None, problem, errors: Arc::new(Mutex::new(errors.into())),
            started: Instant::now() - Duration::from_secs(ago), exited: exited.map(|(s, code)| (Instant::now() - Duration::from_secs(s), Some(code))), frames }.problem();
        assert_eq!(capture(Some(FpsProblem::Missing), 0, None, 0, ""), Some(FpsProblem::Missing));
        assert_eq!(capture(None, 5, None, 0, ""), None); // just started
        assert_eq!(capture(None, 20, None, 0, ""), Some(FpsProblem::NoFrames));
        assert_eq!(capture(None, 20, None, 9, ""), None);
        assert_eq!(capture(None, 20, Some((1, 0)), 9, ""), None); // the game may have closed
        assert_eq!(capture(None, 20, Some((4, 6)), 9, "warning: a\r\nerror: access denied\r\n\r\n"), Some(FpsProblem::Stopped("error: access denied".into())));
        assert_eq!(capture(None, 20, Some((4, 6)), 0, ""), Some(FpsProblem::Stopped("exit code 6".into())));
        assert!(complaint(&"x".repeat(999), None).len() == 160);
    }

    #[test]
    fn a_missing_presentmon_is_reported() {
        let none = std::env::temp_dir().join("playscope-no-presentmon");
        assert_eq!(Capture::start(&none, &none, 1, "x", 0, &Default::default()).problem(), Some(FpsProblem::Missing));
    }

    #[test]
    fn requested_vsync_is_the_most_common_sync_interval() {
        let c = PmCsv::header("SwapChainAddress,SyncInterval,MsBetweenPresents").unwrap();
        let rows = |l: &[&str]| l.iter().map(|l| c.row(l).unwrap()).collect::<Vec<_>>();
        assert_eq!(summarise(&c, &rows(&["0xA,0,5", "0xA,0,5", "0xA,1,5", "0xB,1,5"])).sync_interval, Some(0)); // the game's chain only
        assert_eq!(summarise(&c, &rows(&["0xA,1,5", "0xA,0,5"])).sync_interval, Some(0)); // a tie goes to the lower
        assert_eq!(summarise(&c, &rows(&["0xA,-1,5"])).sync_interval, Some(-1));
        assert_eq!(summarise(&c, &rows(&["0xA,NA,5"])).sync_interval, None);
        let none = PmCsv::header("SwapChainAddress,MsBetweenPresents").unwrap();
        assert_eq!(summarise(&none, &[none.row("0xA,5").unwrap()]).sync_interval, None); // no column is unknown, not off
    }

    #[test]
    fn amd_helper_display_lines() {
        let mut s = Shared::default();
        amd_line(&mut s, "display\tname=early"); // before "displays": ignored
        amd_line(&mut s, "info\ttuning_status=available");
        amd_line(&mut s, "displays\tstatus=ok\tcount=9");
        for i in 0..9 { amd_line(&mut s, &format!("display\tindex={i}\tname=LG ULTRAGEAR\tfreesync_supported=true")) }
        assert_eq!(s.info["tuning_status"], "available");
        let (status, list) = s.amd_displays.clone().unwrap();
        assert_eq!((status.as_str(), list.len()), ("ok", 8));
        assert_eq!(list[0]["name"], "LG ULTRAGEAR");
        let mut session = session();
        assert_eq!(session.helper(), display::Helper::NoHelper);
        session.amd_installed = true;
        assert_eq!(session.helper(), display::Helper::Pending);
        session.amd_exited = true;
        assert_eq!(session.helper(), display::Helper::Unavailable);
        session.amd_timed_out = true;
        assert_eq!(session.helper(), display::Helper::TimedOut);
        amd_line(&mut session.shared.lock().unwrap(), "displays\tstatus=unavailable");
        assert_eq!(session.helper(), display::Helper::Unavailable);
        amd_line(&mut session.shared.lock().unwrap(), "displays\tstatus=ok");
        amd_line(&mut session.shared.lock().unwrap(), "display\tname=X\tnative_width=1920\tnative_height=1080\tfreesync_enabled=false");
        assert_eq!(session.helper(), display::Helper::Listed(vec![display::AmdDisplay { name: Some("X".into()), native: Some((1920, 1080)), supported: None, enabled: Some(false) }]));
        assert!(session.second().display.is_empty()); // the overlay's session never probes
    }

    #[test]
    fn helper_output() {
        let m = kv("gpu=AMD Radeon RX 9070 XT\tdriver=32.0.21030.2001\tadrenalin=25.11.1");
        assert_eq!(m["gpu"], "AMD Radeon RX 9070 XT");
        assert_eq!(m["adrenalin"], "25.11.1");
        assert_eq!(driver_version(&m), "25.11.1");
        let m = kv("gpu=NVIDIA GeForce RTX 4080\tdriver=32.0.15.6636\tadrenalin=\tnvidia=566.36");
        assert_eq!(driver_version(&m), "566.36");
        assert_eq!(driver_version(&kv("gpu=Intel Arc A770\tdriver=32.0.101.6299\tadrenalin=\tnvidia=")), "32.0.101.6299");
    }
}
