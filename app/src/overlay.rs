//! The optional in-game overlay: a small black pill with CPU, GPU and FPS at the top of the screen.
//! It is an ordinary window of PlayScope's own that sits on top. Nothing is injected into the game or drawn by it,
//! clicks go through it, and it never takes the keyboard. Its shortcut is one Windows passes on, not a keyboard hook. It can't show over exclusive full screen.
//! Pure logic tests run on any OS: rustc --edition 2021 --test app/src/overlay.rs -o /tmp/overlay && /tmp/overlay

/// The latest second. None is a reading this PC doesn't have.
#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub struct Readings {
    pub cpu_temp: Option<f64>,
    pub cpu_watts: Option<f64>,
    pub gpu_temp: Option<f64>,
    pub gpu_watts: Option<f64>,
    pub fps: Option<f64>,
    pub ping_ms: Option<f64>,
    pub loss_pct: Option<f64>,
}

impl Readings {
    /// PresentMon and the sensors start again when a match starts or ends. Until they answer, what was there stays.
    pub fn carry(self, before: Readings, seconds: u64) -> Readings {
        if seconds >= 15 { return self }
        Readings { cpu_temp: self.cpu_temp.or(before.cpu_temp), cpu_watts: self.cpu_watts.or(before.cpu_watts),
            gpu_temp: self.gpu_temp.or(before.gpu_temp), gpu_watts: self.gpu_watts.or(before.gpu_watts),
            fps: self.fps.or(before.fps.filter(|_| seconds < 4)),
            ping_ms: self.ping_ms.or(before.ping_ms), loss_pct: self.loss_pct.or(before.loss_pct) }
    }
}

/// Where on the monitor the overlay pill sits.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Position { #[default] TopCenter, TopLeft, TopRight, BottomLeft, BottomRight }

impl Position {
    pub const ALL: [Position; 5] = [Position::TopCenter, Position::TopLeft, Position::TopRight, Position::BottomLeft, Position::BottomRight];
    pub fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "top-left" => Self::TopLeft, "top-right" => Self::TopRight,
            "bottom-left" => Self::BottomLeft, "bottom-right" => Self::BottomRight,
            _ => Self::TopCenter,
        }
    }
    pub fn name(self) -> &'static str {
        match self { Self::TopCenter => "top-center", Self::TopLeft => "top-left", Self::TopRight => "top-right", Self::BottomLeft => "bottom-left", Self::BottomRight => "bottom-right" }
    }
    pub fn from_u8(v: u8) -> Self { Self::ALL.get(v as usize).copied().unwrap_or_default() }
    pub fn index(self) -> usize { Self::ALL.iter().position(|p| *p == self).unwrap_or(0) }
    pub fn place(self, (left, top, right, bottom): (i32, i32, i32, i32), w: i32, h: i32, size: i32) -> (i32, i32) {
        let margin = size * 2 / 3;
        match self {
            Self::TopCenter => (left + (right - left - w) / 2, top + margin),
            Self::TopLeft => (left + margin, top + margin),
            Self::TopRight => (right - w - margin, top + margin),
            Self::BottomLeft => (left + margin, bottom - h - margin),
            Self::BottomRight => (right - w - margin, bottom - h - margin),
        }
    }
}

/// Shown while Settings is open, to see where it goes and how it looks.
pub const EXAMPLE: Readings = Readings { cpu_temp: Some(70.0), cpu_watts: Some(69.0), gpu_temp: Some(66.0), gpu_watts: Some(306.0), fps: Some(187.0), ping_ms: Some(24.0), loss_pct: None };

type Rgb = (u8, u8, u8);
const CPU: Rgb = (0x6E, 0xA8, 0xFF);
const GPU: Rgb = (0xB4, 0xB8, 0xC0);
const FPS: Rgb = (0x5F, 0xE3, 0xA1);
const NET: Rgb = (0x3C, 0xBF, 0xA3);
const LOSS: Rgb = (0xE9, 0xA9, 0x4B);
const WHITE: Rgb = (0xFF, 0xFF, 0xFF);

#[derive(Clone, PartialEq, Debug)]
struct Item {
    text: String,
    unit: &'static str,
    color: Rgb,
    /// Room is kept for this, so the pill doesn't change width as numbers do.
    room: &'static str,
}

/// What the pill says, left to right. A part with no readings is left out, but FPS always shows.
fn items(r: &Readings) -> Vec<Item> {
    let label = |text: &str, color| Item { text: text.into(), unit: "", color, room: "" };
    let value = |v: f64, unit, room| Item { text: format!("{v:.0}"), unit, color: WHITE, room };
    let mut out = Vec::new();
    for (name, color, temp, watts) in [("CPU", CPU, r.cpu_temp, r.cpu_watts), ("GPU", GPU, r.gpu_temp, r.gpu_watts)] {
        if temp.is_none() && watts.is_none() { continue }
        out.push(label(name, color));
        out.extend(temp.map(|t| value(t, "°C", "00")));
        out.extend(watts.map(|w| value(w, "W", "000")));
    }
    out.push(label("FPS", FPS));
    out.push(r.fps.map_or(Item { text: "–".into(), unit: "", color: WHITE, room: "000" }, |f| value(f, "", "000")));
    if let Some(ms) = r.ping_ms {
        out.push(label("PING", NET));
        out.push(value(ms, "ms", "000"));
    }
    if let Some(loss) = r.loss_pct.filter(|&v| v >= 0.1) {
        out.push(label("LOSS", LOSS));
        out.push(Item { text: format!("{loss:.1}"), unit: "%", color: WHITE, room: "0.0" });
    }
    out
}

/// 17 pixels on a 1080p screen, and the same share of taller ones.
fn text_size(screen_height: i32) -> i32 { (screen_height * 17 / 1080).max(13) }

/// How much of the pixel at x, y is inside a w by h pill, 0 to 1.
fn inside(x: i32, y: i32, w: i32, h: i32) -> f32 {
    let r = h as f32 / 2.0;
    let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
    let (dx, dy) = (px - px.clamp(r, (w as f32 - r).max(r)), py - r);
    (r - (dx * dx + dy * dy).sqrt() + 0.5).clamp(0.0, 1.0)
}

const BACKGROUND: f32 = 0.9;

/// Text drawn on black (0x00RRGGBB) to the see-through pixels Windows wants: premultiplied 0xAARRGGBB.
fn blend(pixel: u32, inside: f32) -> u32 {
    let channel = |shift: u32| (pixel >> shift & 255) as f32;
    let text = channel(16).max(channel(8)).max(channel(0)) / 255.0;
    let alpha = BACKGROUND + (1.0 - BACKGROUND) * text;
    let c = |v: f32| (v * inside).round() as u32;
    c(alpha * 255.0) << 24 | c(channel(16)) << 16 | c(channel(8)) << 8 | c(channel(0))
}

#[cfg(windows)]
pub use window::{front_process, hotkey_is_free, Overlay, PRESSED};

#[cfg(windows)]
mod window {
    use super::*;
    use std::ptr::{null, null_mut};
    use std::sync::atomic::{AtomicBool, Ordering};
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM};
    use windows_sys::Win32::Graphics::Gdi::*;
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, UnregisterHotKey, MOD_NOREPEAT};
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain([0]).collect() }

    /// The shortcut was pressed.
    pub static PRESSED: AtomicBool = AtomicBool::new(false);

    /// Windows sends the shortcut here. No keyboard hook, so no other key is ever seen.
    unsafe extern "system" fn on_message(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        if message == WM_HOTKEY {
            PRESSED.store(true, Ordering::Relaxed);
            raven::Rwake_up();
            return 0
        }
        DefWindowProcW(window, message, w, l)
    }

    unsafe fn owner(window: HWND) -> u32 {
        let mut pid = 0;
        if !window.is_null() { GetWindowThreadProcessId(window, &mut pid); }
        pid
    }

    /// The process whose window is in front, or 0.
    pub fn front_process() -> u32 { unsafe { owner(GetForegroundWindow()) } }

    /// False if another program has this shortcut. PlayScope's own counts as another's.
    pub fn hotkey_is_free((modifiers, key): (u32, u32)) -> bool {
        unsafe { RegisterHotKey(null_mut(), 2, modifiers, key) != 0 && { UnregisterHotKey(null_mut(), 2); true } }
    }

    /// Belongs to the thread that made it, whose message loop must keep running.
    pub struct Overlay { window: HWND, game: HWND, hotkey: Option<(u32, u32)>, position: Position, shown: Option<(Readings, (i32, i32, i32, i32), Position)> }

    impl Overlay {
        pub fn new() -> Self { Overlay { window: null_mut(), game: null_mut(), hotkey: None, position: Position::default(), shown: None } }

        pub fn set_position(&mut self, pos: Position) { self.position = pos; }

        /// Over the game while its window is in front, or while what is in front is on another screen. False if it is neither.
        /// The game's process isn't opened, only asked who owns the window.
        pub fn show_over_game(&mut self, pid: u32, readings: Readings) -> bool {
            unsafe {
                let front = GetForegroundWindow();
                if pid == 0 || front.is_null() { return false }
                if owner(front) == pid { self.game = front }
                let on = |window| MonitorFromWindow(window, MONITOR_DEFAULTTOPRIMARY);
                let visible = owner(self.game) == pid && IsWindowVisible(self.game) != 0 && IsIconic(self.game) == 0
                    && (front == self.game || on(front) != on(self.game));
                if visible { self.show(self.game, readings) }
                visible
            }
        }

        /// Asks Windows for the shortcut, or gives it back. False if another program has it.
        pub fn set_hotkey(&mut self, wanted: Option<(u32, u32)>) -> bool {
            if wanted == self.hotkey { return true }
            unsafe {
                if self.window.is_null() && !self.create() { return false }
                if self.hotkey.take().is_some() { UnregisterHotKey(self.window, 1); }
                let Some((modifiers, key)) = wanted else { return true };
                let ok = RegisterHotKey(self.window, 1, modifiers | MOD_NOREPEAT, key) != 0;
                if ok { self.hotkey = wanted }
                ok
            }
        }

        /// On the screen being used, with made-up numbers.
        pub fn show_example(&mut self) { unsafe { self.show(GetForegroundWindow(), EXAMPLE) } }

        pub fn hide(&mut self) {
            if self.shown.take().is_some() { unsafe { ShowWindow(self.window, SW_HIDE); } }
        }

        unsafe fn show(&mut self, over: HWND, readings: Readings) {
            let mut info: MONITORINFO = std::mem::zeroed();
            info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
            if GetMonitorInfoW(MonitorFromWindow(over, MONITOR_DEFAULTTOPRIMARY), &mut info) == 0 { return }
            let m = info.rcMonitor;
            let now = (readings, (m.left, m.top, m.right, m.bottom), self.position);
            if self.shown == Some(now) { return }
            if self.window.is_null() && !self.create() { return }
            if !self.draw(&items(&readings), now.1) { return }
            // Asked for again each time, because a game can put itself on top as well.
            SetWindowPos(self.window, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
            self.shown = Some(now);
        }

        unsafe fn create(&mut self) -> bool {
            let (class, title) = (wide("PlayScopeOverlay"), wide("PlayScope overlay"));
            let mut c: WNDCLASSW = std::mem::zeroed();
            c.lpfnWndProc = Some(on_message);
            c.hInstance = GetModuleHandleW(null());
            c.lpszClassName = class.as_ptr();
            RegisterClassW(&c); // fails harmlessly if it is already there
            self.window = CreateWindowExW(WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                class.as_ptr(), title.as_ptr(), WS_POPUP, 0, 0, 1, 1, null_mut(), null_mut(), c.hInstance, null());
            !self.window.is_null()
        }

        unsafe fn draw(&self, items: &[Item], (left, top, right, bottom): (i32, i32, i32, i32)) -> bool {
            let size = text_size(bottom - top);
            paint(items, size, |dc, w, h, _| {
                let (x, y) = self.position.place((left, top, right, bottom), w, h, size);
                let at = POINT { x, y };
                let how = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
                UpdateLayeredWindow(self.window, null_mut(), &at, &SIZE { cx: w, cy: h }, dc, &POINT { x: 0, y: 0 }, 0, &how, ULW_ALPHA) != 0
            }).unwrap_or(false)
        }
    }

    /// Paints the pill, then hands over the finished picture, its width and height, and its pixels.
    pub(super) unsafe fn paint<T>(items: &[Item], size: i32, done: impl FnOnce(HDC, i32, i32, &[u32]) -> T) -> Option<T> {
        let dc = CreateCompatibleDC(null_mut());
        if dc.is_null() { return None }
        let face = wide("Segoe UI Semibold");
        // Greyscale smoothing: ClearType's coloured edges need to know what is behind the text.
        let font = |px: i32| CreateFontW(-px, 0, 0, 0, FW_SEMIBOLD as _, 0, 0, 0, DEFAULT_CHARSET as _, 0, 0, ANTIALIASED_QUALITY as _, 0, face.as_ptr());
        let (big, small) = (font(size), font((size * 2 / 3).max(10)));
        let old_font = SelectObject(dc, big);
        let width = |font: HGDIOBJ, s: &str| {
            let text: Vec<u16> = s.encode_utf16().collect();
            let mut extent = SIZE { cx: 0, cy: 0 };
            SelectObject(dc, font);
            GetTextExtentPoint32W(dc, text.as_ptr(), text.len() as i32, &mut extent);
            extent.cx
        };
        let (pad, gap, h) = (size, size * 5 / 9, size * 2);
        // (item, where its text starts, where its unit starts)
        let mut x = pad;
        let mut placed = Vec::new();
        for item in items {
            let text = width(big, &item.text);
            placed.push((item, x, x + text + 1));
            x += text.max(width(big, item.room)) + if item.unit.is_empty() { 0 } else { 1 + width(small, item.unit) } + gap;
        }
        let w = x - gap + pad;

        let mut header: BITMAPINFO = std::mem::zeroed();
        header.bmiHeader = BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h,
            biPlanes: 1, biBitCount: 32, biCompression: BI_RGB, ..std::mem::zeroed() };
        let mut bits = null_mut();
        let bitmap = CreateDIBSection(dc, &header, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        let mut result = None;
        if !bitmap.is_null() {
            let old_bitmap = SelectObject(dc, bitmap);
            SetBkMode(dc, TRANSPARENT as _);
            SetTextAlign(dc, TA_LEFT | TA_BASELINE);
            let baseline = h / 2 + size * 35 / 100; // capitals and digits are about 0.7 of the size
            let write = |font: HGDIOBJ, x: i32, s: &str, (r, g, b): Rgb| {
                let text: Vec<u16> = s.encode_utf16().collect();
                SelectObject(dc, font);
                SetTextColor(dc, r as u32 | (g as u32) << 8 | (b as u32) << 16);
                TextOutW(dc, x, baseline, text.as_ptr(), text.len() as i32);
            };
            for (item, x, unit) in placed {
                write(big, x, &item.text, item.color);
                if !item.unit.is_empty() { write(small, unit, item.unit, item.color) }
            }
            GdiFlush();
            let pixels = std::slice::from_raw_parts_mut(bits as *mut u32, (w * h) as usize);
            for (i, p) in pixels.iter_mut().enumerate() { *p = blend(*p, inside(i as i32 % w, i as i32 / w, w, h)) }
            result = Some(done(dc, w, h, pixels));
            SelectObject(dc, old_bitmap);
            DeleteObject(bitmap);
        }
        SelectObject(dc, old_font);
        DeleteObject(big);
        DeleteObject(small);
        DeleteDC(dc);
        result
    }

    impl Drop for Overlay {
        fn drop(&mut self) { if !self.window.is_null() { unsafe { DestroyWindow(self.window); } } }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn text(r: &Readings) -> String { items(r).iter().map(|i| format!("{}{}", i.text, i.unit)).collect::<Vec<_>>().join(" ") }
    #[test]
    fn says_what_this_pc_can_measure() {
        assert_eq!(text(&EXAMPLE), "CPU 70°C 69W GPU 66°C 306W FPS 187 PING 24ms");
        // Without the CPU sensor driver there is nothing to say about the CPU.
        assert_eq!(text(&Readings { cpu_temp: None, cpu_watts: None, ping_ms: None, ..EXAMPLE }), "GPU 66°C 306W FPS 187");
        assert_eq!(text(&Readings { gpu_watts: None, fps: Some(99.6), loss_pct: Some(1.2), ..EXAMPLE }), "CPU 70°C 69W GPU 66°C FPS 100 PING 24ms LOSS 1.2%");
        assert_eq!(text(&Readings::default()), "FPS –");
    }
    #[test]
    fn places_pill_in_each_position() {
        let mon = (0, 0, 1920, 1080);
        assert_eq!(Position::TopCenter.place(mon, 200, 34, 18), (860, 12));
        assert_eq!(Position::TopLeft.place(mon, 200, 34, 18), (12, 12));
        assert_eq!(Position::TopRight.place(mon, 200, 34, 18), (1708, 12));
        assert_eq!(Position::BottomLeft.place(mon, 200, 34, 18), (12, 1034));
        assert_eq!(Position::BottomRight.place(mon, 200, 34, 18), (1708, 1034));
        assert_eq!(Position::parse("bottom-right"), Position::BottomRight);
        assert_eq!(Position::parse("unknown"), Position::TopCenter);
    }
    #[test]
    fn keeps_the_numbers_while_a_match_starts() {
        let new = Readings { fps: None, gpu_temp: Some(50.0), ..Default::default() };
        assert_eq!(new.carry(EXAMPLE, 1), Readings { gpu_temp: Some(50.0), ..EXAMPLE });
        assert_eq!(new.carry(EXAMPLE, 5), Readings { gpu_temp: Some(50.0), fps: None, ..EXAMPLE }); // FPS gets old quickly
        assert_eq!(new.carry(EXAMPLE, 15), new);
    }
    #[test]
    fn grows_with_the_screen() {
        assert_eq!((text_size(1080), text_size(1440), text_size(2160), text_size(600)), (17, 22, 34, 13));
    }
    #[test]
    fn pill_has_round_ends_and_a_readable_background() {
        assert_eq!((inside(0, 0, 200, 34), inside(199, 33, 200, 34)), (0.0, 0.0));
        assert_eq!((inside(100, 0, 200, 34), inside(100, 17, 200, 34)), (1.0, 1.0));
        assert_eq!(blend(0xFFFFFF, 1.0), 0xFFFFFFFF);
        assert_eq!(blend(0, 1.0), 230 << 24);
        assert_eq!(blend(0xFFFFFF, 0.0), 0);
        // Premultiplied colours can never be stronger than their alpha.
        for p in [0x6EA8FF, 0x102030, 0x5FE3A1] { for i in [0.2, 0.5, 1.0] {
            let b = blend(p, i);
            assert!([16, 8, 0].iter().all(|s| (b >> s & 255) <= b >> 24));
        } }
    }
}
