//! Recording Manager inside the app: the worker that archives recordings, what the recorder tells it about matches
//! and sessions, and the Recordings page. The rules it follows are in recordings.rs, which tests on any computer.
//! It reads nothing from games and adds nothing to them: matches are what the recorder already finds.
use crate::appearance::Tone;
use crate::recordings::{self, Activity, Engine, Item, LabelKind, Meta, Outcome, Queue, Session, Settings, Stage, Wait};
use crate::{data_dir, log_line, ui};
use raven::*;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub fn settings_path() -> PathBuf { data_dir().join("recordings.ini") }
fn queue_path() -> PathBuf { data_dir().join("recordings-queue.txt") }
fn context_path() -> PathBuf { data_dir().join("recording-context.csv") }

/// THE FINALS on Steam, whose rounds finals.id knows the arena and mode of.
const FINALS_APP: u32 = 2073850;

fn now_unix() -> i64 { chrono::Utc::now().timestamp() }

/// Unreadable for a moment, as while it is replaced, is the same as off: nothing is copied by mistake.
pub fn read_settings() -> Settings {
    std::fs::read_to_string(settings_path()).map(|t| Settings::parse(&t)).unwrap_or_default()
}

fn save_settings(s: &Settings) -> Result<(), String> {
    s.check()?;
    let path = settings_path();
    let temp = path.with_extension("ini.tmp");
    std::fs::write(&temp, s.serialize()).map_err(|e| format!("Could not save: {e}"))?;
    std::fs::rename(&temp, &path).map_err(|e| format!("Could not save: {e}"))?;
    ENABLED.store(s.enabled, Ordering::Relaxed);
    Ok(())
}

// ---------- from the recorder ----------

static ACTIVITY: Mutex<Activity> = Mutex::new(Activity { match_active: false, match_ended: None, game: None, undetected: None });
/// The match or play session being recorded now, for recordings saved while it goes on.
static LIVE: Mutex<Option<Session>> = Mutex::new(None);

/// Each second: whether an online match is on, the game running, and a game whose matches can't be seen.
pub fn set_activity(match_active: bool, game: Option<String>, undetected: Option<String>) {
    let mut a = ACTIVITY.lock().unwrap();
    if a.match_active && !match_active { a.match_ended = Some(Instant::now()) }
    (a.match_active, a.game, a.undetected) = (match_active, game, undetected);
}

pub fn set_live(s: Option<Session>) { *LIVE.lock().unwrap() = s }

/// The live session goes on until `now`. `gpu` fills in the driver and card once the recorder knows them.
pub fn update_live(now: i64, gpu: Option<(String, String)>) {
    if let Some(s) = LIVE.lock().unwrap().as_mut() {
        s.end = now;
        if let Some((driver, card)) = gpu { (s.driver, s.gpu) = (driver, card) }
    }
}

/// Whether the live session still lacks its driver and card, so the recorder only looks while it does.
pub fn live_needs_gpu() -> bool { LIVE.lock().unwrap().as_ref().is_some_and(|s| s.driver.is_empty()) }

/// A finished match or play session, kept for a year to name the recordings made during it.
pub fn note_session(s: &Session) {
    use std::io::Write;
    let path = context_path();
    let new = !path.exists();
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        if new { let _ = writeln!(f, "{}", recordings::CONTEXT_HEADER); }
        let _ = writeln!(f, "{}", s.row());
    }
}

pub fn prune_context() {
    let Ok(text) = std::fs::read_to_string(context_path()) else { return };
    let cutoff = now_unix() - 400 * 86400;
    let kept: Vec<&str> = text.lines().filter(|l| !l.starts_with(|c: char| c.is_ascii_digit()) || l.split(',').next().and_then(|t| t.parse::<i64>().ok()).is_some_and(|t| t >= cutoff)).collect();
    if kept.len() != text.lines().count() { let _ = std::fs::write(context_path(), kept.join("\n") + "\n"); }
}

fn sessions() -> Vec<Session> {
    let mut all = Session::parse_all(&std::fs::read_to_string(context_path()).unwrap_or_default());
    if let Some(live) = LIVE.lock().unwrap().clone() { all.push(live) }
    all
}

// ---------- the worker ----------

/// Turned off: a transfer under way stops at its next piece.
static ENABLED: AtomicBool = AtomicBool::new(false);
static RETRY: AtomicBool = AtomicBool::new(false);
/// What the Recordings page shows. Written by the worker, also during a transfer.
static STATE: Mutex<Option<ui::Recordings>> = Mutex::new(None);

pub fn start() {
    ENABLED.store(read_settings().enabled, Ordering::Relaxed);
    std::thread::spawn(worker);
}

fn activity() -> Activity { ACTIVITY.lock().unwrap().clone() }

/// What the page shows of the queue: how many wait and how big, how many are archived, what was freed, the history.
fn base_view(engine: &Engine, settings: &Settings) -> ui::Recordings {
    let (q, on) = (&engine.queue, settings.enabled);
    // One that only waits to be checked before it is deleted is no problem once deleting is turned off.
    let kept: Vec<&Item> = q.kept().filter(|i| i.retry_at == 0 || settings.delete_after.is_some()).collect();
    let (n, bytes) = q.pending();
    let failed: Vec<&Item> = q.items.iter().filter(|i| i.stage == Stage::Failed).collect();
    let mut done: Vec<&Item> = q.items.iter().filter(|i| matches!(i.stage, Stage::Archived | Stage::Deleted)).collect();
    done.sort_by_key(|i| -i.done_at());
    let mut history: Vec<String> = failed.iter().map(|i| format!("Not archived · {} · {}", file_name(&i.source), i.error)).collect();
    history.extend(done.iter().take(40).map(|i| {
        let at = chrono::DateTime::from_timestamp(i.done_at(), 0).map(|t| t.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M:%S").to_string()).unwrap_or_default();
        let state = if i.stage == Stage::Deleted { "Local copy deleted" } else if !i.error.is_empty() { "Check local copy" } else { "Archived" };
        let note = if i.error.is_empty() { String::new() } else { format!(" · {}", i.error) };
        format!("{state} · {} · {} · {}{note}", crate::when(&at), recordings::size_text(i.size), i.name.display())
    }));
    let problem = match failed.len() {
        0 => kept.first().map(|i| format!("{}: {} {}", file_name(&i.source), i.error,
            if i.retry_at > 0 { "PlayScope will check it again later." } else { "Choose Retry transfers to archive it again." })),
        1 => Some(format!("1 recording couldn't be archived. {} Choose Retry transfers to try again.", failed[0].error)),
        n => Some(format!("{n} recordings couldn't be archived. The last said: {} Choose Retry transfers to try again.", failed[failed.len() - 1].error)),
    };
    ui::Recordings {
        on, history, failed: failed.len() + kept.len(), problem: problem.filter(|_| on),
        pending: n.to_string(), pending_label: if n == 0 { "Waiting".into() } else { format!("Waiting · {}", recordings::size_text(bytes)) },
        archived: q.archived().to_string(), reclaimed: recordings::size_text(q.reclaimed()), ..Default::default()
    }
}

fn file_name(p: &Path) -> String { p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default() }

fn publish(view: ui::Recordings) { *STATE.lock().unwrap() = Some(view) }

/// What a transfer asks of the app: whether it may go on, what to name a recording by, and where to show progress.
struct AppHost {
    settings: Settings,
    view: ui::Recordings,
    limiter: recordings::Limiter,
    /// Bytes a second, smoothed, and when the speed was last worked out.
    speed: f64,
    measured: Option<(Instant, u64)>,
    shown: Instant,
    /// What the dashboard said about a recording, and when it was asked.
    asked: HashMap<PathBuf, (Instant, Option<crate::agent::Details>)>,
}

impl AppHost {
    fn show(&mut self, item: &Item, done: u64, verifying: bool) {
        let now = Instant::now();
        if let Some((at, before)) = self.measured {
            let secs = now.duration_since(at).as_secs_f64();
            if secs >= 0.5 && done >= before {
                let rate = (done - before) as f64 / secs;
                self.speed = if self.speed == 0.0 { rate } else { self.speed * 0.7 + rate * 0.3 };
                self.measured = Some((now, done));
            }
        } else { self.measured = Some((now, done)) }
        if now.duration_since(self.shown) < Duration::from_millis(250) && done < item.size { return }
        self.shown = now;
        let name = if item.name.as_os_str().is_empty() { file_name(&item.source) } else { item.name.display().to_string() };
        let speed = if self.speed > 0.0 { format!(" · {}/s", recordings::size_text(self.speed as u64)) } else { String::new() };
        // An archived recording is only checked again just before its original is deleted.
        let deleting = item.stage == Stage::Archived;
        let (title, how) = if deleting { ("Checking before deleting", "checked") } else if verifying { ("Verifying recording", "checked") } else { ("Transferring recordings", "") };
        self.view.title = title.into();
        self.view.tone = Tone::Good;
        self.view.detail = if deleting { "Its copy on the share is compared with it once more, then it is deleted from this PC.".into() }
            else if verifying { "Its copy on the share is compared with it byte for byte before it counts as archived.".into() }
            else { format!("To {}. Transfers pause as soon as an online match starts.", self.settings.destination.trim()) };
        let left = recordings::time_left(item.size.saturating_sub(done), self.speed).map(|t| format!(" · {t}")).unwrap_or_default();
        let amount = format!("{} of {}{}{speed}{left}", recordings::size_text(done), recordings::size_text(item.size), if how.is_empty() { String::new() } else { format!(" {how}") });
        self.view.transfer = Some((name, if item.size == 0 { 1.0 } else { done as f32 / item.size as f32 }, amount));
        publish(self.view.clone());
    }

    /// THE FINALS' arena, mode and season from finals.id, through the dashboard. None: wait for them.
    fn finals(&mut self, item: &Item) -> Option<Option<crate::agent::Details>> {
        let form = crate::saved_settings();
        if !form.enabled { return Some(None) }
        let Ok(config) = form.config() else { return Some(None) };
        let Some(origin) = config.recording_origin() else { return Some(None) };
        let cached = self.asked.get(&item.source).filter(|(at, _)| at.elapsed() < Duration::from_secs(120)).map(|(_, d)| d.clone());
        let answer = match cached {
            Some(d) => d,
            None => {
                let d = crate::agent::recording_details(&origin, &config.token, &config.pc, item.created, item.modified);
                self.asked.insert(item.source.clone(), (Instant::now(), d.clone()));
                d
            }
        };
        // finals.id may not have the round yet: wait for a while after the recording, until the dashboard has checked since.
        let fresh = now_unix() - item.modified < 3600;
        let unchecked = answer.as_ref().is_some_and(|d| d.on && d.map.is_none() && d.synced.map_or(true, |s| s < item.modified + 600));
        if fresh && unchecked { return None }
        Some(answer)
    }
}

impl recordings::Host for AppHost {
    fn allowed(&mut self) -> bool {
        ENABLED.load(Ordering::Relaxed) && !crate::updates::QUIT.load(Ordering::Relaxed)
            && recordings::decide(&activity(), &self.settings, Instant::now()).is_none()
    }

    fn meta(&mut self, item: &Item) -> Option<(Meta, bool)> {
        let all = sessions();
        let session = recordings::associate(&all, item.created, item.modified).cloned();
        let game = session.as_ref().map(|s| s.game.clone()).filter(|g| !g.is_empty()).or_else(|| {
            let folder = item.game_folder(&self.settings.sources)?;
            let known: Vec<&str> = all.iter().map(|s| s.game.as_str()).filter(|g| !g.is_empty()).collect();
            Some(recordings::spelled_like(&folder, &known))
        });
        let local = |t: i64| chrono::DateTime::from_timestamp(t, 0).map(|t| t.with_timezone(&chrono::Local));
        let made = local(if item.created > 0 { item.created } else { item.modified });
        let date = made.map(|t| t.format("%Y-%m-%d").to_string()).unwrap_or_default();
        let s = session.clone().unwrap_or_default();
        let g = game.clone().unwrap_or_default();
        let mut meta = Meta {
            game: g.clone(), date: date.clone(), time: made.map(|t| t.format("%H-%M-%S").to_string()).unwrap_or_default(),
            version: self.settings.label(&g, LabelKind::Version, &date).map(String::from).unwrap_or(s.version.clone()),
            season: self.settings.label(&g, LabelKind::Season, &date).unwrap_or_default().to_string(),
            build: s.build.clone(), driver: s.driver.clone(), gpu: s.gpu.clone(), fps: s.fps.map(|f| format!("{f:.0}")).unwrap_or_default(),
            pc: pc_name(), original: item.source.file_stem().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(), ..Default::default()
        };
        let template = format!("{}{}", self.settings.folders, self.settings.file).to_lowercase();
        let wants = ["{map}", "{mode}", "{season}"].iter().any(|v| template.contains(v));
        let finals = s.steam_app == Some(FINALS_APP) || g.eq_ignore_ascii_case("The Finals");
        if wants && finals && session.as_ref().is_some_and(|s| !s.play) {
            if let Some(d) = self.finals(item)?.filter(|d| d.on) {
                meta.map = d.map.unwrap_or_default();
                meta.mode = d.mode.unwrap_or_default();
                if meta.season.is_empty() { meta.season = d.season.unwrap_or_default() }
            }
        }
        Some((meta, game.is_some()))
    }

    fn sent(&mut self, item: &Item, done: u64, bytes: u64) {
        self.throttle(bytes);
        self.show(item, done, false);
    }

    fn throttle(&mut self, bytes: u64) {
        let wait = self.limiter.after(bytes, Instant::now());
        if !wait.is_zero() { std::thread::sleep(wait) }
    }

    fn checking(&mut self, item: &Item, done: u64) { self.show(item, done, true) }

    fn now(&self) -> i64 { now_unix() }
}

fn pc_name() -> String {
    let pc = crate::saved_settings().pc;
    if pc.trim().is_empty() { crate::push::computer_name() } else { pc.trim().to_string() }
}

/// The Recording Manager reads recordings and uses the share as the signed-in user, not as the administrator PlayScope
/// runs as: Windows gives an administrator started at sign-in neither the user's saved network passwords nor their
/// mapped drives. The user's own rights come from their desktop, File Explorer, in this Windows session, so PlayScope
/// sees the share as File Explorer does and can't delete anything the user couldn't. Without that non-elevated token,
/// no recording or share operation is attempted.
mod user {
    use std::cell::Cell;
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Security::{GetTokenInformation, ImpersonateLoggedOnUser, RevertToSelf, TokenElevation, TokenSessionId,
        TOKEN_DUPLICATE, TOKEN_IMPERSONATE, TOKEN_QUERY};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS};
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION};

    thread_local! { static AS_USER: Cell<usize> = const { Cell::new(0) } }

    fn info<T: Default>(token: HANDLE, class: i32) -> Option<T> {
        let mut out = T::default();
        let mut len = 0u32;
        let ok = unsafe { GetTokenInformation(token, class, (&mut out as *mut T).cast(), std::mem::size_of::<T>() as u32, &mut len) };
        (ok != 0).then_some(out)
    }

    /// A token of File Explorer in this Windows session that isn't elevated. The caller closes it.
    fn desktop() -> Option<HANDLE> {
        let mut own: HANDLE = std::ptr::null_mut();
        if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut own) } == 0 { return None }
        let session: Option<u32> = info(own, TokenSessionId);
        unsafe { CloseHandle(own) };
        let session = session?;
        let snap = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
        if snap == INVALID_HANDLE_VALUE { return None }
        let mut e: PROCESSENTRY32W = unsafe { std::mem::zeroed() };
        e.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut found = None;
        let mut ok = unsafe { Process32FirstW(snap, &mut e) };
        while ok != 0 && found.is_none() {
            let len = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
            if String::from_utf16_lossy(&e.szExeFile[..len]).eq_ignore_ascii_case("explorer.exe") {
                let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, e.th32ProcessID) };
                if !process.is_null() {
                    let mut token: HANDLE = std::ptr::null_mut();
                    if unsafe { OpenProcessToken(process, TOKEN_QUERY | TOKEN_DUPLICATE | TOKEN_IMPERSONATE, &mut token) } != 0 {
                        let elevated = info::<u32>(token, TokenElevation).map_or(true, |e| e != 0); // TOKEN_ELEVATION is one number
                        if info::<u32>(token, TokenSessionId) == Some(session) && !elevated { found = Some(token) } else { unsafe { CloseHandle(token) }; }
                    }
                    unsafe { CloseHandle(process) };
                }
            }
            ok = unsafe { Process32NextW(snap, &mut e) };
        }
        unsafe { CloseHandle(snap) };
        found
    }

    /// Runs `f` only while impersonating the signed-in, non-elevated desktop user.
    pub fn run<T>(f: impl FnOnce() -> T) -> Result<T, String> {
        if AS_USER.get() != 0 { return Ok(f()) }
        let Some(token) = desktop() else {
            return Err("PlayScope couldn't use your Windows account because File Explorer isn't available.".into())
        };
        struct Back(HANDLE);
        impl Drop for Back {
            fn drop(&mut self) {
                unsafe { RevertToSelf() };
                AS_USER.set(0);
                unsafe { CloseHandle(self.0) };
            }
        }
        if unsafe { ImpersonateLoggedOnUser(token) } == 0 {
            let why = std::io::Error::last_os_error();
            unsafe { CloseHandle(token) };
            return Err(format!("PlayScope couldn't use your Windows account: {why}"))
        }
        AS_USER.set(token as usize);
        let _back = Back(token);
        Ok(f())
    }

    /// Runs `f` as PlayScope itself, for its own files in ProgramData, even inside `run`.
    pub fn own(f: &mut dyn FnMut() -> std::io::Result<()>) -> std::io::Result<()> {
        let token = AS_USER.get();
        if token == 0 { return f() }
        if unsafe { RevertToSelf() } == 0 { return Err(std::io::Error::last_os_error()) }
        AS_USER.set(0);
        let out = f();
        if unsafe { ImpersonateLoggedOnUser(token as HANDLE) } == 0 {
            let why = std::io::Error::last_os_error();
            panic!("couldn't restore Recording Manager user impersonation: {why}")
        }
        AS_USER.set(token);
        out
    }
}

/// Copying is done gently: Windows gives this thread's disk and processor use the lowest priority.
fn background() {
    use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_MODE_BACKGROUND_BEGIN};
    unsafe { SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN); }
}

fn worker() {
    background();
    let mut queue = Queue::load(&queue_path());
    queue.save_with = user::own;
    let mut engine = Engine::new(queue);
    let mut host = AppHost { settings: Settings::default(), view: Default::default(), limiter: recordings::Limiter::new(0), speed: 0.0,
        measured: None, shown: Instant::now(), asked: HashMap::new() };
    let mut scanned: Option<Instant> = None;
    let mut pruned: Option<Instant> = None;
    let mut share: Option<(Instant, &str, String)> = None; // can't be used: when to try again, what to say and why
    let mut logged = String::new();
    let mut log = |line: String| if line != logged { log_line(&format!("Recording Manager: {line}")); logged = line };
    loop {
        let settings = read_settings();
        ENABLED.store(settings.enabled, Ordering::Relaxed);
        if settings.limit_mbps != host.settings.limit_mbps { host.limiter = recordings::Limiter::new(settings.limit_mbps) }
        host.settings = settings.clone();
        if RETRY.swap(false, Ordering::Relaxed) {
            let n = engine.queue.retry_failed();
            let _ = engine.queue.save();
            share = None;
            if n > 0 { log(format!("trying {n} recordings again")) }
        }
        let mut view = base_view(&engine, &settings);
        if !settings.enabled {
            view.title = "Video archive is off".into();
            view.detail = "Set up the destination and save your settings before turning it on. No files are being copied or deleted.".into();
            publish(view);
            std::thread::sleep(Duration::from_secs(1));
            continue
        }
        if let Err(e) = settings.check() {
            (view.title, view.detail, view.tone) = ("Check the settings below".into(), e, Tone::Bad);
            publish(view);
            std::thread::sleep(Duration::from_secs(2));
            continue
        }
        let wait = recordings::decide(&activity(), &settings, Instant::now());
        // Looking for recordings lists folders and nothing more, and even that waits while a match is on.
        if !matches!(wait, Some(Wait::Match)) && scanned.map_or(true, |t| t.elapsed() >= Duration::from_secs(30)) {
            if let Err(why) = user::run(|| engine.scan(&settings, now_unix())) { log(why) }
            scanned = Some(Instant::now());
            view = base_view(&engine, &settings);
        }
        if pruned.map_or(true, |t| t.elapsed() >= Duration::from_secs(3600)) {
            if let Err(why) = user::run(|| engine.queue.prune(now_unix(), |p| p.exists())) { log(why) }
            let _ = engine.queue.save();
            pruned = Some(Instant::now());
        }
        if let Some(w) = wait {
            (view.title, view.detail, view.tone) = if engine.queue.pending().0 > 0 { (w.text(), w.detail().into(), if w == Wait::Match { Tone::Warn } else { Tone::Quiet }) }
                else { ("All recordings archived".into(), "New recordings are looked for outside online matches.".into(), Tone::Good) };
            publish(view);
            std::thread::sleep(Duration::from_secs(1));
            continue
        }
        if let Some((_, title, why)) = share.as_ref().filter(|(at, ..)| *at > Instant::now()) {
            (view.title, view.detail, view.tone) = (title.to_string(), format!("{why} PlayScope tries again every minute. Nothing is lost meanwhile."), Tone::Bad);
            publish(view);
            std::thread::sleep(Duration::from_secs(1));
            continue
        }
        host.view = view.clone();
        host.measured = None;
        match user::run(|| engine.step(&settings, &mut host)) {
            Ok(Outcome::Progress) => { share = None; continue }
            Ok(Outcome::Paused) => {}
            Ok(Outcome::NoShare(why)) | Err(why) => {
                log(format!("can't reach the share: {why}"));
                share = Some((Instant::now() + Duration::from_secs(60), "Waiting for network share", why));
            }
            Ok(Outcome::Full(why)) => {
                log(why.clone());
                share = Some((Instant::now() + Duration::from_secs(60), "Network share is full", why));
            }
            Ok(Outcome::Later) | Ok(Outcome::Idle) => {
                share = None;
                let view = base_view(&engine, &settings);
                let (n, _) = engine.queue.pending();
                let soon = engine.queue.items.iter().filter(|i| i.stage.pending()).min_by_key(|i| i.retry_at);
                let (title, detail, tone) = match soon {
                    None => ("All recordings archived".into(), "New recordings are found within a minute of being saved, and archived outside online matches.".into(), Tone::Good),
                    Some(i) if !i.error.is_empty() => ("Trying again soon".into(), format!("{}: {}", file_name(&i.source), i.error), Tone::Warn),
                    Some(_) => ("Waiting for match details".into(), format!("finals.id hasn't got the arena and mode of {} yet. {} archived once it has, or after an hour without them.", if n == 1 { "a recording" } else { "some recordings" }, if n == 1 { "It is" } else { "They are" }), Tone::Quiet),
                };
                publish(ui::Recordings { title, detail, tone, ..view });
                std::thread::sleep(Duration::from_secs(5));
            }
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}

// ---------- the Recordings page ----------

/// The folders and seasons as listed on the page, saved with the rest.
static SOURCES: Mutex<Vec<String>> = Mutex::new(Vec::new());
static LABELS: Mutex<Vec<recordings::Label>> = Mutex::new(Vec::new());
static FOUND: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
// Compare against the initial controls, including any detected folders we filled in for the user.
static BASELINE: Mutex<Option<Settings>> = Mutex::new(None);
static CONFIRMING: Mutex<Option<Settings>> = Mutex::new(None);
static FILLING: AtomicBool = AtomicBool::new(false);
static TEST: Mutex<Option<std::sync::mpsc::Receiver<String>>> = Mutex::new(None);

fn window() -> Rid { crate::settings_window() }
fn text(name: &str) -> String {
    unsafe {
        let ptr = Rtext_input_get_text(widget_find(window(), name));
        if ptr.is_null() { String::new() } else { std::ffi::CStr::from_ptr(ptr).to_string_lossy().into_owned() }
    }
}
fn combo(name: &str) -> i32 { unsafe { Rcombo_box_get_selected(widget_find(window(), name)) } }
fn spin(name: &str) -> f64 { unsafe { Rspin_box_get_value(widget_find(window(), name)) } }
fn message(m: &str) { ui::set_recordings_message(window(), m) }

/// The names offered on the page: folders and file name for each choice but Custom, which is last.
const NAMING: [(&str, &str); 3] = [(recordings::FOLDERS, recordings::FILE), ("{Game}", recordings::FILE), ("{Game}", "{Original}")];

/// The folders and file name chosen: a choice's own, or what is typed under Custom.
fn naming() -> (String, String) {
    match usize::try_from(combo("rec.naming")).ok().and_then(|i| NAMING.get(i)) {
        Some((folders, file)) => (folders.to_string(), file.to_string()),
        None => (text("rec.folders").trim().to_string(), text("rec.file").trim().to_string()),
    }
}

/// What the page says now, typed or not.
fn form() -> Settings {
    let delete = combo("rec.after") == 1;
    let (folders, file) = naming();
    Settings {
        enabled: unsafe { Rcheckbox_is_checked(widget_find(window(), "rec.enabled")) != 0 },
        sources: SOURCES.lock().unwrap().clone(), destination: text("rec.dest").trim().to_string(),
        folders, file, fallback: text("rec.fallback").trim().to_string(),
        delete_after: delete.then(|| spin("rec.days").round().clamp(0.0, 3650.0) as u32),
        cooldown_secs: (spin("rec.cooldown").round().clamp(0.0, 60.0) * 60.0) as u64,
        undetected: if combo("rec.undetected") == 1 { recordings::Undetected::Transfer } else { recordings::Undetected::Wait },
        pause_for_games: unsafe { Rcheckbox_is_checked(widget_find(window(), "rec.games")) != 0 },
        limit_mbps: spin("rec.limit").round().clamp(0.0, 10000.0) as u32,
        labels: LABELS.lock().unwrap().clone(),
    }
}

/// Something on the page waits for Save.
pub fn draft() -> bool {
    let f = form();
    BASELINE.lock().unwrap().as_ref().is_some_and(|saved| Settings { enabled: saved.enabled, ..f } != *saved)
}

/// The folder AMD Software saves ReLive recordings to, if it has been changed or set.
fn relive_folder() -> Option<PathBuf> {
    use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_SZ};
    let wide = |t: &str| t.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
    let mut buffer = vec![0u16; 1024];
    let mut size = (buffer.len() * 2) as u32;
    let result = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, wide(r"Software\AMD\DVR").as_ptr(), wide("CaptureFileOutput").as_ptr(), RRF_RT_REG_SZ,
            std::ptr::null_mut(), buffer.as_mut_ptr().cast(), &mut size)
    };
    if result != 0 { return None }
    let len = buffer.iter().position(|&c| c == 0)?;
    (len > 0).then(|| PathBuf::from(String::from_utf16_lossy(&buffer[..len])))
}

/// Folders recording programs save to on this PC, other than those in `sources`.
fn found_sources(sources: &[String]) -> Vec<(String, PathBuf)> {
    let home = PathBuf::from(std::env::var("USERPROFILE").unwrap_or_default());
    let appdata = PathBuf::from(std::env::var("APPDATA").unwrap_or_default());
    recordings::common_sources(&home, &appdata, relive_folder(), |p| p.is_dir()).into_iter()
        .filter(|(_, p)| !sources.iter().any(|s| recordings::norm(s) == recordings::norm(&p.to_string_lossy()))).collect()
}

fn lists() {
    let sources = SOURCES.lock().unwrap().clone();
    let labels: Vec<String> = LABELS.lock().unwrap().iter().map(|l| l.text()).collect();
    let found = found_sources(&sources);
    *FOUND.lock().unwrap() = found.iter().map(|f| f.1.clone()).collect();
    ui::show_recording_lists(window(), &sources, &found.iter().map(|(what, p)| format!("{what} · {}", p.display())).collect::<Vec<_>>(), &labels);
}

/// Fills the page from the saved file, replacing anything typed and not saved.
pub fn fill_page() {
    let s = read_settings();
    FILLING.store(true, Ordering::Relaxed);
    // Until it is first set up, the recording folders found on this PC are filled in, and saved with the rest.
    *SOURCES.lock().unwrap() = if s.sources.is_empty() && s.destination.is_empty() { found_sources(&[]).into_iter().map(|(_, p)| p.to_string_lossy().to_string()).collect() } else { s.sources.clone() };
    *LABELS.lock().unwrap() = s.labels.clone();
    let w = window();
    unsafe {
        Rcheckbox_set_checked(widget_find(w, "rec.enabled"), s.enabled as i32);
        Rcheckbox_set_checked(widget_find(w, "rec.games"), s.pause_for_games as i32);
        for (name, value) in [("rec.dest", &s.destination), ("rec.folders", &s.folders), ("rec.file", &s.file), ("rec.fallback", &s.fallback)] {
            Rtext_input_set_text(widget_find(w, name), cstr(value).as_ptr());
        }
        let chosen = NAMING.iter().position(|(folders, file)| *folders == s.folders && *file == s.file).unwrap_or(NAMING.len());
        Rcombo_box_set_selected(widget_find(w, "rec.naming"), chosen as i32);
        ui::show_recording_custom(w, chosen == NAMING.len());
        Rcombo_box_set_selected(widget_find(w, "rec.after"), s.delete_after.is_some() as i32);
        Rspin_box_set_value(widget_find(w, "rec.days"), s.delete_after.unwrap_or(7) as f64);
        Rcombo_box_set_selected(widget_find(w, "rec.undetected"), (s.undetected == recordings::Undetected::Transfer) as i32);
        Rspin_box_set_value(widget_find(w, "rec.cooldown"), (s.cooldown_secs as f64 / 60.0).round());
        Rspin_box_set_value(widget_find(w, "rec.limit"), s.limit_mbps as f64);
    }
    lists();
    preview();
    ui::show_recording_days(w, s.delete_after.is_some());
    *BASELINE.lock().unwrap() = Some(form());
    FILLING.store(false, Ordering::Relaxed);
}

/// Where a recording would go with what is typed now.
fn preview() {
    let f = form();
    let root = if f.destination.trim().is_empty() { r"\\NAS\Gameplay".to_string() } else { f.destination.trim().trim_end_matches(['\\', '/']).to_string() };
    let shown = |known: bool| format!("{root}\\{}", recordings::relative_name(&f, &Meta::example(&pc_name()), known, "mp4").display());
    let check = [&f.folders, &f.file, &f.fallback].iter().find_map(|t| recordings::check_template(t).err());
    match check {
        Some(e) => ui::show_recording_preview(window(), &format!("This template {e}."), ""),
        None => ui::show_recording_preview(window(), &format!("A Ranked match of The Finals on Monaco: {}", shown(true)), &format!("A recording whose game isn't known: {}", shown(false))),
    }
}

fn commit(f: Settings) {
    match save_settings(&f) {
        Ok(()) => {
            let status = match f.delete_after {
                None => "Saved. Original videos stay on this PC.".into(),
                Some(0) => "Saved. Local originals will be deleted after verification.".into(),
                Some(1) => "Saved. Local originals will be deleted one day after archiving.".into(),
                Some(days) => format!("Saved. Local originals will be deleted {days} days after archiving."),
            };
            *BASELINE.lock().unwrap() = Some(f);
            message(&status);
        }
        Err(e) => message(&e),
    }
}

fn save() {
    unsafe extern "C" fn confirmed(_: Rid, accepted: i32, _: *mut std::ffi::c_void) {
        let Some(f) = CONFIRMING.lock().unwrap().take() else { return };
        if accepted == 1 { commit(f) } else { message("Cancelled. The deletion rule has not changed.") }
    }
    let saved = read_settings();
    let f = Settings { enabled: saved.enabled, ..form() };
    if let Err(e) = f.check() { message(&e); return }
    if let Some(days) = f.earlier_deletion(&saved) {
        *CONFIRMING.lock().unwrap() = Some(f);
        if crate::win::visible().is_some() {
            let when = match days { 0 => "immediately after verification".into(), 1 => "one day after archiving".into(), n => format!("{n} days after archiving") };
            let yes = crate::win::confirm(&format!("Delete original videos from this PC {when}?\n\nThis includes previously archived videos. Those already due may be deleted as soon as the archive runs. The verified copy stays on the network share."));
            unsafe { confirmed(window(), yes as i32, std::ptr::null_mut()) }
        } else { ui::confirm_retention(window(), days, Some(confirmed)); }
    } else { commit(f) }
}

/// Pause immediately, even with invalid edits in the form. Never apply pending retention rules.
fn switch() {
    if FILLING.load(Ordering::Relaxed) { return }
    let toggle = widget_find(window(), "rec.enabled");
    let enabled = unsafe { Rcheckbox_is_checked(toggle) != 0 };
    let saved = read_settings();
    let result = if enabled && draft() {
        Err("Save or discard your archive changes before turning it on.".to_string())
    } else {
        save_settings(&Settings { enabled, ..saved })
    };
    match result {
        Ok(()) if enabled => message("Video archive is on. It checks for recordings within a minute."),
        Ok(()) => message("Video archive is off. Transfers will resume when you turn it on."),
        Err(e) => {
            FILLING.store(true, Ordering::Relaxed);
            unsafe { Rcheckbox_set_checked(toggle, (!enabled) as i32) }
            FILLING.store(false, Ordering::Relaxed);
            message(&e)
        }
    }
}

/// Shows the template fields for Custom, starting from the choice made before, and the preview.
fn naming_chosen() {
    if FILLING.load(Ordering::Relaxed) { return }
    let i = usize::try_from(combo("rec.naming")).unwrap_or(0);
    if let Some((folders, file)) = NAMING.get(i) {
        FILLING.store(true, Ordering::Relaxed);
        for (name, value) in [("rec.folders", folders), ("rec.file", file)] { unsafe { Rtext_input_set_text(widget_find(window(), name), cstr(value).as_ptr()) } }
        FILLING.store(false, Ordering::Relaxed);
    }
    ui::show_recording_custom(window(), i >= NAMING.len());
    preview();
}

fn pick_folder(title: &str) -> Option<String> {
    let title = cstr(title);
    let desc = RFileDialogDesc { parent: window(), title: title.as_ptr(), directory: std::ptr::null(), file_name: std::ptr::null(), filters: std::ptr::null(),
        filter_count: 0, default_extension: std::ptr::null(), flags: 0 };
    let ptr = unsafe { Rfile_dialog_select_folder(&desc) };
    if ptr.is_null() { return None }
    let path = unsafe { std::ffi::CStr::from_ptr(ptr) }.to_string_lossy().replace('/', "\\");
    (!path.is_empty()).then_some(path)
}

fn add_source(path: String) {
    let path = path.trim().trim_matches('"').trim_end_matches('\\').to_string();
    if path.is_empty() { message("Choose the folder your recordings are saved in."); return }
    let mut list = SOURCES.lock().unwrap().clone();
    if list.iter().any(|s| recordings::norm(s) == recordings::norm(&path)) { message("That folder is already in the list."); return }
    if list.len() >= recordings::SOURCES { message("At most 20 folders can be added."); return }
    list.push(path.clone());
    if let Err(e) = (Settings { enabled: false, sources: list.clone(), ..form() }).check() { message(&e); return }
    if !Path::new(&path).is_dir() { message(&format!("{path} isn't a folder on this PC.")); return }
    *SOURCES.lock().unwrap() = list;
    lists();
    message("Added. Choose Save to use it.");
}

fn remove_source() {
    let i = unsafe { Rlist_view_get_selected(widget_find(window(), "rec.sources")) };
    let mut list = SOURCES.lock().unwrap();
    let Some(i) = usize::try_from(i).ok().filter(|i| *i < list.len()) else { drop(list); message("Choose a folder in the list first."); return };
    list.remove(i);
    drop(list);
    lists();
    message("Removed. Choose Save to stop looking in it. Recordings already archived stay on the share.");
}

fn add_label() {
    let kind = if combo("rec.label.kind") == 1 { LabelKind::Version } else { LabelKind::Season };
    match recordings::Label::new(&text("rec.label.game"), kind, &text("rec.label.from"), &text("rec.label.name")) {
        Ok(l) => {
            let mut labels = LABELS.lock().unwrap();
            if labels.len() >= recordings::LABELS { drop(labels); message("At most 100 can be entered."); return }
            labels.retain(|o| !(o.kind == l.kind && o.game.eq_ignore_ascii_case(&l.game) && o.from == l.from));
            labels.push(l);
            labels.sort_by(|a, b| (a.game.to_lowercase(), a.from.clone()).cmp(&(b.game.to_lowercase(), b.from.clone())));
            drop(labels);
            for name in ["rec.label.from", "rec.label.name"] { unsafe { Rtext_input_set_text(widget_find(window(), name), c"".as_ptr()) } }
            lists();
            message("Added. Choose Save to use it.");
        }
        Err(e) => message(&e),
    }
}

fn remove_label() {
    let i = unsafe { Rlist_view_get_selected(widget_find(window(), "rec.labels")) };
    let mut labels = LABELS.lock().unwrap();
    let Some(i) = usize::try_from(i).ok().filter(|i| *i < labels.len()) else { drop(labels); message("Choose one in the list first."); return };
    labels.remove(i);
    drop(labels);
    lists();
    message("Removed. Choose Save to use the list as it is now.");
}

fn test_share() {
    let mut test = TEST.lock().unwrap();
    if test.is_some() { return }
    let dest = text("rec.dest").trim().to_string();
    if let Err(e) = (Settings { enabled: false, sources: vec![], destination: dest.clone(), ..Default::default() }).check() { message(&e); return }
    if dest.is_empty() { message("Enter the network share first, such as \\\\NAS\\Gameplay."); return }
    let (tx, rx) = std::sync::mpsc::channel();
    *test = Some(rx);
    unsafe { Rwidget_set_enabled(widget_find(window(), "rec.test"), R_FALSE) }
    message(&format!("Testing {dest}…"));
    std::thread::spawn(move || {
        let _ = tx.send(match user::run(|| recordings::test_share(&dest)) {
            Ok(Ok(())) => format!("{dest} works: PlayScope can write to it and read back what it wrote."),
            Ok(Err(e)) | Err(e) => e,
        });
    });
}

fn open_share() {
    let dest = read_settings().destination;
    if dest.trim().is_empty() { message("Enter and save a network share first."); return }
    if let Some(explorer) = crate::system::windows_file("explorer.exe") {
        let _ = std::process::Command::new(explorer).arg(dest.trim()).spawn();
    }
}

pub fn bind_actions() {
    action_bind("rec.enabled", |_, _| switch());
    action_bind("rec.discard", |_, _| { fill_page(); message("Archive changes discarded.") });
    action_bind("rec.save", |_, _| save());
    action_bind("rec.test", |_, _| test_share());
    action_bind("rec.preview", |_, _| if !FILLING.load(Ordering::Relaxed) { preview() });
    action_bind("rec.naming", |_, _| naming_chosen());
    action_bind("rec.source.browse", |_, _| if let Some(p) = pick_folder("Folder your recordings are saved in") { add_source(p) });
    action_bind("rec.source.remove", |_, _| remove_source());
    action_bind("rec.found.add", |_, _| {
        let i = combo("rec.found");
        let found = FOUND.lock().unwrap().clone();
        if let Some(p) = usize::try_from(i).ok().and_then(|i| found.get(i)) { add_source(p.to_string_lossy().to_string()) }
    });
    action_bind("rec.dest.browse", |_, _| if let Some(p) = pick_folder("Network share to archive recordings to") {
        unsafe { Rtext_input_set_text(widget_find(window(), "rec.dest"), cstr(&p).as_ptr()) }
        preview();
    });
    action_bind("rec.after", |_, _| ui::show_recording_days(window(), combo("rec.after") == 1));
    action_bind("rec.label.add", |_, _| add_label());
    action_bind("rec.label.remove", |_, _| remove_label());
    action_bind("rec.retry", |_, _| { RETRY.store(true, Ordering::Relaxed); message("Trying them again.") });
    action_bind("rec.open", |_, _| open_share());
}

/// Each frame: the share test's answer, and what the worker is doing.
pub fn poll(main: &mut ui::Main) {
    if main.page() == ui::Page::Recordings {
        unsafe { ui::show(widget_find(window(), "rec.draft"), draft()) }
    }
    let mut test = TEST.lock().unwrap();
    if let Some(rx) = test.as_ref() {
        let answer = match rx.try_recv() {
            Ok(m) => Some(m),
            Err(std::sync::mpsc::TryRecvError::Disconnected) => Some("The test stopped. Try again.".into()),
            Err(std::sync::mpsc::TryRecvError::Empty) => None,
        };
        if let Some(m) = answer {
            message(&m);
            unsafe { Rwidget_set_enabled(widget_find(window(), "rec.test"), R_TRUE) }
            *test = None;
        }
    }
    drop(test);
    if let Some(view) = STATE.lock().unwrap().clone() { main.update_recordings(view) }
}
