// The game's monitor and its settings during a match: output mode, HDR, FreeSync (from playscope-amd.exe), the
// monitor's advertised VRR range, the V-Sync the game asked for, and how much frame time fell inside that range.
// Read-only. Whether VRR was actually active is never measured here: frame rate inside the range is not proof.
// Absent means unknown: nothing is ever sent as 0/false just because it couldn't be read.
// Included by perf.rs. Pure logic tests run on any OS: rustc --edition 2021 --test src/display.rs -o /tmp/display && /tmp/display
use std::collections::HashMap;

/// A field value. perf/main turn these into InfluxDB fields; booleans are integers 1/0.
#[derive(Clone, Debug, PartialEq)]
pub enum V { I(i64), N(f64), S(String) }

pub type Fields = Vec<(&'static str, V)>;

fn flag(b: bool) -> V { V::I(b as i64) }
fn bounded(s: &str) -> String { s.chars().filter(|c| !c.is_control()).take(64).collect::<String>().trim().to_string() }

// ---------- EDID ----------

/// A monitor-advertised refresh range.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Range { pub min: f64, pub max: f64, pub source: &'static str }

/// What PlayScope uses from a monitor's EDID.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Edid {
    pub name: Option<String>,
    pub native: Option<(u32, u32)>,       // first detailed timing (the preferred mode)
    pub amd_vsdb: Option<Range>,          // AMD's FreeSync block in a CTA-861 extension
    pub range_limits: Option<(u32, u32)>, // Display Range Limits descriptor, vertical Hz
}

fn checksum_ok(block: &[u8]) -> bool { block.iter().fold(0u8, |s, &x| s.wrapping_add(x)) == 0 }

/// Parses a base EDID block and its CTA-861 extensions. Anything malformed is skipped, never guessed: the base block
/// must have its header and checksum, and only the extensions it announces, each with a good checksum, are read.
pub fn parse_edid(b: &[u8]) -> Option<Edid> {
    if b.len() < 128 || b[..8] != [0, 255, 255, 255, 255, 255, 255, 0] || !checksum_ok(&b[..128]) { return None }
    let mut e = Edid::default();
    for d in (54..126).step_by(18).map(|i| &b[i..i + 18]) {
        if d[0] != 0 || d[1] != 0 {
            // Detailed timing: the first one is the preferred (native) mode.
            if e.native.is_none() {
                let w = d[2] as u32 | ((d[4] as u32 >> 4) << 8);
                let h = d[5] as u32 | ((d[7] as u32 >> 4) << 8);
                if w > 0 && h > 0 { e.native = Some((w, h)) }
            }
            continue
        }
        match d[3] {
            0xFC => {
                let text: String = d[5..18].iter().take_while(|&&c| c != 0x0A).map(|&c| c as char).collect();
                let name = bounded(&text);
                if !name.is_empty() { e.name = Some(name) }
            }
            0xFD => {
                // EDID 1.4: byte 4 bits 0/1 add 255 to the min/max vertical rate.
                let min = d[5] as u32 + if d[4] & 1 != 0 { 255 } else { 0 };
                let max = d[6] as u32 + if d[4] & 2 != 0 { 255 } else { 0 };
                if min > 0 && max > min { e.range_limits = Some((min, max)) }
            }
            _ => {}
        }
    }
    for ext in b[128..].chunks_exact(128).take(b[126] as usize) {
        if ext[0] != 0x02 || !checksum_ok(ext) { continue } // CTA-861 only
        let end = (ext[2] as usize).clamp(4, 127);
        let mut i = 4;
        while i < end {
            let (tag, len) = (ext[i] >> 5, (ext[i] & 31) as usize);
            if i + 1 + len > end { break }
            if tag == 3 { if let Some(r) = amd_vsdb(&ext[i + 1..i + 1 + len]) { e.amd_vsdb = Some(r) } }
            i += 1 + len;
        }
    }
    Some(e)
}

/// AMD's vendor-specific data block, laid out as Linux's drm_edid.c reads it: OUI 00-00-1A (little endian), version,
/// feature caps (bit 0 = FreeSync), min Hz, max Hz; version 3 moves max into two later bytes with up to 12 bits.
fn amd_vsdb(p: &[u8]) -> Option<Range> {
    if p.len() < 8 || p.len() > 21 || p[..3] != [0x1A, 0x00, 0x00] { return None }
    let version = p[3];
    let min_len = match version { 0 => return None, 1 => 8, 2 => 13, _ => 15 };
    if p.len() < min_len || p[4] & 1 == 0 { return None }
    let min = p[5] as u32;
    let mut max = p[6] as u32;
    if version >= 3 {
        let mut ext = p[13] as u32 | (p[14] as u32 & 3) << 8;
        if p.len() >= 21 { ext |= (p[20] as u32 & 3) << 10 }
        if ext > 0 { max = ext }
    }
    (min > 0 && max > min).then(|| Range { min: min as f64, max: max as f64, source: "edid_amd_vsdb" })
}

/// The monitor-advertised VRR range. The AMD block says so explicitly; the plain range-limits descriptor is only a
/// VRR range once the driver says the monitor does FreeSync (DisplayPort Adaptive-Sync, as AMD's Linux driver reads it).
pub fn vrr_range(edid: Option<&Edid>, freesync_supported: Option<bool>) -> Option<Range> {
    let e = edid?;
    e.amd_vsdb.or_else(|| {
        let (min, max) = e.range_limits?;
        (freesync_supported == Some(true)).then(|| Range { min: min as f64, max: max as f64, source: "edid_range_limits" })
    })
}

/// "\\?\DISPLAY#GSM5B7F#5&1a2b&0&UID4352#{e6f07b5f-...}" -> "DISPLAY\GSM5B7F\5&1a2b&0&UID4352", the monitor's
/// device key under HKLM\SYSTEM\CurrentControlSet\Enum.
pub fn device_instance(path: &str) -> Option<String> {
    let rest = path.strip_prefix(r"\\?\")?;
    let parts: Vec<&str> = rest.split('#').collect();
    if parts.len() < 4 || !parts[0].eq_ignore_ascii_case("DISPLAY") || parts[1..3].iter().any(|p| p.is_empty() || p.contains('\\')) { return None }
    Some(parts[..3].join(r"\"))
}

/// Short, stable id for "is this the same monitor". Not reversible to a serial or path.
pub fn display_key(path: &str) -> String {
    let mut h: u32 = 0x811c9dc5;
    for b in path.to_ascii_lowercase().bytes() { h ^= b as u32; h = h.wrapping_mul(0x01000193) }
    format!("{h:08x}")
}

// ---------- one second's reading ----------

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Monitor {
    pub key: String,
    pub name: Option<String>,             // Windows' friendly name (from the EDID)
    pub width: u32, pub height: u32,      // Windows display mode
    pub refresh_hz: Option<f64>,
    pub hdr_supported: Option<bool>, pub hdr: Option<bool>, // ADVANCED_COLOR_INFO_2 only
    pub ac_supported: Option<bool>, pub ac_enabled: Option<bool>, // legacy Advanced Color (HDR or WCG)
    pub edid: Option<Edid>,
    pub twins: usize, // active monitors with the same name and native resolution, this one included
}

impl Monitor {
    fn identity(&self) -> Option<(String, (u32, u32))> {
        let e = self.edid.as_ref()?;
        Some((e.name.clone().or(self.name.clone())?.to_ascii_lowercase(), e.native?))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Window { pub width: u32, pub height: u32, pub fills: bool }

#[derive(Clone, Debug, PartialEq)]
pub enum Reading { Ok(Monitor, Window), Status(&'static str) }

// ---------- FreeSync from playscope-amd.exe ----------

/// One display as ADLX lists it.
#[derive(Clone, Debug, PartialEq)]
pub struct AmdDisplay { pub name: Option<String>, pub native: Option<(u32, u32)>, pub supported: Option<bool>, pub enabled: Option<bool> }

impl AmdDisplay {
    /// A "display\t..." line from the helper, as key=value pairs.
    pub fn from_kv(kv: &HashMap<String, String>) -> AmdDisplay {
        let num = |k: &str| kv.get(k).and_then(|v| v.parse::<u32>().ok()).filter(|n| *n > 0);
        let yes = |k: &str| match kv.get(k).map(String::as_str) { Some("true") => Some(true), Some("false") => Some(false), _ => None };
        AmdDisplay { name: kv.get("name").map(|n| bounded(n)).filter(|n| !n.is_empty()), native: num("native_width").zip(num("native_height")),
            supported: yes("freesync_supported"), enabled: yes("freesync_enabled") }
    }
}

/// What the helper said, or why it said nothing.
#[derive(Clone, Debug, PartialEq)]
pub enum Helper { NoHelper, Pending, TimedOut, Unavailable, Listed(Vec<AmdDisplay>) }

#[derive(Clone, Debug, PartialEq)]
pub struct FreeSync { pub status: &'static str, pub supported: Option<bool>, pub enabled: Option<bool> }

/// FreeSync for this monitor. Matched by EDID name and native resolution. More than one candidate on either side
/// (identical panels) is "ambiguous" with no answer, even when the candidates happen to agree.
pub fn freesync_for(helper: &Helper, m: &Monitor) -> FreeSync {
    let status = |s| FreeSync { status: s, supported: None, enabled: None };
    let list = match helper {
        Helper::NoHelper => return status("no_helper"),
        Helper::Pending => return status("pending"),
        Helper::TimedOut => return status("timed_out"),
        Helper::Unavailable => return status("adlx_unavailable"),
        Helper::Listed(l) => l,
    };
    let Some((name, native)) = m.identity() else { return status("display_unidentified") };
    let found: Vec<&AmdDisplay> = list.iter().filter(|d| d.native == Some(native) && d.name.as_ref().is_some_and(|n| n.to_ascii_lowercase() == name)).collect();
    match found.len() {
        0 => status("not_amd_display"),
        1 if m.twins <= 1 => FreeSync { status: "ok", supported: found[0].supported, enabled: found[0].enabled },
        _ => status("ambiguous"),
    }
}

// ---------- fields ----------

fn monitor_fields(m: &Monitor, w: &Window) -> Fields {
    let mut f: Fields = vec![("display_source", V::S("windows_displayconfig".into())), ("display_key", V::S(m.key.clone()))];
    if let Some(n) = m.name.as_ref().map(|n| bounded(n)).filter(|n| !n.is_empty()) { f.push(("display_name", V::S(n))) }
    if m.width > 0 && m.height > 0 { f.extend([("display_width", V::I(m.width as i64)), ("display_height", V::I(m.height as i64))]) }
    if let Some(hz) = m.refresh_hz.filter(|hz| hz.is_finite() && *hz > 0.0) { f.push(("display_refresh_hz", V::N((hz * 1000.0).round() / 1000.0))) }
    for (k, v) in [("display_hdr_supported", m.hdr_supported), ("display_hdr", m.hdr),
        ("display_advanced_color_supported", m.ac_supported), ("display_advanced_color_enabled", m.ac_enabled)] {
        if let Some(b) = v { f.push((k, flag(b))) }
    }
    if w.width > 0 && w.height > 0 {
        f.extend([("game_window_width", V::I(w.width as i64)), ("game_window_height", V::I(w.height as i64)), ("game_window_fills_display", flag(w.fills))]);
    }
    f
}

fn freesync_fields(fs: &FreeSync, range: Option<Range>) -> Fields {
    let mut f: Fields = vec![("freesync_status", V::S(fs.status.into()))];
    if fs.status == "ok" {
        f.push(("freesync_source", V::S("adlx".into())));
        if let Some(b) = fs.supported { f.push(("freesync_supported", flag(b))) }
        if let Some(b) = fs.enabled { f.push(("freesync_enabled", flag(b))) }
    }
    if let Some(r) = range { f.extend([("vrr_min_hz", V::N(r.min)), ("vrr_max_hz", V::N(r.max)), ("vrr_range_source", V::S(r.source.into()))]) }
    f
}

/// Frame time (ms) by each frame's own rate against the range: (below, inside, above). Frames count up to 1 s each.
/// The edges are inside, within 0.01 Hz.
pub fn split(frame_ms: &[f32], r: Range) -> (f64, f64, f64) {
    let mut out = (0.0, 0.0, 0.0);
    for &ms in frame_ms {
        let ms = ms as f64;
        if !(ms > 0.0 && ms.is_finite()) { continue }
        let (rate, t) = (1000.0 / ms, ms.min(1000.0));
        // Inclusive, give or take the rounding of frame times PresentMon prints.
        if rate < r.min - 0.01 { out.0 += t } else if rate > r.max + 0.01 { out.2 += t } else { out.1 += t }
    }
    out
}

/// Whole ms for (below, inside, above) that add up to exactly their rounded total, by largest remainder,
/// so they always match the same second's share of pm_observed_ms.
pub fn whole_ms(parts: (f64, f64, f64)) -> (u64, u64, u64) {
    let p = [parts.0, parts.1, parts.2];
    let total = p.iter().sum::<f64>().round() as u64;
    let mut out: Vec<u64> = p.iter().map(|x| x.floor() as u64).collect();
    let mut order = [0usize, 1, 2];
    order.sort_by(|&a, &b| (p[b] - p[b].floor()).total_cmp(&(p[a] - p[a].floor())).then(a.cmp(&b)));
    let mut left = total.saturating_sub(out.iter().sum());
    for &i in order.iter().cycle().take(3) { if left == 0 { break } out[i] += 1; left -= 1 }
    (out[0], out[1], out[2])
}

fn captured_ms(frame_ms: &[f32]) -> u64 {
    frame_ms.iter().map(|&ms| ms as f64).filter(|ms| *ms > 0.0 && ms.is_finite()).map(|ms| ms.min(1000.0)).sum::<f64>().round() as u64
}

/// Monitor, mode, HDR: when any of these change the match is "mixed".
type Signature = (String, u32, u32, Option<i64>, Option<bool>, Option<bool>);

struct Snapshot { sig: Signature, seconds: u64, latest: Fields, windows: Vec<(Window, u64)>, windows_overflow: bool }

/// Bounds for long sessions with many changes. Past them, seconds still count, the match is still "mixed", and the
/// summary says it is limited: an untracked configuration could have had more seconds than the one reported.
const MAX_SNAPSHOTS: usize = 32;
const MAX_WINDOWS: usize = 16;
const MAX_SYNC_VALUES: usize = 16;

/// The display side of one match: per-second fields, and the match summary.
#[derive(Default)]
pub struct Tracker {
    seconds: u64, ok_seconds: u64,
    snapshots: Vec<Snapshot>,
    overflow: bool,              // a snapshot past MAX_SNAPSHOTS was seen
    previous: Option<Signature>, // the last second's snapshot, None if it wasn't ok
    below: u64, inside: u64, above: u64,
    captured: u64,
    sync: HashMap<i64, u64>, sync_off: u64, sync_on: u64, sync_unknown: u64,
}

impl Tracker {
    /// One second. `frame_ms` are the game's MsBetweenPresents, `sync_interval` its most common SyncInterval.
    pub fn second(&mut self, reading: &Reading, helper: &Helper, frame_ms: &[f32], sync_interval: Option<i64>) -> Fields {
        self.seconds += 1;
        let mut f: Fields = vec![];
        if !frame_ms.is_empty() {
            self.captured += captured_ms(frame_ms);
            match sync_interval {
                Some(0) => self.sync_off += 1,
                Some(n) if n >= 1 => self.sync_on += 1,
                _ => self.sync_unknown += 1,
            }
            if let Some(n) = sync_interval {
                f.push(("sync_interval", V::I(n)));
                if self.sync.len() < MAX_SYNC_VALUES || self.sync.contains_key(&n) { *self.sync.entry(n).or_default() += 1 }
            }
        }
        let (m, w) = match reading {
            Reading::Status(s) => {
                self.previous = None;
                f.insert(0, ("display_capture_status", V::S((*s).into())));
                return f
            }
            Reading::Ok(m, w) => (m, w),
        };
        self.ok_seconds += 1;
        f.insert(0, ("display_capture_status", V::S("ok".into())));
        let fs = freesync_for(helper, m);
        let range = vrr_range(m.edid.as_ref(), fs.supported);
        let mut snap = monitor_fields(m, w);
        snap.extend(freesync_fields(&fs, range));
        f.extend(snap.iter().cloned());
        let sig: Signature = (m.key.clone(), m.width, m.height, m.refresh_hz.map(|hz| (hz * 100.0).round() as i64), m.hdr, m.ac_enabled);
        // This second's frames were made since the last reading. Only judge them when that reading saw the same
        // monitor and mode: never the first second, nor one after a change, alt-tab or failed reading.
        let steady = self.previous.as_ref() == Some(&sig);
        self.previous = Some(sig.clone());
        if let (Some(r), false, true) = (range, frame_ms.is_empty(), steady) {
            let (b, i, a) = whole_ms(split(frame_ms, r));
            if b + i + a > 0 {
                (self.below, self.inside, self.above) = (self.below + b, self.inside + i, self.above + a);
                f.extend([("vrr_range_inside_ms", V::I(i as i64)), ("vrr_range_below_ms", V::I(b as i64)),
                    ("vrr_range_above_ms", V::I(a as i64)), ("vrr_range_observed_ms", V::I((b + i + a) as i64))]);
            }
        }
        let i = match self.snapshots.iter().position(|s| s.sig == sig) {
            Some(i) => i,
            None if self.snapshots.len() >= MAX_SNAPSHOTS => { self.overflow = true; return f }
            None => { self.snapshots.push(Snapshot { sig, seconds: 0, latest: vec![], windows: vec![], windows_overflow: false }); self.snapshots.len() - 1 }
        };
        let s = &mut self.snapshots[i];
        s.seconds += 1;
        // Without the window: that is summarised separately, as its most common size.
        s.latest = snap.into_iter().filter(|(k, _)| !k.starts_with("game_window_")).collect();
        if w.width > 0 && w.height > 0 {
            match s.windows.iter().position(|x| x.0 == *w) {
                Some(j) => s.windows[j].1 += 1,
                None if s.windows.len() < MAX_WINDOWS => s.windows.push((*w, 1)),
                None => s.windows_overflow = true,
            }
        }
        f
    }

    /// The match summary. Empty if no second was probed.
    pub fn match_fields(&self) -> Fields {
        let mut f: Fields = vec![];
        if self.seconds == 0 { return f }
        f.extend([("display_version", V::I(1)), ("display_seconds", V::I(self.seconds as i64)), ("display_ok_seconds", V::I(self.ok_seconds as i64)),
            ("vrr_active_status", V::S("unmeasured".into()))]);
        // Most seconds among those tracked wins; a tie goes to the one seen first.
        if let Some(s) = self.snapshots.iter().rev().max_by_key(|s| s.seconds) {
            f.extend([("display_dominant_seconds", V::I(s.seconds as i64)), ("display_mixed", flag(self.snapshots.len() > 1 || self.overflow)),
                ("display_summary_limited", flag(self.overflow || s.windows_overflow))]);
            f.extend(s.latest.iter().cloned());
            if let Some((w, _)) = s.windows.iter().rev().max_by_key(|x| x.1) {
                f.extend([("game_window_width", V::I(w.width as i64)), ("game_window_height", V::I(w.height as i64)), ("game_window_fills_display", flag(w.fills))]);
            }
        }
        let observed = self.below + self.inside + self.above;
        if observed > 0 {
            f.extend([("vrr_range_version", V::I(1)), ("vrr_range_inside_ms", V::I(self.inside as i64)), ("vrr_range_below_ms", V::I(self.below as i64)),
                ("vrr_range_above_ms", V::I(self.above as i64)), ("vrr_range_observed_ms", V::I(observed as i64))]);
        }
        if self.sync_off + self.sync_on + self.sync_unknown > 0 {
            f.push(("pm_observed_ms", V::I(self.captured as i64)));
            f.extend([("sync_interval_off_seconds", V::I(self.sync_off as i64)), ("sync_interval_on_seconds", V::I(self.sync_on as i64)),
                ("sync_interval_unknown_seconds", V::I(self.sync_unknown as i64))]);
            if let Some((n, _)) = self.sync.iter().max_by(|a, b| a.1.cmp(b.1).then(b.0.cmp(a.0))) { f.push(("sync_interval_mode", V::I(*n))) }
        }
        f
    }
}

// ---------- Windows ----------

/// Reads the game's monitor each second. EDIDs are cached per monitor for the match.
#[derive(Default)]
pub struct Probe { #[allow(dead_code)] edids: HashMap<String, Option<Edid>> }

#[cfg(not(windows))]
impl Probe { pub fn read(&mut self, _pid: u32) -> Reading { Reading::Status("unavailable") } }

#[cfg(windows)]
mod win {
    use super::*;
    use std::mem::{size_of, zeroed};
    use std::ptr::null_mut;
    use windows_sys::Win32::Devices::Display::*;
    use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM, POINT, RECT};
    use windows_sys::Win32::Graphics::Gdi::{ClientToScreen, GetMonitorInfoW, MonitorFromWindow, MONITORINFOEXW, MONITOR_DEFAULTTONULL};
    use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_BINARY};
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain([0]).collect() }
    fn text(w: &[u16]) -> String { String::from_utf16_lossy(&w[..w.iter().position(|&c| c == 0).unwrap_or(w.len())]) }

    struct Find { pid: u32, best: HWND, area: i64 }

    unsafe extern "system" fn each(h: HWND, l: LPARAM) -> BOOL {
        let f = &mut *(l as *mut Find);
        let mut pid = 0;
        GetWindowThreadProcessId(h, &mut pid);
        if pid == f.pid && IsWindowVisible(h) != 0 && GetWindow(h, GW_OWNER).is_null() {
            let mut r: RECT = zeroed();
            GetWindowRect(h, &mut r);
            let area = (r.right - r.left) as i64 * (r.bottom - r.top) as i64;
            if f.best.is_null() || area > f.area { (f.best, f.area) = (h, area) }
        }
        1
    }

    /// The game's window: the foreground one if the game owns it, else its biggest visible top-level window.
    unsafe fn game_window(pid: u32) -> HWND {
        let front = GetForegroundWindow();
        let mut owner = 0;
        GetWindowThreadProcessId(front, &mut owner);
        if !front.is_null() && owner == pid { return front }
        let mut f = Find { pid, best: null_mut(), area: 0 };
        EnumWindows(Some(each), &mut f as *mut Find as LPARAM);
        f.best
    }

    unsafe fn info<T>(packet: &mut T, kind: DISPLAYCONFIG_DEVICE_INFO_TYPE, adapter: windows_sys::Win32::Foundation::LUID, id: u32) -> bool {
        let header = packet as *mut T as *mut DISPLAYCONFIG_DEVICE_INFO_HEADER;
        (*header).r#type = kind;
        (*header).size = size_of::<T>() as u32;
        (*header).adapterId = adapter;
        (*header).id = id;
        DisplayConfigGetDeviceInfo(header) == 0
    }

    /// DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO_2 (Windows 11 24H2), not in windows-sys 0.59.
    #[repr(C)]
    struct ColorInfo2 { header: DISPLAYCONFIG_DEVICE_INFO_HEADER, value: u32, encoding: i32, bits: u32, mode: i32 }
    const GET_ADVANCED_COLOR_INFO_2: DISPLAYCONFIG_DEVICE_INFO_TYPE = 15;
    const ADVANCED_COLOR_MODE_HDR: i32 = 2;

    fn read_edid(path: &str) -> Option<Edid> {
        let key = wide(&format!(r"SYSTEM\CurrentControlSet\Enum\{}\Device Parameters", device_instance(path)?));
        let mut buf = vec![0u8; 4096];
        let mut len = buf.len() as u32;
        let ok = unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, key.as_ptr(), wide("EDID").as_ptr(), RRF_RT_REG_BINARY, null_mut(), buf.as_mut_ptr().cast(), &mut len) } == 0;
        if !ok { return None }
        parse_edid(&buf[..len as usize])
    }

    struct Target { gdi: String, path: String, monitor: Monitor }

    impl Probe {
        pub fn read(&mut self, pid: u32) -> Reading {
            unsafe {
                let h = game_window(pid);
                if h.is_null() { return Reading::Status("no_game_window") }
                if IsIconic(h) != 0 { return Reading::Status("game_minimized") }
                let mon = MonitorFromWindow(h, MONITOR_DEFAULTTONULL);
                if mon.is_null() { return Reading::Status("no_game_window") }
                let mut mi: MONITORINFOEXW = zeroed();
                mi.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
                if GetMonitorInfoW(mon, &mut mi as *mut MONITORINFOEXW as *mut _) == 0 { return Reading::Status("unavailable") }
                let gdi = text(&mi.szDevice);
                let mut client: RECT = zeroed();
                let mut origin = POINT { x: 0, y: 0 };
                let window = if GetClientRect(h, &mut client) != 0 && ClientToScreen(h, &mut origin) != 0 {
                    let (w, ht) = ((client.right - client.left).max(0) as u32, (client.bottom - client.top).max(0) as u32);
                    let r = mi.monitorInfo.rcMonitor;
                    Window { width: w, height: ht, fills: origin.x == r.left && origin.y == r.top && w as i32 == r.right - r.left && ht as i32 == r.bottom - r.top }
                } else { Window::default() };
                let Some(targets) = self.targets() else { return Reading::Status("unavailable") };
                let on_screen: Vec<&Target> = targets.iter().filter(|t| t.gdi.eq_ignore_ascii_case(&gdi)).collect();
                // A duplicated (mirrored) screen drives several monitors at once: no single answer.
                let t = match on_screen.as_slice() { [t] => *t, [] => return Reading::Status("unavailable"), _ => return Reading::Status("mirrored") };
                let mut m = t.monitor.clone();
                let id = m.identity();
                m.twins = targets.iter().filter(|o| id.is_some() && o.monitor.identity() == id && o.path != t.path).count() + 1;
                Reading::Ok(m, window)
            }
        }

        unsafe fn targets(&mut self) -> Option<Vec<Target>> {
            let (mut np, mut nm) = (0u32, 0u32);
            let mut paths: Vec<DISPLAYCONFIG_PATH_INFO> = vec![];
            let mut modes: Vec<DISPLAYCONFIG_MODE_INFO> = vec![];
            let mut done = false;
            for _ in 0..3 {
                if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut np, &mut nm) != 0 { return None }
                paths = vec![zeroed(); np as usize];
                modes = vec![zeroed(); nm as usize];
                match QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &mut np, paths.as_mut_ptr(), &mut nm, modes.as_mut_ptr(), null_mut()) {
                    0 => { done = true; break }
                    122 => continue, // ERROR_INSUFFICIENT_BUFFER: the setup changed in between
                    _ => return None,
                }
            }
            if !done { return None }
            paths.truncate(np as usize);
            modes.truncate(nm as usize);
            let mut out = vec![];
            for p in &paths {
                let (s, t) = (&p.sourceInfo, &p.targetInfo);
                let mut source: DISPLAYCONFIG_SOURCE_DEVICE_NAME = zeroed();
                if !info(&mut source, DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, s.adapterId, s.id) { continue }
                let mut target: DISPLAYCONFIG_TARGET_DEVICE_NAME = zeroed();
                if !info(&mut target, DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME, t.adapterId, t.id) { continue }
                let path = text(&target.monitorDevicePath);
                let mut m = Monitor { key: display_key(&path), ..Default::default() };
                let name = text(&target.monitorFriendlyDeviceName);
                if !name.trim().is_empty() { m.name = Some(bounded(&name)) }
                let idx = s.Anonymous.modeInfoIdx as usize;
                if let Some(mode) = modes.get(idx).filter(|md| md.infoType == DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE) {
                    (m.width, m.height) = (mode.Anonymous.sourceMode.width, mode.Anonymous.sourceMode.height);
                }
                let r = t.refreshRate;
                if r.Denominator > 0 && r.Numerator > 0 { m.refresh_hz = Some(r.Numerator as f64 / r.Denominator as f64) }
                let mut ac: DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO = zeroed();
                if info(&mut ac, DISPLAYCONFIG_DEVICE_INFO_GET_ADVANCED_COLOR_INFO, t.adapterId, t.id) {
                    let v = ac.Anonymous.value;
                    (m.ac_supported, m.ac_enabled) = (Some(v & 1 != 0), Some(v & 2 != 0));
                }
                let mut c2: ColorInfo2 = zeroed();
                if info(&mut c2, GET_ADVANCED_COLOR_INFO_2, t.adapterId, t.id) {
                    (m.hdr_supported, m.hdr) = (Some(c2.value & 16 != 0), Some(c2.mode == ADVANCED_COLOR_MODE_HDR));
                }
                m.edid = self.edids.entry(path.clone()).or_insert_with(|| read_edid(&path)).clone();
                out.push(Target { gdi: text(&source.viewGdiDeviceName), path, monitor: m });
            }
            Some(out)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A valid EDID: base block with a 2560x1440 preferred timing, a name, range limits 48-170 Hz, and optionally
    /// one CTA extension holding `blocks`.
    fn edid(name: &str, blocks: &[&[u8]]) -> Vec<u8> {
        let mut b = vec![0u8; 128];
        b[..8].copy_from_slice(&[0, 255, 255, 255, 255, 255, 255, 0]);
        let dtd = &mut b[54..72];
        dtd[0] = 0x01; dtd[1] = 0x02; // pixel clock
        dtd[2] = 0x00; dtd[4] = 0xA0; // 2560 = 0xA00
        dtd[5] = 0xA0; dtd[7] = 0x50; // 1440 = 0x5A0
        let n = &mut b[72..90];
        n[3] = 0xFC;
        for (i, c) in name.bytes().take(13).enumerate() { n[5 + i] = c }
        if name.len() < 13 { n[5 + name.len()] = 0x0A }
        let r = &mut b[90..108];
        r[3] = 0xFD; r[5] = 48; r[6] = 170;
        if !blocks.is_empty() {
            b[126] = 1;
            let mut ext = vec![0u8; 128];
            ext[0] = 0x02; ext[1] = 3;
            let mut i = 4;
            for blk in blocks { ext[i] = (3 << 5) | blk.len() as u8; ext[i + 1..i + 1 + blk.len()].copy_from_slice(blk); i += 1 + blk.len() }
            ext[2] = i as u8;
            b.extend(ext);
        }
        sum(&mut b);
        b
    }
    /// Sets every block's checksum byte.
    fn sum(b: &mut [u8]) {
        for block in b.chunks_exact_mut(128) { block[127] = 0; block[127] = 0u8.wrapping_sub(block.iter().fold(0u8, |s, &x| s.wrapping_add(x))) }
    }
    const VSDB_V1: &[u8] = &[0x1A, 0x00, 0x00, 1, 0x01, 48, 165, 0];

    #[test]
    fn edid_basics() {
        let e = parse_edid(&edid("LG ULTRAGEAR", &[])).unwrap();
        assert_eq!(e.name.as_deref(), Some("LG ULTRAGEAR"));
        assert_eq!(e.native, Some((2560, 1440)));
        assert_eq!(e.range_limits, Some((48, 170)));
        assert_eq!(e.amd_vsdb, None);
        assert!(parse_edid(&[0u8; 128]).is_none());
        assert!(parse_edid(&edid("X", &[])[..100]).is_none());
        // A 13-character name has no terminator.
        assert_eq!(parse_edid(&edid("ABCDEFGHIJKLM", &[])).unwrap().name.as_deref(), Some("ABCDEFGHIJKLM"));
        // Range limits offsets for rates over 255 Hz.
        let mut b = edid("X", &[]);
        b[90 + 4] = 2; b[90 + 6] = 105;
        sum(&mut b);
        assert_eq!(parse_edid(&b).unwrap().range_limits, Some((48, 360)));
    }

    #[test]
    fn edid_checksums_and_extension_count() {
        let good = edid("X", &[VSDB_V1]);
        assert!(parse_edid(&good).unwrap().amd_vsdb.is_some());
        // A bad base checksum: nothing at all.
        let mut b = good.clone();
        b[127] ^= 1;
        assert!(parse_edid(&b).is_none());
        // A bad extension checksum: the base is fine, the extension is not evidence.
        let mut b = good.clone();
        b[255] ^= 1;
        let e = parse_edid(&b).unwrap();
        assert_eq!((e.name.as_deref(), e.amd_vsdb), (Some("X"), None));
        // Extensions the base doesn't announce are stray bytes.
        let mut b = good.clone();
        b[126] = 0;
        sum(&mut b);
        assert_eq!(parse_edid(&b).unwrap().amd_vsdb, None);
        // Announced but missing (truncated registry value): what's there is read, nothing invented.
        let mut b = edid("X", &[]);
        b[126] = 2;
        sum(&mut b);
        assert_eq!(parse_edid(&b).unwrap().amd_vsdb, None);
        // A second, valid extension after a non-CTA one is still read.
        let mut b = edid("X", &[]);
        b[126] = 2;
        let mut other = vec![0u8; 128];
        other[0] = 0x70; // DisplayID
        b.extend(other);
        b.extend_from_slice(&good[128..]);
        sum(&mut b);
        assert_eq!(parse_edid(&b).unwrap().amd_vsdb.map(|r| r.max), Some(165.0));
    }

    #[test]
    fn amd_vsdb_versions() {
        let r = |blk: &[u8]| parse_edid(&edid("X", &[blk])).unwrap().amd_vsdb;
        assert_eq!(r(VSDB_V1), Some(Range { min: 48.0, max: 165.0, source: "edid_amd_vsdb" }));
        assert_eq!(r(&[0x1A, 0, 0, 1, 0x00, 48, 165, 0]), None); // FreeSync bit off
        assert_eq!(r(&[0x1B, 0, 0, 1, 0x01, 48, 165, 0]), None); // another vendor
        assert_eq!(r(&[0x1A, 0, 0, 1, 0x01, 48, 165]), None);    // too short
        assert_eq!(r(&[0x1A, 0, 0, 1, 0x01, 165, 48, 0]), None); // backwards
        assert_eq!(r(&[0x1A, 0, 0, 0, 0x01, 48, 165, 0]), None); // version 0
        // v2 needs 13 bytes.
        assert_eq!(r(&[0x1A, 0, 0, 2, 0x01, 48, 144, 0, 0, 0, 0, 0]), None);
        assert_eq!(r(&[0x1A, 0, 0, 2, 0x01, 48, 144, 0, 0, 0, 0, 0, 0]).map(|r| r.max), Some(144.0));
        // v3: max from bytes 13/14 (here 0x1_68 = 360), and 21-byte blocks add two more bits.
        let mut v3 = vec![0x1A, 0, 0, 3, 0x01, 48, 255, 0, 0, 0, 0, 0, 0, 0x68, 0x01];
        assert_eq!(r(&v3).map(|r| r.max), Some(360.0));
        v3.extend([0, 0, 0, 0, 0, 0x01]);
        assert_eq!(r(&v3).map(|r| r.max), Some(360.0 + 1024.0));
        // v3 with the new fields empty keeps the old max.
        assert_eq!(r(&[0x1A, 0, 0, 3, 0x01, 48, 240, 0, 0, 0, 0, 0, 0, 0, 0]).map(|r| r.max), Some(240.0));
        // Other blocks before it are skipped.
        assert!(r(&[0xD8, 0x5D, 0xC4, 1, 2, 3]).is_none());
        assert_eq!(parse_edid(&edid("X", &[&[0xD8, 0x5D, 0xC4, 1, 2, 3], VSDB_V1])).unwrap().amd_vsdb.map(|r| r.max), Some(165.0));
    }

    #[test]
    fn range_limits_need_freesync() {
        let e = parse_edid(&edid("X", &[])).unwrap();
        assert_eq!(vrr_range(Some(&e), None), None);
        assert_eq!(vrr_range(Some(&e), Some(false)), None);
        assert_eq!(vrr_range(Some(&e), Some(true)), Some(Range { min: 48.0, max: 170.0, source: "edid_range_limits" }));
        let v = parse_edid(&edid("X", &[VSDB_V1])).unwrap();
        assert_eq!(vrr_range(Some(&v), None).map(|r| r.source), Some("edid_amd_vsdb")); // explicit, no driver answer needed
        assert_eq!(vrr_range(None, Some(true)), None);
    }

    #[test]
    fn device_paths() {
        let p = r"\\?\DISPLAY#GSM5B7F#5&1a2b3c&0&UID4352#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}";
        assert_eq!(device_instance(p).as_deref(), Some(r"DISPLAY\GSM5B7F\5&1a2b3c&0&UID4352"));
        assert_eq!(device_instance(r"\\?\USB#VID_1#2#{x}"), None);
        assert_eq!(device_instance(r"\\?\DISPLAY#..\..#2#{x}"), None);
        assert_eq!(device_instance("DISPLAY#A#B#{x}"), None);
        assert_eq!(display_key(p).len(), 8);
        assert_eq!(display_key(p), display_key(&p.to_uppercase()));
        assert_ne!(display_key(p), display_key(&p.replace("4352", "4353")));
    }

    fn monitor(name: &str, twins: usize) -> Monitor {
        Monitor { key: "k1".into(), name: Some(name.into()), width: 2560, height: 1440, refresh_hz: Some(143.9725), hdr_supported: None, hdr: None,
            ac_supported: Some(true), ac_enabled: Some(false), edid: parse_edid(&edid(name, &[VSDB_V1])), twins }
    }
    fn amd(name: &str, supported: Option<bool>, enabled: Option<bool>) -> AmdDisplay { AmdDisplay { name: Some(name.into()), native: Some((2560, 1440)), supported, enabled } }

    #[test]
    fn helper_lines() {
        let kv: HashMap<String, String> = [("index", "0"), ("name", "LG ULTRAGEAR\u{7}"), ("native_width", "2560"), ("native_height", "1440"),
            ("freesync_supported", "true"), ("freesync_enabled", "maybe")].iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        assert_eq!(AmdDisplay::from_kv(&kv), AmdDisplay { name: Some("LG ULTRAGEAR".into()), native: Some((2560, 1440)), supported: Some(true), enabled: None });
        assert_eq!(AmdDisplay::from_kv(&HashMap::new()), AmdDisplay { name: None, native: None, supported: None, enabled: None });
    }

    #[test]
    fn freesync_matching() {
        let m = monitor("LG ULTRAGEAR", 1);
        let fs = |h: &Helper, m: &Monitor| freesync_for(h, m);
        assert_eq!(fs(&Helper::NoHelper, &m).status, "no_helper");
        assert_eq!(fs(&Helper::Pending, &m).status, "pending");
        assert_eq!(fs(&Helper::TimedOut, &m).status, "timed_out");
        assert_eq!(fs(&Helper::Unavailable, &m).status, "adlx_unavailable");
        let one = Helper::Listed(vec![amd("lg ultragear", Some(true), Some(false)), amd("Other", Some(true), Some(true))]);
        assert_eq!(fs(&one, &m), FreeSync { status: "ok", supported: Some(true), enabled: Some(false) });
        // Unknown stays unknown.
        assert_eq!(fs(&Helper::Listed(vec![amd("LG ULTRAGEAR", None, None)]), &m), FreeSync { status: "ok", supported: None, enabled: None });
        assert_eq!(fs(&Helper::Listed(vec![amd("Other", Some(true), Some(true))]), &m).status, "not_amd_display");
        // Identical panels: ambiguous even when they agree, on either side.
        let two = Helper::Listed(vec![amd("LG ULTRAGEAR", Some(true), Some(true)), amd("LG ULTRAGEAR", Some(true), Some(true))]);
        assert_eq!(fs(&two, &m), FreeSync { status: "ambiguous", supported: None, enabled: None });
        assert_eq!(fs(&one, &monitor("LG ULTRAGEAR", 2)).status, "ambiguous");
        // Same name, other native resolution.
        let mut other = amd("LG ULTRAGEAR", Some(true), Some(true));
        other.native = Some((1920, 1080));
        assert_eq!(fs(&Helper::Listed(vec![other]), &m).status, "not_amd_display");
        let mut bare = m.clone();
        bare.edid = None;
        assert_eq!(fs(&one, &bare).status, "display_unidentified");
    }

    #[test]
    fn range_split() {
        let r = Range { min: 48.0, max: 165.0, source: "edid_amd_vsdb" };
        // 200 fps above, 100 fps inside, 30 fps below, a 5 s freeze counts 1 s, junk skipped.
        let (b, i, a) = split(&[5.0, 10.0, 10.0, 33.3, 5000.0, 0.0, -1.0, f32::NAN], r);
        assert!((a - 5.0).abs() < 1e-6 && (i - 20.0).abs() < 1e-6 && (b - 1033.3).abs() < 1e-3, "{b} {i} {a}");
        // Edges are inside.
        let (b, i, a) = split(&[1000.0 / 48.0, 1000.0 / 165.0], r);
        assert_eq!((b, a), (0.0, 0.0));
        assert!(i > 0.0);
    }

    #[test]
    fn whole_ms_add_up_to_the_rounded_total() {
        assert_eq!(whole_ms((0.4, 0.4, 0.4)), (1, 0, 0)); // 1.2 -> 1: separate rounding would give 0
        assert_eq!(whole_ms((0.6, 0.6, 0.6)), (1, 1, 0)); // 1.8 -> 2: separate rounding would give 3
        assert_eq!(whole_ms((0.5, 0.5, 0.0)), (1, 0, 0));
        assert_eq!(whole_ms((10.0, 990.0, 0.0)), (10, 990, 0));
        assert_eq!(whole_ms((0.0, 0.0, 0.0)), (0, 0, 0));
        // Against the same second's captured ms, for awkward frame times.
        let r = Range { min: 48.0, max: 165.0, source: "edid_amd_vsdb" };
        for frames in [vec![6.06f32; 3], vec![20.83, 6.05, 7.3333, 21.0], vec![16.6667; 61], vec![0.3, 0.3, 0.3, 30.4]] {
            let (b, i, a) = whole_ms(split(&frames, r));
            assert_eq!(b + i + a, captured_ms(&frames), "{frames:?}");
        }
    }

    fn get<'a>(f: &'a Fields, k: &str) -> Option<&'a V> { f.iter().find(|x| x.0 == k).map(|x| &x.1) }

    #[test]
    fn seconds_and_match() {
        let mut t = Tracker::default();
        let helper = Helper::Listed(vec![amd("LG ULTRAGEAR", Some(true), Some(true))]);
        let w = Window { width: 2560, height: 1440, fills: true };
        let ok = Reading::Ok(monitor("LG ULTRAGEAR", 1), w);
        let frames = vec![10.0f32; 100]; // 100 fps, inside 48-165
        // The first second's frames came before any reading: not judged.
        let s = t.second(&ok, &helper, &frames, Some(0));
        assert!(get(&s, "vrr_range_observed_ms").is_none());
        assert_eq!(get(&s, "vrr_max_hz"), Some(&V::N(165.0)));
        let s = t.second(&ok, &helper, &frames, Some(0));
        assert_eq!(get(&s, "display_capture_status"), Some(&V::S("ok".into())));
        assert_eq!(get(&s, "display_refresh_hz"), Some(&V::N(143.973)));
        assert_eq!(get(&s, "display_hdr"), None); // only from INFO_2
        assert_eq!(get(&s, "display_advanced_color_enabled"), Some(&V::I(0)));
        assert_eq!(get(&s, "freesync_enabled"), Some(&V::I(1)));
        assert_eq!(get(&s, "vrr_max_hz"), Some(&V::N(165.0)));
        assert_eq!(get(&s, "vrr_range_inside_ms"), Some(&V::I(1000)));
        assert_eq!(get(&s, "vrr_range_observed_ms"), Some(&V::I(1000)));
        assert_eq!(get(&s, "sync_interval"), Some(&V::I(0)));
        assert_eq!(get(&s, "game_window_fills_display"), Some(&V::I(1)));
        assert!(get(&s, "vrr_active_status").is_none());
        // Alt-tabbed: frames still captured, but not judged against a range.
        let s = t.second(&Reading::Status("game_minimized"), &helper, &frames, Some(0));
        assert_eq!(get(&s, "display_capture_status"), Some(&V::S("game_minimized".into())));
        assert!(get(&s, "vrr_range_observed_ms").is_none() && get(&s, "display_width").is_none());
        // Back from alt-tab: the frames since the last good reading aren't judged either.
        let s = t.second(&ok, &helper, &frames, Some(0));
        assert!(get(&s, "vrr_range_observed_ms").is_none());
        // HDR turned on, in a smaller window, no sync interval column, 200 fps: a change, so not judged.
        let mut hdr = monitor("LG ULTRAGEAR", 1);
        hdr.hdr = Some(true);
        let small = Window { width: 1280, height: 720, fills: false };
        let s = t.second(&Reading::Ok(hdr.clone(), small), &helper, &vec![5.0f32; 200], None);
        assert!(get(&s, "vrr_range_observed_ms").is_none());
        // Steady in HDR: judged, all above the range.
        let s = t.second(&Reading::Ok(hdr, small), &helper, &vec![5.0f32; 200], None);
        assert_eq!(get(&s, "vrr_range_above_ms"), Some(&V::I(1000)));
        // Changing back is a change too; no frames says nothing about V-Sync or range.
        let s = t.second(&ok, &helper, &[], None);
        assert!(get(&s, "sync_interval").is_none() && get(&s, "vrr_range_observed_ms").is_none());
        t.second(&ok, &helper, &frames, Some(1));
        let m = t.match_fields();
        assert_eq!(get(&m, "display_seconds"), Some(&V::I(8)));
        assert_eq!(get(&m, "display_ok_seconds"), Some(&V::I(7)));
        assert_eq!(get(&m, "display_dominant_seconds"), Some(&V::I(5)));
        assert_eq!(get(&m, "display_mixed"), Some(&V::I(1)));
        assert_eq!(get(&m, "display_summary_limited"), Some(&V::I(0)));
        assert_eq!(get(&m, "display_hdr"), None); // the dominant snapshot had no HDR answer
        assert_eq!(get(&m, "game_window_width"), Some(&V::I(2560)));
        assert_eq!(get(&m, "vrr_active_status"), Some(&V::S("unmeasured".into())));
        assert_eq!(get(&m, "vrr_range_inside_ms"), Some(&V::I(2000)));
        assert_eq!(get(&m, "vrr_range_above_ms"), Some(&V::I(1000)));
        assert_eq!(get(&m, "vrr_range_observed_ms"), Some(&V::I(3000)));
        assert_eq!(get(&m, "pm_observed_ms"), Some(&V::I(7000))); // every captured second, judged or not
        assert_eq!(get(&m, "sync_interval_off_seconds"), Some(&V::I(4)));
        assert_eq!(get(&m, "sync_interval_on_seconds"), Some(&V::I(1)));
        assert_eq!(get(&m, "sync_interval_unknown_seconds"), Some(&V::I(2)));
        assert_eq!(get(&m, "sync_interval_mode"), Some(&V::I(0)));
        assert_eq!(get(&m, "freesync_status"), Some(&V::S("ok".into())));
    }

    #[test]
    fn moving_monitor_judges_neither_side_of_the_move() {
        let mut t = Tracker::default();
        let helper = Helper::Listed(vec![amd("LG ULTRAGEAR", Some(true), Some(true)), amd("Second", Some(true), Some(true))]);
        let w = Window { width: 2560, height: 1440, fills: true };
        let a = Reading::Ok(monitor("LG ULTRAGEAR", 1), w);
        let mut second = monitor("Second", 1);
        second.key = "k2".into();
        let b = Reading::Ok(second, w);
        let frames = vec![10.0f32; 100];
        for r in [&a, &a, &b, &b, &a] { t.second(r, &helper, &frames, Some(0)); }
        let m = t.match_fields();
        // Judged: second 2 on A and second 4 on B. The first second, the move and the move back are not.
        assert_eq!(get(&m, "vrr_range_observed_ms"), Some(&V::I(2000)));
        assert_eq!(get(&m, "pm_observed_ms"), Some(&V::I(5000)));
        assert_eq!(get(&m, "display_mixed"), Some(&V::I(1)));
        // A failed reading in between breaks the run as well.
        let mut t = Tracker::default();
        t.second(&a, &helper, &frames, None);
        t.second(&Reading::Status("unavailable"), &helper, &frames, None);
        let s = t.second(&a, &helper, &frames, None);
        assert!(get(&s, "vrr_range_observed_ms").is_none());
    }

    #[test]
    fn long_sessions_stay_bounded() {
        let mut t = Tracker::default();
        let helper = Helper::NoHelper;
        for i in 0..500u32 {
            let mut m = monitor("LG ULTRAGEAR", 1);
            m.width = 1000 + i; // a new mode every second
            t.second(&Reading::Ok(m, Window { width: i + 1, height: 1, fills: false }), &helper, &[10.0], Some(i as i64));
        }
        let mut m = monitor("LG ULTRAGEAR", 1);
        m.width = 1000;
        for i in 0..100u32 { t.second(&Reading::Ok(m.clone(), Window { width: 5000 + i, height: 1, fills: false }), &helper, &[10.0], Some(1)); }
        assert_eq!(t.snapshots.len(), MAX_SNAPSHOTS);
        assert!(t.snapshots.iter().all(|s| s.windows.len() <= MAX_WINDOWS));
        assert!(t.sync.len() <= MAX_SYNC_VALUES);
        let f = t.match_fields();
        assert_eq!(get(&f, "display_seconds"), Some(&V::I(600)));
        assert_eq!(get(&f, "display_dominant_seconds"), Some(&V::I(101)));
        assert_eq!(get(&f, "display_width"), Some(&V::I(1000)));
        assert_eq!(get(&f, "display_mixed"), Some(&V::I(1)));
        assert_eq!(get(&f, "display_summary_limited"), Some(&V::I(1)));
        assert_eq!(get(&f, "sync_interval_mode"), Some(&V::I(1)));
        // Too many window sizes in one configuration limits the summary too; within bounds it isn't limited.
        let mut t = Tracker::default();
        for i in 0..MAX_WINDOWS as u32 { t.second(&Reading::Ok(m.clone(), Window { width: i + 1, height: 1, fills: false }), &helper, &[], None); }
        assert_eq!(get(&t.match_fields(), "display_summary_limited"), Some(&V::I(0)));
        t.second(&Reading::Ok(m.clone(), Window { width: 999, height: 1, fills: false }), &helper, &[], None);
        assert_eq!(get(&t.match_fields(), "display_summary_limited"), Some(&V::I(1)));
    }

    #[test]
    fn nothing_known_sends_nothing_false() {
        let mut t = Tracker::default();
        assert!(t.match_fields().is_empty());
        let s = t.second(&Reading::Status("no_game_window"), &Helper::Pending, &[], None);
        assert_eq!(s, vec![("display_capture_status", V::S("no_game_window".into()))]);
        let m = t.match_fields();
        for k in ["display_mixed", "display_summary_limited", "display_dominant_seconds", "freesync_supported", "vrr_range_observed_ms", "pm_observed_ms", "sync_interval_mode"] {
            assert!(get(&m, k).is_none(), "{k}");
        }
        // No range known: no range time, and no FreeSync booleans while the helper is still running.
        let mut m = monitor("Plain", 1);
        m.edid = parse_edid(&edid("Plain", &[]));
        let s = t.second(&Reading::Ok(m, Window::default()), &Helper::Pending, &[10.0; 100], Some(1));
        assert_eq!(get(&s, "freesync_status"), Some(&V::S("pending".into())));
        assert!(get(&s, "freesync_supported").is_none() && get(&s, "vrr_min_hz").is_none() && get(&s, "vrr_range_observed_ms").is_none());
        assert!(get(&s, "game_window_width").is_none());
        assert!(get(&t.match_fields(), "vrr_range_version").is_none());
    }
}
