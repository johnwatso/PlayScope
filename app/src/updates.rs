// Updates through WinSparkle, the Windows counterpart of Sparkle. It reads the feed published with each release,
// checks the installer's signature against PUBLIC_KEY, and runs it. WinSparkle.dll comes with the installer; without
// it (the ZIP download) this does nothing.
// WinSparkle's own timer is off, because its window could appear over a game: main() asks when nothing is being played.
use std::ffi::{c_char, c_int, CString};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32};

const FEED: &str = "https://github.com/johnwatso/PlayScope/releases/latest/download/appcast.xml";
/// The private half signs releases: GitHub secret UPDATE_SIGNING_KEY. Changing this strands every installed copy.
const PUBLIC_KEY: &str = "AZ/Jsojsmi0xft13+x4pqOw2tJ+iOSRIXjLfMi8w3Dg=";

/// A game is running, so don't close for an update.
pub static PLAYING: AtomicBool = AtomicBool::new(false);
/// WinSparkle has started the installer and wants PlayScope to close.
pub static QUIT: AtomicBool = AtomicBool::new(false);

type Run = unsafe extern "C" fn();
pub struct Updater { check: Run, check_quietly: Run, cleanup: Run }

unsafe extern "C" fn can_shut_down() -> c_int { !PLAYING.load(Ordering::Relaxed) as c_int }
unsafe extern "C" fn shut_down() { QUIT.store(true, Ordering::Relaxed) }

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
            let init = get!("win_sparkle_init", Run);
            let updater = Updater {
                check: get!("win_sparkle_check_update_with_ui", Run),
                check_quietly: get!("win_sparkle_check_update_without_ui", Run),
                cleanup: get!("win_sparkle_cleanup", Run),
            };
            if set_key(CString::new(PUBLIC_KEY).ok()?.as_ptr()) != 1 { return None } // never update unsigned
            set_feed(CString::new(FEED).ok()?.as_ptr());
            set_details(wide("PlayScope").as_ptr(), wide("PlayScope").as_ptr(), wide(env!("CARGO_PKG_VERSION")).as_ptr());
            on_can_shut_down(can_shut_down);
            on_shut_down(shut_down);
            set_automatic(0);
            init();
            Some(updater)
        }
    }
    /// Says so if there is nothing new.
    pub fn check(&self) { unsafe { (self.check)() } }
    /// Only appears if there is an update the user hasn't skipped.
    pub fn check_quietly(&self) { unsafe { (self.check_quietly)() } }
}

impl Drop for Updater {
    fn drop(&mut self) { unsafe { (self.cleanup)() } }
}
