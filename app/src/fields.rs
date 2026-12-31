//! One set of form values and actions for Glass and the compatibility window.
//! Read a page snapshot on the UI thread. Never run an action from a paint
//! callback: pickers and confirmations run their own Windows message loop.
use crate::{
    editor,
    ui::{self, Page},
    win,
};
use raven::*;
use std::cell::RefCell;
use std::collections::VecDeque;

type Id = &'static str;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Button,
    Switch,
    Expand,
    Choice,
    List,
    Edit(usize),
    Number(u32),
}
use Kind::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Command {
    pub id: Id,
    pub title: Id,
    pub kind: Kind,
    action: Id,
}

pub fn button(title: Id, action: Id) -> Command {
    Command { id: action, title, kind: Button, action }
}

#[derive(PartialEq)]
pub enum Row {
    Section(Id),
    Note(String),
    Value(Command, String, bool, bool),
    Actions(Vec<(Command, bool)>),
    Stats([(String, String); 3]),
    Progress(f32),
    Plot(Vec<f64>),
}

#[derive(Default, PartialEq)]
pub struct Form {
    pub message: String,
    pub rows: Vec<Row>,
    pub draft: Option<(Command, Command)>,
}

thread_local! {
    static QUEUE: RefCell<VecDeque<Command>> = const { RefCell::new(VecDeque::new()) };
    static RESULTS: RefCell<(bool,Vec<f64>)> = const { RefCell::new((false,Vec::new())) };
}

pub fn results(paused: bool, values: &[f64]) {
    RESULTS.replace((paused, values.to_vec()));
}

fn widget(id: Id) -> Rid {
    widget_find(crate::settings_window(), id)
}
fn shown(id: Id) -> bool {
    unsafe { Rwidget_get_visibility(widget(id)) == R_VISIBLE }
}
fn enabled(id: Id) -> bool {
    let w = widget(match id {
        "settings.test" => "test",
        "updates.check" => "check",
        _ => id,
    });
    w == R_INVALID_ID || unsafe { Rwidget_is_enabled(w) != 0 }
}
unsafe fn string(ptr: *const std::ffi::c_char) -> String {
    if ptr.is_null() {
        String::new()
    } else {
        std::ffi::CStr::from_ptr(ptr).to_string_lossy().into_owned()
    }
}
fn label(id: Id) -> String {
    unsafe { string(Rlabel_get_text(widget(id))) }
}
unsafe fn item(w: Rid, kind: Kind, i: i32) -> String {
    if i < 0 {
        return String::new();
    }
    string(if kind == List { Rlist_view_get_item_text(w, i) } else { Rcombo_box_get_item_text(w, i) })
}
unsafe fn count(w: Rid, kind: Kind) -> i32 {
    if kind == List {
        Rlist_view_get_item_count(w)
    } else {
        Rcombo_box_get_item_count(w)
    }
}
unsafe fn selected(w: Rid, kind: Kind) -> i32 {
    if kind == List {
        Rlist_view_get_selected(w)
    } else {
        Rcombo_box_get_selected(w)
    }
}

pub fn queue(cmd: Command) {
    QUEUE.with_borrow_mut(|q| q.push_back(cmd))
}

pub fn dispatch() {
    while let Some(c) = QUEUE.with_borrow_mut(VecDeque::pop_front) {
        if !enabled(c.id) {
            continue;
        }
        let w = widget(c.id);
        unsafe {
            match c.kind {
                Button => (),
                Expand => Rexpander_set_expanded(w, (Rexpander_is_expanded(w) == 0) as i32),
                Switch => {
                    let on = !crate::checked(c.id);
                    if c.id == "overlay" && on && !win::confirm("Turn on the in-game overlay?\n\nAnti-cheat software could flag the overlay. No anti-cheat maker has approved it. A game could refuse to run or ban your account. Check your games’ rules before continuing.") { continue }
                    Rcheckbox_set_checked(w, on as i32);
                    if c.id == "overlay" {
                        crate::switch_overlay(on)
                    }
                }
                Choice | List => {
                    let values = (0..count(w, c.kind)).map(|i| item(w, c.kind, i)).collect::<Vec<_>>();
                    let Some(index) = editor::choose(c.title, &values, selected(w, c.kind)) else { continue };
                    if c.kind == List {
                        Rlist_view_set_selected(w, index)
                    } else {
                        Rcombo_box_set_selected(w, index)
                    }
                }
                Edit(limit) => {
                    let Some(value) = editor::edit(c.title, crate::input_text(c.id), limit, c.id == "token", None) else {
                        continue;
                    };
                    Rtext_input_set_text(w, cstr(&value).as_ptr());
                }
                Number(max) => {
                    let Some(value) = editor::edit(c.title, Rspin_box_get_value(w).to_string(), 5, false, Some(max)) else {
                        continue;
                    };
                    if let Ok(n) = value.parse::<u32>() {
                        Rspin_box_set_value(w, n as f64)
                    }
                }
            }
            // Programmatic Raven setters deliberately do not fire OnChanged.
            if !c.action.is_empty() {
                Raction_fire(cstr(c.action).as_ptr(), if w == R_INVALID_ID { crate::settings_window() } else { w })
            }
        }
    }
}

impl Form {
    fn section(&mut self, title: Id) {
        self.rows.push(Row::Section(title))
    }
    fn note(&mut self, text: impl Into<String>) {
        let text = text.into();
        if !text.is_empty() {
            self.rows.push(Row::Note(text))
        }
    }
    fn info(&mut self, id: Id) {
        self.note(label(id))
    }
    fn actions(&mut self, options: &[(Id, Id)]) {
        self.rows.push(Row::Actions(
            options
                .iter()
                .filter(|(_, a)| match *a {
                    "rec.retry" | "rec.source.remove" | "play.remove" | "rec.label.remove" | "t.run" => shown(a),
                    _ => true,
                })
                .map(|(title, a)| (button(title, a), enabled(a)))
                .collect(),
        ));
    }
    fn field(&mut self, id: Id, title: Id, kind: Kind, action: Id) -> bool {
        let w = widget(id);
        let mut active = enabled(id);
        let mut on = false;
        let text = unsafe {
            match kind {
                Switch => {
                    on = crate::checked(id);
                    String::new()
                }
                Expand => {
                    on = Rexpander_is_expanded(w) != 0;
                    String::new()
                }
                Choice | List => {
                    let n = count(w, kind);
                    active &= n > 0;
                    let i = selected(w, kind);
                    if n == 0 {
                        "None".into()
                    } else if i < 0 {
                        format!("Choose from {n}…")
                    } else {
                        item(w, kind, i)
                    }
                }
                Edit(_) if id == "token" => {
                    if crate::input_text(id).is_empty() {
                        String::new()
                    } else {
                        "••••••••".into()
                    }
                }
                Edit(_) => crate::input_text(id),
                Number(_) => Rspin_box_get_value(w).to_string(),
                Button => unreachable!(),
            }
        };
        self.rows.push(Row::Value(Command { id, title, kind, action }, text, on, active));
        on
    }
    fn settings(&mut self) {
        self.message = label("message");
        if shown("connection.draft") {
            self.draft = Some((button("Discard", "settings.discard"), button("Save", "settings.save")));
        }
        self.actions(&[
            ("Connection", "settings.connection"),
            ("Games", "settings.games"),
            ("Appearance", "settings.appearance"),
            ("Overlay", "settings.overlay"),
            ("System", "settings.system"),
        ]);
        self.section("Dashboard connection");
        self.info("connection");
        self.field("enabled", "Send matches to my dashboard", Switch, "");
        self.field("pc", "Name of this PC", Edit(64), "");
        if self.field("details", "Connection details", Expand, "") {
            self.note("Create an upload token in dashboard Settings and choose Connect this PC, or enter the details here. Test connection writes one test point.");
            self.field("url", "Upload address", Edit(256), "");
            self.field("org", "Organization", Edit(256), "");
            self.field("bucket", "Bucket", Edit(256), "");
            self.field("token", "Write-only token", Edit(4096), "");
        }
        if shown("setup") {
            self.actions(&[("Test connection", "settings.test"), ("Open setup guide", "dashboard.open")]);
        } else {
            self.actions(&[("Test connection", "settings.test")]);
        }
        self.section("Games");
        self.field("auto_play", "Record single-player Steam games", Switch, "settings.auto_play");
        self.note("For games with both modes, a play session starts after 3 minutes without an online match.");
        if self.field("steam", "Steam recording rules", Expand, "") {
            self.field("steam.game", "Steam game", Choice, "steam.pick");
            self.field("steam.mode", "Recording mode", Choice, "steam.mode");
            self.info("steam.about");
            if shown("steam.changed") {
                self.field("steam.list", "Games with custom rules", List, "");
                self.actions(&[("Back to automatic", "steam.reset")]);
            }
        }
        if self.field("programs", "Games from other stores", Expand, "") {
            self.field("play.exe", "Program (game.exe)", Edit(64), "");
            self.field("play.name", "Name to show", Edit(64), "");
            self.field("play.list", "Added games", List, "");
            self.actions(&[("Add", "play.add_program"), ("Remove", "play.remove")]);
        }
        self.section("Appearance");
        self.field("theme", "Theme", Choice, "settings.theme");
        self.field("accent", "Accent colour", Choice, "settings.accent");
        self.section("In-game overlay");
        self.field("overlay", "Show CPU, GPU, FPS and ping", Switch, "");
        self.note("Preview the overlay here. Anti-cheat software could flag it.");
        self.field("overlay.pos", "Position", Choice, "settings.overlay_pos");
        self.field("hotkey", "Shortcut (e.g. Ctrl+Shift+F10)", Edit(32), "settings.hotkey");
        self.section("System");
        if shown("autostart.row") {
            self.field("autostart", "Start when I sign in", Switch, "settings.autostart");
        }
        self.field("updates", "Install updates while no game is running", Switch, "settings.updates");
        if shown("check") {
            self.actions(&[("Check for updates", "updates.check")]);
        }
        self.note("Diagnostics include versions, helper status and sensor readings. Review the local file before sharing.");
        self.actions(&[("Export diagnostics…", "diagnostics.export")]);
        self.note(concat!("PlayScope   ·   ", env!("CARGO_PKG_VERSION")));
    }
    fn videos(&mut self) {
        self.message = label("rec.message");
        if shown("rec.draft") {
            self.draft = Some((button("Discard", "rec.discard"), button("Save", "rec.save")));
        }
        self.info("rec.title");
        self.info("rec.detail");
        if shown("rec.transfer") {
            self.info("rec.current");
            self.rows.push(Row::Progress(unsafe { Rprogress_bar_get_value(widget("rec.bar")) }));
            self.info("rec.speed");
        }
        if shown("rec.stats") {
            self.rows.push(Row::Stats([
                (label("rec.pending.label"), label("rec.pending")),
                ("Archived".into(), label("rec.archived")),
                ("Reclaimed".into(), label("rec.reclaimed")),
            ]));
        }
        if shown("rec.problem") {
            self.info("rec.problem.text")
        }
        if shown("rec.history.box") {
            self.field("rec.history", "Transfer history", List, "");
            if shown("rec.selected") {
                self.info("rec.selected")
            }
            self.actions(&[("Open share", "rec.open"), ("Retry transfers", "rec.retry")]);
        }
        self.section("Recording Manager");
        self.field("rec.enabled", "Archive recordings to a network share", Switch, "rec.enabled");
        self.note("Transfers pause during online matches. Save folder and naming changes before turning archiving on.");
        self.field("rec.dest", "Network share", Edit(260), "rec.preview");
        self.actions(&[("Browse…", "rec.dest.browse"), ("Test", "rec.test")]);
        self.field("rec.sources", "Recording folders", List, "");
        self.actions(&[("Add folder…", "rec.source.browse"), ("Remove", "rec.source.remove")]);
        if shown("rec.found.row") {
            self.field("rec.found", "Detected folders", Choice, "");
            self.actions(&[("Add found folder", "rec.found.add")]);
        }
        self.section("Names and retention");
        self.field("rec.naming", "Names on the share", Choice, "rec.naming");
        if shown("rec.custom") {
            self.note("Use {Game} {Season} {Version} {Build} {Date} {Time} {Map} {Mode} {Driver} {GPU} {PC} {FPS} {Original}.");
            self.field("rec.folders", "Folders", Edit(200), "rec.preview");
            self.field("rec.file", "File name", Edit(200), "rec.preview");
        }
        self.info("rec.preview");
        self.info("rec.preview.unknown");
        self.field("rec.after", "After archiving", Choice, "rec.after");
        if shown("rec.days.row") {
            self.field("rec.days", "Days to keep on this PC", Number(3650), "");
            self.note("0 deletes the original immediately after verification. Originals are only removed while the verified copy is on the share.");
        }
        if self.field("rec.more", "More settings", Expand, "") {
            self.field("rec.cooldown", "Minutes to wait after a match", Number(60), "");
            self.field("rec.undetected", "Games with undetected matches", Choice, "");
            self.field("rec.games", "Wait while any game is running", Switch, "");
            self.field("rec.limit", "Speed limit in MB/s (0 for none)", Number(10000), "");
            self.field("rec.fallback", "Name for unknown games", Edit(200), "rec.preview");
            self.section("Seasons and versions");
            self.note("Each rule overrides the detected label from its start date until the next rule.");
            self.field("rec.label.game", "Game", Edit(64), "");
            self.field("rec.label.kind", "Kind", Choice, "");
            self.field("rec.label.from", "From (YYYY-MM-DD)", Edit(10), "");
            self.field("rec.label.name", "Name", Edit(64), "");
            self.field("rec.labels", "Saved labels", List, "");
            self.actions(&[("Add", "rec.label.add"), ("Remove", "rec.label.remove")]);
        }
    }
    fn tuning(&mut self) {
        self.info("t.gpu");
        self.info("t.settings");
        self.actions(&[("Read settings", "t.refresh")]);
        self.info("t.stage");
        self.info("t.next");
        if shown("t.setup") {
            self.field("t.goal", "Goal", Choice, "");
            self.field("t.loss", "Maximum score loss", Choice, "");
        }
        if shown("t.base") {
            self.field("t.base", "Baseline", Choice, "");
        }
        if shown("t.setup") {
            self.actions(&[("Start tuning", "t.start")]);
        }
        if shown("t.active") {
            let pause = RESULTS.with_borrow(|r| if r.0 { "Resume" } else { "Pause" });
            self.actions(&[(pause, "t.pause"), ("Stop", "t.stop"), ("Finish and review", "t.finish")]);
        }
        self.info("t.message");
        self.info("t.test");
        self.rows.push(Row::Stats([
            ("Baseline".into(), label("t.score0")),
            ("Latest".into(), label("t.score1")),
            ("Best observed".into(), label("t.score2")),
        ]));
        RESULTS.with_borrow(|r| {
            if !r.1.is_empty() {
                self.rows.push(Row::Plot(r.1.clone()))
            }
        });
        for id in ["t.delta", "t.review", "t.validation"] {
            self.info(id);
        }
        self.actions(&[("Save profile", "t.profile"), ("Export results", "t.export"), ("Run Time Spy", "t.run")]);
        if shown("t.enterprise") {
            self.note(
                "Enterprise · Up to 3 Time Spy tests in 30 minutes with unchanged settings. Cancel a running test in 3DMark.",
            );
            self.actions(&[("Run 3 tests", "t.repeat"), ("Stop after this test", "t.cancel")]);
        }
        self.section("Hardware controls");
        self.note("Manual mode · Make changes in your tuning utility. Assisted and Automatic require verified controls and rollback for this GPU and driver.");
        self.info("t.caps");
        self.field("t.history", "Benchmarks and incidents", List, "");
        self.section("Practice with a simulated GPU");
        self.note("Simulated RX 9070 XT · Efficiency · −70 to 0 mV. Up to 8 trials or 5 minutes. Stops at 85 °C, 330 W, sensor loss, regression or diminishing returns. Restores the simulated original. No physical changes.");
        self.actions(&[("Start assisted demo", "t.assist"), ("Authorise automatic demo", "t.auto")]);
        self.info("t.lab");
        self.actions(&[("Apply simulated step", "t.step"), ("Pause / resume", "t.hold"), ("Stop / reset", "t.reset")]);
        self.section("Invitations");
        self.actions(&[("Maybe later", "t.later"), ("Don't ask again", "t.never")]);
        for (id, title) in
            ["t.pref0", "t.pref1", "t.pref2", "t.pref3", "t.pref4", "t.pref5", "t.pref6"].into_iter().zip(ui::TUNE_NOTICES)
        {
            self.field(id, title, Switch, "");
        }
        self.actions(&[("Save notification preferences", "t.prefs")]);
    }
}

pub fn read(page: Page) -> Form {
    let mut f = Form::default();
    match page {
        Page::Settings => f.settings(),
        Page::Tuning => f.tuning(),
        Page::Recordings => f.videos(),
        _ => (),
    }
    f
}
