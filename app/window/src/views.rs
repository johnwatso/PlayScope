//! What is drawn. Each function paints one part and notes what in it can be used.
//! Positions are in logical pixels from the part's own corner.
use crate::appearance::Tone;
use crate::ui::{View,Game,Live,clock,number,initials,CHART_SECONDS};
pub use crate::ui::Page;
use crate::fields::{self, Command, Form, Kind};
use crate::theme::Theme;
use smooth_compose::{Align, Painter, TextStyle};
use smooth_shapes::color::{rgb, Color};
use smooth_shapes::{rect, Rect};

const REGULAR: u16 = 400;
const BOLD: u16 = 600;

impl Page {
    pub fn label(self) -> &'static str { match self { Page::Overview => "Overview", Page::Activity => "Activity", Page::Recordings => "Videos", Page::Tuning => "Tuning", Page::Settings => "Settings" } }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Act { Go(Page), Pill, Field(Command), Row(usize), Games, Filter(usize) }

/// Something that can be used, and how it says so.
#[derive(Clone, PartialEq, Debug)]
pub struct Spot { pub at: Rect, pub radius: f32, pub act: Act, pub label: String }

/// What the window shows now.
pub struct State {
    pub view: View,
    pub form: Form,
    pub page: Page,
    pub pill: bool,
    /// The row whose details show.
    pub row: Option<usize>,
    pub games: bool,
    /// 0 for all games, else its place in `State::names` plus one.
    pub filter: usize,
    pub theme: Theme,
}

impl State {
    /// The games in the history, most recent first.
    pub fn names(&self) -> Vec<&str> {
        let mut names: Vec<&str> = Vec::new();
        for r in &self.view.recent { if !names.contains(&r.game.as_str()) { names.push(&r.game) } }
        names
    }
}

/// Glyphs of Windows' own icon font.
mod glyph {
    use super::Page;
    pub const PC: char = '\u{E7F4}';
    pub const OPEN: char = '\u{E8A7}';
    pub const GAME: char = '\u{E7FC}';
    pub const CLOCK: char = '\u{E823}';
    pub const SPEED: char = '\u{EC4A}';
    pub const RIGHT: char = '\u{E76C}';
    pub const DOWN: char = '\u{E70D}';
    pub const UP: char = '\u{E70E}';
    pub fn page(p: Page) -> char { match p { Page::Overview => '\u{E80F}', Page::Activity => '\u{E81C}', Page::Recordings => '\u{E714}', Page::Tuning => '\u{E9E9}', Page::Settings => '\u{E713}' } }
}

pub struct Ui<'a, 'p> { pub p: &'a mut Painter<'p>, pub t: Theme, pub spots: Vec<Spot> }

impl<'a, 'p> Ui<'a, 'p> {
    pub fn new(p: &'a mut Painter<'p>, t: Theme) -> Self { Ui { p, t, spots: Vec::new() } }

    fn put(&self, s: &str, at: Rect, size: f32, weight: u16, color: Color, align: Align) { self.p.text(s, at, TextStyle { size, weight, align, color, wrap: false }) }
    fn text(&self, s: &str, at: Rect, size: f32) { self.put(s, at, size, REGULAR, self.t.text, Align::Left) }
    fn bold(&self, s: &str, at: Rect, size: f32) { self.put(s, at, size, BOLD, self.t.text, Align::Left) }
    fn muted(&self, s: &str, at: Rect, size: f32) { self.put(s, at, size, REGULAR, self.t.muted, Align::Left) }
    /// Breaks into lines. Returns how high it is.
    fn para(&self, s: &str, x: f32, y: f32, w: f32, size: f32, color: Color) -> f32 {
        let h = self.p.height(s, size, REGULAR, w);
        self.p.text(s, rect(x, y, w, h + 1.0), TextStyle { size, weight: REGULAR, align: Align::Left, color, wrap: true });
        h
    }
    fn card(&self, at: Rect) { self.p.fill(at, 18.0, self.t.card) }
    fn spot(&mut self, at: Rect, radius: f32, act: Act, label: &str) { self.spots.push(Spot { at, radius, act, label: label.into() }) }
    fn button(&mut self, at: Rect, label: &str, act: Act) {
        self.p.fill(at, at.h / 2.0, self.t.button);
        self.put(label, at, 13.0, BOLD, self.t.text, Align::Center);
        self.spot(at, at.h / 2.0, act, label);
    }
    fn dot(&self, x: f32, y: f32, tone: Tone) { self.p.circle(x, y, 4.0, self.t.tone(tone)) }
    /// A game's initials on a colour of its own.
    fn tile(&self, at: Rect, name: &str, size: f32, path: Option<&std::path::PathBuf>) {
        if let Some(image) = path.and_then(cover) {
            self.p.image(&image,at,at.w*0.22,1.0);
            return
        }
        const TILES: [u32; 5] = [0x5C291A, 0x26384A, 0x3D338A, 0x084F40, 0x702B12];
        self.p.fill(at, at.w * 0.22, rgb(TILES[name.bytes().map(usize::from).sum::<usize>() % TILES.len()]));
        self.put(&initials(name), at, size, BOLD, rgb(0xEBEDF2), Align::Center);
    }
    fn title(&self, s: &str, w: f32) { self.bold(s, rect(4.0, 0.0, w, 34.0), 24.0) }
}

// ---------- the bar ----------

pub const BAR: f32 = 52.0;
const GAP: f32 = 10.0;

/// The three islands and where the selected page is, for a window this wide.
pub struct Bar { pub islands: [Rect; 3], pages: [Rect; 5], full: bool }

impl Bar {
    pub fn selected(&self, page: Page) -> Rect { self.pages[Page::ALL.iter().position(|p| *p == page).unwrap_or(0)] }
    pub fn right(&self) -> f32 { self.islands[2].right() }
}

pub fn bar_layout(measure: &dyn Fn(&str, f32, u16) -> f32, s: &State, width: f32) -> Bar {
    let layout = |full: bool| {
        let pc = if s.form.draft.is_some() { 96.0 } else if full { 14.0 + 18.0 + 10.0 + measure(&s.view.pc, 13.0, BOLD).clamp(50.0, 120.0) + 16.0 } else { BAR };
        let mut x = pc + GAP + 5.0;
        let from = x - 5.0;
        // With little room only the selected page says its name.
        let pages = Page::ALL.map(|p| {
            let w = if full || p == s.page { 12.0 + 18.0 + 8.0 + measure(p.label(), 13.0, BOLD) + 14.0 } else { 46.0 };
            let at = rect(x, 5.0, w, BAR - 10.0);
            x += w + 2.0;
            at
        });
        let middle = rect(from, 0.0, x + 3.0 - from, BAR);
        let last = if s.form.draft.is_some() { 98.0 } else if full { 16.0 + 8.0 + 9.0 + measure(link_label(&s.view), 13.0, REGULAR) + 10.0 + 14.0 + 16.0 } else { 62.0 };
        Bar { islands: [rect(0.0, 0.0, pc, BAR), middle, rect(middle.right() + GAP, 0.0, last, BAR)], pages, full }
    };
    let bar = layout(true);
    if bar.right() <= width - 28.0 { bar } else { layout(false) }
}

fn link_label(v: &View) -> &'static str { if v.link.tone == Tone::Bad { "Check connection" } else { "Dashboard" } }

pub fn bar(ui: &mut Ui, s: &State, b: &Bar) {
    let t = ui.t;
    let pc = b.islands[0];
    if let Some((discard,_)) = s.form.draft {
        ui.button(pc.inset(5.0,5.0),"Discard",Act::Field(discard));
    } else {
    let icon = if b.full { rect(14.0, 0.0, 18.0, BAR) } else { pc };
    ui.p.icon(glyph::PC, icon, 17.0, t.muted);
    ui.dot(icon.cx() + 9.0, icon.cy() + 7.0, if s.view.connected { Tone::Good } else { Tone::Quiet });
    if b.full {
        ui.put(&s.view.pc, rect(42.0, 0.0, pc.w - 54.0, BAR), 13.0, BOLD, t.text, Align::Left);
    }
    }
    for (p, at) in Page::ALL.into_iter().zip(b.pages) {
        let on = p == s.page;
        let named = b.full || on;
        ui.p.icon(glyph::page(p), if named { rect(at.x + 12.0, at.y, 18.0, at.h) } else { at }, 16.0, if on { t.accent } else { t.muted });
        if named { ui.put(p.label(), rect(at.x + 38.0, at.y, at.w - 40.0, at.h), 13.0, if on { BOLD } else { REGULAR }, t.text, Align::Left) }
        if on { ui.p.fill(rect(at.cx()-10.0,at.bottom()-5.0,20.0,2.5),1.25,t.accent); }
        ui.spot(at, 21.0, Act::Go(p), p.label());
    }
    let last = b.islands[2];
    if let Some((_,save)) = s.form.draft {
        let at = last.inset(5.0,5.0);
        ui.p.fill(at,21.0,t.accent);
        ui.put("Save",at,14.0,BOLD,t.on_accent(),Align::Center);
        ui.spot(at,21.0,Act::Field(save),"Save changes");
        return
    }
    ui.dot(last.x + 20.0, last.cy(), s.view.link.tone);
    if b.full { ui.text(link_label(&s.view), rect(last.x + 33.0, 0.0, last.w, BAR), 13.0) }
    ui.p.icon(if s.view.link.tone == Tone::Bad { glyph::RIGHT } else { glyph::OPEN }, rect(last.right() - 32.0, 0.0, 16.0, BAR), 13.0, t.muted);
    let bad = s.view.link.tone == Tone::Bad;
    ui.spot(last.inset(5.0, 5.0), 21.0, Act::Field(if bad { fields::button("Check connection","settings.connection") } else { fields::button("Dashboard","dashboard.open") }), if bad { "Check connection" } else { "Open dashboard" });
}

// ---------- the pill ----------

pub const PILL: f32 = 38.0;

fn status(v: &View) -> (Tone, &str) {
    match (&v.live, v.dot) {
        (Some(l), _) => (Tone::Good, if l.play { "Play session" } else { "Recording" }),
        (None, _) if v.idle && v.fps_notice.as_ref().is_some_and(|n| n.1) => (Tone::Warn, "FPS unavailable"),
        (None, Tone::Warn) => (Tone::Warn, "Waiting for match"),
        (None, Tone::Bad) => (Tone::Bad, "Cannot record"),
        _ => (Tone::Good, "Ready to record"),
    }
}

/// Folded: its size, for the glass.
pub fn pill_width(measure: &dyn Fn(&str, f32, u16) -> f32, v: &View) -> f32 {
    let time = v.live.as_ref().map_or(0.0, |l| 10.0 + measure(&"0".repeat(clock(l.seconds).len()), 13.0, REGULAR));
    17.0 + 8.0 + 10.0 + measure(status(v).1, 13.0, BOLD) + time + 18.0
}

pub fn pill_folded(ui: &mut Ui, v: &View, w: f32) {
    let (tone, text) = status(v);
    ui.dot(21.0, PILL / 2.0, tone);
    ui.bold(text, rect(35.0, 0.0, w, PILL), 13.0);
    if let Some(l) = &v.live { ui.put(&clock(l.seconds), rect(0.0, 0.0, w - 18.0, PILL), 13.0, REGULAR, ui.t.muted, Align::Right) }
    ui.spot(rect(0.0, 0.0, w, PILL), PILL / 2.0, Act::Pill, &format!("{text}. Show details"));
}

pub const PILL_OPEN: f32 = 380.0;

/// Unfolded. Returns how high it is.
pub fn pill_open(ui: &mut Ui, v: &View) -> f32 {
    let t = ui.t;
    let w = PILL_OPEN - 36.0;
    let (tone, state) = status(v);
    ui.spot(rect(0.0, 0.0, PILL_OPEN, 58.0), 26.0, Act::Pill, "Hide details");
    ui.dot(22.0, 29.0, tone);
    let mut y = 68.0;
    if let Some(l) = &v.live {
        ui.bold(&v.title, rect(36.0, 10.0, w - 100.0, 22.0), 16.0);
        ui.muted(&v.place, rect(36.0, 31.0, w - 100.0, 18.0), 12.0);
        ui.put(&clock(l.seconds), rect(0.0, 10.0, PILL_OPEN - 20.0, 38.0), 22.0, BOLD, t.text, Align::Right);
        let ping = l.ping.map_or("–".into(), |p| format!("{}{p:.0} ms", if l.ping_estimated { "~" } else { "" }));
        let mut boxes = vec![(number(l.fps, ""), "FPS"), (number(l.low, ""), "1% low")];
        if !l.play { boxes.push((ping, "Ping")) }
        boxes.push((number(l.gpu_temp, "°"), "GPU"));
        for ((value, label), at) in boxes.iter().zip(rect(18.0, y, w, 58.0).columns(boxes.len(), 8.0)) {
            ui.p.fill(at, 14.0, t.well);
            ui.put(value, rect(at.x + 12.0, at.y + 8.0, at.w - 14.0, 24.0), 18.0, BOLD, t.text, Align::Left);
            ui.muted(label, rect(at.x + 12.0, at.y + 32.0, at.w - 14.0, 18.0), 12.0);
        }
        y += 70.0;
    } else {
        ui.bold(state, rect(36.0, 18.0, w - 20.0, 22.0), 16.0);
        y = 50.0;
        y += ui.para(&v.subtitle, 18.0, y, w, 13.0, t.muted) + 12.0;
    }
    ui.p.fill(rect(18.0, y, w, 1.0), 0.0, t.line);
    y += 10.0;
    ui.dot(22.0, y + 9.0, v.link.tone);
    let detail = if v.link.detail.is_empty() { v.link.text.clone() } else { format!("{} · {}", v.link.text, v.link.detail) };
    ui.muted(&detail, rect(36.0, y, w - 18.0, 18.0), 12.0);
    y += 24.0;
    if !v.link.error.is_empty() { y += ui.para(&v.link.error, 36.0, y, w - 18.0, 12.0, t.tone(Tone::Bad)) + 6.0 }
    if v.live.is_some() { ui.button(rect(18.0, y + 4.0, w, 34.0), "View live", Act::Go(Page::Overview)); y += 44.0 }
    y + 8.0
}

// ---------- the pages ----------

/// Paints a page this wide. Returns how high it is.
pub fn page(ui: &mut Ui, s: &State, w: f32, view_h: f32) -> f32 {
    match s.page {
        Page::Overview => overview(ui, s, w, view_h),
        Page::Activity => activity(ui, s, w),
        _ => form(ui, s, w),
    }
}

fn overview(ui: &mut Ui, s: &State, w: f32, view_h: f32) -> f32 {
    let (t, v) = (ui.t, &s.view);
    if let Some(l) = &v.live {
        // The pill is over the middle.
        ui.title(&v.title, w / 2.0 - 100.0);
        ui.muted(&v.place, rect(4.0, 33.0, w, 20.0), 14.0);
        let end = live(ui, l, w, 64.0, view_h);
        return notices(ui,v,w,end + 10.0);
    }
    ui.title("Overview", w / 2.0 - 100.0);
    let mut y = 50.0;
    y = notices(ui,v,w,y);
    if let Some(r) = &v.recap {
        let at = rect(0.0, y, w, 194.0);
        ui.card(at);
        let first = v.recent.first().filter(|_| r.games == 1);
        let name = first.map_or_else(|| format!("{} games", r.games), |g| g.game.clone());
        ui.tile(rect(20.0, y + 18.0, 44.0, 44.0), &name, 16.0, first.and_then(|r| r.thumbnail.as_ref()));
        ui.muted("Last session", rect(78.0, y + 17.0, w, 18.0), 13.0);
        ui.bold(&name, rect(78.0, y + 36.0, w - 250.0, 28.0), 20.0);
        ui.put(&r.when, rect(0.0, y + 18.0, w - 20.0, 44.0), 14.0, REGULAR, t.muted, Align::Right);
        ui.p.fill(rect(20.0, y + 80.0, w - 40.0, 1.0), 0.0, t.line);
        let mut parts = vec![("Average FPS", number(r.fps, ""), r.best.map_or("No FPS data".into(), |b| format!("Best average {b:.0} FPS")), t.text)];
        if r.online > 0 { parts.push(("Lag spikes", r.spikes.to_string(), format!("{} of {} affected", r.affected, r.online), if r.spikes > 0 { t.tone(Tone::Warn) } else { t.text })) }
        parts.push((&r.count_label, r.count.to_string(), r.started.clone(), t.text));
        for (i, ((label, value, note, color), c)) in parts.iter().zip(rect(20.0, y + 94.0, w - 40.0, 84.0).columns(parts.len(), 20.0)).enumerate() {
            if i > 0 { ui.p.fill(rect(c.x - 10.0, c.y, 1.0, c.h), 0.0, t.line) }
            let x = c.x + if i > 0 { 10.0 } else { 0.0 };
            ui.muted(label, rect(x, c.y, c.w, 18.0), 13.0);
            ui.put(value, rect(x, c.y + 18.0, c.w, 42.0), 32.0, BOLD, *color, Align::Left);
            ui.muted(note, rect(x, c.y + 63.0, c.w, 18.0), 12.0);
        }
        y = at.bottom() + 12.0;
    }
    if v.recent.is_empty() {
        ui.card(rect(0.0, y, w, 96.0));
        ui.bold("Waiting for your first game", rect(20.0, y + 18.0, w - 40.0, 24.0), 17.0);
        ui.muted("Start a game to see live readings. Your results will appear here when you finish.", rect(20.0, y + 48.0, w - 40.0, 22.0), 14.0);
        return y + 96.0;
    }
    let count = v.recent.len().min(3);
    let details = s.row.filter(|r| *r < count).map_or(0.0, |_| 28.0);
    ui.card(rect(0.0, y, w, 78.0 + 50.0 * count as f32 + details + 8.0));
    ui.bold("Recent activity", rect(20.0, y + 12.0, w, 28.0), 17.0);
    let all = rect(w - 104.0, y + 11.0, 90.0, 30.0);
    ui.put("View all", rect(all.x + 12.0, all.y, 60.0, all.h), 13.0, BOLD, t.accent, Align::Left);
    ui.p.icon(glyph::RIGHT, rect(all.right() - 24.0, all.y, 14.0, all.h), 10.0, t.accent);
    ui.spot(all, 15.0, Act::Go(Page::Activity), "View all activity");
    rows(ui, s, (0..count).collect(), rect(8.0, y + 48.0, w - 16.0, 0.0)) + 8.0
}

/// A table of the history, with these entries of it. Returns where it ends.
fn rows(ui: &mut Ui, s: &State, which: Vec<usize>, at: Rect) -> f32 {
    let t = ui.t;
    // The right edge of each column, from the right, and how wide it is.
    let cols = [(at.right() - 12.0, 104.0), (at.right() - 124.0, 62.0), (at.right() - 198.0, 76.0), (at.right() - 286.0, 118.0)];
    let cell = |ui: &Ui, i: usize, y: f32, h: f32, s: &str, size: f32, weight: u16, color: Color| ui.put(s, rect(cols[i].0 - cols[i].1, y, cols[i].1, h), size, weight, color, Align::Right);
    let mut y = at.y;
    ui.muted("Game", rect(at.x + 12.0, y, 100.0, 28.0), 12.0);
    for (i, label) in ["Network", "Avg FPS", "Duration", "Started"].into_iter().enumerate() { cell(ui, i, y, 28.0, label, 12.0, REGULAR, t.muted) }
    y += 30.0;
    for i in which {
        let r = &s.view.recent[i];
        ui.p.fill(rect(at.x + 12.0, y - 1.0, at.w - 24.0, 1.0), 0.0, t.line);
        ui.tile(rect(at.x + 12.0, y + 9.0, 32.0, 32.0), &r.game, 12.0, r.thumbnail.as_ref());
        ui.bold(&r.game, rect(at.x + 56.0, y, cols[3].0 - cols[3].1 - at.x - 64.0, 50.0), 14.0);
        let network = if r.network_color == Tone::Quiet { t.muted } else { t.tone(r.network_color) };
        cell(ui, 0, y, 50.0, &r.network, 13.0, REGULAR, network);
        cell(ui, 1, y, 50.0, &r.fps, 14.0, BOLD, t.text);
        cell(ui, 2, y, 50.0, &r.duration, 13.0, REGULAR, t.muted);
        cell(ui, 3, y, 50.0, &r.when, 13.0, REGULAR, t.muted);
        ui.spot(rect(at.x, y + 1.0, at.w, 48.0), 14.0, Act::Row(i), &format!("{}, {}, {}, {} FPS, {}", r.game, r.when, r.duration, r.fps, r.network));
        y += 50.0;
        if s.row == Some(i) {
            ui.muted(&format!("{} · {} · {}", r.game, r.day, r.detail), rect(at.x + 56.0, y - 4.0, at.w - 68.0, 22.0), 13.0);
            y += 28.0;
        }
    }
    y
}

fn live(ui: &mut Ui, l: &Live, w: f32, mut y: f32, view_h: f32) -> f32 {
    let t = ui.t;
    let loss = if l.loss_pct > 0.0 && l.loss_pct < 0.1 { "<0.1%".into() } else { format!("{:.1}%", l.loss_pct) };
    let loss_color = if l.loss_pct >= 1.0 { t.tone(Tone::Bad) } else if l.loss_pct >= 0.1 { t.tone(Tone::Warn) } else { t.text };
    let mut top = vec![("FPS", number(l.fps, ""), t.text), ("1% low", number(l.low, ""), t.text)];
    if !l.play {
        top.push(("Ping", l.ping.map_or("–".into(), |p| format!("{}{p:.0} ms", if l.ping_estimated { "~" } else { "" })), t.text));
        top.push(("Packet loss", loss, loss_color));
    }
    for ((label, value, color), at) in top.iter().zip(rect(0.0, y, w, 76.0).columns(top.len(), 10.0)) {
        ui.card(at);
        ui.muted(label, rect(at.x + 16.0, at.y + 10.0, at.w - 20.0, 18.0), 13.0);
        ui.put(value, rect(at.x + 16.0, at.y + 28.0, at.w - 20.0, 38.0), 28.0, BOLD, *color, Align::Left);
    }
    y += 86.0;
    let h = (view_h - y - 86.0).clamp(170.0, 380.0);
    let at = rect(0.0, y, w, h);
    ui.card(at);
    ui.bold("Frame rate", rect(16.0, y + 10.0, 200.0, 22.0), 14.0);
    ui.put("Last 2 minutes", rect(0.0, y + 10.0, w - 16.0, 22.0), 12.0, REGULAR, t.muted, Align::Right);
    let plot = rect(50.0, y + 42.0, w - 66.0, h - 72.0);
    let most = (l.chart.iter().flatten().cloned().fold(0.0, f64::max) * 1.15).max(30.0);
    let step = [10.0, 20.0, 50.0, 100.0, 200.0, 500.0].into_iter().find(|s| most / s <= 5.0).unwrap_or(1000.0);
    let mut mark = 0.0;
    while mark <= most {
        let my = plot.bottom() - (mark / most) as f32 * plot.h;
        ui.p.fill(rect(plot.x, my, plot.w, 1.0), 0.0, t.line);
        ui.put(&format!("{mark:.0}"), rect(0.0, my - 9.0, 42.0, 18.0), 11.0, REGULAR, t.muted, Align::Right);
        mark += step;
    }
    // Now is on the right. A second without a reading leaves a gap.
    let px = |i: usize| plot.right() - (l.chart.len() - 1 - i) as f32 / (CHART_SECONDS - 1) as f32 * plot.w;
    let mut from = 0;
    while from < l.chart.len() {
        let run: Vec<f32> = l.chart[from..].iter().map_while(|v| v.map(|v| (v / most) as f32)).collect();
        if run.len() > 1 { ui.p.chart(rect(px(from), plot.y, px(from + run.len() - 1) - px(from), plot.h), &run, 2.0, t.accent, true) }
        from += run.len() + 1;
    }
    if l.chart.iter().flatten().count() < 2 { ui.put("Waiting for the first frame samples…", plot, 13.0, REGULAR, t.muted, Align::Center) }
    for ago in [100, 80, 60, 40, 20, 0] {
        let x = plot.right() - ago as f32 / (CHART_SECONDS - 1) as f32 * plot.w;
        let (at, align) = if ago == 0 { (rect(x - 80.0, plot.bottom() + 4.0, 80.0, 18.0), Align::Right) } else { (rect(x - 40.0, plot.bottom() + 4.0, 80.0, 18.0), Align::Center) };
        ui.put(&if ago == 0 { "now".into() } else { format!("{ago} s ago") }, at, 11.0, REGULAR, t.muted, align);
    }
    y = at.bottom() + 10.0;
    let mut row = rect(0.0, y, w, 66.0);
    if !l.play {
        let at = row.cut_left((w - 20.0) / 2.0);
        row.cut_left(10.0);
        ui.card(at);
        ui.put(&format!("{} lag spike{}", l.spikes, if l.spikes == 1 { "" } else { "s" }), rect(at.x + 16.0, y + 10.0, at.w - 32.0, 24.0), 16.0, BOLD, if l.spikes > 0 { t.tone(Tone::Warn) } else { t.text }, Align::Left);
        ui.muted(&l.event, rect(at.x + 16.0, y + 35.0, at.w - 32.0, 18.0), 12.0);
    }
    for ((label, value), at) in [("GPU", l.gpu_temp), ("CPU", l.cpu_temp)].into_iter().zip(row.columns(2, 10.0)) {
        ui.card(at);
        ui.muted(label, rect(at.x + 16.0, y + 10.0, at.w, 16.0), 12.0);
        ui.bold(&number(value, " °C"), rect(at.x + 16.0, y + 28.0, at.w - 20.0, 28.0), 20.0);
    }
    y + 66.0
}

fn activity(ui: &mut Ui, s: &State, w: f32) -> f32 {
    let (t, v) = (ui.t, &s.view);
    ui.title("Activity", w / 2.0 - 100.0);
    ui.muted("Last 7 days on this PC", rect(4.0, 33.0, w, 20.0), 14.0);
    let mut y = 64.0;
    if let Some(tot) = &v.totals {
        let parts = [(glyph::GAME, tot.count.to_string(), tot.count_label.as_str()), (glyph::CLOCK, tot.time.clone(), "Play time"), (glyph::SPEED, number(tot.fps, ""), "Average FPS")];
        for ((icon, value, label), at) in parts.iter().zip(rect(0.0, y, w, 74.0).columns(3, 10.0)) {
            ui.card(at);
            ui.p.circle(at.x + 36.0, at.cy(), 20.0, t.accent.alpha(0.16));
            ui.p.icon(*icon, rect(at.x + 16.0, at.y, 40.0, at.h), 17.0, t.accent);
            ui.bold(value, rect(at.x + 68.0, at.y + 11.0, at.w - 72.0, 32.0), 22.0);
            ui.muted(label, rect(at.x + 68.0, at.y + 44.0, at.w - 72.0, 18.0), 12.0);
        }
        y += 84.0;
    }
    if !v.shelf.is_empty() {
        let head = rect(0.0, y, w, 46.0);
        let h = if s.games { 46.0 + 30.0 + 84.0 * v.shelf.len() as f32 } else { 46.0 };
        ui.p.fill(rect(0.0, y, w, h), 18.0, t.card);
        ui.text("Games and network history", rect(16.0, y, w, 46.0), 14.0);
        ui.p.icon(if s.games { glyph::UP } else { glyph::DOWN }, rect(w - 38.0, y, 22.0, 46.0), 12.0, t.muted);
        ui.spot(head, 18.0, Act::Games, if s.games { "Hide games and network history" } else { "Show games and network history" });
        if s.games {
            y += 46.0;
            ui.muted("Newest on the right. Green circle: no lag spikes. Amber square: lag spikes. Grey dash: play session.", rect(16.0, y, w - 32.0, 20.0), 12.0);
            y += 30.0;
            for g in &v.shelf { game(ui, g, rect(16.0, y, w - 32.0, 84.0)); y += 84.0 }
        } else { y += h }
        y += 14.0;
    }
    if v.recent.is_empty() {
        ui.card(rect(0.0, y, w, 90.0));
        ui.bold("No activity in the last 7 days", rect(20.0, y + 18.0, w - 40.0, 24.0), 17.0);
        ui.muted("Matches and play sessions appear here once they end.", rect(20.0, y + 46.0, w - 40.0, 22.0), 14.0);
        return y + 90.0;
    }
    // Which game: a row of choices.
    let names = s.names();
    let mut x = 5.0;
    let mut choices = vec!["All games"];
    choices.extend(names.iter().copied());
    let widths: Vec<f32> = choices.iter().map(|n| (ui.p.measure(n, 13.0, BOLD) + 28.0).min(190.0)).collect();
    for (i, (name, cw)) in choices.iter().zip(&widths).enumerate() {
        if x + cw > w { x = 5.0; y += 38.0; }
        let at = rect(x, y + 4.0, *cw, 32.0);
        let on = s.filter == i;
        if on { ui.p.fill(at, 16.0, t.raised) }
        ui.put(name, at.inset(12.0, 0.0), 13.0, if on { BOLD } else { REGULAR }, t.text, Align::Center);
        ui.spot(at, 16.0, Act::Filter(i), name);
        x += cw + 2.0;
    }
    y += 50.0;
    let game = s.filter.checked_sub(1).and_then(|i| names.get(i));
    let which: Vec<usize> = (0..v.recent.len()).filter(|i| game.is_none_or(|g| v.recent[*i].game == *g)).collect();
    let extra = if s.row.is_some_and(|r| which.contains(&r)) { 28.0 } else { 0.0 };
    ui.card(rect(0.0, y, w, 6.0 + 30.0 + 50.0 * which.len() as f32 + extra + 8.0));
    rows(ui, s, which, rect(8.0, y + 6.0, w - 16.0, 0.0)) + 8.0
}

fn game(ui: &mut Ui, g: &Game, at: Rect) {
    let t = ui.t;
    ui.p.fill(rect(at.x, at.y, at.w, 1.0), 0.0, t.line);
    ui.tile(rect(at.x, at.y + 14.0, 40.0, 54.0), &g.name, 14.0, g.art.as_ref());
    ui.bold(&g.name, rect(at.x + 54.0, at.y + 10.0, at.w - 140.0, 22.0), 15.0);
    ui.muted(&g.summary, rect(at.x + 54.0, at.y + 31.0, at.w - 140.0, 18.0), 12.0);
    if g.fps.is_some() {
        ui.put(&number(g.fps, ""), rect(at.x, at.y + 10.0, at.w, 28.0), 20.0, BOLD, t.text, Align::Right);
        ui.put("Avg FPS", rect(at.x, at.y + 38.0, at.w, 16.0), 12.0, REGULAR, t.muted, Align::Right);
    }
    let room = ((at.w - 150.0) / 14.0) as usize;
    for (i, (smooth, _)) in g.matches[g.matches.len().saturating_sub(room)..].iter().enumerate() {
        let x = at.x + 54.0 + i as f32 * 14.0;
        match smooth {
            Some(true) => ui.p.circle(x + 5.5, at.y + 62.0, 5.5, t.tone(Tone::Good)),
            Some(false) => ui.p.fill(rect(x, at.y + 56.5, 11.0, 11.0), 1.5, t.tone(Tone::Warn)),
            None => ui.p.fill(rect(x, at.y + 60.0, 11.0, 4.0), 1.0, t.muted),
        }
    }
}

use smooth_compose::Bitmap;
use std::{cell::RefCell,collections::HashMap,path::PathBuf,rc::Rc};

fn cover(path: &PathBuf) -> Option<Rc<Bitmap>> {
    thread_local! { static IMAGES: RefCell<HashMap<PathBuf,Option<Rc<Bitmap>>>> = RefCell::new(HashMap::new()); }
    IMAGES.with_borrow_mut(|images| {
        if images.len() >= 96 { images.clear() }
        images.entry(path.clone()).or_insert_with(|| {
            let bytes = std::fs::read(path).ok()?;
            let (mut w,mut h) = (0,0);
            unsafe {
                let src = raven::Rimage_decode(bytes.as_ptr().cast(),bytes.len(),&mut w,&mut h);
                if src.is_null() { return None }
                let mut pixels = std::slice::from_raw_parts(src,w as usize*h as usize*4).to_vec();
                raven::Rpixels_free(src);
                for pixel in pixels.chunks_exact_mut(4) {
                    pixel.swap(0,2);
                    let alpha = pixel[3] as u16;
                    for c in &mut pixel[..3] { *c = (*c as u16 * alpha / 255) as u8; }
                }
                Some(Bitmap::new(w as u32,h as u32,pixels))
            }
        }).clone()
    })
}

fn notices(ui: &mut Ui, v: &View, w: f32, mut y: f32) -> f32 {
    let mut notice = |text: &str, buttons: &[Command]| {
        let h = ui.p.height(text,14.0,REGULAR,w-40.0) + 30.0 + if buttons.is_empty() { 0.0 } else { 46.0 };
        ui.card(rect(0.0,y,w,h));
        ui.para(text,20.0,y+14.0,w-40.0,14.0,ui.t.text);
        let mut x = 20.0;
        for c in buttons {
            let width = ui.p.measure(c.title,13.0,BOLD)+32.0;
            ui.button(rect(x,y+h-48.0,width,34.0),c.title,Act::Field(*c));
            x += width + 8.0;
        }
        y += h+12.0;
    };
    if v.setup {
        notice("Connect this PC to your dashboard to see matches across devices. You can also keep recording locally.", &[
            fields::button("Connect this PC","settings.connection"),fields::button("Setup guide","dashboard.open"),fields::button("Keep local","setup.skip")]);
    }
    if let Some((text,fix)) = &v.fps_notice {
        let actions = [fields::button("Fix FPS recording","fps.fix")];
        notice(text,if *fix { &actions } else { &[] });
    }
    if let Some(text) = &v.dashboard_notice { notice(text,&[fields::button("Dashboard settings","dashboard.settings")]); }
    y
}

fn form(ui: &mut Ui, s: &State, w: f32) -> f32 {
    use fields::Row;
    let t = ui.t;
    ui.title(match s.page { Page::Recordings => "Video archive", Page::Tuning => "Tuning Assistant", _ => "Settings" }, w/2.0-88.0);
    let mut y = 48.0;
    if s.form.draft.is_some() {
        ui.put("Unsaved changes",rect(w-160.0,0.0,156.0,34.0),13.0,BOLD,t.accent,Align::Right);
    }
    if !s.form.message.is_empty() {
        let h = ui.p.height(&s.form.message,14.0,REGULAR,w-36.0) + 28.0;
        ui.p.fill(rect(0.0,y,w,h),16.0,t.accent.alpha(0.13));
        ui.para(&s.form.message,18.0,y+14.0,w-36.0,14.0,t.text);
        y += h+10.0;
    }
    for (i,row) in s.form.rows.iter().enumerate() {
        match row {
            Row::Section(name) => {
                y += 8.0;
                ui.bold(name,rect(5.0,y,w-10.0,32.0),17.0);
                y += 39.0;
            }
            Row::Note(text) => {
                if i==0 {
                    ui.bold(text,rect(5.0,y,w-10.0,28.0),17.0);
                    y += 31.0;
                } else {
                    y += ui.para(text,8.0,y+2.0,w-16.0,13.0,t.muted)+12.0;
                }
            }
            Row::Value(c, value, on, active) => {
                let outer = rect(0.0,y,w,54.0);
                ui.p.fill(outer,14.0,t.card);
                let width = match c.kind { Kind::Switch | Kind::Expand => 78.0, _ => (w*0.48).max(280.0) };
                let area = rect(w-width-10.0,y+9.0,width,36.0);
                ui.put(c.title,rect(18.0,y,w-width-38.0,54.0),14.0,BOLD,if *active { t.text } else { t.muted },Align::Left);
                match c.kind {
                    Kind::Switch => {
                        ui.p.fill(rect(w-64.0,y+15.0,44.0,24.0),12.0,if *on { t.accent } else { t.rim });
                        ui.p.circle(if *on { w-32.0 } else { w-52.0 },y+27.0,8.0,if *on { t.on_accent() } else { t.text });
                    }
                    Kind::Expand => ui.p.icon(if *on { '\u{E70E}' } else { '\u{E70D}' },rect(w-54.0,y,36.0,54.0),14.0,t.accent),
                    _ => {
                        ui.p.fill(area,10.0,t.well);
                        ui.put(if value.is_empty() { "Enter value…" } else { value },rect(area.x+13.0,area.y,area.w-49.0,area.h),13.0,REGULAR,if *active && !value.is_empty() { t.text } else { t.muted },Align::Left);
                        if *active { ui.p.icon(if matches!(c.kind,Kind::Choice|Kind::List) { '\u{E70D}' } else { '\u{E70F}' },rect(area.right()-32.0,area.y,24.0,area.h),12.0,t.muted); }
                    }
                }
                if *active { ui.spot(outer,14.0,Act::Field(*c),c.title); }
                y += 60.0;
            }
            Row::Actions(buttons) => {
                let mut x = 2.0;
                for (c, active) in buttons {
                    let width = ui.p.measure(c.title,13.0,BOLD)+34.0;
                    if x + width > w { y += 42.0; x = 2.0; }
                    let at = rect(x,y+2.0,width,36.0);
                    if *active {
                        if matches!(c.id,"t.start"|"t.finish") {
                            ui.p.fill(at,18.0,t.accent);
                            ui.put(c.title,at,13.0,BOLD,t.on_accent(),Align::Center);
                            ui.spot(at,18.0,Act::Field(*c),c.title);
                        } else { ui.button(at,c.title,Act::Field(*c)); }
                    } else { ui.put(c.title,at,13.0,REGULAR,t.muted,Align::Center); }
                    x += width+8.0;
                }
                if !buttons.is_empty() { y += 48.0; }
            }
            Row::Stats(stats) => {
                for ((label,value),area) in stats.iter().zip(rect(0.0,y,w,78.0).columns(3,10.0)) {
                    ui.card(area);
                    ui.muted(label,rect(area.x+16.0,y+11.0,area.w-32.0,20.0),13.0);
                    ui.bold(value,rect(area.x+16.0,y+31.0,area.w-32.0,36.0),23.0);
                }
                y += 88.0;
            }
            Row::Progress(done) => {
                ui.p.fill(rect(8.0,y,w-16.0,6.0),3.0,t.well);
                ui.p.fill(rect(8.0,y,(w-16.0)*done,6.0),3.0,t.accent);
                y += 16.0;
            }
            Row::Plot(values) => {
                ui.card(rect(0.0,y,w,120.0));
                let plot = rect(75.0,y+16.0,w-96.0,88.0);
                let lo = values.iter().copied().fold(f64::INFINITY,f64::min)*0.995;
                let hi = values.iter().copied().fold(f64::NEG_INFINITY,f64::max)*1.005;
                let points = values.iter().map(|n| ((n-lo)/(hi-lo).max(0.001)) as f32).collect::<Vec<_>>();
                for (value,at) in [(lo,plot.bottom()),(hi,plot.y)] {
                    ui.put(&format!("{value:.0}"),rect(5.0,at-10.0,58.0,20.0),12.0,REGULAR,t.muted,Align::Right);
                    ui.p.fill(rect(plot.x,at,plot.w,1.0),0.0,t.line);
                }
                if points.len()>1 { ui.p.chart(plot,&points,2.0,t.accent,true) }
                for (i,v) in points.iter().enumerate() {
                    let f = if points.len()>1 { i as f32/(points.len()-1) as f32 } else { 0.5 };
                    ui.p.circle(plot.x+f*plot.w,plot.bottom()-v*plot.h,3.5,t.accent);
                }
                y += 132.0;
            }
        }
    }
    y
}
