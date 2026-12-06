// Updates through WinSparkle, the Windows counterpart of Sparkle. It reads the feed published with each release,
// checks the installer's signature against PUBLIC_KEY, and runs it. WinSparkle.dll comes with the installer; without
// it (the ZIP download) this does nothing.
// Updates install without asking. WinSparkle always shows a window when it checks, so look_for_update() reads the feed
// first. Automatic installation waits for games to close; a manual check can install while a game stays open.
use std::ffi::{c_char, c_int, CString};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32};

const FEED: &str = "https://github.com/johnwatso/PlayScope/releases/latest/download/appcast.xml";
/// The private half signs releases: GitHub secret UPDATE_SIGNING_KEY. Changing this strands every installed copy.
const PUBLIC_KEY: &str = "AZ/Jsojsmi0xft13+x4pqOw2tJ+iOSRIXjLfMi8w3Dg=";

/// A game is running, so automatic installation must wait.
pub static PLAYING: AtomicBool = AtomicBool::new(false);
static MANUAL: AtomicBool = AtomicBool::new(false);
/// look_for_update() found a later version.
pub static FOUND: AtomicBool = AtomicBool::new(false);
/// WinSparkle has started the installer and wants PlayScope to close.
pub static QUIT: AtomicBool = AtomicBool::new(false);

type Run = unsafe extern "C" fn();
pub struct Updater { check: Run, install: Run, cleanup: Run }

unsafe extern "C" fn can_shut_down() -> c_int {
    (crate::version::may_close_for_update(PLAYING.load(Ordering::Relaxed), MANUAL.load(Ordering::Relaxed)) && crate::prepare_update()) as c_int
}
unsafe extern "C" fn shut_down() { QUIT.store(true, Ordering::Relaxed) }
unsafe extern "C" fn update_error() { MANUAL.store(false, Ordering::Relaxed); crate::cancel_prepared_update() }
unsafe extern "C" fn update_dismissed() {
    if !crate::update_prepared() { MANUAL.store(false, Ordering::Relaxed) }
}

impl Updater {
    pub fn start(dir: &Path) -> Option<Updater> {
        let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
        unsafe {
            let dll = LoadLibraryExW(wide(dir.join("WinSparkle.dll").to_str()?).as_ptr(), std::ptr::null_mut(), LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32);
            if dll.is_null() { return None }
            // Each type below is copied from winsparkle.h.
            macro_rules! get { ($name:literal, $t:ty) => { std::mem::transmute::<unsafe extern "system" fn() -> isize, $t>(GetProcAddress(dll, concat!($name, "\0").as_ptr())?) } }
            let set_feed = get!("win_sparkle_set_appcast_url", unsafe extern "C" fn(*const c_char));
            let set_key = get!("win_sparkle_set_eddsa_public_key", unsafe extern "C" fn(*const c_char) -> c_int);
            let set_details = get!("win_sparkle_set_app_details", unsafe extern "C" fn(*const u16, *const u16, *const u16));
            let set_automatic = get!("win_sparkle_set_automatic_check_for_updates", unsafe extern "C" fn(c_int));
            let on_can_shut_down = get!("win_sparkle_set_can_shutdown_callback", unsafe extern "C" fn(unsafe extern "C" fn() -> c_int));
            let on_shut_down = get!("win_sparkle_set_shutdown_request_callback", unsafe extern "C" fn(Run));
            let on_error = get!("win_sparkle_set_error_callback", unsafe extern "C" fn(Run));
            let on_dismissed = get!("win_sparkle_set_update_dismissed_callback", unsafe extern "C" fn(Run));
            let on_cancelled = get!("win_sparkle_set_update_cancelled_callback", unsafe extern "C" fn(Run));
            let init = get!("win_sparkle_init", Run);
            let updater = Updater {
                check: get!("win_sparkle_check_update_with_ui", Run),
                install: get!("win_sparkle_check_update_with_ui_and_install", Run),
                cleanup: get!("win_sparkle_cleanup", Run),
            };
            if set_key(CString::new(PUBLIC_KEY).ok()?.as_ptr()) != 1 { return None } // never update unsigned
            set_feed(CString::new(FEED).ok()?.as_ptr());
            set_details(wide("PlayScope").as_ptr(), wide("PlayScope").as_ptr(), wide(env!("CARGO_PKG_VERSION")).as_ptr());
            on_can_shut_down(can_shut_down);
            on_shut_down(shut_down);
            on_error(update_error);
            on_dismissed(update_dismissed);
            on_cancelled(update_error);
            set_automatic(0);
            init();
            Some(updater)
        }
    }
    /// Says so if there is nothing new.
    pub fn check(&self) { MANUAL.store(true, Ordering::Relaxed); unsafe { (self.check)() } }
    pub fn manual_active(&self) -> bool { MANUAL.load(Ordering::Relaxed) }
    /// Downloads the update, checks its signature and runs it, showing only progress.
    pub fn install(&self) { MANUAL.store(false, Ordering::Relaxed); unsafe { (self.install)() } }
}

/// Reads the feed in the background and sets FOUND if it offers a later version. Nothing is sent but the request.
pub fn look_for_update() {
    std::thread::spawn(|| {
        use std::os::windows::process::CommandExt;
        let script = format!("$ErrorActionPreference='Stop'; [Net.ServicePointManager]::SecurityProtocol=[Net.SecurityProtocolType]::Tls12; \
            $c=New-Object Net.WebClient; $c.Encoding=[Text.Encoding]::UTF8; [Console]::Out.Write($c.DownloadString('{FEED}'))");
        let output = std::process::Command::new("powershell.exe").args(["-NoProfile", "-NonInteractive", "-Command", &script])
            .creation_flags(0x08004000).stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null()).output();
        if let Ok(output) = output {
            let newer = output.status.success() && crate::version::feed_is_newer(&String::from_utf8_lossy(&output.stdout), env!("CARGO_PKG_VERSION"));
            FOUND.store(newer, Ordering::Relaxed);
        }
    });
}

impl Drop for Updater {
    fn drop(&mut self) { unsafe { (self.cleanup)() } }
}
