//! What the pages are told. The same as in the app's src/ui.rs, which this replaces once every page is here.
use crate::appearance::Tone;
use std::path::PathBuf;

/// How many results a game's card shows, and how long the chart is.
pub const SQUARES: usize = 34;
pub const CHART_SECONDS: usize = 120;

#[derive(Clone, PartialEq, Default)]
pub struct View {
    pub dot: Tone,
    pub title: String,
    pub subtitle: String,
    pub place: String,         // "Online match · Sydney", "Single-player session"
    pub live: Option<Live>,
    pub recap: Option<Recap>,
    pub shelf: Vec<Game>,      // the games of the last 7 days, most recent first
    pub recent: Vec<Row>,      // newest first
    pub totals: Option<Totals>,
    pub link: Link,
    pub connected: bool, // recent heartbeat reply and no upload error
    pub dashboard: bool, // there is one to open
    pub idle: bool, // no game is running and nothing is wrong
    pub fps_notice: Option<(String, bool)>, // why FPS isn't recorded, and whether to offer to fix it
    pub dashboard_notice: Option<String>, // the dashboard is out of date
    pub setup: bool, // nobody has connected one yet, or chosen to do without
    pub pc: String,
}

/// The status bar: how things are with the dashboard.
#[derive(Clone, PartialEq, Default)]
pub struct Link { pub tone: Tone, pub text: String, pub detail: String, pub error: String } // error: what the server said, for Settings

/// The match being played. None shows as a dash.
#[derive(Clone, PartialEq, Default)]
pub struct Live {
    pub seconds: u64,
    pub fps: Option<f64>,
    pub low: Option<f64>,
    pub gpu_temp: Option<f64>,
    pub cpu_temp: Option<f64>,
    pub ping: Option<f64>,
    /// The ping is from the last router before the server, which never answered.
    pub ping_estimated: bool,
    pub spikes: u64,
    pub loss_pct: f64,
    pub event: String,
    pub chart: Vec<Option<f64>>, // frames in each second, oldest first, at most CHART_SECONDS
    pub play: bool, // a play session of a chosen game: no network to show
}

/// A recorded match or play session. `day` is the heading it goes under.
#[derive(Clone, PartialEq)]
pub struct Row { pub day: String, pub game: String, pub when: String, pub duration: String, pub detail: String, pub fps: String, pub network: String, pub network_color: Tone, pub thumbnail: Option<PathBuf> }

/// The latest session.
#[derive(Clone, PartialEq)]
pub struct Recap {
    pub games: usize,
    pub best: Option<f64>,
    pub affected: usize,
    pub online: usize,
    pub started: String,
    pub when: String,
    pub fps: Option<f64>,
    pub spikes: u64,
    pub count: usize,
    pub count_label: String,
}

/// The last 7 days.
#[derive(Clone, PartialEq)]
pub struct Totals { pub count: usize, pub count_label: String, pub time: String, pub fps: Option<f64> }

/// A game and its matches in the last 7 days.
#[derive(Clone, PartialEq)]
pub struct Game {
    pub name: String,
    pub summary: String,
    pub fps: Option<f64>,
    pub art: Option<PathBuf>,
    pub matches: Vec<(Option<bool>, String)>, // newest last, at most SQUARES: without lag spikes (None for a play session), and what it says when pointed at
}

pub fn clock(seconds: u64) -> String {
    let (h, m, s) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m}:{s:02}") }
}

pub fn number(value: Option<f64>, unit: &str) -> String { value.map_or("–".into(), |v| format!("{v:.0}{unit}")) }

pub fn initials(name: &str) -> String { name.split_whitespace().filter_map(|w| w.chars().find(|c| c.is_alphanumeric())).take(2).collect::<String>().to_uppercase() }
