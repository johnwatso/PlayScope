// Direct NVIDIA GPU telemetry via nvml.dll, which ships with every NVIDIA GeForce/Studio/Quadro driver.
// Loaded dynamically from System32 (with a Known Folder fallback to Program Files\NVIDIA Corporation\NVSMI\nvml.dll),
// so there is no SDK dependency, no kernel driver (WinRing0/PawnIO), and no nvidia-smi subprocess.
// Pure logic tests run on any OS: rustc --edition 2021 --test app/src/nvml.rs -o /tmp/nvml && /tmp/nvml
use std::collections::HashMap;

/// Power limit offset in whole percent from the card's default, matching AMD's tuning_power_limit_pct.
pub fn power_limit_pct(limit_mw: u32, default_mw: u32) -> Option<i64> {
    if limit_mw == 0 || default_mw == 0 { return None }
    Some((((limit_mw as f64 / default_mw as f64) - 1.0) * 100.0).round() as i64)
}

/// Whether a GPU temperature reading in °C is physically plausible.
/// Filters out uninitialized 0 °C and NVIDIA Blackwell/LHM 255 °C ghost sensors.
pub fn plausible_temp(c: f64) -> bool {
    c.is_finite() && c > 0.0 && c <= 150.0
}

/// Merges LibreHardwareMonitor sensor readings with native NVML readings.
/// When NVML is active (non-empty), NVML is authoritative for every GPU metric it reports,
/// and LHM's supplementary GPU temperatures (gpu_hotspot, gpu_memory_temp) are sanity-checked
/// against NVML's gpu_temp so stuck or bogus LHM readings (e.g. 99 °C or 255 °C) are dropped.
pub fn merge_sensors(lhm: &HashMap<String, f64>, nvml: &HashMap<String, f64>) -> HashMap<String, f64> {
    let mut out = lhm.clone();
    // Filter impossible GPU temperatures even when NVML isn't present (e.g. AMD/Intel).
    for k in ["gpu_temp", "gpu_hotspot", "gpu_memory_temp"] {
        if out.get(k).is_some_and(|&v| !plausible_temp(v)) {
            out.remove(k);
        }
    }
    if nvml.is_empty() {
        return out;
    }
    for (k, &v) in nvml {
        if v.is_finite() {
            out.insert(k.clone(), v);
        }
    }
    if let Some(&core) = nvml.get("gpu_temp").filter(|&&v| plausible_temp(v)) {
        if let Some(&hot) = out.get("gpu_hotspot") {
            // A real GPU hotspot sits at or slightly above core temp, never wildly below it or >45 °C above it.
            if hot < core - 5.0 || hot > core + 45.0 {
                out.remove("gpu_hotspot");
            }
        }
    }
    out
}

/// Human-readable description of an NVML return code, for diagnostics.
pub fn status_name(code: i32) -> &'static str {
    match code {
        0 => "SUCCESS",
        1 => "UNINITIALIZED",
        2 => "INVALID_ARGUMENT",
        3 => "NOT_SUPPORTED",
        4 => "NO_PERMISSION",
        6 => "NOT_FOUND",
        7 => "INSUFFICIENT_SIZE",
        8 => "INSUFFICIENT_POWER",
        9 => "DRIVER_NOT_LOADED",
        10 => "TIMEOUT",
        12 => "NVML_LIBRARY_NOT_FOUND",
        13 => "FUNCTION_NOT_FOUND",
        15 => "GPU_IS_LOST",
        999 => "UNKNOWN",
        _ => "ERROR",
    }
}

/// Summary of a one-shot NVML probe, used in exported diagnostics.
#[derive(Clone, Debug, Default)]
pub struct ProbeReport {
    available: bool,
    source: &'static str,
    driver: String,
    gpu_count: u32,
    // Only fixed diagnostics and numeric measurements. Never append device names or OS errors.
    lines: Vec<String>,
}

impl ProbeReport {
    pub fn format(&self) -> String {
        let mut out = String::from("\n=== NVIDIA NVML Probe ===\n");
        out.push_str(&format!("available: {}\n", self.available));
        if !self.source.is_empty() { out.push_str(&format!("library: {}\n", self.source)); }
        // NVML returns a driver string such as 566.36. Reject unexpected text.
        if let Some((major, minor)) = self.driver.split_once('.') {
            if [major, minor].iter().all(|p| (1..=5).contains(&p.len()) && p.bytes().all(|c| c.is_ascii_digit())) {
                out.push_str(&format!("driver: {}\n", self.driver));
            }
        }
        out.push_str(&format!("gpu_count: {}\n", self.gpu_count));
        for line in &self.lines {
            out.push_str(line);
            out.push('\n');
        }
        out
    }
}

#[cfg(windows)]
mod imp {
    use super::*;
    use std::ffi::{c_char, c_int, c_uint, c_void, CStr, OsStr};
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::{FreeLibrary, HMODULE};
    use windows_sys::Win32::System::LibraryLoader::{
        GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32,
    };

    type NvmlReturn = c_int;
    type NvmlDevice = *mut c_void;

    const NVML_SUCCESS: NvmlReturn = 0;
    const NVML_TEMPERATURE_GPU: c_uint = 0;
    const NVML_CLOCK_GRAPHICS: c_uint = 0;
    const NVML_CLOCK_MEM: c_uint = 2;
    // NVML_STRUCT_VERSION(FanSpeedInfo, 1) = (1 << 24) | sizeof(NvmlFanSpeedInfo)
    const NVML_FAN_SPEED_INFO_V1: c_uint = (1 << 24) | 12;

    #[repr(C)]
    struct NvmlUtilization {
        gpu: c_uint,
        memory: c_uint,
    }

    #[repr(C)]
    struct NvmlMemory {
        total: u64,
        free: u64,
        used: u64,
    }

    #[repr(C)]
    struct NvmlFanSpeedInfo {
        version: c_uint,
        fan: c_uint,
        speed: c_uint,
    }

    type FnInit = unsafe extern "C" fn() -> NvmlReturn;
    type FnShutdown = unsafe extern "C" fn() -> NvmlReturn;
    type FnDriverVersion = unsafe extern "C" fn(*mut c_char, c_uint) -> NvmlReturn;
    type FnDeviceCount = unsafe extern "C" fn(*mut c_uint) -> NvmlReturn;
    type FnDeviceHandle = unsafe extern "C" fn(c_uint, *mut NvmlDevice) -> NvmlReturn;
    type FnDeviceName = unsafe extern "C" fn(NvmlDevice, *mut c_char, c_uint) -> NvmlReturn;
    type FnTemperature = unsafe extern "C" fn(NvmlDevice, c_uint, *mut c_uint) -> NvmlReturn;
    type FnPowerUsage = unsafe extern "C" fn(NvmlDevice, *mut c_uint) -> NvmlReturn;
    type FnClockInfo = unsafe extern "C" fn(NvmlDevice, c_uint, *mut c_uint) -> NvmlReturn;
    type FnUtilization = unsafe extern "C" fn(NvmlDevice, *mut NvmlUtilization) -> NvmlReturn;
    type FnMemoryInfo = unsafe extern "C" fn(NvmlDevice, *mut NvmlMemory) -> NvmlReturn;
    type FnFanSpeed = unsafe extern "C" fn(NvmlDevice, *mut c_uint) -> NvmlReturn;
    type FnFanSpeedV2 = unsafe extern "C" fn(NvmlDevice, c_uint, *mut c_uint) -> NvmlReturn;
    type FnFanSpeedRpm = unsafe extern "C" fn(NvmlDevice, *mut NvmlFanSpeedInfo) -> NvmlReturn;
    type FnConstraints = unsafe extern "C" fn(NvmlDevice, *mut c_uint, *mut c_uint) -> NvmlReturn;
    type FnPowerLimit = unsafe extern "C" fn(NvmlDevice, *mut c_uint) -> NvmlReturn;
    type FnPerfState = unsafe extern "C" fn(NvmlDevice, *mut c_uint) -> NvmlReturn;

    unsafe fn sym<T>(dll: HMODULE, name: &[u8]) -> Option<T> {
        let ptr = GetProcAddress(dll, name.as_ptr())?;
        Some(std::mem::transmute_copy(&ptr))
    }

    fn load_library() -> Option<(HMODULE, &'static str)> {
        let wide = |s: &OsStr| -> Vec<u16> { s.encode_wide().chain(Some(0)).collect() };
        let sys = wide(OsStr::new("nvml.dll"));
        let h = unsafe { LoadLibraryExW(sys.as_ptr(), std::ptr::null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32) };
        if !h.is_null() {
            return Some((h, "System32"));
        }
        // Preserve older / non-DCH installs without trusting ProgramFiles or dependency search paths from the environment.
        let path = crate::system::program_files()?.join("NVIDIA Corporation/NVSMI/nvml.dll");
        let w = wide(path.as_os_str());
        let h = unsafe { LoadLibraryExW(w.as_ptr(), std::ptr::null_mut(), LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32) };
        if !h.is_null() {
            return Some((h, "NVSMI"));
        }
        None
    }

    fn c_buf_str(buf: &[c_char]) -> String {
        let ptr = buf.as_ptr();
        unsafe { CStr::from_ptr(ptr) }
            .to_string_lossy()
            .chars()
            .filter(|c| !c.is_control())
            .collect::<String>()
            .trim()
            .to_string()
    }

    struct Api {
        dll: HMODULE,
        source: &'static str,
        shutdown: FnShutdown,
        driver_version: Option<FnDriverVersion>,
        device_count: FnDeviceCount,
        device_handle: FnDeviceHandle,
        device_name: Option<FnDeviceName>,
        temperature: Option<FnTemperature>,
        power_usage: Option<FnPowerUsage>,
        clock_info: Option<FnClockInfo>,
        utilization: Option<FnUtilization>,
        memory_info: Option<FnMemoryInfo>,
        fan_speed: Option<FnFanSpeed>,
        fan_speed_v2: Option<FnFanSpeedV2>,
        fan_speed_rpm: Option<FnFanSpeedRpm>,
        constraints: Option<FnConstraints>,
        power_limit: Option<FnPowerLimit>,
        power_default_limit: Option<FnPowerLimit>,
        perf_state: Option<FnPerfState>,
    }

    // Raw function pointers and HMODULE are process-global and thread-safe to move across threads.
    unsafe impl Send for Api {}

    impl Api {
        fn open() -> Result<Self, String> {
            let Some((dll, source)) = load_library() else {
                return Err("nvml.dll not found".into());
            };
            unsafe {
                let init: Option<FnInit> = sym(dll, b"nvmlInit_v2\0").or_else(|| sym(dll, b"nvmlInit\0"));
                let shutdown: Option<FnShutdown> = sym(dll, b"nvmlShutdown\0");
                let device_count: Option<FnDeviceCount> =
                    sym(dll, b"nvmlDeviceGetCount_v2\0").or_else(|| sym(dll, b"nvmlDeviceGetCount\0"));
                let device_handle: Option<FnDeviceHandle> =
                    sym(dll, b"nvmlDeviceGetHandleByIndex_v2\0").or_else(|| sym(dll, b"nvmlDeviceGetHandleByIndex\0"));
                let (Some(init), Some(shutdown), Some(device_count), Some(device_handle)) =
                    (init, shutdown, device_count, device_handle)
                else {
                    FreeLibrary(dll);
                    return Err("nvml.dll missing required entry points".into());
                };
                let rc = init();
                if rc != NVML_SUCCESS {
                    FreeLibrary(dll);
                    return Err(format!("nvmlInit failed: {} ({rc})", status_name(rc)));
                }
                Ok(Api {
                    dll,
                    source,
                    shutdown,
                    driver_version: sym(dll, b"nvmlSystemGetDriverVersion\0"),
                    device_count,
                    device_handle,
                    device_name: sym(dll, b"nvmlDeviceGetName\0"),
                    temperature: sym(dll, b"nvmlDeviceGetTemperature\0"),
                    power_usage: sym(dll, b"nvmlDeviceGetPowerUsage\0"),
                    clock_info: sym(dll, b"nvmlDeviceGetClockInfo\0"),
                    utilization: sym(dll, b"nvmlDeviceGetUtilizationRates\0"),
                    memory_info: sym(dll, b"nvmlDeviceGetMemoryInfo\0"),
                    fan_speed: sym(dll, b"nvmlDeviceGetFanSpeed\0"),
                    fan_speed_v2: sym(dll, b"nvmlDeviceGetFanSpeed_v2\0"),
                    fan_speed_rpm: sym(dll, b"nvmlDeviceGetFanSpeedRPM\0"),
                    constraints: sym(dll, b"nvmlDeviceGetPowerManagementLimitConstraints\0"),
                    power_limit: sym(dll, b"nvmlDeviceGetPowerManagementLimit\0"),
                    power_default_limit: sym(dll, b"nvmlDeviceGetPowerManagementDefaultLimit\0"),
                    perf_state: sym(dll, b"nvmlDeviceGetPerformanceState\0"),
                })
            }
        }

        fn driver(&self) -> String {
            let Some(f) = self.driver_version else { return String::new() };
            let mut buf = [0 as c_char; 80];
            let rc = unsafe { f(buf.as_mut_ptr(), buf.len() as c_uint) };
            if rc == NVML_SUCCESS { c_buf_str(&buf) } else { String::new() }
        }

        fn count(&self) -> Result<u32, NvmlReturn> {
            let mut n: c_uint = 0;
            let rc = unsafe { (self.device_count)(&mut n) };
            if rc == NVML_SUCCESS { Ok(n) } else { Err(rc) }
        }

        fn handle(&self, index: u32) -> Result<NvmlDevice, NvmlReturn> {
            let mut h: NvmlDevice = std::ptr::null_mut();
            let rc = unsafe { (self.device_handle)(index, &mut h) };
            if rc == NVML_SUCCESS && !h.is_null() { Ok(h) } else { Err(rc) }
        }

        fn name(&self, dev: NvmlDevice) -> String {
            let Some(f) = self.device_name else { return String::new() };
            let mut buf = [0 as c_char; 96];
            let rc = unsafe { f(dev, buf.as_mut_ptr(), buf.len() as c_uint) };
            if rc == NVML_SUCCESS { c_buf_str(&buf) } else { String::new() }
        }

        fn sample_device(&self, dev: NvmlDevice) -> HashMap<String, f64> {
            let mut m = HashMap::new();
            unsafe {
                if let Some(f) = self.temperature {
                    let mut t: c_uint = 0;
                    if f(dev, NVML_TEMPERATURE_GPU, &mut t) == NVML_SUCCESS && plausible_temp(t as f64) {
                        m.insert("gpu_temp".into(), t as f64);
                    }
                }
                if let Some(f) = self.power_usage {
                    let mut mw: c_uint = 0;
                    if f(dev, &mut mw) == NVML_SUCCESS {
                        m.insert("gpu_power".into(), mw as f64 / 1000.0);
                    }
                }
                if let Some(f) = self.clock_info {
                    let mut mhz: c_uint = 0;
                    if f(dev, NVML_CLOCK_GRAPHICS, &mut mhz) == NVML_SUCCESS {
                        m.insert("gpu_clock".into(), mhz as f64);
                    }
                    let mut mem: c_uint = 0;
                    if f(dev, NVML_CLOCK_MEM, &mut mem) == NVML_SUCCESS {
                        m.insert("gpu_mem_clock".into(), mem as f64);
                    }
                }
                if let Some(f) = self.utilization {
                    let mut u = NvmlUtilization { gpu: 0, memory: 0 };
                    if f(dev, &mut u) == NVML_SUCCESS {
                        m.insert("gpu_load".into(), u.gpu as f64);
                    }
                }
                if let Some(f) = self.memory_info {
                    let mut mem = NvmlMemory { total: 0, free: 0, used: 0 };
                    if f(dev, &mut mem) == NVML_SUCCESS {
                        m.insert("gpu_vram_mb".into(), mem.used as f64 / (1024.0 * 1024.0));
                    }
                }
                let mut fan_pct: Option<u32> = None;
                if let Some(f) = self.fan_speed_v2 {
                    let mut pct: c_uint = 0;
                    if f(dev, 0, &mut pct) == NVML_SUCCESS { fan_pct = Some(pct); }
                }
                if fan_pct.is_none() {
                    if let Some(f) = self.fan_speed {
                        let mut pct: c_uint = 0;
                        if f(dev, &mut pct) == NVML_SUCCESS { fan_pct = Some(pct); }
                    }
                }
                if let Some(pct) = fan_pct {
                    m.insert("gpu_fan_pct".into(), pct as f64);
                }
                if let Some(f) = self.fan_speed_rpm {
                    let mut info = NvmlFanSpeedInfo { version: NVML_FAN_SPEED_INFO_V1, fan: 0, speed: 0 };
                    if f(dev, &mut info) == NVML_SUCCESS {
                        m.insert("gpu_fan_rpm".into(), info.speed as f64);
                    }
                }
            }
            m
        }

        fn power_limits(&self, dev: NvmlDevice) -> (Option<u32>, Option<u32>) {
            let lim = self.power_limit.and_then(|f| {
                let mut mw = 0;
                (unsafe { f(dev, &mut mw) } == NVML_SUCCESS && mw > 0).then_some(mw)
            });
            let def = self.power_default_limit.and_then(|f| {
                let mut mw = 0;
                (unsafe { f(dev, &mut mw) } == NVML_SUCCESS && mw > 0).then_some(mw)
            });
            (lim, def)
        }
    }

    impl Drop for Api {
        fn drop(&mut self) {
            unsafe {
                let _ = (self.shutdown)();
                FreeLibrary(self.dll);
            }
        }
    }

    pub struct Session {
        api: Api,
        device: NvmlDevice,
        info: HashMap<String, String>,
    }

    unsafe impl Send for Session {}

    impl Session {
        pub fn open() -> Option<Self> {
            let api = Api::open().ok()?;
            let count = api.count().ok()?;
            if count == 0 { return None; }
            let device = api.handle(0).ok()?;
            let mut info = HashMap::new();
            info.insert("nvml_status".into(), "available".into());
            let driver = api.driver();
            if !driver.is_empty() {
                info.insert("nvidia".into(), driver);
            }
            let name = api.name(device);
            if !name.is_empty() {
                info.insert("gpu".into(), name.clone());
            }
            if count > 1 {
                info.insert("tuning_status".into(), "multiple NVIDIA GPUs".into());
            } else {
                info.insert("tuning_status".into(), "available".into());
                if !name.is_empty() {
                    info.insert("tuning_gpu".into(), name);
                }
                if let Some(f) = api.constraints {
                    let (mut lo, mut hi) = (0,0);
                    if unsafe { f(device, &mut lo, &mut hi) } == NVML_SUCCESS && lo > 0 && hi >= lo {
                        info.insert("range_power_limit_mw".into(), format!("{lo}:{hi}:unknown"));
                    }
                }
                let (lim, def) = api.power_limits(device);
                if let Some(v) = lim { info.insert("tuning_power_limit_mw".into(), v.to_string()); }
                if let Some(v) = def { info.insert("tuning_default_power_limit_mw".into(), v.to_string()); }
                if let (Some(l), Some(d)) = (lim, def) {
                    if let Some(pct) = power_limit_pct(l, d) {
                        info.insert("tuning_power_limit_pct".into(), pct.to_string());
                        info.insert("tuning_default_power_limit_pct".into(), "0".into());
                    }
                }
            }
            Some(Session { api, device, info })
        }

        pub fn limit_changed(&self) -> Option<bool> {
            let old = self.info.get("tuning_power_limit_mw")?.parse::<u32>().ok()?;
            Some(self.api.power_limits(self.device).0? != old)
        }

        pub fn info(&self) -> HashMap<String, String> {
            self.info.clone()
        }

        pub fn sample(&self) -> HashMap<String, f64> {
            self.api.sample_device(self.device)
        }
    }

    pub fn probe() -> ProbeReport {
        let mut r = ProbeReport::default();
        let api = match Api::open() {
            Ok(a) => a,
            Err(e) => {
                r.lines.push(format!("error: {e}"));
                return r;
            }
        };
        r.available = true;
        r.source = api.source;
        r.driver = api.driver();
        let count = match api.count() {
            Ok(n) => n,
            Err(rc) => {
                r.lines.push(format!("device_count_error: {} ({rc})", status_name(rc)));
                return r;
            }
        };
        r.gpu_count = count;
        for i in 0..count.min(8) {
            let dev = match api.handle(i) {
                Ok(d) => d,
                Err(rc) => {
                    r.lines.push(format!("gpu[{i}]: handle error {} ({rc})", status_name(rc)));
                    continue;
                }
            };
            unsafe {
                if let Some(f) = api.temperature {
                    let mut t: c_uint = 0;
                    let rc = f(dev, NVML_TEMPERATURE_GPU, &mut t);
                    r.lines.push(if rc == NVML_SUCCESS { format!("gpu[{i}].temp_c: {t}") } else { format!("gpu[{i}].temp_c: {} ({rc})", status_name(rc)) });
                }
                if let Some(f) = api.power_usage {
                    let mut mw: c_uint = 0;
                    let rc = f(dev, &mut mw);
                    r.lines.push(if rc == NVML_SUCCESS { format!("gpu[{i}].power_w: {:.1}", mw as f64 / 1000.0) } else { format!("gpu[{i}].power_w: {} ({rc})", status_name(rc)) });
                }
                if let Some(f) = api.clock_info {
                    let mut mhz: c_uint = 0;
                    let rc = f(dev, NVML_CLOCK_GRAPHICS, &mut mhz);
                    r.lines.push(if rc == NVML_SUCCESS { format!("gpu[{i}].clock_mhz: {mhz}") } else { format!("gpu[{i}].clock_mhz: {} ({rc})", status_name(rc)) });
                    let mut mem: c_uint = 0;
                    let rc = f(dev, NVML_CLOCK_MEM, &mut mem);
                    r.lines.push(if rc == NVML_SUCCESS { format!("gpu[{i}].mem_clock_mhz: {mem}") } else { format!("gpu[{i}].mem_clock_mhz: {} ({rc})", status_name(rc)) });
                }
                if let Some(f) = api.utilization {
                    let mut u = NvmlUtilization { gpu: 0, memory: 0 };
                    let rc = f(dev, &mut u);
                    r.lines.push(if rc == NVML_SUCCESS { format!("gpu[{i}].load_pct: {} (mem_ctrl: {})", u.gpu, u.memory) } else { format!("gpu[{i}].load_pct: {} ({rc})", status_name(rc)) });
                }
                if let Some(f) = api.memory_info {
                    let mut mem = NvmlMemory { total: 0, free: 0, used: 0 };
                    let rc = f(dev, &mut mem);
                    r.lines.push(if rc == NVML_SUCCESS {
                        format!("gpu[{i}].vram_mb: {:.0} / {:.0}", mem.used as f64 / 1048576.0, mem.total as f64 / 1048576.0)
                    } else {
                        format!("gpu[{i}].vram_mb: {} ({rc})", status_name(rc))
                    });
                }
                if let Some(f) = api.fan_speed_v2 {
                    let mut pct: c_uint = 0;
                    let rc = f(dev, 0, &mut pct);
                    r.lines.push(if rc == NVML_SUCCESS { format!("gpu[{i}].fan_pct: {pct}") } else { format!("gpu[{i}].fan_pct: {} ({rc})", status_name(rc)) });
                } else if let Some(f) = api.fan_speed {
                    let mut pct: c_uint = 0;
                    let rc = f(dev, &mut pct);
                    r.lines.push(if rc == NVML_SUCCESS { format!("gpu[{i}].fan_pct: {pct}") } else { format!("gpu[{i}].fan_pct: {} ({rc})", status_name(rc)) });
                }
                if let Some(f) = api.fan_speed_rpm {
                    let mut info = NvmlFanSpeedInfo { version: NVML_FAN_SPEED_INFO_V1, fan: 0, speed: 0 };
                    let rc = f(dev, &mut info);
                    r.lines.push(if rc == NVML_SUCCESS { format!("gpu[{i}].fan_rpm: {}", info.speed) } else { format!("gpu[{i}].fan_rpm: {} ({rc})", status_name(rc)) });
                }
                if let Some(f) = api.perf_state {
                    let mut ps: c_uint = 0;
                    let rc = f(dev, &mut ps);
                    if rc == NVML_SUCCESS { r.lines.push(format!("gpu[{i}].pstate: P{ps}")); }
                }
                let (lim, def) = api.power_limits(dev);
                if let (Some(l), Some(d)) = (lim, def) {
                    r.lines.push(format!("gpu[{i}].power_limit_w: {:.1} (default {:.1}, offset {}%)",
                        l as f64 / 1000.0, d as f64 / 1000.0, power_limit_pct(l, d).unwrap_or(0)));
                }
            }
        }
        r
    }
}

#[cfg(not(windows))]
mod imp {
    use super::*;
    pub struct Session;
    impl Session {
        pub fn open() -> Option<Self> { None }
        pub fn limit_changed(&self) -> Option<bool> { None }
        pub fn info(&self) -> HashMap<String, String> { HashMap::new() }
        pub fn sample(&self) -> HashMap<String, f64> { HashMap::new() }
    }
    pub fn probe() -> ProbeReport {
        ProbeReport { available: false, lines: vec!["not Windows".into()], ..Default::default() }
    }
}

pub use imp::{probe, Session};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn probe_keeps_measurements_and_only_numeric_driver_versions() {
        let mut probe = ProbeReport {
            driver: "566.36".into(),
            lines: vec!["gpu[0].temp_c: 61".into()],
            ..Default::default()
        };
        assert!(probe.format().contains("driver: 566.36"));
        assert!(probe.format().contains("gpu[0].temp_c: 61"));
        for driver in ["566.36\nuser=私", "192.168.0.1", "user.example", "1.2?token=secret"] {
            probe.driver = driver.into();
            assert!(!probe.format().contains("driver:"));
        }
    }

    fn map(pairs: &[(&str, f64)]) -> HashMap<String, f64> {
        pairs.iter().map(|&(k, v)| (k.to_string(), v)).collect()
    }

    #[test]
    fn power_limit_offset_rounds_like_amd() {
        assert_eq!(power_limit_pct(352_000, 320_000), Some(10));
        assert_eq!(power_limit_pct(256_000, 320_000), Some(-20));
        assert_eq!(power_limit_pct(320_000, 320_000), Some(0));
        assert_eq!(power_limit_pct(0, 320_000), None);
        assert_eq!(power_limit_pct(320_000, 0), None);
    }

    #[test]
    fn nvml_overrides_lhm_and_filters_bogus_hotspot() {
        // Classic RTX 50-series / broken LHM case: LHM reports 99 C core and 255 C hotspot, NVML reads 61 C.
        let lhm = map(&[("cpu_temp", 64.0), ("gpu_temp", 99.0), ("gpu_hotspot", 255.0), ("gpu_power", 0.0)]);
        let nvml = map(&[("gpu_temp", 61.0), ("gpu_power", 245.5), ("gpu_clock", 2730.0)]);
        let merged = merge_sensors(&lhm, &nvml);
        assert_eq!(merged.get("cpu_temp"), Some(&64.0));
        assert_eq!(merged.get("gpu_temp"), Some(&61.0));
        assert_eq!(merged.get("gpu_power"), Some(&245.5));
        assert_eq!(merged.get("gpu_clock"), Some(&2730.0));
        assert_eq!(merged.get("gpu_hotspot"), None);
    }

    #[test]
    fn stuck_99_hotspot_is_dropped_when_core_is_cool() {
        let lhm = map(&[("gpu_temp", 99.0), ("gpu_hotspot", 99.0)]);
        let nvml = map(&[("gpu_temp", 48.0)]);
        let merged = merge_sensors(&lhm, &nvml);
        assert_eq!(merged.get("gpu_temp"), Some(&48.0));
        assert_eq!(merged.get("gpu_hotspot"), None);
    }

    #[test]
    fn plausible_hotspot_is_preserved_alongside_nvml() {
        let lhm = map(&[("gpu_temp", 65.0), ("gpu_hotspot", 78.0), ("gpu_memory_temp", 72.0)]);
        let nvml = map(&[("gpu_temp", 66.0), ("gpu_power", 280.0)]);
        let merged = merge_sensors(&lhm, &nvml);
        assert_eq!(merged.get("gpu_temp"), Some(&66.0));
        assert_eq!(merged.get("gpu_hotspot"), Some(&78.0));
        assert_eq!(merged.get("gpu_memory_temp"), Some(&72.0));
    }

    #[test]
    fn non_nvidia_keeps_lhm_but_drops_impossible_temps() {
        let lhm = map(&[("gpu_temp", 68.0), ("gpu_hotspot", 255.0), ("cpu_temp", 70.0)]);
        let merged = merge_sensors(&lhm, &HashMap::new());
        assert_eq!(merged.get("gpu_temp"), Some(&68.0));
        assert_eq!(merged.get("gpu_hotspot"), None);
        assert_eq!(merged.get("cpu_temp"), Some(&70.0));
    }
}
