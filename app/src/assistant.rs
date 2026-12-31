//! Windows-only coordination. UI actions never come from dashboard requests.
use crate::{benchmarks, data_dir, exe_dir, perf, ui};
use playscope_tuning::{self as tuning, fingerprint, label, median, Book, Info, Run, Snapshot};
use raven::*;
use std::{
    collections::{HashMap, VecDeque},
    fs,
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex, OnceLock,
    },
};

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}
fn path() -> std::path::PathBuf {
    data_dir().join("tuning-v1.json")
}
struct State {
    book: Book,
    latest: Snapshot,
    sensors: HashMap<String, f64>,
    opened: i64,
    message: String,
    notice: Option<(usize, String)>,
    dirty: bool,
}
static STATE: OnceLock<Mutex<State>> = OnceLock::new();
static REQUEST: AtomicBool = AtomicBool::new(false);
static BENCH: AtomicBool = AtomicBool::new(false);
static RENDERING: AtomicBool = AtomicBool::new(false);
static DATA: Mutex<VecDeque<(i64, HashMap<String, f64>)>> = Mutex::new(VecDeque::new());
fn state() -> std::sync::MutexGuard<'static, State> {
    STATE.get().unwrap().lock().unwrap()
}
impl State {
    fn save(&mut self) -> bool {
        self.dirty = true;
        if tuning::save(&path(), &self.book).is_err() {
            self.message = "Could not save tuning history. Check the data folder.".into();
            return false;
        }
        true
    }
    fn notify(&mut self, kind: usize, text: String) {
        if self.book.preferences & (1 << kind) == 0
            && self.notice.as_ref().is_none_or(|(old, _)| *old <= kind)
        {
            self.notice = Some((kind, text))
        }
    }
    fn reference(&self) -> Option<&Run> {
        self.book.runs.iter().rev().find(|r| {
            r.outcome == "Observed"
                && r.snapshot.as_ref().is_some_and(|s| {
                    s.driver == self.latest.driver
                        && s.info.get("gpu") == self.latest.info.get("gpu")
                })
        })
    }
}
pub fn init() {
    let file = path();
    let restored = tuning::read::<Book>(&file);
    let damaged = file.exists() && restored.is_none();
    let mut book = restored.unwrap_or_default();
    let mut message = String::new();
    if damaged {
        let _ = fs::rename(&file, file.with_extension("damaged"));
        message = "History was unreadable. Review the saved damaged file.".into();
    }
    if let Some(s) = book.sessions.back_mut().filter(|s| !s.finished) {
        s.pause(now());
        message =
            "Session paused after restart. Check the current settings before resuming.".into();
    }
    let _ = STATE.set(Mutex::new(State {
        book,
        latest: Default::default(),
        sensors: Default::default(),
        opened: now(),
        message,
        notice: None,
        dirty: true,
    }));
    std::thread::spawn(|| {
        let mut last = 0;
        let mut was_open = false;
        loop {
            let open = BENCH.load(Ordering::Relaxed);
            let requested = REQUEST.swap(false, Ordering::Relaxed);
            if requested || open && now() - last >= 15 || was_open && !open {
                let from = now();
                let (mut info, sensors) = if requested && !open {
                    perf::inventory_with_sensors(&exe_dir(), &data_dir())
                } else {
                    (
                        perf::benchmark_settings(&exe_dir(), &data_dir()),
                        HashMap::new(),
                    )
                };
                let driver = perf::driver_version(&info);
                info.retain(|k, _| {
                    k.starts_with("tuning_")
                        || k.starts_with("range_")
                        || matches!(
                            k.as_str(),
                            "gpu" | "cpu" | "ram_gb" | "driver" | "adrenalin" | "nvidia"
                        )
                });
                let s = Snapshot {
                    time: now(),
                    info,
                    driver,
                };
                let mut st = state();
                if open || was_open {
                    if s.time - from <= 10 {
                        st.book.observe(s.clone());
                    }
                    if !open {
                        st.save();
                    }
                }
                if st.message == "Reading settings…" {
                    st.message.clear();
                }
                if let Some(session) = st
                    .book
                    .sessions
                    .back_mut()
                    .filter(|v| !v.finished && !v.paused)
                {
                    if s.driver != session.original.driver
                        || ["gpu", "tuning_device_id", "tuning_subsystem_id"]
                            .iter()
                            .any(|k| s.info.get(*k) != session.original.info.get(*k))
                    {
                        session.pause(now());
                        st.message =
                            "Device or driver changed. Check the original device before resuming."
                                .into();
                        st.save();
                    }
                }
                st.latest = s;
                st.sensors = sensors;
                st.dirty = true;
                last = now();
            }
            was_open = open;
            std::thread::sleep(std::time::Duration::from_secs(1));
        }
    });
}
pub fn processes(all: &HashMap<u32, String>) {
    let rendering = all.values().any(|v| benchmarks::is_test(v));
    RENDERING.store(rendering, Ordering::Relaxed);
    BENCH.store(
        rendering || all.values().any(|v| benchmarks::is_app(v)),
        Ordering::Relaxed,
    );
}
pub fn sample(p: &perf::Second) {
    if let Ok(mut rows) = DATA.try_lock() {
        let time = now();
        if rows.back().is_some_and(|(t, _)| *t >= time) {
            return;
        }
        while rows.len() >= 7200 {
            rows.pop_front();
        }
        rows.push_back((time, p.sensors.clone()));
    }
}
pub fn import(run: &benchmarks::Run) -> std::io::Result<Run> {
    let mut st = state();
    if let Some(r) = st.book.runs.iter().find(|r| {
        (!run.run_id.is_empty() && r.id == run.run_id)
            || (r.start == run.start_unix && r.test == run.test)
    }) {
        if r.start == run.start_unix
            && r.end == run.end_unix.unwrap_or_default()
            && r.test == run.test
            && r.id == run.run_id
            && r.gpu == run.gpu
            && r.version == run.version
            && r.graphics == run.graphics_score.is_some()
            && r.score == run.graphics_score.unwrap_or(run.score)
        {
            return Ok(r.clone());
        }
        return Err(std::io::ErrorKind::InvalidData.into());
    }
    let end = run.end_unix.unwrap_or_default();
    // Give the next probe time to close a fresh run before committing its attribution.
    if end > 0
        && end <= now()
        && end >= st.opened
        && now() - end < 45
        && !st.book.snapshots.iter().any(|s| s.time >= end)
    {
        return Err(std::io::ErrorKind::WouldBlock.into());
    }
    let rows = DATA.lock().unwrap();
    let metric = |k: &str, peak: bool| {
        let samples: Vec<f64> = rows
            .iter()
            .filter(|(t, _)| *t >= run.start_unix && *t < end)
            .filter_map(|(_, v)| v.get(k).copied().filter(|x| x.is_finite() && *x > 0.))
            .collect();
        if samples.is_empty() || (samples.len() as f64) < 0.8 * (end - run.start_unix) as f64 {
            return None;
        }
        if peak {
            samples.into_iter().reduce(f64::max)
        } else {
            Some(samples.iter().sum::<f64>() / samples.len() as f64)
        }
    };
    let trial = Run {
        start: run.start_unix,
        end,
        id: run.run_id.clone(),
        test: run.test.clone(),
        gpu: run.gpu.clone(),
        score: run.graphics_score.unwrap_or(run.score),
        graphics: run.graphics_score.is_some(),
        version: run.version.clone(),
        power: metric("gpu_power", false),
        peak: metric("gpu_power", true),
        temp: metric("gpu_temp", false),
        hotspot: metric("gpu_hotspot", true),
        load: metric("gpu_load", false),
        clock: metric("gpu_clock", false),
        ..Default::default()
    };
    drop(rows);
    let r = st
        .book
        .import(trial, now())
        .ok_or(std::io::ErrorKind::InvalidData)?;
    let fresh = r.start >= st.opened
        && r.end >= r.start
        && r.end <= now()
        && now() - r.end <= 900
        && !r.id.is_empty()
        && !r.version.is_empty()
        && benchmarks::is_test(&format!("3DMark{}.exe", r.test.replace(' ', "")));
    if fresh && (r.outcome == "Observed" || r.outcome == "Unattributed") {
        if st.book.active().is_none() && now() >= st.book.snooze && st.book.preferences & 1 == 0 {
            st.notify(
                0,
                format!(
                    "{} recorded. Open Tuning Assistant to compare your GPU settings.",
                    r.test
                ),
            );
            st.book.snooze = now() + 7 * 86400;
        } else if st.book.active().is_some_and(|s| !s.paused) {
            st.notify(
                3,
                format!(
                    "{} recorded. Review the result before running again.",
                    r.test
                ),
            );
        } else if st.book.preferences & 2 == 0 && st.book.preferences & 1 != 0 {
            st.notify(1, format!("{} recorded.", r.test));
        }
    }
    if !st.save() {
        st.book
            .runs
            .retain(|v| v.start != r.start || v.test != r.test);
        return Err(std::io::ErrorKind::Other.into());
    }
    Ok(r)
}
pub fn game(g: tuning::Game) {
    std::thread::spawn(move || {
        let mut st = state();
        if st.book.gameplay.len() >= 2048 {
            st.book.gameplay.pop_front();
        }
        st.book.gameplay.push_back(g);
        st.save();
    });
}
pub fn incident(time: i64, info: &Info, events: &str, interrupted: bool, samples: &str) {
    let planned = events
        .split('|')
        .any(|s| s.contains(",sleep,") || s.contains(",planned,") || s.contains(",restart,"));
    let abnormal = events.split('|').any(|s| {
        s.contains(',')
            && !(s.contains(",sleep,") || s.contains(",restart,") || s.contains(",planned,"))
    });
    if !abnormal && (!interrupted || planned) {
        return;
    }
    let mut st = state();
    if st.book.incidents.iter().any(|r| r.time == time) {
        return;
    }
    let key = fingerprint(info);
    let minutes = st
        .book
        .gameplay
        .iter()
        .filter(|g| key.is_some() && g.config == key)
        .map(|g| g.seconds)
        .sum::<u64>()
        / 60;
    if st.book.incidents.len() >= 64 {
        st.book.incidents.pop_front();
    }
    st.book.incidents.push_back(tuning::Incident {
        time,
        config: key,
        events: events.into(),
        interrupted,
        game: info.get("game").cloned().unwrap_or_default(),
        samples: samples.into(),
    });
    if let Some(s) = st.book.sessions.back_mut().filter(|s| !s.finished) {
        s.pause(now());
    }
    CANCEL.store(true, Ordering::SeqCst);
    st.notify(
        if interrupted { 6 } else { 5 },
        format!("Review the latest recording. {minutes} min with these settings. Cause unknown."),
    );
    st.save();
}

fn candidates(st: &State) -> Vec<Run> {
    let mut seen = std::collections::HashSet::new();
    st.book
        .runs
        .iter()
        .rev()
        .filter(|r| {
            r.outcome == "Observed"
                && r.snapshot.as_ref().is_some_and(|s| {
                    s.driver == st.latest.driver
                        && ["gpu", "tuning_device_id", "tuning_subsystem_id"]
                            .iter()
                            .all(|k| s.info.get(*k) == st.latest.info.get(*k))
                })
                && seen.insert((r.key(), r.test.clone(), r.version.clone(), r.graphics))
        })
        .cloned()
        .collect()
}
fn refresh() {
    REQUEST.store(true, Ordering::Relaxed)
}
fn handle(w: Rid, action: &str) {
    let mut st = state();
    let pick = |id: &str| unsafe { Rcombo_box_get_selected(widget_find(w, id)).max(0) as usize };
    st.message.clear();
    match action {
        "refresh" => {
            refresh();
            st.message = "Reading settings…".into();
        }
        "start" => {
            let orig = st.latest.clone();
            let choice = pick("t.base");
            let runs = candidates(&st);
            let pending = Run {
                gpu: orig.info.get("gpu").cloned().unwrap_or_default(),
                snapshot: Some(orig.clone()),
                ..Default::default()
            };
            let selected = match choice {
                0 => runs
                    .iter()
                    .find(|r| r.key() == fingerprint(&orig.info))
                    .or_else(|| (!pending.gpu.is_empty()).then_some(&pending)),
                1 => runs.iter().find(|r| {
                    r.snapshot
                        .as_ref()
                        .is_some_and(|s| s.info.get("tuning_factory").is_some_and(|v| v == "true"))
                }),
                n => runs.get(n - 2),
            };
            if now() - orig.time > 60 || orig.time == 0 {
                refresh();
                st.message =
                    "Refreshing the original settings. Check them and press Start again.".into();
            } else if let Some(r) = selected {
                if st
                    .book
                    .new_session(now(), pick("t.goal"), orig, r.clone(), pick("t.loss") as u8)
                {
                    st.message = "Manual session started. No settings applied.".into();
                }
            } else {
                st.message="Run 3DMark with the chosen settings first. Leave the launcher open before and after the run.".into();
            }
        }
        "pause" => {
            CANCEL.store(true, Ordering::SeqCst);
            let fresh = now() - st.latest.time <= 60;
            let latest = st.latest.clone();
            if let Some(s) = st.book.sessions.back_mut().filter(|s| !s.finished) {
                if s.paused
                    && (latest.driver != s.original.driver
                        || ["gpu", "tuning_device_id", "tuning_subsystem_id"]
                            .iter()
                            .any(|k| latest.info.get(*k) != s.original.info.get(*k)))
                {
                    st.message =
                        "Restore the original device and driver or finish this session.".into();
                } else if s.paused && !fresh {
                    refresh();
                    st.message = "Read settings again before resuming.".into();
                } else {
                    if s.paused {
                        s.resume(now())
                    } else {
                        s.pause(now())
                    }
                }
            }
        }
        "stop" | "finish" => {
            CANCEL.store(true, Ordering::SeqCst);
            if let Some(s) = st.book.sessions.back_mut() {
                s.pause(now());
                s.finished = true;
                s.paused = false;
            }
            st.message = "Manual session ended. Review your settings in the tuning utility.".into();
            st.notify(
                4,
                "Session ended. Check the results and continue gameplay validation.".into(),
            );
        }
        "later" | "never" => {
            st.book.snooze = now() + 7 * 86400;
            if action == "never" {
                st.book.preferences |= 1;
                unsafe {
                    Rcheckbox_set_checked(widget_find(w, "t.pref0"), 0);
                }
            }
            st.notice = None;
            st.message = "Invitation preference saved.".into();
        }
        "prefs" => {
            st.book.preferences = 0;
            for i in 0..7 {
                if unsafe { Rcheckbox_is_checked(widget_find(w, &format!("t.pref{i}"))) } == 0 {
                    st.book.preferences |= 1 << i
                }
            }
            st.message = "Notification preferences saved.".into();
        }
        "profile" => {
            if let Some(key) = fingerprint(&st.latest.info) {
                let name = label(&st.latest.info);
                let snapshot = st.latest.clone();
                if st.book.saved.len() >= 128 && !st.book.saved.contains_key(&key) {
                    st.message = "128 profiles saved. Export results before adding more.".into();
                    st.dirty = true;
                    return;
                }
                st.book.saved.insert(key.clone(), snapshot);
                st.book.profiles.insert(key, name);
                st.message = "Saved the observed profile locally. No settings applied.".into();
            } else {
                st.message = "Read the graphics settings first.".into();
            }
        }
        "export" => {
            let file = data_dir().join("tuning-results.csv");
            let mut text = String::from(
                "unix_time,test,score,kind,outcome,configuration,gpu_power_w,gpu_temp_c\n",
            );
            for r in &st.book.runs {
                let number = |v: Option<f64>| v.map(|x| format!("{x:.2}")).unwrap_or_default();
                let test: String = r
                    .test
                    .chars()
                    .filter(|c| c.is_ascii_alphanumeric() || *c == ' ')
                    .collect();
                text += &format!(
                    "{},{},{},{},{},{},{},{}\n",
                    r.start,
                    test,
                    r.score,
                    if r.graphics { "graphics" } else { "overall" },
                    r.outcome,
                    r.key().unwrap_or_default(),
                    number(r.power),
                    number(r.temp)
                );
            }
            st.message = if fs::write(&file, text).is_ok() {
                format!("Saved {}", file.display())
            } else {
                "Could not save the report.".into()
            };
        }
        "cancel" => {
            CANCEL.store(true, Ordering::SeqCst);
            st.message = "No further tests will start. Cancel a running test in 3DMark.".into();
        }
        "run" | "repeat" => {
            drop(st);
            enterprise(if action == "repeat" { 3 } else { 1 });
            return;
        }
        _ => return,
    }
    st.save();
}

unsafe extern "C" fn clicked(
    _: *const std::ffi::c_char,
    event: RNotificationEvent,
    action: *const std::ffi::c_char,
    _: *mut std::ffi::c_void,
) {
    let w = crate::settings_window();
    if event == R_NOTIFICATION_ACTION_INVOKED && !action.is_null() {
        let id = std::ffi::CStr::from_ptr(action).to_string_lossy();
        if id == "later" || id == "never" {
            handle(w, &id);
            return;
        }
    }
    if event == R_NOTIFICATION_ACTIVATED || event == R_NOTIFICATION_ACTION_INVOKED {
        crate::open_page(ui::Page::Tuning);
        crate::show_window(w)
    }
}

static LAB: Mutex<Option<tuning::control::Lab>> = Mutex::new(None);
fn simulate(w: Rid, action: &str) {
    let mut slot = LAB.lock().unwrap();
    let path = data_dir().join("simulated-recovery.json");
    let t = now() as u64;
    let result = (|| -> Result<(), &str> {
        if action == "reset" {
            if let Some(lab) = slot.as_mut() {
                lab.stop()?;
            } else if path.exists() {
                fs::remove_file(&path).map_err(|_| "Check simulation journal")?;
            }
            *slot = None;
            return Ok(());
        }
        if action == "assist" || action == "auto" {
            if slot.as_ref().is_some_and(|l| l.next.is_some()) {
                return Err("Stop the current demo first");
            }
            *slot = Some(tuning::control::Lab::begin(action == "auto", t, path)?);
            return Ok(());
        }
        let Some(lab) = slot.as_mut() else {
            return Ok(());
        };
        if action == "hold" {
            lab.paused = !lab.paused;
            return Ok(());
        }
        if lab.next.is_some() && !lab.paused && (action == "step" || lab.automatic) {
            lab.advance(t, action == "step")?;
        }
        Ok(())
    })();
    let text = match (result, slot.as_ref()) {
        (Err(e), _) => e.to_string(),
        (_, None) => "Simulation idle".into(),
        (_, Some(lab)) if lab.paused => "Simulation paused".into(),
        (_, Some(lab)) => format!(
            "{}  {}",
            lab.message,
            lab.next
                .map(|v| format!("Proposed offset {v} mV"))
                .unwrap_or_default()
        ),
    };
    ui::set_label(widget_find(w, "t.lab"), &text);
}
pub unsafe fn bind(w: Rid) {
    for name in ["assist", "auto", "hold", "step", "reset"] {
        action_bind(&format!("t.{name}"), move |_, _| simulate(w, name));
    }
    Rnotification_set_callback(Some(clicked), std::ptr::null_mut());
    for name in [
        "refresh", "start", "pause", "stop", "finish", "profile", "export", "prefs", "never",
        "later", "run", "repeat", "cancel",
    ] {
        action_bind(&format!("t.{name}"), move |_, _| handle(w, name));
    }
    let prefs = state().book.preferences;
    for i in 0..7 {
        Rcheckbox_set_checked(
            widget_find(w, &format!("t.pref{i}")),
            ((prefs & (1 << i)) == 0) as i32,
        );
    }
    ui::show(widget_find(w, "t.run"), enterprise_path().is_some());
    ui::show(widget_find(w, "t.enterprise"), enterprise_path().is_some());
}
pub fn opened() {
    state().dirty = true;
    refresh()
}
pub unsafe fn poll(w: Rid, playing: bool) {
    static LAST: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);
    if now() - LAST.load(Ordering::Relaxed) >= 3
        && LAB
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|l| l.next.is_some() && l.automatic && !l.paused)
    {
        LAST.store(now(), Ordering::Relaxed);
        simulate(w, "tick");
    }
    let Ok(mut st) = STATE.get().unwrap().try_lock() else {
        return;
    };
    if !playing && !RENDERING.load(Ordering::Relaxed) {
        if let Some((kind, body)) = st.notice.take() {
            let actions = [
                RNotificationAction {
                    id: c"start".as_ptr(),
                    label: c"Start tuning".as_ptr(),
                },
                RNotificationAction {
                    id: c"later".as_ptr(),
                    label: c"Maybe later".as_ptr(),
                },
                RNotificationAction {
                    id: c"never".as_ptr(),
                    label: c"Don't ask again".as_ptr(),
                },
            ];
            let text = cstr(&body);
            let desc = RNotificationDesc {
                size: std::mem::size_of::<RNotificationDesc>() as u32,
                tag: c"tuning".as_ptr(),
                title: if kind == 0 {
                    c"Looking to get more from your GPU?"
                } else {
                    c"PlayScope Tuning Assistant"
                }
                .as_ptr(),
                body: text.as_ptr(),
                urgency: R_NOTIFICATION_NORMAL,
                icon: std::ptr::null(),
                actions: actions.as_ptr(),
                action_count: if kind == 0 { 3 } else { 0 },
                window: w,
            };
            drop(st);
            Rnotification_show_desc(&desc);
            return;
        }
    }
    if crate::page_shown() != ui::Page::Tuning || !st.dirty {
        return;
    }
    st.dirty = false;
    let set = |id: &str, v: &str| ui::set_label(widget_find(w, &format!("t.{id}")), v);
    let info = &st.latest.info;
    let gpu = info
        .get("gpu")
        .map_or("GPU not yet identified", String::as_str);
    set("gpu", &format!("{}   ·   Driver {}", gpu, st.latest.driver));
    let sensor = |k: &str, u: &str| {
        st.sensors
            .get(k)
            .map(|v| format!("   ·   {v:.0} {u}"))
            .unwrap_or_default()
    };
    set(
        "settings",
        &format!(
            "{}{}{}   ·   Manual mode",
            label(info),
            sensor("gpu_temp", "°C"),
            sensor("gpu_power", "W")
        ),
    );
    let caps = tuning::control::discover(info);
    let mut lines = vec![];
    for (key, cap) in &caps {
        if let Some(x) = cap.current {
            let range = cap
                .range
                .map(|(lo, hi, step)| {
                    format!(
                        "   ·   {lo} to {hi}, step {}",
                        step.map_or("unknown".into(), |v| v.to_string())
                    )
                })
                .unwrap_or_default();
            let default = cap
                .default
                .map(|v| format!("   ·   default {v}"))
                .unwrap_or_default();
            lines.push(format!(
                "{}   {x} {}{default}{range}",
                key.replace('_', " "),
                cap.unit
            ));
        }
    }
    for k in [
        "tuning_factory",
        "tuning_memory_timing",
        "tuning_auto_uv",
        "tuning_auto_oc",
        "tuning_auto_vram_oc",
        "tuning_zero_rpm",
        "tuning_fan_curve",
    ] {
        if let Some(v) = info.get(k) {
            lines.push(format!("{}   {v}", k[7..].replace('_', " ")))
        }
    }
    let details = lines.join("\n");
    set(
        "caps",
        if lines.is_empty() {
            "No configured values reported. Live clocks and voltages cannot identify settings."
        } else {
            &details
        },
    );
    let active = st.book.active();
    let session = st.book.sessions.back();
    ui::show(widget_find(w, "t.active"), active.is_some());
    ui::show(widget_find(w, "t.setup"), active.is_none());
    ui::show(widget_find(w, "t.base"), active.is_none());
    let base = widget_find(w, "t.base");
    let old = Rcombo_box_get_selected(base);
    Rcombo_box_clear_items(base);
    for name in ["Current settings", "Factory settings (previously observed)"] {
        Rcombo_box_add_item(base, cstr(name).as_ptr());
    }
    for r in candidates(&st) {
        Rcombo_box_add_item(
            base,
            cstr(&format!(
                "{} · {} · {}",
                r.test,
                r.version,
                label(&r.snapshot.unwrap().info)
            ))
            .as_ptr(),
        );
    }
    Rcombo_box_set_selected(base, old.clamp(0, Rcombo_box_get_item_count(base) - 1));
    let paused = active.is_some_and(|s| s.paused);
    Rbutton_set_text(
        widget_find(w, "t.pause"),
        if paused { c"Resume" } else { c"Pause" }.as_ptr(),
    );
    let reference = session
        .map(|s| &s.reference)
        .or_else(|| st.reference())
        .filter(|r| !r.test.is_empty());
    let runs: Vec<_> = st
        .book
        .runs
        .iter()
        .filter(|r| {
            reference.is_some_and(|ref_run| ref_run.comparable(r))
                && session.is_none_or(|s| s.includes(r))
        })
        .collect();
    let baseline: Vec<_> = runs
        .iter()
        .copied()
        .rev()
        .filter(|r| r.key() == reference.and_then(Run::key))
        .take(5)
        .collect();
    let current = fingerprint(info);
    let trials: Vec<_> = runs
        .iter()
        .copied()
        .rev()
        .filter(|r| r.key() == current)
        .take(5)
        .collect();
    let med = |rs: &[&Run], field: fn(&Run) -> Option<f64>| {
        median(rs.iter().filter_map(|r| field(r)).collect())
    };
    let score = |r: &Run| Some(r.score);
    let a = med(&baseline, score);
    let b = med(&trials, score);
    let change = a.zip(b).map(|(x, y)| 100. * (y / x - 1.));
    let diff = |field: fn(&Run) -> Option<f64>, unit: &str| {
        med(&baseline, field)
            .zip(med(&trials, field))
            .map(|(x, y)| format!("   ·   {:+.1} {unit}", y - x))
            .unwrap_or_default()
    };
    let title = reference
        .map(|r| {
            format!(
                "{}   ·   {} score   ·   {}",
                r.test,
                if r.graphics { "Graphics" } else { "Overall" },
                r.version
            )
        })
        .unwrap_or_else(|| "No matched benchmark yet".into());
    set("test", &title);
    let scores: Vec<_> = runs.iter().map(|r| r.score).collect();
    for (i, n) in [
        a,
        scores.last().copied(),
        scores.iter().copied().reduce(f64::max),
    ]
    .iter()
    .enumerate()
    {
        set(
            &format!("score{i}"),
            &n.map(|x| format!("{x:.0}")).unwrap_or("–".into()),
        );
    }
    crate::fields::results(paused, &scores[scores.len().saturating_sub(30)..]);
    ui::tuning_plot(w, &scores[scores.len().saturating_sub(30)..]);
    let same = reference.and_then(Run::key) == current;
    let variation = tuning::review::spread;
    let spread = variation(&baseline).max(variation(&trials));
    set(
        "delta",
        &format!(
            "{} baseline runs   ·   {:.1}% spread{}",
            baseline.len(),
            spread,
            if same {
                String::new()
            } else {
                format!(
                    "   ·   {} trials{}{}{}",
                    trials.len(),
                    change
                        .map(|v| format!("   ·   {v:+.1}% score"))
                        .unwrap_or_default(),
                    diff(|r| r.power, "W"),
                    diff(|r| r.temp, "°C")
                )
            }
        ),
    );
    let games: Vec<_> = st
        .book
        .gameplay
        .iter()
        .filter(|g| current.is_some() && g.config == current)
        .collect();
    let incidents = st
        .book
        .incidents
        .iter()
        .filter(|i| current.is_some() && i.config == current)
        .count();
    set("validation",&format!("{} recordings   ·   {} min gameplay   ·   {} incidents logged   ·   Stability unconfirmed",games.len(),games.iter().map(|g|g.seconds).sum::<u64>()/60,incidents));
    let goal = session.map_or(0, |s| s.objective.min(6));
    let stage = if paused {
        "Paused"
    } else if active.is_some() {
        "Manual"
    } else if session.is_some() {
        "Session complete"
    } else {
        "Choose an objective"
    };
    set("stage", &format!("{stage}   ·   {}", ui::GOALS[goal]));
    let next = if paused {
        "Review the current configuration and incident history before resuming.".into()
    } else if incidents > 0 {
        "Review the incident evidence. Consider returning to your baseline externally.".into()
    } else if active.is_none() && session.is_some() {
        format!(
            "Original {}. Baseline {}. Current {}. Choose what to keep in your tuning utility.",
            label(&session.unwrap().original.info),
            reference
                .and_then(|r| r.snapshot.as_ref())
                .map(|s| label(&s.info))
                .unwrap_or_default(),
            label(info)
        )
    } else if current.is_none() {
        "Settings unavailable. Run the same preset and review scores in history. Automatic comparison needs a readable configuration.".into()
    } else if reference.is_none() {
        "Open 3DMark. Wait until settings are visible, then run the same preset three times.".into()
    } else if baseline.len() < 3 || variation(&baseline) > 3. {
        "Repeat the baseline under the same conditions. Aim for three similar results.".into()
    } else if active.is_none() {
        "Choose an objective and start a session to review the next adjustment.".into()
    } else if goal == 5 || goal == 6 {
        "Keep this configuration unchanged and test it through normal gameplay.".into()
    } else if same {
        if st.latest.time < now() - 60 {
            "Read settings again before considering a change.".into()
        } else if RENDERING.load(Ordering::Relaxed)
            || crate::updates::PLAYING.load(Ordering::Relaxed)
        {
            "Wait for rendering to finish. Review settings before making a change.".into()
        } else {
            proposal(&caps, goal, gpu, info, &st.book)
        }
    } else {
        tuning::review::compare(&baseline, &trials, goal, session.map_or(2, |s| s.loss))
    };
    set(
        "review",
        &session
            .map(|s| {
                let elapsed = s
                    .windows
                    .iter()
                    .map(|(start, end)| end.unwrap_or_else(now).saturating_sub(*start).max(0))
                    .sum::<i64>()
                    / 60;
                format!(
                    "{elapsed} min in session · {}",
                    tuning::review::summary(&st.book, &runs)
                )
            })
            .unwrap_or_default(),
    );
    set("next", &next);
    set("message", &st.message);
    let history = widget_find(w, "t.history");
    Rlist_view_clear_items(history);
    let add = |s: String| {
        Rlist_view_add_item(history, cstr(&s).as_ptr());
    };
    for session in st.book.sessions.iter().rev().take(8) {
        add(format!(
            "{} · {} · {} · {}",
            if session.finished {
                "Finished"
            } else if session.paused {
                "Paused"
            } else {
                "Active"
            },
            ui::GOALS[session.objective.min(6)],
            session.reference.test,
            label(&session.original.info)
        ));
    }
    for (id, name) in &st.book.profiles {
        add(format!(
            "Saved · {name} · {}",
            id.chars().take(8).collect::<String>()
        ));
    }
    for i in st.book.incidents.iter().rev().take(10) {
        add(format!(
            "{} · {} · {}",
            i.game,
            if i.interrupted {
                "Interrupted"
            } else {
                "Windows event"
            },
            i.events
        ));
    }
    for r in st.book.runs.iter().rev().take(64) {
        let stamp = chrono::DateTime::from_timestamp(r.start, 0)
            .map(|t| {
                t.with_timezone(&chrono::Local)
                    .format("%b %d %H:%M")
                    .to_string()
            })
            .unwrap_or_default();
        add(format!(
            "{stamp} · {} · {:.0} · {}",
            r.test,
            r.score,
            r.snapshot
                .as_ref()
                .map(|s| label(&s.info))
                .unwrap_or_else(|| r.outcome.clone())
        ));
    }
}

fn proposal(
    caps: &std::collections::BTreeMap<String, tuning::control::Capability>,
    goal: usize,
    gpu: &str,
    info: &Info,
    book: &Book,
) -> String {
    let key = match goal {
        1 => "max_frequency_mhz",
        4 => "power_limit_pct",
        _ => "voltage_mv",
    };
    let c = &caps[key];
    if gpu.to_lowercase().contains("radeon") {
        if let (Some(x), Some((lo, hi, Some(step)))) = (c.current, c.range) {
            if let Some(y) = x
                .checked_add(if goal == 1 { step } else { -step })
                .filter(|v| (lo..=hi).contains(v))
            {
                let mut candidate = info.clone();
                candidate.insert(format!("tuning_{key}"), y.to_string());
                candidate.insert("tuning_factory".into(), "false".into());
                let id = fingerprint(&candidate);
                if book.incidents.iter().any(|i| i.config == id)
                    || book.runs.iter().any(|r| r.key() == id)
                {
                    return "This step already has history. Review scores and any incident before considering a different setting.".into();
                }
                if info.get("tuning_preset").is_some()
                    || ["tuning_auto_uv", "tuning_auto_oc", "tuning_auto_vram_oc"]
                        .iter()
                        .any(|k| info.get(*k).is_some_and(|v| v == "true"))
                {
                    return "An automatic mode or preset is active. Save it and establish a manual baseline first.".into();
                }
                return format!("In Adrenalin → Performance → Tuning, test {} {x} → {y} {} only. Driver units may be offsets. Save your current profile first. Stop if errors appear.",key.replace('_'," "),c.unit);
            }
        }
    }
    "Change only one supported setting in your vendor utility. Save the original first and repeat the same workload.".into()
}

// Deliberately no user-provided executable, definition, arguments or unattended fallback.
fn enterprise_path() -> Option<std::path::PathBuf> {
    if !data_dir().join("3dmark-enterprise").is_file() {
        return None;
    }
    let root = crate::system::program_files()?;
    ["UL/3DMark", "Futuremark/3DMark"]
        .iter()
        .map(|p| root.join(p))
        .find(|p| p.join("3DMarkCmd.exe").is_file() && p.join("timespy.3dmdef").is_file())
}
static LAUNCHED: AtomicBool = AtomicBool::new(false);
static CANCEL: AtomicBool = AtomicBool::new(false);
fn enterprise(count: usize) {
    let Some(dir) = enterprise_path() else { return };
    if crate::updates::PLAYING.load(Ordering::Relaxed)
        || RENDERING.load(Ordering::Relaxed)
        || LAUNCHED.swap(true, Ordering::SeqCst)
    {
        let mut st = state();
        st.message = "Close any game or other benchmark before launching Time Spy.".into();
        st.dirty = true;
        return;
    }
    CANCEL.store(false, Ordering::SeqCst);
    std::thread::spawn(move || {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(1800);
        let mut series = Vec::<Run>::new();
        let mut execute = || -> Option<()> {
            for index in 0..count {
                if index > 0 {
                    std::thread::sleep(std::time::Duration::from_secs(10));
                }
                if CANCEL.load(Ordering::SeqCst)
                    || std::time::Instant::now() >= deadline
                    || enterprise_path()? != dir
                {
                    return None;
                }
                {
                    let mut st = state();
                    st.message = format!("Checking Time Spy test {} of {count}…", index + 1);
                    st.dirty = true;
                }
                let mut cmd = std::process::Command::new(crate::system::system32_file(
                    "WindowsPowerShell/v1.0/powershell.exe",
                )?);
                let signed=perf::hidden(&mut cmd).current_dir(&dir).args(["-NoProfile","-NonInteractive","-Command",
                "$s=Get-AuthenticodeSignature -LiteralPath .\\3DMarkCmd.exe; if ($s.Status -ne 'Valid' -or $s.SignerCertificate.Subject -notmatch 'CN=(UL |Futuremark)') { exit 1 }"]).status().ok()?.success();
                if !signed {
                    return None;
                }
                let info = perf::benchmark_settings(&exe_dir(), &data_dir());
                let before = Snapshot {
                    time: now(),
                    driver: perf::driver_version(&info),
                    info,
                };
                if fingerprint(&before.info).is_none()
                    || crate::updates::PLAYING.load(Ordering::Relaxed)
                    || RENDERING.load(Ordering::Relaxed)
                {
                    return None;
                }
                let pin = fingerprint(&before.info)?;
                if series.first().is_some_and(|r| {
                    r.key().as_ref() != Some(&pin)
                        || r.snapshot
                            .as_ref()
                            .is_none_or(|s| s.driver != before.driver)
                }) {
                    return None;
                }
                let started = before.time;
                state().book.observe(before);
                let out = data_dir().join("enterprise");
                fs::create_dir_all(&out).ok()?;
                let file = out.join(format!("3DMark-TimeSpy-run-{started}.3dmark-result"));
                if file.exists() {
                    return None;
                }
                if CANCEL.load(Ordering::SeqCst) || std::time::Instant::now() >= deadline {
                    return None;
                }
                {
                    let mut st = state();
                    st.message = format!("Running Time Spy · {} of {count}", index + 1);
                    st.dirty = true;
                }
                let status =
                    perf::hidden(&mut std::process::Command::new(dir.join("3DMarkCmd.exe")))
                        .current_dir(&dir)
                        .arg("--definition=timespy.3dmdef")
                        .arg(format!("--out={}", file.display()))
                        .status()
                        .ok()?;
                if !status.success() {
                    return None;
                }
                let result = crate::zip_entry(&file, "[Rr]esult.[Xx][Mm][Ll]")?;
                let arielle = crate::zip_entry(&file, "[Aa]rielle.[Xx][Mm][Ll]")?;
                let run = benchmarks::parse("result.3dmark-result", &result, &arielle)?;
                if run.test != "Time Spy"
                    || run.start_unix < started
                    || run.end_unix? > now()
                    || run.run_id.is_empty()
                {
                    return None;
                }
                let info = perf::benchmark_settings(&exe_dir(), &data_dir());
                state().book.observe(Snapshot {
                    time: now(),
                    driver: perf::driver_version(&info),
                    info,
                });
                let validated = data_dir().join("enterprise").join("validated");
                fs::create_dir_all(&validated).ok()?;
                let evidence = import(&run).ok()?;
                fs::rename(&file, validated.join(file.file_name()?)).ok()?;
                if evidence.outcome != "Observed"
                    || evidence.key().as_ref() != Some(&pin)
                    || series.first().is_some_and(|r| !r.comparable(&evidence))
                    || series.iter().any(|r| r.id == evidence.id)
                {
                    return None;
                }
                series.push(evidence);
                if tuning::review::spread(&series.iter().collect::<Vec<_>>()) > 3. {
                    return None;
                }
            }
            Some(())
        };
        let ok = execute().is_some();
        LAUNCHED.store(false, Ordering::SeqCst);
        let mut st = state();
        st.message = if ok {
            format!(
                "{} Time Spy result(s) imported. Review the measured scores.",
                series.len()
            )
        } else if CANCEL.load(Ordering::SeqCst) {
            "Stopped. No more tests will launch.".into()
        } else {
            "Series stopped. Check the licence, signature, timing, settings and score spread."
                .into()
        };
        st.dirty = true;
    });
}
