//! The window: glass over whatever is behind it, a page that scrolls, the bar and the pill.
//! Windows' compositor moves everything. Parts are only painted again when what they say changes.
//! Sizes here are physical pixels unless they come from views.rs.
use crate::appearance::{system_dark, Accent, Look};
use crate::theme::Theme;
use crate::views::{self, Act, Page, Spot, State, Ui};
use crate::{ui::View, fields};
#[cfg(feature="pictures")] use crate::sample;
use smooth_compose::effect::Effect;
use smooth_compose::glass::{fade, ui_color};
use smooth_compose::parts::{glide, Frame};
use smooth_compose::play::bloom;
use smooth_compose::{Backdrop, Gfx, Glass, GlassStyle, Layer, Shape};
use smooth_motion::Motion;
use smooth_shapes::{rect, Rect};
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;
use windows::core::*;
use windows::System::DispatcherQueueController;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
#[cfg(feature="pictures")]
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::*;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::System::WinRT::*;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::*;
use windows::UI::ViewManagement::UISettings;
use windows_numerics::Vector2;

const SIZE: (i32, i32) = (900, 640);
const MIN_SIZE: (i32, i32) = (720, 540);
const MARGIN: f32 = 16.0;
const TOP: f32 = 14.0;
const WIDEST: f32 = 1100.0;
#[cfg(feature="pictures")]
const SHOT_TIMER: usize = 2;

/// Which part of the window something is in. The one in front comes last.
const PAGE: usize = 0;
const BAR: usize = 1;
const PILL: usize = 2;

pub fn complain(text: &str) { unsafe { MessageBoxW(None, &HSTRING::from(text), w!("PlayScope"), MB_OK | MB_ICONERROR); } }

thread_local! { static APP: RefCell<Option<App>> = const { RefCell::new(None) }; }

/// Nothing if the window isn't there yet, or if Windows calls back while something is being done.
fn with(f: impl FnOnce(&mut App) -> Result<()>) {
    APP.with(|a| {
        if let Ok(mut a) = a.try_borrow_mut() {
            if let Some(a) = a.as_mut() {
                if f(a).is_err() && a.gfx.recover() { let _ = a.arrange(false); }
            }
        }
    })
}

struct System {
    /// Asked for in Windows' settings, and something this graphics card and power plan can do.
    /// Where Windows can't blur, it would show black instead of what is behind.
    transparent: bool,
    motion: Motion,
}

impl System {
    fn read() -> System {
        let (mut on, mut size) = (1u32, 4u32);
        unsafe {
            let _ = RegGetValueW(HKEY_CURRENT_USER, w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"), w!("EnableTransparency"), RRF_RT_REG_DWORD, None, Some(&mut on as *mut u32 as *mut _), Some(&mut size));
            let mut moves = BOOL(1);
            let _ = SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&mut moves as *mut BOOL as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
            let able = CompositionCapabilities::GetForCurrentView().and_then(|c| c.AreEffectsFast()).unwrap_or(true)
                && UISettings::new().and_then(|s| s.AdvancedEffectsEnabled()).unwrap_or(true);
            System { transparent: on != 0 && able, motion: Motion { reduced: !moves.as_bool(), ..Default::default() } }
        }
    }
}

struct App {
    hwnd: HWND,
    gfx: Rc<Gfx>,
    _target: DesktopWindowTarget,
    root: ContainerVisual,
    /// Windows lets this window see what is behind it.
    can_blur: bool,
    system: System,
    scale: f32,
    size: (f32, f32),
    behind: SpriteVisual,
    tint: SpriteVisual,
    viewport: ContainerVisual,
    thumb: Frame,
    drag: Option<f32>,
    scroller: ContainerVisual,
    page: Layer,
    page_height: f32,
    scroll: f32,
    islands: [Glass; 3],
    /// Holds the bar's text and its highlights.
    bar: ContainerVisual,
    bar_text: Layer,
    chosen: Frame,
    pill: Glass,
    folded: Layer,
    open: Layer,
    pill_box: ContainerVisual,
    hover: [Frame; 3],
    ring: [Frame; 3],
    spots: [Vec<Spot>; 3],
    /// Where each part's corner is.
    origin: [(f32, f32); 3],
    state: State,
    pointer: Option<(f32, f32)>,
    over: Option<(usize, usize)>,
    down: Option<(usize, Act)>,
    focus: Option<(usize, Act)>,

    shots: Option<(PathBuf, usize)>,
}

impl App {
    fn new(hwnd: HWND, shots: Option<PathBuf>) -> Result<App> {
        let gfx = Gfx::new()?;
        if !gfx.shared.has_family("Segoe UI Variable Text") { gfx.shared.set_family("Segoe UI") }
        let c = gfx.compositor.clone();
        let target = unsafe { c.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(hwnd, false)? };
        let root = c.CreateContainerVisual()?;
        target.SetRoot(&root)?;
        // Windows 11 rounds the window's corners, except while it fills the screen. Windows 10 can't.
        unsafe { let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &DWMWCP_ROUND as *const _ as *const _, 4); }
        let yes = BOOL(1);
        let can_blur = unsafe { DwmSetWindowAttribute(hwnd, DWMWA_USE_HOSTBACKDROPBRUSH, &yes as *const _ as *const _, 4).is_ok() };
        let theme = Theme::new(Look { dark: system_dark(), accent: Accent::Blue });
        let kids = root.Children()?;
        let (behind, tint, scroller) = (c.CreateSpriteVisual()?, c.CreateSpriteVisual()?, c.CreateContainerVisual()?);
        kids.InsertAtTop(&behind)?;
        kids.InsertAtTop(&tint)?;
        let viewport = c.CreateContainerVisual()?;
        viewport.SetClip(&c.CreateInsetClip()?)?;
        kids.InsertAtTop(&viewport)?;
        viewport.Children()?.InsertAtTop(&scroller)?;
        let thumb = Frame::new(&gfx, (1.0, 1.0), 0.0, theme.muted.alpha(0.45))?;
        kids.InsertAtTop(&thumb.visual)?;
        let frame = |line: f32| Frame::new(&gfx, (1.0, 1.0), line, theme.hover);
        let (hover, ring) = ([frame(0.0)?, frame(0.0)?, frame(0.0)?], [frame(2.0)?, frame(2.0)?, frame(2.0)?]);
        let page = gfx.layer()?;
        for v in [&page.visual.cast::<Visual>()?, &hover[PAGE].visual.cast()?, &ring[PAGE].visual.cast()?] { scroller.Children()?.InsertAtTop(v)? }

        let glass = || -> Result<Glass> { let g = Glass::new(&gfx, (1.0, 1.0))?; g.over()?; kids.InsertAtTop(&g.root)?; g.show()?; Ok(g) };
        let islands = [glass()?, glass()?, glass()?];
        let bar = c.CreateContainerVisual()?;
        kids.InsertAtTop(&bar)?;
        let (bar_text, chosen) = (gfx.layer()?, frame(0.0)?);
        for v in [&chosen.visual.cast::<Visual>()?, &hover[BAR].visual.cast()?, &bar_text.visual.cast()?, &ring[BAR].visual.cast()?] { bar.Children()?.InsertAtTop(v)? }

        let pill = glass()?;
        pill.set_anchor(0.5, 0.0)?;
        let (folded, open, pill_box) = (gfx.layer()?, gfx.layer()?, c.CreateContainerVisual()?);
        for v in [&folded.visual.cast::<Visual>()?, &pill_box.cast()?] { pill.content.Children()?.InsertAtTop(v)? }
        for v in [&open.visual.cast::<Visual>()?, &hover[PILL].visual.cast()?, &ring[PILL].visual.cast()?] { pill_box.Children()?.InsertAtTop(v)? }
        fade(&pill_box, None, 0.0, Duration::ZERO, Duration::ZERO)?;

        let state = State { view: View::default(), form: Default::default(), page: Page::Overview, pill: false, row: None, games: false, filter: 0, theme };
        let mut app = App { hwnd, gfx, _target: target, root, can_blur, system: System::read(), scale: 1.0, size: (0.0, 0.0), behind, tint, viewport, thumb, drag: None, scroller, page, page_height: 0.0, scroll: 0.0,
            islands, bar, bar_text, chosen, pill, folded, open, pill_box, hover, ring, spots: Default::default(), origin: [(0.0, 0.0); 3], state,
            pointer: None, over: None, down: None, focus: None, shots: shots.map(|p| (p, 0)) };
        app.dress()?;
        Ok(app)
    }

    /// The colours, after the theme or a setting of Windows changed.
    fn dress(&mut self) -> Result<()> {
        let live = self.can_blur && self.system.transparent;
        match self.apply_style(live) {
            Err(error) if live => {
                // A driver can advertise backdrop support but reject an effect.
                // Keep the Glass controls and retry only the background without blur.
                self.can_blur = false;
                if self.shots.is_none() {
                    crate::log_line(&format!("Glass blur unavailable, using the solid background: {error:?}"));
                }
                self.apply_style(false)
            }
            result => result,
        }
    }

    fn apply_style(&mut self, live: bool) -> Result<()> {
        let (t, c) = (self.state.theme, self.gfx.compositor.clone());
        if live {
            // Blurring washes colours out.
            let source = CompositionEffectSourceParameter::Create(h!("behind"))?;
            let effect = Effect::saturation(source.cast()?, 1.5);
            let brush = c.CreateEffectFactory(&effect)?.CreateBrush()?;
            brush.SetSourceParameter(h!("behind"), &c.CreateHostBackdropBrush()?)?;
            self.behind.SetBrush(&brush)?;
            self.tint.SetBrush(&c.CreateColorBrushWithColor(ui_color(t.tint))?)?;
        } else {
            // A quiet wash of the selected accent when the desktop can't be sampled.
            let background = c.CreateLinearGradientBrush()?;
            background.SetEndPoint(Vector2 { X: 1.0, Y: 0.85 })?;
            for (position, mix) in [(0.0, 0.09), (0.62, 0.0), (1.0, 0.045)] {
                background.ColorStops()?.Append(&c.CreateColorGradientStopWithOffsetAndColor(position, ui_color(t.solid.mix(t.accent, mix)))?)?;
            }
            self.behind.SetBrush(&background)?;
            self.tint.SetBrush(None::<&CompositionBrush>)?;
        }
        let style = GlassStyle::new(&self.gfx, if live { Backdrop::Live } else { Backdrop::Solid }, self.dpi(), if t.look.dark { 0.75 } else { 0.32 })?;
        let palette = t.glass();
        for g in self.islands.iter().chain([&self.pill]) { g.style(&style, &palette)? }
        for f in &self.hover { f.color(&self.gfx, t.hover)? }
        for f in &self.ring { f.color(&self.gfx, t.accent)? }
        self.chosen.color(&self.gfx, t.button)?;
        self.thumb.color(&self.gfx, t.muted.alpha(0.45))?;
        unsafe {
            let dark = BOOL(t.look.dark as i32);
            let _ = DwmSetWindowAttribute(self.hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark as *const _ as *const _, 4);
            let q = |v: f32| (v * 255.0).round() as u32;
            let caption = q(t.solid.r) | q(t.solid.g) << 8 | q(t.solid.b) << 16;
            let _ = DwmSetWindowAttribute(self.hwnd, DWMWA_CAPTION_COLOR, &caption as *const _ as *const _, 4);
        }
        self.arrange(false)
    }

    fn dpi(&self) -> f32 { unsafe { GetDpiForWindow(self.hwnd).max(96) as f32 / 96.0 } }

    /// Everything in its place, for the size the window has now.
    fn arrange(&mut self, animate: bool) -> Result<()> {
        let mut r = RECT::default();
        unsafe { GetClientRect(self.hwnd, &mut r)? }
        if r.right <= 0 || r.bottom <= 0 { return Ok(()) }
        self.scale = self.dpi();
        self.size = (r.right as f32, r.bottom as f32);
        let all = Vector2 { X: self.size.0, Y: self.size.1 };
        for v in [&self.behind, &self.tint] { v.SetSize(all)? }
        self.root.SetSize(all)?;
        self.viewport.SetSize(Vector2 { X: all.X, Y: (self.room() + TOP) * self.scale })?;
        self.thumb.visual.SetSize(all)?;
        for g in self.islands.iter().chain([&self.pill]) { g.resize_overlay(all.X, all.Y)? }
        self.paint_page()?;
        self.paint_bar(animate)?;
        self.paint_pill(animate)
    }

    fn page_width(&self) -> f32 { (self.size.0 / self.scale - 2.0 * MARGIN).min(WIDEST) }

    /// The page ends above the navigation, including while a long form scrolls.
    fn room(&self) -> f32 { (self.size.1 / self.scale - views::BAR - 3.0 * TOP).max(1.0) }

    fn paint_page(&mut self) -> Result<()> {
        let (k, w, view_h) = (self.scale, self.page_width(), self.room());
        let s = &self.state;
        let mut h = 0.0;
        self.gfx.offscreen(1, 1, k, |p| h = views::page(&mut Ui::new(p, s.theme), s, w, view_h))?;
        let mut spots = Vec::new();
        self.page.paint(w, h, k, |p| { let mut ui = Ui::new(p, s.theme); views::page(&mut ui, s, w, view_h); spots = ui.spots })?;
        smooth_compose::parts::soft_edges(&self.gfx, &self.page, &self.scroller.cast()?, 0.0, (view_h+TOP)*k, h*k, 26.0*k)?;
        self.page_height = h;
        self.spots[PAGE] = spots;
        let area = Vector2 { X: w * k, Y: h * k };
        self.scroller.SetSize(area)?;
        for f in [&self.hover[PAGE], &self.ring[PAGE]] { f.visual.SetSize(area)? }
        self.scroll_to(self.scroll, false)?;
        self.renew(PAGE)
    }

    /// The bar covers the end of the page, so there is room to scroll past it.
    fn scroll_to(&mut self, y: f32, animate: bool) -> Result<()> {
        let room = self.room();
        self.scroll = y.min(self.page_height - room).max(0.0);
        if self.page_height > room {
            let k = self.scale;
            let (top, height) = self.scroll_handle();
            self.thumb.go(rect(self.size.0 - 10.0*k, top*k, 4.0*k, height*k), 2.0*k,
                if animate { self.system.motion.retreat() } else { None }, Duration::ZERO)?;
        } else { self.thumb.hide(Duration::ZERO)?; }
        let x = ((self.size.0 / self.scale - self.page_width()) / 2.0 * self.scale).round();
        let at = ((TOP - self.scroll) * self.scale).round();
        self.origin[PAGE] = (x, at);
        glide(&self.scroller, x, at, if animate { self.system.motion.retreat() } else { None })
    }

    fn scroll_handle(&self) -> (f32, f32) {
        let room = self.room();
        let h = (room * room / self.page_height.max(1.0)).max(30.0).min(room);
        (TOP + (room - h) * self.scroll / (self.page_height-room).max(1.0), h)
    }

    fn drag_scroll(&mut self, y: f32) -> Result<()> {
        if let Some(grab) = self.drag {
            let fraction = (y/self.scale - TOP - grab) / (self.room()-self.scroll_handle().1).max(1.0);
            self.scroll_to(fraction*(self.page_height-self.room()), false)?;
        }
        Ok(())
    }

    fn paint_bar(&mut self, animate: bool) -> Result<()> {
        let k = self.scale;
        let shared = self.gfx.shared.clone();
        let measure = |s: &str, size: f32, weight: u16| shared.measure(s, size, weight, None).0;
        let b = views::bar_layout(&measure, &self.state, self.size.0 / k);
        let (x, y) = (((self.size.0 - b.right() * k) / 2.0).round(), (self.size.1 - (views::BAR + TOP) * k).round());
        let spring = if animate { self.system.motion.follow() } else { None };
        for (g, i) in self.islands.iter().zip(b.islands) { g.move_to(Shape { rect: i.scale(k).offset(x, y), radius: views::BAR / 2.0 * k }, spring)? }
        let area = Vector2 { X: b.right() * k, Y: views::BAR * k };
        self.bar.SetSize(area)?;
        glide(&self.bar, x, y, None)?;
        self.origin[BAR] = (x, y);
        for f in [&self.hover[BAR], &self.ring[BAR], &self.chosen] { f.visual.SetSize(area)? }
        let mut spots = Vec::new();
        let s = &self.state;
        self.bar_text.paint(b.right(), views::BAR, k, |p| { let mut ui = Ui::new(p, s.theme); views::bar(&mut ui, s, &b); spots = ui.spots })?;
        self.spots[BAR] = spots;
        self.chosen.go(b.selected(s.page).scale(k), 21.0 * k, spring, Duration::ZERO)?;
        self.renew(BAR)
    }

    fn paint_pill(&mut self, animate: bool) -> Result<()> {
        let k = self.scale;
        let shared = self.gfx.shared.clone();
        let s = &self.state;
        let w = views::pill_width(&|t, size, weight| shared.measure(t, size, weight, None).0, &s.view).round();
        let mut spots = Vec::new();
        self.folded.paint(w, views::PILL, k, |p| { let mut ui = Ui::new(p, s.theme); views::pill_folded(&mut ui, &s.view, w); spots = ui.spots })?;
        self.pill.pin(&self.folded.visual.cast()?, w * k, views::PILL * k)?;
        let mut size = (w, views::PILL);
        if s.pill {
            let mut h = 0.0;
            self.gfx.offscreen(1, 1, k, |p| h = views::pill_open(&mut Ui::new(p, s.theme), &s.view))?;
            size = (views::PILL_OPEN, h);
            self.open.paint(size.0, h, k, |p| { let mut ui = Ui::new(p, s.theme); views::pill_open(&mut ui, &s.view); spots = ui.spots })?;
            self.pill.pin(&self.pill_box, size.0 * k, h * k)?;
        }
        let area = Vector2 { X: size.0 * k, Y: size.1 * k };
        for f in [&self.hover[PILL], &self.ring[PILL]] { f.visual.SetSize(area)? }
        self.spots[PILL] = spots;
        let at = rect((self.size.0 - area.X) / 2.0, TOP * k, area.X, area.Y);
        self.origin[PILL] = (at.x, at.y);
        let m = self.system.motion;
        let spring = if !animate { None } else if s.pill { m.panel() } else { m.retreat() };
        self.pill.move_to(Shape { rect: at, radius: (if s.pill { 26.0 } else { views::PILL / 2.0 }) * k }, spring)?;
        self.renew(PILL)
    }

    fn open_pill(&mut self, open: bool) -> Result<()> {
        if self.state.pill == open { return Ok(()) }
        self.state.pill = open;
        let m = self.system.motion;
        for f in [&self.hover[PILL], &self.ring[PILL]] { f.hide(Duration::ZERO)? }
        self.paint_pill(true)?;
        fade(&self.folded.visual, None, if open { 0.0 } else { 1.0 }, if open { m.content_out() } else { m.content_in() }, Duration::ZERO)?;
        fade(&self.pill_box, None, if open { 1.0 } else { 0.0 }, if open { m.content_in() } else { m.content_out() }, Duration::ZERO)
    }

    fn go(&mut self, page: Page) -> Result<()> {
        self.open_pill(false)?;
        if self.state.page == page { return self.scroll_to(0.0, true) }
        self.state.page = page;
        self.state.form = fields::read(page);
        self.focus = None;
        self.state.row = None;
        self.scroll = 0.0;
        self.hover[PAGE].hide(Duration::ZERO)?;
        self.paint_page()?;
        fade(&self.page.visual, Some(0.0), 1.0, self.system.motion.content_in(), Duration::ZERO)?;
        self.paint_bar(true)
    }

    /// New readings: paints only what shows them.
    fn tell(&mut self, view: View) -> Result<()> {
        if self.state.view == view { return Ok(()) }
        let old = std::mem::replace(&mut self.state.view, view);
        let v = &self.state.view;
        let bar = old.pc != v.pc || old.connected != v.connected || old.link != v.link;
        let started = old.live.is_some() != v.live.is_some();
        if old.recent != v.recent { self.state.row = None; self.state.filter = 0; }
        let page = match self.state.page {
            Page::Overview => old.setup != v.setup || old.fps_notice != v.fps_notice || old.dashboard_notice != v.dashboard_notice || started || v.live.is_some() || old.recent != v.recent || old.recap != v.recap,
            Page::Activity => old.recent != v.recent || old.shelf != v.shelf || old.totals != v.totals,
            _ => false,
        };
        if page { if started { self.scroll = 0.0 } self.paint_page()? }
        if bar { self.paint_bar(true)? }
        self.paint_pill(true)
    }

    fn refresh_form(&mut self) -> Result<()> {
        let next = fields::read(self.state.page);
        if next == self.state.form { return Ok(()) }
        let message = !next.message.is_empty() && next.message != self.state.form.message;
        let bar = next.draft != self.state.form.draft;
        self.state.form = next;
        if bar { self.paint_bar(true)?; }
        if message { self.scroll = 0.0 }
        self.paint_page()
    }

    fn look(&mut self, look: Look) -> Result<()> { self.state.theme = Theme::new(look); self.dress() }

    // ---------- pointer and keyboard ----------

    fn place(&self, part: usize, spot: &Spot) -> Rect { spot.at.scale(self.scale).offset(self.origin[part].0, self.origin[part].1) }

    fn hit(&self, x: f32, y: f32) -> Option<(usize, usize)> {
        // Later spots are in front of earlier ones.
        let spot = |part: usize| self.spots[part].iter().rposition(|s| self.place(part, s).contains(x, y)).map(|i| (part, i));
        if self.pill.target().rect.contains(x, y) { return spot(PILL) }
        if self.islands.iter().any(|g| g.target().rect.contains(x, y)) { return spot(BAR) }
        if y > (self.room()+TOP)*self.scale { return None }
        spot(PAGE)
    }

    fn point(&mut self) -> Result<()> {
        let now = self.pointer.and_then(|(x, y)| self.hit(x, y));
        if now == self.over { return Ok(()) }
        let m = self.system.motion;
        if let Some((part, _)) = self.over.filter(|o| now.is_none_or(|n| n.0 != o.0)) { self.hover[part].hide(m.content_out())? }
        self.over = now;
        if let Some((part, i)) = now {
            let s = &self.spots[part][i];
            // The folded pill has no highlight of its own. It lifts instead.
            if part != PILL || self.state.pill { self.hover[part].go(s.at.scale(self.scale), s.radius * self.scale, None, m.content_out())? }
        }
        self.pill.lift(if !self.state.pill && matches!(now, Some((PILL, _))) { 2.0 * self.scale } else { 0.0 }, m.feedback())
    }

    /// After a part was painted again: what the pointer and the keyboard are on may have moved.
    fn renew(&mut self, part: usize) -> Result<()> {
        if self.over.is_some_and(|o| o.0 == part) { self.hover[part].hide(Duration::ZERO)?; self.over = None }
        self.show_focus(None)?;
        self.point()
    }

    fn show_focus(&mut self, moved: Option<()>) -> Result<()> {
        let m = self.system.motion;
        let at = self.focus.and_then(|(part, act)| self.spots[part].iter().find(|s| s.act == act).map(|s| (part, s.at, s.radius)));
        for part in [PAGE, BAR, PILL] {
            match at {
                Some((p, r, radius)) if p == part => {
                    if part == PAGE && moved.is_some() {
                        let (from, to) = (r.y + TOP - 20.0, r.bottom() + TOP + views::BAR + 2.0 * TOP + 12.0 - self.size.1 / self.scale);
                        let y = if self.scroll > from { from } else { self.scroll.max(to) };
                        self.scroll_to(y, true)?;
                    }
                    self.ring[part].go(r.scale(self.scale), radius * self.scale, m.follow().filter(|_| moved.is_some()), Duration::ZERO)?
                }
                _ => self.ring[part].hide(Duration::ZERO)?,
            }
        }
        Ok(())
    }

    fn press(&mut self, part: usize, act: Act, at: Option<(f32, f32)>) -> Result<()> {
        if let (Some((x, y)), true) = (at, part != PILL || self.state.pill) {
            if let Some(s) = self.spots[part].iter().find(|s| s.act == act) {
                // Light spreads from the click. Windows takes it away when it has faded.
                let light = bloom(&self.gfx, s.at.scale(self.scale), s.radius * self.scale, (x - self.origin[part].0, y - self.origin[part].1), self.state.theme.accent.alpha(0.16), self.system.motion.bloom())?;
                let parent = [&self.scroller, &self.bar, &self.pill_box][part].clone();
                parent.Children()?.InsertAtTop(&light)?;
                let done = self.gfx.compositor.CreateScopedBatch(CompositionBatchTypes::Animation)?;
                fade(&light, None, 0.0, self.system.motion.bloom(), Duration::ZERO)?;
                done.End()?;
                done.Completed(&windows::Foundation::TypedEventHandler::new(move |_, _| parent.Children()?.Remove(&light)))?;
            }
        }
        match act {
            Act::Go(p) => { crate::open_page(p); self.open_pill(false) },
            Act::Pill => self.open_pill(!self.state.pill),
            Act::Row(i) => { self.state.row = if self.state.row == Some(i) { None } else { Some(i) }; self.paint_page() }
            Act::Games => { self.state.games = !self.state.games; self.paint_page() }
            Act::Filter(i) => { self.state.filter = i; self.state.row = None; self.paint_page() }
            Act::Field(command) => { fields::queue(command); self.open_pill(false) }
        }
    }

    fn key(&mut self, key: VIRTUAL_KEY) -> Result<()> {
        let held = |k: VIRTUAL_KEY| unsafe { GetKeyState(k.0 as i32) < 0 };
        let page = self.size.1 / self.scale - views::BAR - 100.0;
        match key {
            VK_TAB => {
                let all: Vec<(usize, Act)> = [PILL, PAGE, BAR].into_iter().flat_map(|p| self.spots[p].iter().map(move |s| (p, s.act))).collect();
                if all.is_empty() { return Ok(()) }
                let now = self.focus.and_then(|f| all.iter().position(|a| *a == f));
                let n = all.len();
                self.focus = Some(all[match (now, held(VK_SHIFT)) { (Some(i), false) => (i + 1) % n, (Some(i), true) => (i + n - 1) % n, (None, false) => 0, (None, true) => n - 1 }]);
                self.show_focus(Some(()))
            }
            VK_RETURN | VK_SPACE => match self.focus { Some((part, act)) if self.spots[part].iter().any(|s| s.act == act) => { self.press(part, act, None)?; self.show_focus(None) } _ => Ok(()) },
            VK_ESCAPE => { if self.state.pill { self.open_pill(false) } else { self.focus = None; self.show_focus(None) } }
            VK_DOWN => self.scroll_to(self.scroll + 60.0, true),
            VK_UP => self.scroll_to(self.scroll - 60.0, true),
            VK_NEXT => self.scroll_to(self.scroll + page, true),
            VK_PRIOR => self.scroll_to(self.scroll - page, true),
            VK_HOME => self.scroll_to(0.0, true),
            VK_END => self.scroll_to(f32::MAX, true),
            VIRTUAL_KEY(n @ 0x31..=0x35) if held(VK_CONTROL) => self.press(BAR, Act::Go(Page::ALL[n as usize - 0x31]), None),
            _ => Ok(()),
        }
    }

    // ---------- pictures for checking ----------

    /// Saves what the last step shows, then takes the next.
    #[cfg(feature="pictures")]
    fn shoot(&mut self) -> Result<()> {
        const STEPS: [&str; 20] = ["", "overview", "recording", "pill", "activity-pill", "activity-games", "activity-end", "videos", "offline", "narrow", "narrow-recording", "light-overview", "light-recording", "light-pill", "over-white", "tuning", "settings", "connection", "videos-light", "tuning-light"];
        let Some((dir, step)) = self.shots.clone() else { return Ok(()) };
        if matches!(step, 2 | 10 | 12) {
            assert!(self.page_height <= self.room()+1.0, "Live readings must fit above navigation");
        }
        if step > 0 && step < STEPS.len() { save(self.hwnd, &dir.join(format!("{:02}-{}.bmp", step, STEPS[step]))) }
        self.shots = Some((dir, step + 1));
        let (hwnd, k) = (self.hwnd, self.scale);
        let resize = move |w: i32, h: i32| unsafe { PostMessageW(Some(hwnd), WM_APP, WPARAM((w as f32 * k) as usize), LPARAM((h as f32 * k) as isize)) };
        match step + 1 {
            1 => {
                if let Some((dir, _)) = &self.shots { let caps = CompositionCapabilities::GetForCurrentView();
                    let _ = std::fs::write(dir.join("glass.txt"), format!("see-through: {}\nblur allowed for this window: {}\neffects supported: {:?}\neffects fast: {:?}\ntransparency effects: {:?}\n",
                        self.can_blur && self.system.transparent, self.can_blur, caps.as_ref().map(|c| c.AreEffectsSupported()), caps.as_ref().map(|c| c.AreEffectsFast()), UISettings::new().and_then(|s| s.AdvancedEffectsEnabled())));
                }
                self.look(Look { dark: true, accent: Accent::Blue })?;
                self.pointer = Some((self.origin[PAGE].0 + 300.0 * self.scale, 440.0 * self.scale));
                self.point()
            }
            2 => { self.pointer = None; self.point()?; self.tell(sample::playing(754)) }
            3 => self.press(PILL, Act::Pill, None),
            4 => { self.go(Page::Activity)?; self.press(PILL, Act::Pill, None) }
            5 => { self.open_pill(false)?; self.press(PAGE, Act::Games, None)?; self.press(PAGE, Act::Row(1), None) }
            6 => self.scroll_to(f32::MAX, true),
            7 => self.go(Page::Recordings),
            8 => { self.go(Page::Overview)?; self.tell(sample::offline())?; self.open_pill(true) }
            9 => { self.open_pill(false)?; self.tell(sample::idle())?; resize(MIN_SIZE.0, MIN_SIZE.1) }
            10 => { self.tell(sample::playing(754)) }
            11 => { self.tell(sample::idle())?; resize(SIZE.0, SIZE.1)?; self.look(Look { dark: false, accent: Accent::Blue }) }
            12 => { self.tell(sample::playing(754)) }
            13 => { self.go(Page::Activity)?; self.open_pill(true) }
            14 => { WHITE.set(true); unsafe { let _ = InvalidateRect(FindWindowW(w!("PlayScopeBehind"), None).ok(), None, true); } self.go(Page::Overview)?; self.tell(sample::idle())?; self.look(Look { dark: true, accent: Accent::Blue }) }
            15 => self.go(Page::Tuning),
            16 => self.go(Page::Settings),
            17 => {
                let w = crate::settings_window();
                crate::ui::show_details(w, true);
                unsafe { crate::ui::show(raven::widget_find(w, "connection.draft"), true); }
                self.refresh_form()?;
                assert!(self.spots[BAR].iter().any(|s| matches!(s.act,Act::Field(c) if c.id=="settings.save")));
                Ok(())
            }
            18 => { self.look(Look { dark: false, accent: Accent::Purple })?; self.go(Page::Recordings) }
            19 => self.go(Page::Tuning),
            _ => { unsafe { raven::Rquit(0) } Ok(()) }
        }
    }
}

#[cfg(feature="pictures")]
thread_local! { static WHITE: Cell<bool> = const { Cell::new(false) }; }

/// What is on the screen where this window is, as a bitmap file.
#[cfg(feature="pictures")]
fn save(hwnd: HWND, path: &std::path::Path) {
    unsafe {
        let mut r = RECT::default();
        if DwmGetWindowAttribute(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut _ as *mut _, 16).is_err() { return }
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        let screen = GetDC(None);
        let dc = CreateCompatibleDC(Some(screen));
        let mut info = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: 40, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
        let bitmap = CreateCompatibleBitmap(screen, w, h);
        let old = SelectObject(dc, bitmap.into());
        let _ = BitBlt(dc, 0, 0, w, h, Some(screen), r.left, r.top, SRCCOPY | CAPTUREBLT);
        SelectObject(dc, old);
        let mut pixels = vec![0u8; (w * h * 4) as usize];
        GetDIBits(dc, bitmap, 0, h as u32, Some(pixels.as_mut_ptr() as *mut _), &mut info, DIB_RGB_COLORS);
        let mut out = b"BM".to_vec();
        for v in [54 + pixels.len() as u32, 0, 54, 40, w as u32, -h as u32, 1 | 32 << 16, 0, pixels.len() as u32, 0, 0, 0, 0] { out.extend(v.to_le_bytes()) }
        out.extend(pixels);
        let _ = std::fs::write(path, out);
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(dc);
        ReleaseDC(None, screen);
    }
}

/// Something colourful to see through the glass in pictures, instead of an empty desktop.
#[cfg(feature="pictures")]
unsafe extern "system" fn on_behind(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if msg != WM_PAINT { return DefWindowProcW(hwnd, msg, w, l) }
    let mut ps = PAINTSTRUCT::default();
    let dc = BeginPaint(hwnd, &mut ps);
    const N: usize = 96;
    let spots: [(f32, f32, [f32; 3]); 4] = [(0.1, 0.1, [240.0, 120.0, 60.0]), (0.9, 0.2, [220.0, 60.0, 130.0]), (0.3, 0.9, [40.0, 110.0, 230.0]), (0.9, 0.9, [90.0, 60.0, 220.0])];
    let mut px = vec![0xFFFFFFu32; N * N];
    if !WHITE.get() {
        for (i, p) in px.iter_mut().enumerate() {
            let (x, y) = ((i % N) as f32 / N as f32, (i / N) as f32 / N as f32);
            let (mut sum, mut c) = (0.0, [0.0; 3]);
            for (sx, sy, sc) in spots { let k = 1.0 / ((x - sx).powi(2) + (y - sy).powi(2) + 0.03); sum += k; for j in 0..3 { c[j] += sc[j] * k } }
            *p = c.iter().fold(0, |a, v| a << 8 | (v / sum) as u32);
        }
    }
    let info = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: 40, biWidth: N as i32, biHeight: -(N as i32), biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
    let mut r = RECT::default();
    let _ = GetClientRect(hwnd, &mut r);
    SetStretchBltMode(dc, HALFTONE);
    StretchDIBits(dc, 0, 0, r.right, r.bottom, 0, 0, N as i32, N as i32, Some(px.as_ptr() as *const _), &info, DIB_RGB_COLORS, SRCCOPY);
    let _ = EndPaint(hwnd, &ps);
    LRESULT(0)
}

unsafe extern "system" fn on_message(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let at = || ((l.0 & 0xFFFF) as i16 as f32, (l.0 >> 16 & 0xFFFF) as i16 as f32);
    match msg {
        WM_SIZE => with(|a| a.arrange(false)),
        WM_GETMINMAXINFO => {
            let k = GetDpiForWindow(hwnd).max(96) as i32;
            (*(l.0 as *mut MINMAXINFO)).ptMinTrackSize = POINT { x: MIN_SIZE.0 * k / 96, y: MIN_SIZE.1 * k / 96 };
        }
        WM_DPICHANGED => {
            let r = *(l.0 as *const RECT);
            let _ = SetWindowPos(hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
            with(|a| a.dress());
        }
        WM_SETTINGCHANGE | WM_THEMECHANGED => with(|a| { a.system = System::read(); a.dress() }),
        WM_DISPLAYCHANGE => with(|a| if a.gfx.recover() { a.dress() } else { Ok(()) }),
        #[cfg(feature="pictures")]
        WM_APP => { let _ = SetWindowPos(hwnd, None, 0, 0, w.0 as i32, l.0 as i32, SWP_NOZORDER | SWP_NOMOVE | SWP_NOACTIVATE); }
        WM_ERASEBKGND => return LRESULT(1),
        WM_MOUSEMOVE => {
            let mut t = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
            let _ = TrackMouseEvent(&mut t);
            with(|a| { if a.shots.is_some() { return Ok(()) } a.pointer = Some(at()); a.drag_scroll(at().1)?; a.point() });
        }
        WM_MOUSELEAVE => with(|a| { if a.shots.is_some() { return Ok(()) } a.pointer = None; a.point() }),
        WM_LBUTTONDOWN => {
            SetCapture(hwnd);
            with(|a| {
                let (x, y) = at();
                if x >= a.size.0 - MARGIN*a.scale && y < (a.room()+TOP)*a.scale && a.page_height > a.room() {
                    let (top,h) = a.scroll_handle();
                    let grab = y/a.scale - top;
                    a.drag = Some(if (0.0..=h).contains(&grab) { grab } else { h/2.0 });
                    a.down = None;
                    return a.drag_scroll(y)
                }
                a.pointer = Some((x, y));
                a.point()?;
                a.focus = None;
                a.show_focus(None)?;
                a.down = a.over.map(|(p, i)| (p, a.spots[p][i].act));
                if a.state.pill && !a.pill.target().rect.contains(x, y) && a.down.is_none() { a.open_pill(false)? }
                if matches!(a.down, Some((PILL, Act::Pill))) && !a.state.pill { a.pill.press(true, a.system.motion.feedback())? }
                Ok(())
            });
        }
        WM_CAPTURECHANGED => with(|a| { a.drag = None; Ok(()) }),
        WM_LBUTTONUP => {
            let _ = ReleaseCapture();
            with(|a| {
                a.pill.press(false, a.system.motion.bounce())?;
                let (x, y) = at();
                let up = a.hit(x, y).map(|(p, i)| (p, a.spots[p][i].act));
                match a.down.take() { Some((part, act)) if up == Some((part, act)) => a.press(part, act, Some((x, y))), _ => Ok(()) }
            });
        }
        WM_SETCURSOR if l.0 & 0xFFFF == HTCLIENT as isize => {
            let mut hand = false;
            with(|a| { hand = a.over.is_some(); Ok(()) });
            SetCursor(LoadCursorW(None, if hand { IDC_HAND } else { IDC_ARROW }).ok());
            return LRESULT(1)
        }
        WM_MOUSEWHEEL => with(|a| {
            let y = a.scroll - (w.0 >> 16 & 0xFFFF) as i16 as f32 * 0.8;
            a.scroll_to(y, true)?;
            a.point()
        }),
        WM_KEYDOWN => with(|a| a.key(VIRTUAL_KEY(w.0 as u16))),
        #[cfg(feature="pictures")]
        WM_TIMER if w.0 == SHOT_TIMER => with(|a| a.shoot()),
        WM_CLOSE => {
            crate::save_geometry(crate::settings_window());
            let _ = ShowWindow(hwnd, SW_HIDE);
            with(|a| a.open_pill(false));
        }
        WM_DESTROY => HANDLE.set(None),
        _ => return DefWindowProcW(hwnd, msg, w, l),
    }
    LRESULT(0)
}

thread_local! { static HANDLE: Cell<Option<HWND>> = const { Cell::new(None) }; }

pub fn classic_reason(arg: Option<&std::ffi::OsStr>) -> Option<&'static str> {
    let mut settings: raven::RAccessibilitySettings = unsafe { std::mem::zeroed() };
    let mut reader = BOOL(0);
    unsafe {
        raven::Raccessibility_get_system_settings(&mut settings);
        // Raven's screen_reader flag also includes UiaClientsAreListening().
        // Use it only as a conservative fallback if Windows cannot answer.
        if SystemParametersInfoW(SPI_GETSCREENREADER, 0, Some((&mut reader as *mut BOOL).cast()), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)).is_err() {
            reader = BOOL(settings.screen_reader);
        }
    }
    crate::startup::classic_reason(arg, settings.high_contrast != 0, reader.as_bool())
}

pub fn attach(geometry: Option<(i32,i32,i32,i32)>, look: Look, shots: Option<PathBuf>) -> Result<DispatcherQueueController> {
    unsafe {
        let _queue: DispatcherQueueController = CreateDispatcherQueueController(DispatcherQueueOptions {
            dwSize: std::mem::size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?;
        let instance: HINSTANCE = GetModuleHandleW(None)?.into();
        let icon = LoadIconW(Some(instance), PCWSTR(1 as _)).unwrap_or_default();
        let class = WNDCLASSW { lpfnWndProc: Some(on_message), hInstance: instance, lpszClassName: w!("PlayScopeWindow"), hIcon: icon, hCursor: LoadCursorW(None, IDC_ARROW)?, ..Default::default() };
        RegisterClassW(&class);
        let testing = shots.is_some();
        #[cfg(feature="pictures")]
        if testing {
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(on_behind), hInstance: instance, lpszClassName: w!("PlayScopeBehind"), ..Default::default() });
            CreateWindowExW(WS_EX_TOOLWINDOW, w!("PlayScopeBehind"), w!(""), WS_POPUP | WS_VISIBLE, 0, 0, GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN), None, None, Some(instance), None)?;
        }
        let hwnd = CreateWindowExW(WS_EX_NOREDIRECTIONBITMAP | if testing { WS_EX_TOPMOST } else { Default::default() }, w!("PlayScopeWindow"), w!("PlayScope"), WS_OVERLAPPEDWINDOW,
            CW_USEDEFAULT, CW_USEDEFAULT, SIZE.0, SIZE.1, None, None, Some(instance), None)?;
        if let Some((x,y,..)) = geometry {
            let _ = SetWindowPos(hwnd, None, x,y,0,0, SWP_NOZORDER | SWP_NOSIZE | SWP_NOACTIVATE);
        }
        let dpi = GetDpiForWindow(hwnd);
        let (w,h) = geometry.map_or(SIZE, |(_,_,w,h)| (w.max(MIN_SIZE.0),h.max(MIN_SIZE.1)));
        let mut r = RECT { left: 0, top: 0, right: w * dpi as i32 / 96, bottom: h * dpi as i32 / 96 };
        AdjustWindowRectExForDpi(&mut r, WS_OVERLAPPEDWINDOW, false, WS_EX_NOREDIRECTIONBITMAP, dpi)?;
        SetWindowPos(hwnd, None, 40, 20, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | if testing { Default::default() } else { SWP_NOMOVE })?;
        let app = App::new(hwnd, shots).and_then(|mut a| { a.look(look)?; Ok(a) });
        if app.is_err() { let _ = DestroyWindow(hwnd); }
        let app = app?;
        APP.with(|a| *a.borrow_mut() = Some(app));
        HANDLE.set(Some(hwnd));
        Ok(_queue)
    }
}

pub fn detach() {
    APP.with(|a| a.borrow_mut().take());
    if let Some(hwnd) = HANDLE.take() { unsafe { let _ = DestroyWindow(hwnd); } }
}

pub fn show() -> bool {
    let Some(hwnd) = HANDLE.get() else { return false };
    unsafe {
        let _ = ShowWindow(hwnd, if IsIconic(hwnd).as_bool() { SW_RESTORE } else { SW_SHOW });
        let _ = SetForegroundWindow(hwnd);
    }
    true
}

pub fn visible() -> Option<bool> {
    HANDLE.get().map(|h| unsafe { IsWindowVisible(h).as_bool() && !IsIconic(h).as_bool() })
}

pub fn geometry() -> Option<(i32,i32,i32,i32)> {
    let h = HANDLE.get()?;
    let (mut pos,mut area) = (RECT::default(), RECT::default());
    unsafe {
        GetWindowRect(h,&mut pos).ok()?;
        GetClientRect(h,&mut area).ok()?;
        let dpi = GetDpiForWindow(h).max(96) as i32;
        Some((pos.left,pos.top,area.right*96/dpi,area.bottom*96/dpi))
    }
}

pub fn owner() -> windows_sys::Win32::Foundation::HWND {
    HANDLE.get().map_or(std::ptr::null_mut(), |h| h.0)
}

pub fn confirm(text: &str) -> bool {
    unsafe { MessageBoxW(HANDLE.get(), &HSTRING::from(text), w!("PlayScope"), MB_ICONWARNING | MB_YESNO | MB_DEFBUTTON2) == IDYES }
}

pub fn tell(v: &View) { with(|a| a.tell(v.clone())) }
pub fn appearance(look: Look) { with(|a| if a.state.theme.look != look { a.look(look) } else { Ok(()) }) }
pub fn go(page: Page) { with(|a| a.go(page)) }

pub fn jump(id: &str) {
    with(|a| {
        if let Some(s) = a.spots[PAGE].iter().find(|s| matches!(s.act, Act::Field(c) if c.id == id)) {
            a.scroll_to(s.at.y - 100.0, true)?;
        }
        Ok(())
    })
}

pub fn refresh() {
    if visible() != Some(true) { return }
    with(App::refresh_form)
}

#[cfg(feature="pictures")]
pub fn pictures() {
    use raven::*;
    let Some(dir) = std::env::args().nth(2).map(PathBuf::from) else { return };
    std::fs::create_dir_all(&dir).unwrap();
    unsafe {
        assert_ne!(Rinit(R_BACKEND_NULL), 0);
        let look = Look { dark: true, accent: Accent::Blue };
        let mut main = crate::ui::Main::create(look, env!("CARGO_PKG_VERSION"), SIZE);
        crate::WINDOW.store(main.window, std::sync::atomic::Ordering::Relaxed);
        Rwindow_hide(main.window);
        let v = sample::idle();
        main.update(v.clone());
        main.update_recordings(crate::ui::Recordings { title: "Ready to archive".into(), detail: "Choose a network share and folders to start.".into(), ..Default::default() });
        crate::ui::set_label(widget_find(main.window, "t.gpu"), "AMD Radeon RX 9070 XT");
        crate::fields::results(false, &[15712.0, 16150.0, 16199.0, 16100.0]);
        assert_eq!(classic_reason(Some(std::ffi::OsStr::new("--glass"))), None);
        assert!(classic_reason(Some(std::ffi::OsStr::new("--classic"))).is_some());
        let _queue = attach(None,look,Some(dir.clone())).unwrap_or_else(|e| {
            let _ = std::fs::write(dir.join("error.txt"), format!("{e:?}"));
            std::process::exit(1)
        });
        tell(&v);
        show();
        exercise(main.window);
        go(Page::Overview);
        SetTimer(HANDLE.get(), SHOT_TIMER, 1050, None);
        while Rwait_frame(0.25) != 0 {}
        detach();
        Rshutdown();
    }
}

/// Exercise production action dispatch and the native editors without touching
/// any saved user settings or starting capture on the Windows runner.
#[cfg(feature="pictures")]
unsafe fn exercise(window: raven::Rid) {
    use raven::*;
    use crate::editor;
    use crate::ui;
    use std::sync::atomic::Ordering;
    let target = |page| {
        with(|a| a.press(BAR,Act::Go(page),None));
        let requested = crate::PAGE_WANTED.swap(0,Ordering::Relaxed);
        assert_eq!(Some(&page),Page::ALL.get(requested.wrapping_sub(1)));
        go(page);
    };
    let click = |id| {
        let mut found = false;
        with(|a| {
            let action = a.spots[PAGE].iter().find(|s| matches!(s.act,Act::Field(c) if c.id==id)).map(|s| s.act);
            if let Some(action) = action { found = true; a.press(PAGE,action,None)?; }
            Ok(())
        });
        assert!(found, "Missing control {id}");
        fields::dispatch();
        refresh();
    };
    target(Page::Settings);
    let details = widget_find(window,"details");
    ui::show_details(window,false);
    refresh();
    click("details");
    assert_ne!(Rexpander_is_expanded(details),0);
    click("details");
    assert_eq!(Rexpander_is_expanded(details),0);
    let checked = crate::checked("enabled");
    click("enabled");
    assert_ne!(crate::checked("enabled"),checked);
    click("enabled");
    assert_eq!(crate::checked("enabled"),checked);
    let fired = Rc::new(Cell::new(false));
    let flag = fired.clone();
    action_bind("settings.test",move |_,_| flag.set(true));
    click("settings.test");
    assert!(fired.get());
    assert_eq!(editor::edit("PC","Test PC".into(),64,false,None).as_deref(),Some("Test PC"));
    assert_eq!(editor::edit("Token","masked".into(),4096,true,None).as_deref(),Some("masked"));
    assert_eq!(editor::choose("Game",&["A".into(),"B".into()],1),Some(1));
    target(Page::Recordings);
    click("rec.more");
    click("rec.more");
    target(Page::Tuning);
    click("t.pref0");
    click("t.pref0");
    target(Page::Activity);
    target(Page::Overview);
}
