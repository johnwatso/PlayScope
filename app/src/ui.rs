//! The window: a sidebar, four pages (Overview, Activity, Recordings, Settings) and a status bar, and how a View is shown on them.
//! It knows nothing about capturing, so that scripts/preview-ui.sh can draw it on any computer.
use raven::*;
use crate::appearance::{Look, Tone};
use std::path::PathBuf;

type Rgb = (f32, f32, f32);
fn rgb(c: u32) -> Rgb { let part = |shift: u32| (c >> shift & 255) as f32 / 255.0; (part(16), part(8), part(0)) }
fn hex(c: u32) -> String { format!("#{c:06X}") }

/// How many recent matches the Activity page lists, and how many games it shows.
pub const ROWS: usize = 40;
pub const GAMES: usize = 6;
/// The matches shown as squares for each game on Activity, and on Overview.
pub const SQUARES: usize = 34;
const PLAYED: usize = 2;
const PLAYED_SQUARES: usize = 18;
pub const CHART_SECONDS: usize = 120;
/// Narrower than this, the sidebar shows only its icons.
const COMPACT_BELOW: f32 = 820.0;
pub const SIZE: (i32, i32) = (900, 640);
const MIN_SIZE: (i32, i32) = (720, 540);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page { Overview, Activity, Recordings, Settings }

impl Page {
    pub const ALL: [Page; 4] = [Page::Overview, Page::Activity, Page::Recordings, Page::Settings];
    fn key(self) -> &'static str { match self { Page::Overview => "overview", Page::Activity => "activity", Page::Recordings => "recordings", Page::Settings => "settings" } }
    pub fn action(self) -> String { format!("nav.{}", self.key()) }
}

#[derive(Clone, PartialEq, Default)]
pub struct View {
    pub dot: Tone,
    pub title: String,
    pub subtitle: String,
    pub art: Option<PathBuf>,  // of the game being played
    pub place: String,         // "Online match · Sydney", "Single-player session"
    pub live: Option<Live>,
    pub recap: Option<Recap>,
    pub shelf: Vec<Game>,      // the games of the last 7 days, most played first
    pub recent: Vec<Row>,      // newest first
    pub totals: Option<Totals>,
    pub link: Link,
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
pub struct Row { pub day: String, pub game: String, pub when: String, pub fps: String, pub network: String, pub network_color: Tone, pub art: Option<PathBuf> }

/// The Recordings page: what Recording Manager is doing, and what it has done.
#[derive(Clone, PartialEq, Default)]
pub struct Recordings {
    pub on: bool,
    pub tone: Tone,
    pub title: String,
    pub detail: String,
    /// The recording being copied or checked, how far (0 to 1), and "1.2 GB of 3.4 GB · 85 MB/s".
    pub transfer: Option<(String, f32, String)>,
    pub pending: String,
    pub pending_label: String,
    pub archived: String,
    pub reclaimed: String,
    /// Newest first, a line each.
    pub history: Vec<String>,
    /// Recordings it gave up on, which Retry starts again.
    pub failed: usize,
    /// Something to fix, in words that say how.
    pub problem: Option<String>,
}

/// The latest session.
#[derive(Clone, PartialEq)]
pub struct Recap { pub when: String, pub fps: Option<f64>, pub spikes: u64, pub count: usize, pub count_label: String, pub network: bool } // network: it had online matches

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

/// Behind the initials of a game without a picture.
const TILES: [Rgb; 5] = [(0.36, 0.16, 0.10), (0.15, 0.22, 0.29), (0.24, 0.20, 0.54), (0.03, 0.31, 0.25), (0.44, 0.17, 0.07)];

fn initials(name: &str) -> String { name.split_whitespace().filter_map(|w| w.chars().find(|c| c.is_alphanumeric())).take(2).collect::<String>().to_uppercase() }

// ---------- icons ----------
// Outlines in the style of Lucide (ISC licence), the set Raven's own icons come from. Drawn in the colour of the text.

const ICONS: &[(&str, &str)] = &[
    ("logo", r#"<circle cx="12" cy="12" r="9.5"/><circle cx="12" cy="12" r="5.5"/><circle cx="12" cy="12" r="1.5"/>"#),
    ("overview", r#"<rect width="7" height="7" x="3" y="3" rx="1.5"/><rect width="7" height="7" x="14" y="3" rx="1.5"/><rect width="7" height="7" x="14" y="14" rx="1.5"/><rect width="7" height="7" x="3" y="14" rx="1.5"/>"#),
    ("activity", r#"<circle cx="12" cy="12" r="9.5"/><path d="M12 7v5l3.5 2"/>"#),
    ("settings", r#"<path d="M9.671 4.136a2.34 2.34 0 0 1 4.659 0 2.34 2.34 0 0 0 3.319 1.915 2.34 2.34 0 0 1 2.33 4.033 2.34 2.34 0 0 0 0 3.831 2.34 2.34 0 0 1-2.33 4.033 2.34 2.34 0 0 0-3.319 1.915 2.34 2.34 0 0 1-4.659 0 2.34 2.34 0 0 0-3.32-1.915 2.34 2.34 0 0 1-2.33-4.033 2.34 2.34 0 0 0 0-3.831A2.34 2.34 0 0 1 6.35 6.051a2.34 2.34 0 0 0 3.319-1.915"/><circle cx="12" cy="12" r="3"/>"#),
    ("monitor", r#"<rect width="20" height="14" x="2" y="3" rx="2"/><path d="M8 21h8M12 17v4"/>"#),
    ("ready", r#"<circle cx="12" cy="12" r="9.5"/><path d="m7.75 12.25 2.75 2.75 5.75-6"/>"#),
    ("radar", r#"<path d="M19.07 4.93A10 10 0 0 0 6.99 3.34"/><path d="M4 6h.01"/><path d="M2.29 9.62A10 10 0 1 0 21.31 8.35"/><path d="M16.24 7.76A6 6 0 1 0 8.23 16.67"/><path d="M12 18h.01"/><path d="M17.99 11.66A6 6 0 0 1 15.77 16.67"/><circle cx="12" cy="12" r="2"/><path d="m13.41 10.59 5.66-5.66"/>"#),
    ("fps", r#"<path d="M4 20v-3M9 20v-7M14 20V9M19 20V4"/>"#),
    ("warning", r#"<path d="m21.73 18-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 4 21h16a2 2 0 0 0 1.73-3"/><path d="M12 9v4"/><path d="M12 17h.01"/>"#),
    ("gamepad", r#"<path d="M6 11h4M8 9v4M15 12h.01M18 10h.01"/><path d="M17.32 5H6.68a4 4 0 0 0-3.978 3.59C2.604 9.416 2 14.456 2 16a3 3 0 0 0 3 3c1 0 1.5-.5 2-1l1.414-1.414A2 2 0 0 1 9.828 16h4.344a2 2 0 0 1 1.414.586L17 18c.5.5 1 1 2 1a3 3 0 0 0 3-3c0-1.545-.604-6.584-.685-7.258A4 4 0 0 0 17.32 5z"/>"#),
    ("time", r#"<circle cx="12" cy="12" r="9.5"/><path d="M12 7v5l3.5 2"/>"#),
    ("cpu", r#"<rect width="14" height="14" x="5" y="5" rx="2"/><rect width="6" height="6" x="9" y="9" rx="1"/><path d="M9 2v3M15 2v3M9 19v3M15 19v3M2 9h3M2 15h3M19 9h3M19 15h3"/>"#),
    ("gpu", r#"<rect width="20" height="12" x="2" y="6" rx="2"/><circle cx="9" cy="12" r="3"/><path d="M15 10h3M15 14h3M6 18v2M10 18v2"/>"#),
    ("bolt", r#"<path d="M13 2 4 14h8l-1 8 9-12h-8z"/>"#),
    ("cloud", r#"<path d="M12 13v8"/><path d="M4 14.899A7 7 0 1 1 15.71 8h1.79a4.5 4.5 0 0 1 2.5 8.242"/><path d="m8 17 4-4 4 4"/>"#),
    ("arrow", r#"<path d="M5 12h14M12 5l7 7-7 7"/>"#),
    ("open", r#"<path d="M15 3h6v6M10 14 21 3M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6"/>"#),
    // Lucide 1.8.0 hard-drive-upload.
    ("recordings", r#"<path d="m16 6-4-4-4 4"/><path d="M12 2v8"/><rect width="20" height="8" x="2" y="14" rx="2"/><path d="M6 18h.01"/><path d="M10 18h.01"/>"#),
];

/// Makes `icons/NAME.svg` available to the window. Once, before it is made.
fn register_icons() {
    static DONE: std::sync::Once = std::sync::Once::new();
    DONE.call_once(|| for (name, body) in ICONS {
        let svg = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round">{body}</svg>"#);
        unsafe { Rfile_register_memory(cstr(&format!("icons/{name}.svg")).as_ptr(), svg.as_ptr() as *const _, svg.len(), 1); }
    });
}

fn icon(name: &str, size: u32, extra: &str) -> String {
    format!(r#"<Image Source="icons/{name}.svg" Width="{size}" Height="{size}" Slot.VAlign="Center" HitTestable="false" {extra}/>"#)
}

// ---------- the look ----------

/// Headings are in Segoe UI Semibold where Windows has it. Elsewhere, such as in the preview, in the regular font.
fn semibold() -> String {
    let path = std::path::Path::new(&std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into())).join(r"Fonts\seguisb.ttf");
    if cfg!(windows) && path.is_file() { format!(r#"Font="{}""#, path.display()) } else { String::new() }
}

/// Windows 11's look, light or dark, with PlayScope's colours. Loading it again changes the window.
fn theme_xml(look: Look) -> String {
    let (notice, alpha) = look.notice();
    format!(r##"
<Theme Name="PlayScope" Look="{name}" Accent="{accent}">
  <Colors Window="{window}" Panel="{card}" AccentText="{on_accent}" Text="{text}" Separator="{line}" Border="{line}"/>
  <Style Widget="Label" Class="muted" Text="{muted}"/>
  <Style Widget="Label" Class="accent" Text="{accent}"/>
  <Style Widget="Border" Class="sidebar" Panel="{sidebar}"/>
  <Style Widget="Border" Class="card" Panel="{card}"/>
  <Style Widget="Border" Class="raised" Panel="{raised}"/>
  <Style Widget="Border" Class="notice" Panel="{notice}"/>
  <Style Widget="Border" Class="line" Panel="{line}"/>
  <Style Widget="Button" Class="nav" State="Hovered" Background="{raised}"/>
  <Style Widget="Button" Class="selected" Background="{raised}"/>
  <Style Widget="Button" Class="selected" State="Hovered" Background="{raised}"/>
</Theme>"##, name = if look.dark { "WindowsDark" } else { "WindowsLight" }, accent = hex(look.accent()), on_accent = hex(look.on_accent()),
        window = hex(look.window()), card = hex(look.card()), text = hex(look.tone(Tone::Text)), line = hex(look.line()), muted = hex(look.muted()),
        sidebar = hex(look.sidebar()), raised = hex(look.raised()), notice = format!("#{notice:06X}{alpha:02X}"))
}

unsafe fn load_theme(look: Look) { Rtheme_load_from_memory(cstr(&theme_xml(look)).as_ptr(), 0); }

// ---------- what is in the window ----------

fn nav(page: Page, label: &str) -> String {
    let key = page.key();
    format!(r##"
      <Button Name="nav.{key}" Style="Flat" Class="nav" OnClicked="nav.{key}" Tooltip="{label}" Height="40">
        <HBox Spacing="12" Slot.HAlign="Left">
          <Border Name="nav.{key}.bar" CornerRadius="2" Visibility="Hidden" Slot.VAlign="Center"><Spacer Width="3" Height="18"/></Border>
          {icon}
          <Label Name="nav.{key}.label" Text="{label}" TextSize="14" Slot.VAlign="Center"/>
        </HBox>
      </Button>"##, icon = icon(key, 20, ""))
}

/// A number with what it is under it, and an icon before both.
fn stat(name: &str, icon_name: &str, label: &str, bold: &str) -> String {
    format!(r##"
        <Border Name="{name}.card" Class="card" CornerRadius="8" Padding="16,12" Slot.Fill="1">
          <HBox Spacing="12">
            {icon}
            <VBox Spacing="0" Slot.Fill="1">
              <Label Name="{name}" Text="–" TextSize="24" {bold}/>
              <Label Name="{name}.label" Text="{label}" TextSize="12" Class="muted"/>
            </VBox>
          </HBox>
        </Border>"##, icon = icon(icon_name, 22, &format!(r#"Name="{name}.icon""#)))
}

/// A reading of the match being played.
fn metric(name: &str, label: &str, bold: &str) -> String {
    format!(r##"
            <Border Name="{name}.tile" Class="raised" CornerRadius="6" Padding="12,8" Slot.Fill="1">
              <VBox Spacing="0">
                <Label Name="{name}" Text="–" TextSize="22" {bold}/>
                <Label Text="{label}" TextSize="12" Class="muted"/>
              </VBox>
            </Border>"##)
}

/// Its picture, or its initials on a colour.
fn cover(name: &str, width: u32, height: u32, text: u32) -> String {
    format!(r##"
          <Overlay Slot.VAlign="Top">
            <Border Name="{name}.tile" CornerRadius="6"><Spacer Width="{width}" Height="{height}"/></Border>
            <Label Name="{name}.initials" Text="" TextSize="{text}" Color="#EBEDF2" Slot.HAlign="Center" Slot.VAlign="Center"/>
            <Image Name="{name}.art" Width="{width}" Height="{height}" CornerRadius="6" Stretch="Cover"/>
          </Overlay>"##)
}

fn game_card(name: &str, squares: usize, art: (u32, u32), bold: &str) -> String {
    let squares: String = (0..squares).map(|i| format!(r##"<Border Name="{name}.{i}" CornerRadius="3" Visibility="Collapsed"><Spacer Width="12" Height="12"/></Border>"##)).collect();
    format!(r##"
      <Border Name="{name}" Class="card" CornerRadius="8" Padding="12" Visibility="Collapsed">
        <HBox Spacing="16">
          {cover}
          <VBox Spacing="2" Slot.Fill="1">
            <HBox Spacing="12">
              <VBox Spacing="2" Slot.Fill="1">
                <Label Name="{name}.name" Text="" TextSize="16" {bold}/>
                <Label Name="{name}.summary" Text="" TextSize="13" Class="muted"/>
              </VBox>
              <VBox Name="{name}.fps.box" Spacing="0">
                <Label Name="{name}.fps" Text="" TextSize="22" Slot.HAlign="Right" {bold}/>
                <Label Text="Avg FPS" TextSize="12" Class="muted" Slot.HAlign="Right"/>
              </VBox>
            </HBox>
            <WrapBox Spacing="4" Slot.Padding="0,8,0,0">{squares}</WrapBox>
          </VBox>
        </HBox>
      </Border>"##, cover = cover(name, art.0, art.1, if art.0 > 60 { 22 } else { 16 }))
}

fn heading(title: &str, lead: &str, bold: &str) -> String {
    format!(r##"
      <VBox Spacing="2">
        <Label Text="{title}" TextSize="26" {bold}/>
        <Label Text="{lead}" TextSize="13" Class="muted" Wrap="true"/>
      </VBox>"##)
}

fn notices() -> String {
    r##"
      <Border Name="notice" CornerRadius="8" Class="notice" Padding="16,12" Visibility="Collapsed">
        <HBox Spacing="12">
          <Image Source="icons/warning.svg" Width="20" Height="20" Name="notice.icon" Slot.VAlign="Center"/>
          <Label Name="notice.text" Text="" TextSize="13" Wrap="true" Slot.Fill="1" Slot.VAlign="Center"/>
          <Button Name="notice.fix" Text="Fix" OnClicked="fps.fix" Slot.VAlign="Center"/>
        </HBox>
      </Border>
      <Border Name="outdated" CornerRadius="8" Class="notice" Padding="16,12" Visibility="Collapsed">
        <HBox Spacing="12">
          <Image Source="icons/warning.svg" Width="20" Height="20" Name="outdated.icon" Slot.VAlign="Center"/>
          <Label Name="outdated.text" Text="" TextSize="13" Wrap="true" Slot.Fill="1" Slot.VAlign="Center"/>
          <Button Text="Open dashboard settings" OnClicked="dashboard.settings" Slot.VAlign="Center"/>
        </HBox>
      </Border>"##.into()
}

fn overview_xml(bold: &str) -> String {
    let played: String = (0..PLAYED).map(|i| game_card(&format!("played{i}"), PLAYED_SQUARES, (64, 96), bold)).collect();
    format!(r##"
    <ScrollBox Name="page.overview">
     <VBox Spacing="20" Slot.Padding="28,24,28,28">
      {heading}
      <Border Name="hero" Class="card" CornerRadius="8" Padding="20,18">
        <HBox Spacing="18">
          <Image Name="hero.ready" Source="icons/ready.svg" Width="52" Height="52" Slot.VAlign="Center"/>
          <Image Name="hero.waiting" Source="icons/radar.svg" Width="52" Height="52" Slot.VAlign="Center" Visibility="Collapsed"/>
          <Image Name="hero.error" Source="icons/warning.svg" Width="52" Height="52" Slot.VAlign="Center" Visibility="Collapsed"/>
          <VBox Spacing="3" Slot.Fill="1" Slot.VAlign="Center">
            <Label Name="hero.title" Text="" TextSize="22" {bold}/>
            <Label Name="hero.text" Text="" TextSize="13" Class="muted" Wrap="true"/>
          </VBox>
          <Border Name="hero.dot" CornerRadius="5" Slot.VAlign="Center"><Spacer Width="10" Height="10"/></Border>
        </HBox>
      </Border>
      <VBox Name="live" Spacing="12" Visibility="Collapsed">
        <Border Class="card" CornerRadius="8" Padding="18">
          <VBox Spacing="14">
            <HBox Spacing="10">
              <Border Name="live.dot" CornerRadius="5" Slot.VAlign="Center"><Spacer Width="10" Height="10"/></Border>
              <Label Name="live.state" Text="" TextSize="15" Class="accent" Slot.Fill="1" Slot.VAlign="Center" {bold}/>
              <Label Name="live.time" Text="" TextSize="15" Slot.VAlign="Center"/>
            </HBox>
            <HBox Spacing="16">
              {cover}
              <VBox Spacing="2" Slot.Fill="1">
                <Label Name="live.game" Text="" TextSize="22" {bold}/>
                <Label Name="live.place" Text="" TextSize="13" Class="muted"/>
                <Spacer Height="6" Slot.Fill="1"/>
                <HBox Spacing="10">{fps}{low}{ping}{loss}</HBox>
              </VBox>
            </HBox>
          </VBox>
        </Border>
        <Border Name="chart.card" Class="card" CornerRadius="8" Padding="16,12">
          <VBox Spacing="6">
            <HBox><Label Text="Frame rate" TextSize="14" Slot.Fill="1" {bold}/><Label Text="Last 2 minutes" TextSize="12" Class="muted"/></HBox>
            <Plot Name="chart" Height="130" Legend="Hidden"/>
            <Label Name="chart.none" Text="The frame rate shows here once the game's frames are counted." TextSize="12" Class="muted" Visibility="Collapsed"/>
          </VBox>
        </Border>
        <HBox Spacing="12">{gpu}{cpu}{spikes}</HBox>
        <Label Name="event" Text="" TextSize="12" Class="muted"/>
      </VBox>
      {notices}
      <Border Name="setup.card" CornerRadius="8" Class="card" Padding="18" Visibility="Collapsed">
        <VBox Spacing="10">
          <Label Text="Connect your dashboard" TextSize="16" {bold}/>
          <Label Text="It keeps every match, and compares drivers, tuning and PCs. This PC only keeps the last 7 days." TextSize="13" Wrap="true"/>
          <Label Text="Already have one? Open it in a browser on this PC, go to PCs and choose Connect this PC." TextSize="13" Class="muted" Wrap="true"/>
          <HBox Spacing="8">
            <Button Text="Set up a dashboard" Style="Primary" OnClicked="dashboard.open"/>
            <Button Text="Use without one" OnClicked="setup.skip"/>
          </HBox>
        </VBox>
      </Border>
      <VBox Name="last" Spacing="10">
        <HBox><Label Text="Last session" TextSize="16" Slot.Fill="1" {bold}/><Label Name="last.when" Text="" TextSize="13" Class="muted" Slot.VAlign="Center"/></HBox>
        <HBox Spacing="12">{last_fps}{last_spikes}{last_count}</HBox>
      </VBox>
      <VBox Name="played" Spacing="10">
        <HBox>
          <Label Text="Recently played" TextSize="16" Slot.Fill="1" Slot.VAlign="Center" {bold}/>
          <Button Style="Flat" OnClicked="nav.activity">
            <HBox Spacing="6"><Label Text="View activity" TextSize="13" Class="accent" Slot.VAlign="Center"/>{arrow}</HBox>
          </Button>
        </HBox>
        {played}
      </VBox>
      <Border Name="overview.empty" Class="card" CornerRadius="8" Padding="20" Visibility="Collapsed">
        <VBox Spacing="6">
          <Label Text="Nothing recorded yet" TextSize="16" {bold}/>
          <Label Text="Your matches and play sessions appear here with their frame rate and lag spikes. Online matches and Steam games are found by themselves." TextSize="13" Class="muted" Wrap="true"/>
          <HBox Slot.Padding="0,6,0,0"><Button Text="Choose games" OnClicked="nav.settings"/></HBox>
        </VBox>
      </Border>
     </VBox>
    </ScrollBox>"##,
        heading = heading("Overview", "What PlayScope is recording on this PC, and your latest games.", bold),
        cover = cover("live", 84, 126, 26), notices = notices(),
        fps = metric("fps", "FPS", bold), low = metric("low", "1% low", bold), ping = metric("ping", "Ping", bold), loss = metric("loss", "Packet loss", bold),
        gpu = stat("gpu", "gpu", "GPU temperature", bold), cpu = stat("cpu", "cpu", "CPU temperature", bold), spikes = stat("spikes", "bolt", "Lag spikes", bold),
        last_fps = stat("last.fps", "fps", "Average FPS", bold), last_spikes = stat("last.spikes", "warning", "Lag spikes", bold), last_count = stat("last.count", "gamepad", "Matches", bold),
        arrow = icon("arrow", 16, r#"Name="activity.arrow""#))
}

fn activity_xml(bold: &str) -> String {
    let games: String = (0..GAMES).map(|i| game_card(&format!("game{i}"), SQUARES, (48, 72), bold)).collect();
    let rows: String = (0..ROWS).map(|i| format!(r##"
        <VBox Name="row{i}" Spacing="0" Visibility="Collapsed">
          <Label Name="row{i}.day" Text="" TextSize="13" Class="muted" Slot.Padding="2,14,0,8" Visibility="Collapsed" {bold}/>
          <Border Name="row{i}.box" Class="card" Padding="14,10">
            <HBox Spacing="12">
              {cover}
              <VBox Spacing="1" Slot.Fill="1" Slot.VAlign="Center"><Label Name="row{i}.game" Text="" TextSize="14"/><Label Name="row{i}.when" Text="" TextSize="12" Class="muted"/></VBox>
              <VBox Spacing="1" Slot.VAlign="Center"><Label Name="row{i}.fps" Text="" TextSize="14" Slot.HAlign="Right"/><Label Name="row{i}.network" Text="" TextSize="12" Slot.HAlign="Right"/></VBox>
            </HBox>
          </Border>
          <Border Name="row{i}.line" Class="line" Visibility="Collapsed"><Spacer Height="1"/></Border>
        </VBox>"##, cover = cover(&format!("row{i}"), 28, 42, 11))).collect();
    format!(r##"
    <ScrollBox Name="page.activity">
     <VBox Spacing="20" Slot.Padding="28,24,28,28">
      {heading}
      <HBox Name="totals" Spacing="12">{count}{time}{fps}</HBox>
      <VBox Name="games" Spacing="10">
        <Label Text="Games" TextSize="16" {bold}/>
        {games}
      </VBox>
      <VBox Name="history" Spacing="0">
        <Label Text="Recent matches" TextSize="16" {bold}/>
        {rows}
      </VBox>
      <Border Name="activity.empty" Class="card" CornerRadius="8" Padding="20" Visibility="Collapsed">
        <VBox Spacing="6">
          <Label Text="No matches in the last 7 days" TextSize="16" {bold}/>
          <Label Text="Each match and play session is listed here once it ends, with its frame rate and lag spikes." TextSize="13" Class="muted" Wrap="true"/>
        </VBox>
      </Border>
     </VBox>
    </ScrollBox>"##,
        heading = heading("Activity", "The last 7 days on this PC. Your dashboard keeps every match.", bold),
        count = stat("total.count", "gamepad", "Matches", bold), time = stat("total.time", "time", "Play time", bold), fps = stat("total.fps", "fps", "Average FPS", bold))
}

/// A row of a settings group: what it is on the left, its control on the right.
fn setting(title: &str, text: &str, control: &str) -> String {
    let text = if text.is_empty() { String::new() } else { format!(r#"<Label Text="{text}" TextSize="12" Class="muted" Wrap="true"/>"#) };
    format!(r##"
        <Border Class="card" CornerRadius="6" Padding="16,12">
          <HBox Spacing="16">
            <VBox Spacing="2" Slot.Fill="1" Slot.VAlign="Center"><Label Text="{title}" TextSize="14"/>{text}</VBox>
            {control}
          </HBox>
        </Border>"##)
}

fn group(title: &str, rows: &str, bold: &str) -> String {
    format!(r##"
      <VBox Spacing="3">
        <Label Text="{title}" TextSize="15" Slot.Padding="2,8,0,6" {bold}/>
        {rows}
      </VBox>"##)
}

/// A label over the control it names, for the forms on the Recordings page.
fn field(label: &str, control: &str) -> String {
    format!(r##"<VBox Spacing="4" Slot.Fill="1"><Label Text="{label}" TextSize="12"/>{control}</VBox>"##)
}

fn recordings_xml(bold: &str) -> String {
    let status = format!(r##"
      <Border Name="rec.hero" Class="card" CornerRadius="8" Padding="20,18">
        <VBox Spacing="14">
          <HBox Spacing="18">
            {icon}
            <VBox Spacing="3" Slot.Fill="1" Slot.VAlign="Center">
              <Label Name="rec.title" Text="" TextSize="20" {bold}/>
              <Label Name="rec.detail" Text="" TextSize="13" Class="muted" Wrap="true"/>
            </VBox>
            <Border Name="rec.dot" CornerRadius="5" Slot.VAlign="Center"><Spacer Width="10" Height="10"/></Border>
          </HBox>
          <VBox Name="rec.transfer" Spacing="6" Visibility="Collapsed">
            <HBox Spacing="12"><Label Name="rec.current" Text="" TextSize="13" Slot.Fill="1"/><Label Name="rec.speed" Text="" TextSize="13" Class="muted"/></HBox>
            <ProgressBar Name="rec.bar" Value="0"/>
          </VBox>
        </VBox>
      </Border>
      <HBox Name="rec.stats" Spacing="12">{pending}{archived}{reclaimed}</HBox>
      <Border Name="rec.problem" CornerRadius="8" Class="notice" Padding="16,12" Visibility="Collapsed">
        <HBox Spacing="12">
          <Image Source="icons/warning.svg" Width="20" Height="20" Name="rec.problem.icon" Slot.VAlign="Center"/>
          <Label Name="rec.problem.text" Text="" TextSize="13" Wrap="true" Slot.Fill="1" Slot.VAlign="Center"/>
        </HBox>
      </Border>
      <VBox Name="rec.history.box" Spacing="8">
        <HBox Spacing="8">
          <Label Text="Recent transfers" TextSize="16" Slot.Fill="1" Slot.VAlign="Center" {bold}/>
          <Button Name="rec.retry" Text="Retry failed" OnClicked="rec.retry" Slot.VAlign="Center"/>
          <Button Text="Open share" OnClicked="rec.open" Slot.VAlign="Center"/>
        </HBox>
        <ListView Name="rec.history" Height="150"/>
        <Label Name="rec.history.none" Text="Nothing has been archived yet." TextSize="12" Class="muted"/>
      </VBox>"##,
        icon = icon("recordings", 44, r#"Name="rec.icon""#),
        pending = stat("rec.pending", "time", "Waiting", bold), archived = stat("rec.archived", "recordings", "Archived", bold),
        reclaimed = stat("rec.reclaimed", "bolt", "Space freed on this PC", bold));
    let manager = setting("Archive recordings to a network share",
        "Off until you turn it on. Recordings go straight from this PC to the share, never to the dashboard, and are copied, not moved, unless you choose otherwise below.",
        r#"<Checkbox Name="rec.enabled" Style="Switch" OnChanged="rec.enabled" Slot.VAlign="Center"/>"#);
    let setup = format!(r##"
        <Border Class="card" CornerRadius="6" Padding="16,12">
          <VBox Spacing="8">
            <Label Text="Network share" TextSize="14"/>
            <Label Text="Its network address, such as \\NAS\Gameplay, or a folder on a mapped drive. PlayScope opens it as you do in File Explorer, with the passwords you saved there." TextSize="12" Class="muted" Wrap="true"/>
            <HBox Spacing="8">
              <TextInput Name="rec.dest" Placeholder="\\NAS\Gameplay" MaxLength="260" Height="34" Slot.Fill="1" OnChanged="rec.preview"/>
              <Button Text="Browse…" OnClicked="rec.dest.browse"/>
              <Button Name="rec.test" Text="Test" OnClicked="rec.test"/>
            </HBox>
          </VBox>
        </Border>
        <Border Class="card" CornerRadius="6" Padding="16,12">
          <VBox Spacing="8">
            <Label Text="Recording folders" TextSize="14"/>
            <Label Text="Where Radeon ReLive, NVIDIA, OBS and Discord save recordings on this PC are added for you. Folders inside them are included, and a recording is copied once its program has finished writing it." TextSize="12" Class="muted" Wrap="true"/>
            <ListView Name="rec.sources" Height="72"/>
            <HBox Spacing="8">
              <Label Name="rec.sources.none" Text="No recording folders found on this PC." TextSize="12" Class="muted" Slot.Fill="1" Slot.VAlign="Center"/>
              <Button Name="rec.source.remove" Text="Remove" OnClicked="rec.source.remove"/>
              <Button Text="Add folder…" OnClicked="rec.source.browse"/>
            </HBox>
            <HBox Name="rec.found.row" Spacing="8">
              <ComboBox Name="rec.found" Selected="-1" Slot.Fill="1"/>
              <Button Text="Add found folder" OnClicked="rec.found.add"/>
            </HBox>
          </VBox>
        </Border>
        <Border Class="card" CornerRadius="6" Padding="16,12">
          <VBox Spacing="8">
            <HBox Spacing="16">
              <VBox Spacing="2" Slot.Fill="1" Slot.VAlign="Center">
                <Label Text="Names on the share" TextSize="14"/>
                <Label Text="From what PlayScope recorded while the recording was made. Anything not known is left out." TextSize="12" Class="muted" Wrap="true"/>
              </VBox>
              <ComboBox Name="rec.naming" Items="By game and season|By game|By game, with their original names|Custom" Selected="0" OnChanged="rec.naming" Width="260" Slot.VAlign="Center"/>
            </HBox>
            <VBox Name="rec.custom" Spacing="8" Visibility="Collapsed">
              <Label Text="Names in braces are filled in: {{Game}} {{Season}} {{Version}} {{Build}} {{Date}} {{Time}} {{Map}} {{Mode}} {{Driver}} {{GPU}} {{PC}} {{FPS}} {{Original}}. Map and mode come from finals.id through your dashboard, for THE FINALS only." TextSize="12" Class="muted" Wrap="true"/>
              <HBox Spacing="8">{folders}{file}</HBox>
            </VBox>
            <Border Class="raised" CornerRadius="6" Padding="12,8">
              <VBox Spacing="2">
                <Label Text="Preview" TextSize="12" Class="muted"/>
                <Label Name="rec.preview" Text="" TextSize="13" Wrap="true"/>
                <Label Name="rec.preview.unknown" Text="" TextSize="12" Class="muted" Wrap="true"/>
              </VBox>
            </Border>
          </VBox>
        </Border>
        {after}"##,
        folders = field("Folders", r#"<TextInput Name="rec.folders" MaxLength="200" Height="34" OnChanged="rec.preview"/>"#),
        file = field("File name", r#"<TextInput Name="rec.file" MaxLength="200" Height="34" OnChanged="rec.preview"/>"#),
        after = [
            setting("After a recording is archived", "It is only deleted once its copy on the share has been compared with it byte for byte, and only while that copy is still there.",
                r#"<ComboBox Name="rec.after" Items="Keep it on this PC|Delete it from this PC" Selected="0" OnChanged="rec.after" Width="220" Slot.VAlign="Center"/>"#),
            format!(r#"<VBox Name="rec.days.row" Spacing="0">{}</VBox>"#, setting("Keep it on this PC for", "Days after it is archived, before it is deleted. 0 deletes it straight away.",
                r#"<HBox Spacing="8" Slot.VAlign="Center"><SpinBox Name="rec.days" Decimals="0" Min="0" Max="3650" Value="7" Step="1" Width="110"/><Label Text="days" TextSize="13" Slot.VAlign="Center"/></HBox>"#)),
        ].concat());
    let more = format!(r##"
        <Expander Name="rec.more" Title="More settings" Expanded="false">
          <VBox Spacing="3" Slot.Padding="0,8,0,0">
            {when}
            <Border Class="card" CornerRadius="6" Padding="16,12">
              <VBox Spacing="8">
                <Label Text="When the game isn't known" TextSize="14"/>
                <Label Text="Folders and name for recordings PlayScope can't match to a game, as for those made before it was installed. Names in braces work as in Custom." TextSize="12" Class="muted" Wrap="true"/>
                <TextInput Name="rec.fallback" MaxLength="200" Height="34" OnChanged="rec.preview"/>
              </VBox>
            </Border>
            <Border Class="card" CornerRadius="6" Padding="16,12">
              <VBox Spacing="8">
                <Label Text="Seasons and versions" TextSize="14"/>
                <Label Text="For games PlayScope can't tell the season or version of. Each applies to recordings from its date until the next one, and is used instead of what PlayScope finds." TextSize="12" Class="muted" Wrap="true"/>
                <HBox Spacing="8">
                  {lgame}{lkind}{lfrom}{lname}
                  <Button Text="Add" OnClicked="rec.label.add" Slot.VAlign="Bottom"/>
                </HBox>
                <ListView Name="rec.labels" Height="72"/>
                <HBox Spacing="8"><Label Name="rec.labels.none" Text="None entered." TextSize="12" Class="muted" Slot.Fill="1" Slot.VAlign="Center"/><Button Name="rec.label.remove" Text="Remove" OnClicked="rec.label.remove"/></HBox>
              </VBox>
            </Border>
          </VBox>
        </Expander>"##,
        when = [
            setting("Wait after an online match", "Transfers pause as soon as a match starts and carry on from where they stopped. In menus and lobbies they run.",
                r#"<HBox Spacing="8" Slot.VAlign="Center"><SpinBox Name="rec.cooldown" Decimals="0" Min="0" Max="60" Value="2" Step="1" Width="110"/><Label Text="minutes" TextSize="13" Slot.VAlign="Center"/></HBox>"#),
            setting("Games whose matches PlayScope can't see", "Games added by their program, and Steam games set to play sessions. Their network traffic isn't looked at, so a match in them can't be told apart.",
                r#"<ComboBox Name="rec.undetected" Items="Wait until they close|Transfer anyway" Selected="0" Width="220" Slot.VAlign="Center"/>"#),
            setting("Wait while any game is running", "Also in single-player games and menus.", r#"<Checkbox Name="rec.games" Style="Switch" Slot.VAlign="Center"/>"#),
            setting("Speed limit", "Megabytes a second. 0 for none.",
                r#"<HBox Spacing="8" Slot.VAlign="Center"><SpinBox Name="rec.limit" Decimals="0" Min="0" Max="10000" Value="0" Step="5" Width="110"/><Label Text="MB/s" TextSize="13" Slot.VAlign="Center"/></HBox>"#),
        ].concat(),
        lgame = field("Game", r#"<TextInput Name="rec.label.game" Placeholder="The Finals" MaxLength="64" Height="34"/>"#),
        lkind = field("Kind", r#"<ComboBox Name="rec.label.kind" Items="Season|Version" Selected="0" Width="110"/>"#),
        lfrom = field("From", r#"<TextInput Name="rec.label.from" Placeholder="2026-09-10" MaxLength="10" Height="34" Width="120"/>"#),
        lname = field("Name", r#"<TextInput Name="rec.label.name" Placeholder="Season 12" MaxLength="64" Height="34"/>"#));
    let save = setting("Save these settings", "The share, folders, names and choices are used once saved. The switch at the top applies at once.",
        r#"<Button Text="Save" Style="Primary" OnClicked="rec.save" Slot.VAlign="Center"/>"#);
    format!(r##"
    <VBox Name="page.recordings" Spacing="0">
     <ScrollBox Slot.Fill="1">
      <VBox Spacing="14" Slot.Padding="28,24,28,28">
       {heading}
       {status}
       {manager}{setup}
       {more}
       {save}
      </VBox>
     </ScrollBox>
     <Border Name="rec.message.box" Class="raised" Padding="28,10" Visibility="Collapsed">
       <Label Name="rec.message" Text="" Wrap="true" TextSize="13"/>
     </Border>
    </VBox>"##,
        heading = heading("Recordings", "Archives your gameplay recordings to a network share, sorted by game, and only outside online matches.", bold),
        manager = group("Recording Manager", &manager, bold), setup = group("Set up", &setup, bold))
}

fn settings_xml(bold: &str) -> String {
    let dashboard = [
        setting("Send matches to my dashboard", "It keeps every match, and compares drivers, tuning and PCs.",
            r#"<HBox Spacing="12" Slot.VAlign="Center"><Button Name="setup" Text="Set up a dashboard" OnClicked="dashboard.open" Slot.VAlign="Center"/><Checkbox Name="enabled" Style="Switch" Slot.VAlign="Center"/></HBox>"#),
        format!(r##"
        <Border Class="card" CornerRadius="6" Padding="16,12">
          <HBox Spacing="16">
            <VBox Spacing="2" Slot.Fill="1" Slot.VAlign="Center">
              <Label Text="Connection" TextSize="14"/>
              <HBox Spacing="8"><Border Name="connection.dot" CornerRadius="4" Slot.VAlign="Center"><Spacer Width="8" Height="8"/></Border><Label Name="connection" Text="" TextSize="12" Class="muted" Wrap="true" Slot.Fill="1"/></HBox>
            </VBox>
            <Button Name="test" Text="Test connection" OnClicked="settings.test" Slot.VAlign="Center"/>
          </HBox>
        </Border>"##),
        setting("Name of this PC", "How the dashboard names it.", r#"<TextInput Name="pc" Placeholder="Windows computer name" MaxLength="64" Width="240" Height="34" Slot.VAlign="Center"/>"#),
        r##"
          <Expander Name="details" Title="Connection details" Expanded="false">
            <VBox Spacing="8" Slot.Padding="8,8,8,8">
              <Label Text="To fill these in by itself, open your dashboard in a browser on this PC, go to PCs and choose Connect this PC." TextSize="12" Class="muted" Wrap="true"/>
              <Label Text="InfluxDB address (port 8086, not the dashboard's)" TextSize="12"/>
              <TextInput Name="url" Placeholder="http://192.168.1.10:8086" MaxLength="256" Height="34"/>
              <HBox Spacing="8">
                <VBox Spacing="4" Slot.Fill="1"><Label Text="Organization" TextSize="12"/><TextInput Name="org" MaxLength="256" Height="34"/></VBox>
                <VBox Spacing="4" Slot.Fill="1"><Label Text="Bucket" TextSize="12"/><TextInput Name="bucket" MaxLength="256" Height="34"/></VBox>
              </HBox>
              <Label Text="Write-only token" TextSize="12"/>
              <TextInput Name="token" Password="true" MaxLength="4096" Height="34"/>
              <Label Text="Test connection adds one test point to the bucket." TextSize="12" Class="muted"/>
            </VBox>
          </Expander>"##.to_string(),
        setting("Save the connection", "The switch, the name of this PC and the connection details are used once saved.",
            r#"<Button Text="Save" Style="Primary" OnClicked="settings.save" Slot.VAlign="Center"/>"#),
    ].concat();
    let games = [
        setting("Record single-player Steam games", "Games Steam lists as single-player are recorded as play sessions. Games with both get a play session after 3 minutes in the game without an online match. Online matches are always found by themselves.",
            r#"<Checkbox Name="auto_play" Style="Switch" OnChanged="settings.auto_play" Slot.VAlign="Center"/>"#),
        r##"
        <Expander Name="steam" Title="Change how a Steam game is recorded" Expanded="false">
          <VBox Spacing="8" Slot.Padding="8,8,8,8">
            <Label Text="Every Steam game is recorded by itself, the way Steam describes it. Choose one only to see how, or if Steam has it wrong." TextSize="12" Class="muted" Wrap="true"/>
            <HBox Spacing="8">
              <ComboBox Name="steam.game" Searchable="true" Selected="-1" OnChanged="steam.pick" Slot.Fill="1"/>
              <ComboBox Name="steam.mode" Items="Automatic|Play sessions|Online matches only|Don't record" Selected="0" OnChanged="steam.mode" Width="190"/>
            </HBox>
            <Label Name="steam.about" Text="" TextSize="12" Class="muted" Wrap="true"/>
            <VBox Name="steam.changed" Spacing="8" Slot.Padding="0,4,0,0">
              <Label Text="Changed games" TextSize="12"/>
              <ListView Name="steam.list" Height="96"/>
              <HBox Spacing="8">
                <Spacer Slot.Fill="1"/>
                <Button Text="Back to automatic" OnClicked="steam.reset"/>
              </HBox>
            </VBox>
          </VBox>
        </Expander>
        <Expander Name="programs" Title="Games from other stores" Expanded="false">
          <VBox Spacing="8" Slot.Padding="8,8,8,8">
            <Label Text="Recorded as play sessions. Enter the game's program as Task Manager shows it under Details while the game runs." TextSize="12" Class="muted" Wrap="true"/>
            <HBox Spacing="8">
              <TextInput Name="play.exe" Placeholder="eldenring.exe" MaxLength="64" Height="34" Slot.Fill="1"/>
              <TextInput Name="play.name" Placeholder="Name to show" MaxLength="64" Height="34" Slot.Fill="1"/>
              <Button Text="Add" OnClicked="play.add_program"/>
            </HBox>
            <ListView Name="play.list" Height="80"/>
            <HBox Spacing="8">
              <Label Name="play.none" Text="No games added." TextSize="12" Class="muted" Slot.Fill="1" Slot.VAlign="Center"/>
              <Spacer Slot.Fill="1"/>
              <Button Name="play.remove" Text="Remove" OnClicked="play.remove"/>
            </HBox>
          </VBox>
        </Expander>"##.to_string(),
    ].concat();
    let appearance = [
        setting("Theme", "", r#"<ComboBox Name="theme" Items="Follow Windows|Dark|Light" Selected="0" OnChanged="settings.theme" Width="200" Slot.VAlign="Center"/>"#),
        setting("Accent colour", "", r#"<ComboBox Name="accent" Items="Green|Blue|Purple|Rose" Selected="0" OnChanged="settings.accent" Width="200" Slot.VAlign="Center"/>"#),
    ].concat();
    let overlay = [
        setting("Show CPU, GPU, FPS and ping over the game", "It shows while a game is running, also outside a match. While this page is open, an example shows where it goes. Anti-cheat software could flag it.",
            r#"<Checkbox Name="overlay" Style="Switch" Slot.VAlign="Center"/>"#),
        setting("Position", "",
            r#"<ComboBox Name="overlay.pos" Items="Top centre|Top left|Top right|Bottom left|Bottom right" Selected="0" OnChanged="settings.overlay_pos" Width="200" Slot.VAlign="Center"/>"#),
        setting("Shortcut to show or hide it", "Such as Ctrl+Shift+F10. Press Enter or choose Apply.",
            r#"<HBox Spacing="8" Slot.VAlign="Center"><TextInput Name="hotkey" Placeholder="None" MaxLength="32" Width="160" Height="34" OnCommitted="settings.hotkey"/><Button Text="Apply" OnClicked="settings.hotkey"/></HBox>"#),
    ].concat();
    let application = [
        format!(r#"<VBox Name="autostart.row" Spacing="0">{}</VBox>"#, setting("Start when I sign in", "", r#"<Checkbox Name="autostart" Style="Switch" OnChanged="settings.autostart" Slot.VAlign="Center"/>"#)),
        setting("Install updates when no game is running", "", r#"<HBox Spacing="12" Slot.VAlign="Center"><Button Name="check" Text="Check for updates" OnClicked="updates.check" Slot.VAlign="Center"/><Checkbox Name="updates" Style="Switch" OnChanged="settings.updates" Slot.VAlign="Center"/></HBox>"#),
    ].concat();
    let diagnostics = [
        setting("Export diagnostics", "Saves an anonymized report (app and server versions, hardware, sensors, drivers and recent logs — with tokens, IPs, server names and user/PC names removed) to share when troubleshooting.",
            r#"<Button Name="diagnostics.export" Text="Export diagnostics…" OnClicked="diagnostics.export" Slot.VAlign="Center"/>"#),
    ].concat();
    format!(r##"
    <VBox Name="page.settings" Spacing="0">
     <ScrollBox Slot.Fill="1">
      <VBox Spacing="14" Slot.Padding="28,24,28,28">
       {heading}
       {dashboard}{games}{appearance}{overlay}{application}{diagnostics}
      </VBox>
     </ScrollBox>
     <Border Name="message.box" Class="raised" Padding="28,10" Visibility="Collapsed">
       <Label Name="message" Text="" Wrap="true" TextSize="13"/>
     </Border>
    </VBox>"##,
        heading = heading("Settings", "Changes to the theme, the games and the overlay apply at once. The dashboard connection is used once saved.", bold),
        dashboard = group("Dashboard", &dashboard, bold), games = group("Game detection", &games, bold), appearance = group("Appearance", &appearance, bold),
        overlay = group("In-game overlay", &overlay, bold), application = group("Starting and updating", &application, bold),
        diagnostics = group("Diagnostics", &diagnostics, bold))
}

fn main_xml(size: (i32, i32)) -> String {
    let bold = semibold();
    let bold = bold.as_str();
    format!(r##"
<Window Title="PlayScope" Width="{width}" Height="{height}" MinWidth="{min_w}" MinHeight="{min_h}" Theme="PlayScope">
  <Shortcut Keys="Ctrl+1" Action="nav.overview"/>
  <Shortcut Keys="Ctrl+2" Action="nav.activity"/>
  <Shortcut Keys="Ctrl+3" Action="nav.recordings"/>
  <Shortcut Keys="Ctrl+4" Action="nav.settings"/>
  <HBox Name="root" Spacing="0">
    <Border Name="sidebar" Class="sidebar" Padding="10,16,10,14">
      <VBox Spacing="4">
        <HBox Name="brand" Spacing="10" Slot.Padding="8,0,8,18">
          {logo}
          <Label Name="brand.name" Text="PlayScope" TextSize="17" Slot.VAlign="Center" {bold}/>
        </HBox>
        {overview}{activity}{recordings}{settings}
        <Spacer Slot.Fill="1"/>
        <HBox Name="this-pc" Spacing="12" Slot.Padding="10,0,8,0">
          {monitor}
          <VBox Name="this-pc.text" Spacing="0" Slot.VAlign="Center">
            <Label Name="pc.name" Text="" TextSize="13"/>
            <Label Text="This PC" TextSize="12" Class="muted"/>
          </VBox>
        </HBox>
        <Label Name="version" Text="" TextSize="12" Class="muted" Slot.Padding="10,10,0,0"/>
        <Spacer Name="sidebar.width" Width="184" Height="0"/>
      </VBox>
    </Border>
    <VBox Spacing="0" Slot.Fill="1">
      <Switcher Name="pages" Index="0" Slot.Fill="1">
        {overview_page}
        {activity_page}
        {recordings_page}
        {settings_page}
      </Switcher>
      <Separator/>
      <HBox Name="statusbar" Spacing="10" Slot.Padding="24,10,16,10">
        <Border Name="link.dot" CornerRadius="5" Slot.VAlign="Center"><Spacer Width="10" Height="10"/></Border>
        <Label Name="link" Text="" TextSize="13" Slot.VAlign="Center"/>
        <Border Name="link.sep" Class="line" Slot.VAlign="Center" Slot.Padding="6,0,6,0"><Spacer Width="1" Height="18"/></Border>
        {cloud}
        <Label Name="link.detail" Text="" TextSize="13" Class="muted" Slot.VAlign="Center"/>
        <Spacer Slot.Fill="1"/>
        <Button Name="dashboard" Style="Primary" OnClicked="dashboard.open" Slot.VAlign="Center">
          <HBox Spacing="8"><Label Text="Open dashboard" Slot.VAlign="Center"/>{open}</HBox>
        </Button>
      </HBox>
    </VBox>
  </HBox>
</Window>"##, width = size.0, height = size.1, min_w = MIN_SIZE.0, min_h = MIN_SIZE.1,
        logo = icon("logo", 26, r#"Name="brand.logo""#), monitor = icon("monitor", 20, r#"Name="this-pc.icon""#),
        cloud = icon("cloud", 18, r#"Name="link.icon""#), open = icon("open", 16, ""),
        overview = nav(Page::Overview, "Overview"), activity = nav(Page::Activity, "Activity"), recordings = nav(Page::Recordings, "Recordings"),
        settings = nav(Page::Settings, "Settings"),
        overview_page = overview_xml(bold), activity_page = activity_xml(bold), recordings_page = recordings_xml(bold), settings_page = settings_xml(bold))
}

// ---------- helpers ----------

pub fn set_label(w: Rid, s: &str) { unsafe { Rlabel_set_text(w, cstr(s).as_ptr()) } }

unsafe fn show(widget: Rid, shown: bool) { Rwidget_set_visibility(widget, if shown { R_VISIBLE } else { R_COLLAPSED }) }

fn shorten(text: &str, most: usize) -> String {
    if text.chars().count() <= most { text.into() } else { text.chars().take(most - 1).collect::<String>().trim_end().to_string() + "…" }
}

pub fn clock(seconds: u64) -> String {
    let (h, m, s) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m}:{s:02}") }
}

/// Changes nothing that isn't shown, so a busy page doesn't cost a match anything.
fn number(value: Option<f64>, unit: &str) -> String { value.map_or("–".into(), |v| format!("{v:.0}{unit}")) }

// ---------- settings ----------

/// Told when the overlay is turned on or off. It doesn't wait for Save.
pub static OVERLAY_SWITCHED: std::sync::OnceLock<fn(bool)> = std::sync::OnceLock::new();
fn overlay_switched(on: bool) { if let Some(f) = OVERLAY_SWITCHED.get() { f(on) } }

/// The settings page, in the window that has it, made ready once.
fn wire_settings(window: Rid) {
    action_bind("overlay.accept", |sender, _| unsafe { Rdialog_close(sender, 1) });
    action_bind("overlay.refuse", |sender, _| unsafe { Rdialog_close(sender, 0) });
    unsafe extern "C" fn overlay_changed(switch: Rid, on: i32, _: *mut std::ffi::c_void) {
        if on == 0 { overlay_switched(false); return }
        Rcheckbox_set_checked(switch, 0); // until the warning is accepted
        warn_about_overlay(Rwidget_get_window(switch));
    }
    unsafe { Rcheckbox_set_changed_callback(widget_find(window, "overlay"), Some(overlay_changed), std::ptr::null_mut()) }
}

const OVERLAY_WARNING: &str = r##"
<VBox Spacing="12" Width="380">
  <Label Text="Anti-cheat software could flag this" TextSize="17"/>
  <Label Text="The overlay is a window of PlayScope's own on top of the game, and adds nothing to the game itself. But no anti-cheat maker has approved it." Wrap="true" TextSize="13"/>
  <Label Text="A game could refuse to run or, at worst, ban your account. Check the rules of the games you play, and use it at your own risk." Wrap="true" TextSize="13"/>
  <HBox Spacing="8" Slot.HAlign="Right">
    <Button Text="Keep it off" Style="Primary" OnClicked="overlay.refuse"/>
    <Button Text="Turn on" OnClicked="overlay.accept"/>
  </HBox>
</VBox>"##;

/// Turns the switch on only if the person still wants to. Returns the warning.
pub fn warn_about_overlay(window: Rid) -> Rid {
    unsafe extern "C" fn closed(_: Rid, accepted: i32, window: *mut std::ffi::c_void) {
        if accepted != 1 { return }
        Rcheckbox_set_checked(widget_find(window as usize as Rid, "overlay"), 1);
        overlay_switched(true);
    }
    let warning = widget_from_xml(OVERLAY_WARNING);
    unsafe { Rdialog_open(window, warning, Some(closed), window as usize as *mut _) }
    warning
}

/// None if this copy can't start by itself.
pub fn show_autostart(window: Rid, on: Option<bool>) {
    unsafe {
        show(widget_find(window, "autostart.row"), on.is_some());
        Rcheckbox_set_checked(widget_find(window, "autostart"), on.unwrap_or(false) as i32);
    }
}

/// The installed Steam games to choose from, and the games recorded their own way: Steam games and other programs.
pub fn show_play(window: Rid, steam: &[String], changed: &[String], programs: &[String]) {
    unsafe {
        let combo = widget_find(window, "steam.game");
        Rcombo_box_clear_items(combo);
        for name in steam { Rcombo_box_add_item(combo, cstr(name).as_ptr()); }
        Rwidget_set_enabled(combo, (!steam.is_empty()) as i32);
        let list = widget_find(window, "steam.list");
        Rlist_view_clear_items(list);
        for label in changed { Rlist_view_add_item(list, cstr(label).as_ptr()); }
        show(widget_find(window, "steam.changed"), !changed.is_empty());
        let list = widget_find(window, "play.list");
        Rlist_view_clear_items(list);
        for label in programs { Rlist_view_add_item(list, cstr(label).as_ptr()); }
        show(list, !programs.is_empty());
        show(widget_find(window, "play.remove"), !programs.is_empty());
        show(widget_find(window, "play.none"), programs.is_empty());
    }
}

/// The Steam game chosen, how it is recorded (0 Automatic, 1 Play sessions, 2 Online matches only, 3 Don't record), and why.
pub fn show_steam_game(window: Rid, index: Option<usize>, mode: i32, about: &str) {
    unsafe {
        let combo = widget_find(window, "steam.game");
        Rcombo_box_set_selected(combo, index.map_or(-1, |i| i as i32));
        let modes = widget_find(window, "steam.mode");
        Rcombo_box_set_selected(modes, mode);
        Rwidget_set_enabled(modes, index.is_some() as i32);
        set_label(widget_find(window, "steam.about"), about);
        show(widget_find(window, "steam.about"), !about.is_empty());
    }
}

/// Offers the guide to someone who has no dashboard.
pub fn show_setup(window: Rid, shown: bool) { unsafe { show(widget_find(window, "setup"), shown) } }

pub fn show_details(window: Rid, open: bool) {
    unsafe {
        let details = widget_find(window, "details");
        Rexpander_set_expanded(details, open as i32);
        if open { Rwidget_scroll_into_view(details) }
    }
}

/// The Recordings page's own lists: the folders looked in, folders found on this PC, and the seasons and versions entered.
pub fn show_recording_lists(window: Rid, sources: &[String], found: &[String], labels: &[String]) {
    unsafe {
        let list = widget_find(window, "rec.sources");
        Rlist_view_clear_items(list);
        for s in sources { Rlist_view_add_item(list, cstr(s).as_ptr()); }
        show(list, !sources.is_empty());
        show(widget_find(window, "rec.source.remove"), !sources.is_empty());
        show(widget_find(window, "rec.sources.none"), sources.is_empty());
        let combo = widget_find(window, "rec.found");
        Rcombo_box_clear_items(combo);
        for f in found { Rcombo_box_add_item(combo, cstr(f).as_ptr()); }
        Rcombo_box_set_selected(combo, if found.is_empty() { -1 } else { 0 });
        show(widget_find(window, "rec.found.row"), !found.is_empty());
        let list = widget_find(window, "rec.labels");
        Rlist_view_clear_items(list);
        for l in labels { Rlist_view_add_item(list, cstr(l).as_ptr()); }
        show(list, !labels.is_empty());
        show(widget_find(window, "rec.label.remove"), !labels.is_empty());
        show(widget_find(window, "rec.labels.none"), labels.is_empty());
    }
}

/// The days to keep a recording only matter when it is deleted after.
pub fn show_recording_days(window: Rid, shown: bool) { unsafe { show(widget_find(window, "rec.days.row"), shown) } }

/// The template fields are shown only for Custom names.
pub fn show_recording_custom(window: Rid, shown: bool) { unsafe { show(widget_find(window, "rec.custom"), shown) } }

/// Where a recording would go with the names typed, and where one of a game that isn't known would.
pub fn show_recording_preview(window: Rid, known: &str, unknown: &str) {
    set_label(widget_find(window, "rec.preview"), known);
    set_label(widget_find(window, "rec.preview.unknown"), unknown);
}

/// Under the Recordings page, like the settings' message. Empty hides it.
pub fn set_recordings_message(window: Rid, message: &str) {
    unsafe {
        set_label(widget_find(window, "rec.message"), message);
        show(widget_find(window, "rec.message.box"), !message.is_empty());
    }
}

/// Under the settings, where it can be read wherever the page is scrolled to. Empty hides it.
pub fn set_message(window: Rid, message: &str) {
    unsafe {
        set_label(widget_find(window, "message"), message);
        show(widget_find(window, "message.box"), !message.is_empty());
    }
}

// ---------- the window ----------

pub struct Main { pub window: Rid, look: Look, page: Page, compact: bool, shown: Option<View>, recordings: Option<Recordings>, art: std::collections::HashMap<PathBuf, Rid> }

impl Main {
    pub fn create(look: Look, version: &str, size: (i32, i32)) -> Self {
        register_icons();
        unsafe {
            load_theme(look);
            // Raven only does this by itself for the theme of the whole application.
            let mut system: RAccessibilitySettings = std::mem::zeroed();
            Raccessibility_get_system_settings(&mut system);
            Raccessibility_set_reduce_motion(system.reduce_motion);
        }
        let window = window_from_xml(&main_xml(size));
        set_label(widget_find(window, "version"), &format!("Version {version}"));
        wire_settings(window);
        unsafe {
            let chart = widget_find(window, "chart");
            let line = Rplot_add_series(chart, cstr("").as_ptr()); // a name would be in front of "42 s ago, 187"
            Rplot_set_series_line(chart, line, R_PLOT_LINE_SOLID, 1.5);
            Rplot_set_series_fill(chart, line, 0.15);
            Rplot_set_axis_visible(chart, R_PLOT_X, 0);
            Rplot_set_axis_grid(chart, R_PLOT_X, 0);
            Rplot_set_axis_format(chart, R_PLOT_Y, cstr("%.0f").as_ptr());
            // X is how long ago, so now is on the right.
            Rplot_set_axis_inverted(chart, R_PLOT_X, 1);
            Rplot_set_axis_format(chart, R_PLOT_X, cstr("%.0f s ago").as_ptr());
            // It only shows the last two minutes: nothing to pan or zoom. Pointing at the line shows that second.
            Rplot_set_axis_locked(chart, R_PLOT_X, 1);
            Rplot_set_axis_locked(chart, R_PLOT_Y, 1);
            Rplot_set_mouse_text(chart, 0);
        }
        let mut main = Main { window, look, page: Page::Overview, compact: false, shown: None, recordings: None, art: Default::default() };
        main.paint();
        main.go(Page::Overview);
        main.adapt();
        main
    }

    pub fn page(&self) -> Page { self.page }

    /// Shows a page. The others keep what was typed in them.
    pub fn go(&mut self, page: Page) {
        self.page = page;
        unsafe {
            Rswitcher_set_index(widget_find(self.window, "pages"), Page::ALL.iter().position(|p| *p == page).unwrap_or(0) as i32);
            for p in Page::ALL {
                let key = p.key();
                Rwidget_set_class(widget_find(self.window, &format!("nav.{key}")), cstr(if p == page { "nav selected" } else { "nav" }).as_ptr());
                Rwidget_set_visibility(widget_find(self.window, &format!("nav.{key}.bar")), if p == page { R_VISIBLE } else { R_HIDDEN });
            }
        }
    }

    /// With little room, the sidebar shows only its icons. Cheap enough to ask each time the window wakes.
    pub fn adapt(&mut self) {
        let (mut x, mut y, mut width, mut height) = (0.0, 0.0, 0.0, 0.0);
        unsafe { Rwidget_get_rect(widget_find(self.window, "root"), &mut x, &mut y, &mut width, &mut height) }
        let compact = width > 0.0 && width < COMPACT_BELOW;
        if compact == self.compact { return }
        self.compact = compact;
        unsafe {
            for name in ["brand.name", "this-pc.text", "version", "sidebar.width", "nav.overview.label", "nav.activity.label", "nav.recordings.label", "nav.settings.label"] {
                show(widget_find(self.window, name), !compact);
            }
        }
    }

    /// The colours set from here rather than by the theme.
    fn paint(&mut self) {
        let look = self.look;
        unsafe {
            let tint = |name: &str, color: u32| { let (r, g, b) = rgb(color); Rimage_set_tint_color(widget_find(self.window, name), r, g, b, 1.0) };
            let fill = |name: &str, color: u32| { let (r, g, b) = rgb(color); Rborder_set_background(widget_find(self.window, name), r, g, b, 1.0) };
            tint("brand.logo", look.accent());
            for p in Page::ALL { fill(&format!("nav.{}.bar", p.key()), look.accent()) }
            for name in ["last.fps.icon", "total.fps.icon", "total.count.icon", "total.time.icon", "last.count.icon", "gpu.icon", "cpu.icon", "activity.arrow",
                "rec.pending.icon", "rec.archived.icon", "rec.reclaimed.icon"] { tint(name, look.accent()) }
            for name in ["notice.icon", "outdated.icon", "rec.problem.icon"] { tint(name, look.tone(Tone::Warn)) }
            for name in ["this-pc.icon", "link.icon"] { tint(name, look.muted()) }
            // The quiet outline of every card. The theme can't give a Border one.
            fn outline(widget: Rid, (r, g, b): Rgb) {
                unsafe {
                    if Rwidget_has_class(widget, c"card".as_ptr()) != 0 { Rborder_set_outline(widget, 1.0, r, g, b, 1.0) }
                    for i in 0..Rwidget_get_child_count(widget) { outline(Rwidget_get_child(widget, i), (r, g, b)) }
                }
            }
            outline(widget_find(self.window, "root"), rgb(look.line()));
            let (r, g, b) = rgb(look.tone(Tone::Good));
            Rplot_set_series_color(widget_find(self.window, "chart"), 0, r, g, b, 1.0);
        }
    }

    pub fn set_look(&mut self, look: Look) {
        if look == self.look { return }
        self.look = look;
        unsafe { load_theme(look) }
        self.paint();
        if let Some(view) = self.shown.take() { self.update(view) }
        if let Some(r) = self.recordings.take() { self.update_recordings(r) }
    }

    /// The Recordings page's status, numbers and history. Changes nothing that is already shown.
    pub fn update_recordings(&mut self, r: Recordings) {
        if self.recordings.as_ref() == Some(&r) { return }
        let (look, window) = (self.look, self.window);
        let old = self.recordings.take();
        let find = |name: &str| widget_find(window, name);
        unsafe {
            set_label(find("rec.title"), &r.title);
            set_label(find("rec.detail"), &r.detail);
            show(find("rec.detail"), !r.detail.is_empty());
            let (cr, cg, cb) = rgb(look.tone(r.tone));
            Rborder_set_background(find("rec.dot"), cr, cg, cb, 1.0);
            let (ir, ig, ib) = rgb(if matches!(r.tone, Tone::Bad | Tone::Warn) { look.tone(r.tone) } else if r.on { look.accent() } else { look.muted() });
            Rimage_set_tint_color(find("rec.icon"), ir, ig, ib, 1.0);
            show(find("rec.transfer"), r.transfer.is_some());
            if let Some((file, done, speed)) = &r.transfer {
                set_label(find("rec.current"), &shorten(file, 70));
                set_label(find("rec.speed"), speed);
                Rprogress_bar_set_value(find("rec.bar"), done.clamp(0.0, 1.0));
            }
            show(find("rec.stats"), r.on || !r.history.is_empty());
            set_label(find("rec.pending"), &r.pending);
            set_label(find("rec.pending.label"), &r.pending_label);
            set_label(find("rec.archived"), &r.archived);
            set_label(find("rec.reclaimed"), &r.reclaimed);
            show(find("rec.problem"), r.problem.is_some());
            if let Some(p) = &r.problem { set_label(find("rec.problem.text"), p) }
            show(find("rec.retry"), r.failed > 0);
            show(find("rec.history"), !r.history.is_empty());
            show(find("rec.history.none"), r.history.is_empty());
            if old.as_ref().map_or(true, |o| o.history != r.history) {
                let list = find("rec.history");
                Rlist_view_clear_items(list);
                for line in &r.history { Rlist_view_add_item(list, cstr(line).as_ptr()); }
            }
        }
        self.recordings = Some(r);
    }

    unsafe fn picture(&mut self, name: &str, game: &str, art: &Option<PathBuf>) {
        let window = self.window;
        let find = |part: &str| widget_find(window, &format!("{name}{part}"));
        let texture = art.as_ref().map_or(R_INVALID_ID, |path| *self.art.entry(path.clone())
            .or_insert_with(|| Rtexture_create_from_file(cstr(&path.to_string_lossy()).as_ptr())));
        show(find(".art"), texture != R_INVALID_ID);
        if texture != R_INVALID_ID { Rimage_set_texture(find(".art"), texture) }
        set_label(find(".initials"), &initials(game));
        let (r, g, b) = TILES[game.bytes().map(usize::from).sum::<usize>() % TILES.len()];
        Rborder_set_background(find(".tile"), r, g, b, 1.0);
    }

    unsafe fn game(&mut self, name: &str, game: Option<&Game>, squares: usize) {
        let (look, window) = (self.look, self.window);
        let part = |p: &str| widget_find(window, &format!("{name}{p}"));
        show(part(""), game.is_some());
        let Some(game) = game else { return };
        set_label(part(".name"), &shorten(&game.name, 34));
        set_label(part(".summary"), &game.summary);
        show(part(".fps.box"), game.fps.is_some());
        set_label(part(".fps"), &number(game.fps, ""));
        self.picture(name, &game.name, &game.art);
        // The newest that fit.
        let shown = &game.matches[game.matches.len().saturating_sub(squares)..];
        for n in 0..squares {
            let square = part(&format!(".{n}"));
            show(square, n < shown.len());
            if let Some((smooth, text)) = shown.get(n) {
                let (r, g, b) = rgb(look.tone(match smooth { Some(true) => Tone::Good, Some(false) => Tone::Warn, None => Tone::Quiet }));
                Rborder_set_background(square, r, g, b, 1.0);
                Rwidget_set_tooltip(square, cstr(text).as_ptr());
            }
        }
    }

    pub fn update(&mut self, view: View) {
        if self.shown.as_ref() == Some(&view) { return }
        let look = self.look;
        let old = self.shown.take();
        let window = self.window;
        let find = |name: &str| widget_find(window, name);
        unsafe {
            let dot = |name: &str, tone: Tone| { let (r, g, b) = rgb(look.tone(tone)); Rborder_set_background(find(name), r, g, b, 1.0) };
            let color = |name: &str, tone: Tone| { let (r, g, b) = rgb(look.tone(tone)); Rlabel_set_color(find(name), r, g, b, 1.0) };
            let tint = |name: &str, c: u32| { let (r, g, b) = rgb(c); Rimage_set_tint_color(find(name), r, g, b, 1.0) };

            // The sidebar and the status bar.
            set_label(find("pc.name"), &shorten(&view.pc, 20));
            Rwidget_set_tooltip(find("this-pc"), cstr(&view.pc).as_ptr());
            dot("link.dot", view.link.tone);
            set_label(find("link"), &view.link.text);
            set_label(find("link.detail"), &view.link.detail);
            for name in ["link.sep", "link.icon", "link.detail"] { show(find(name), !view.link.detail.is_empty()) }
            show(find("dashboard"), view.dashboard);
            dot("connection.dot", view.link.tone);
            let why = if view.link.error.is_empty() { &view.link.detail } else { &view.link.error };
            set_label(find("connection"), &if why.is_empty() { view.link.text.clone() } else { format!("{}. {why}", view.link.text.trim_end_matches('…')) });

            // Overview: what is happening now.
            let live = view.live.as_ref();
            show(find("hero"), live.is_none());
            show(find("live"), live.is_some());
            set_label(find("hero.title"), &shorten(&view.title, 34));
            set_label(find("hero.text"), &view.subtitle);
            dot("hero.dot", view.dot);
            // A tick when ready, the radar while a game runs without a match, a warning when it can't record.
            let hero = match view.dot { Tone::Warn => "hero.waiting", Tone::Bad => "hero.error", _ => "hero.ready" };
            for name in ["hero.ready", "hero.waiting", "hero.error"] { show(find(name), name == hero) }
            tint(hero, if hero == "hero.ready" { look.accent() } else { look.tone(view.dot) });
            if let Some(l) = live {
                dot("live.dot", Tone::Good);
                set_label(find("live.state"), if l.play { "Recording play session" } else { "Recording match" });
                set_label(find("live.time"), &clock(l.seconds));
                set_label(find("live.game"), &shorten(&view.title, 30));
                set_label(find("live.place"), &view.place);
                if old.as_ref().map_or(true, |o| o.title != view.title || o.art != view.art) { self.picture("live", &view.title, &view.art) }
                set_label(find("fps"), &number(l.fps, ""));
                color("fps", Tone::Good);
                set_label(find("low"), &number(l.low, ""));
                // A single-player game has no network to measure, so there is nothing to show rather than a zero.
                show(find("ping.tile"), !l.play);
                show(find("loss.tile"), !l.play);
                set_label(find("ping"), &l.ping.map_or("–".into(), |v| format!("{}{v:.0} ms", if l.ping_estimated { "~" } else { "" })));
                Rwidget_set_tooltip(find("ping.tile"), cstr(if l.ping_estimated { "Estimated from the last router before the server, which doesn't answer pings" } else { "" }).as_ptr());
                set_label(find("loss"), &if l.loss_pct > 0.0 && l.loss_pct < 0.1 { "<0.1%".into() } else { format!("{:.1}%", l.loss_pct) });
                color("loss", if l.loss_pct >= 1.0 { Tone::Bad } else if l.loss_pct >= 0.1 { Tone::Warn } else { Tone::Text });
                set_label(find("gpu"), &number(l.gpu_temp, " °C"));
                set_label(find("cpu"), &number(l.cpu_temp, " °C"));
                show(find("spikes.card"), !l.play);
                set_label(find("spikes"), &l.spikes.to_string());
                color("spikes", if l.spikes > 0 { Tone::Warn } else { Tone::Text });
                tint("spikes.icon", look.tone(if l.spikes > 0 { Tone::Warn } else { Tone::Good }));
                set_label(find("event"), &l.event);
                show(find("event"), !l.event.is_empty());
                let chart = find("chart");
                let drawn = l.chart.iter().flatten().count() > 1;
                show(chart, drawn);
                show(find("chart.none"), !drawn);
                let x: Vec<f64> = (0..l.chart.len()).map(|ago| ago as f64).collect();
                let y: Vec<f64> = l.chart.iter().rev().map(|fps| fps.unwrap_or(f64::NAN)).collect(); // NaN leaves a gap
                Rplot_set_series_data(chart, 0, x.as_ptr(), y.as_ptr(), y.len() as i32);
                Rplot_set_axis_range(chart, R_PLOT_X, 0.0, (CHART_SECONDS - 1) as f64);
                Rplot_set_axis_range(chart, R_PLOT_Y, 0.0, (l.chart.iter().flatten().cloned().fold(0.0, f64::max) * 1.15).max(30.0));
            }
            let setup = view.setup && live.is_none();
            show(find("setup.card"), setup);
            let notice = view.fps_notice.as_ref().filter(|_| !setup);
            show(find("notice"), notice.is_some());
            if let Some((text, fix)) = notice {
                set_label(find("notice.text"), text);
                show(find("notice.fix"), *fix);
            }
            let outdated = view.dashboard_notice.as_ref().filter(|_| !setup && live.is_none());
            show(find("outdated"), outdated.is_some());
            if let Some(text) = outdated { set_label(find("outdated.text"), text) }

            // Overview: the latest session and games, while nothing is being recorded.
            let recap = view.recap.as_ref().filter(|_| live.is_none());
            show(find("last"), recap.is_some());
            if let Some(r) = recap {
                set_label(find("last.when"), &r.when);
                set_label(find("last.fps"), &number(r.fps, ""));
                set_label(find("last.spikes"), &r.spikes.to_string());
                color("last.spikes", if r.spikes > 0 { Tone::Warn } else { Tone::Text });
                tint("last.spikes.icon", look.tone(if r.spikes > 0 { Tone::Warn } else { Tone::Good }));
                show(find("last.spikes.card"), r.network);
                set_label(find("last.count"), &r.count.to_string());
                set_label(find("last.count.label"), &r.count_label);
            }
            let same_shelf = old.as_ref().is_some_and(|o| o.shelf == view.shelf); // as in each second of a match
            show(find("played"), live.is_none() && !view.shelf.is_empty());
            show(find("overview.empty"), live.is_none() && view.shelf.is_empty() && view.idle);
            if !same_shelf {
                for i in 0..PLAYED { self.game(&format!("played{i}"), view.shelf.get(i), PLAYED_SQUARES) }
                for i in 0..GAMES { self.game(&format!("game{i}"), view.shelf.get(i), SQUARES) }
            }

            // Activity.
            show(find("totals"), view.totals.is_some());
            if let Some(t) = &view.totals {
                set_label(find("total.count"), &t.count.to_string());
                set_label(find("total.count.label"), &t.count_label);
                set_label(find("total.time"), &t.time);
                set_label(find("total.fps"), &number(t.fps, ""));
            }
            show(find("games"), !view.shelf.is_empty());
            show(find("history"), !view.recent.is_empty());
            show(find("activity.empty"), view.recent.is_empty());
            if old.as_ref().map_or(true, |o| o.recent != view.recent) {
                for i in 0..ROWS {
                    let row = view.recent.get(i);
                    let part = |p: &str| find(&format!("row{i}{p}"));
                    show(part(""), row.is_some());
                    let Some(row) = row else { continue };
                    // Each day is one card: rounded at its ends, a line between its rows.
                    let first = i == 0 || view.recent[i - 1].day != row.day;
                    let last = view.recent.get(i + 1).map_or(true, |next| next.day != row.day || i + 1 == ROWS);
                    show(part(".day"), first);
                    set_label(part(".day"), &row.day);
                    show(part(".line"), !last);
                    let (top, bottom) = (if first { 8.0 } else { 0.0 }, if last { 8.0 } else { 0.0 });
                    Rborder_set_corner_radius(part(".box"), top, top, bottom, bottom);
                    set_label(part(".game"), &shorten(&row.game, 40));
                    set_label(part(".when"), &row.when);
                    set_label(part(".fps"), &row.fps);
                    set_label(part(".network"), &row.network);
                    color(&format!("row{i}.network"), row.network_color);
                    self.picture(&format!("row{i}"), &row.game, &row.art);
                }
            }
        }
        self.shown = Some(view);
    }
}
