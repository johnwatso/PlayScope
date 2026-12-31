//! The window: a sidebar, five pages (Overview, Activity, Recordings, Tuning, Settings) and a status bar, and how a View is shown on them.
//! It knows nothing about capturing, so that scripts/preview-ui.sh can draw it on any computer.
use raven::*;
use crate::appearance::*;
use std::path::PathBuf;

type Rgb = (f32, f32, f32);
fn rgb(c: u32) -> Rgb { let part = |shift: u32| (c >> shift & 255) as f32 / 255.0; (part(16), part(8), part(0)) }
fn hex(c: u32) -> String { format!("#{c:06X}") }

/// How many recent matches the Activity page lists, and how many games it shows.
pub const ROWS: usize = 40;
pub const GAMES: usize = 6;
/// Results per game on Activity, and rows on Overview.
pub const SQUARES: usize = 34;
const RECENT: usize = 3;
pub const CHART_SECONDS: usize = 120;
/// Narrower than this, the sidebar shows only its icons.
const COMPACT_BELOW: f32 = 880.0;
pub const SIZE: (i32, i32) = (900, 640);
const MIN_SIZE: (i32, i32) = (720, 540);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page { Overview, Activity, Recordings, Tuning, Settings }

impl Page {
    pub const ALL: [Page; 5] = [Page::Overview, Page::Activity, Page::Recordings, Page::Tuning, Page::Settings];
    fn key(self) -> &'static str { match self { Page::Overview => "overview", Page::Activity => "activity", Page::Recordings => "recordings", Page::Tuning => "tuning", Page::Settings => "settings" } }
    pub fn action(self) -> String { format!("nav.{}", self.key()) }
}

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
    /// Recordings it gave up on, or kept because of a problem, which Retry starts again.
    pub failed: usize,
    /// Something to fix, in words that say how.
    pub problem: Option<String>,
}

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

/// Behind the initials of a game without a picture.
const TILES: [Rgb; 5] = [(0.36, 0.16, 0.10), (0.15, 0.22, 0.29), (0.24, 0.20, 0.54), (0.03, 0.31, 0.25), (0.44, 0.17, 0.07)];

pub fn initials(name: &str) -> String { name.split_whitespace().filter_map(|w| w.chars().find(|c| c.is_alphanumeric())).take(2).collect::<String>().to_uppercase() }

// ---------- icons ----------
// Outlines in the style of Lucide (ISC licence), the set Raven's own icons come from. Drawn in the colour of the text.

const ICONS: &[(&str, &str)] = &[
    ("logo", r#"<circle cx="12" cy="12" r="9.5"/><circle cx="12" cy="12" r="5.5"/><circle cx="12" cy="12" r="1.5"/>"#),
    ("overview", r#"<rect width="7" height="7" x="3" y="3" rx="1.5"/><rect width="7" height="7" x="14" y="3" rx="1.5"/><rect width="7" height="7" x="14" y="14" rx="1.5"/><rect width="7" height="7" x="3" y="14" rx="1.5"/>"#),
    ("tuning", r#"<path d="M2 6h4m4 0h12M2 12h12m4 0h4M2 18h6m4 0h10"/><circle cx="8" cy="6" r="2"/><circle cx="16" cy="12" r="2"/><circle cx="10" cy="18" r="2"/>"#),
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
  <Style Widget="Button" Class="selected" Background="{selected}"/>
  <Style Widget="Button" Class="selected" State="Hovered" Background="{raised}"/>
</Theme>"##, name = if look.dark { "WindowsDark" } else { "WindowsLight" }, accent = hex(look.accent()), on_accent = hex(look.on_accent()),
        window = hex(look.window()), card = hex(look.card()), text = hex(look.tone(Tone::Text)), line = hex(look.line()), muted = hex(look.muted()),
        selected = hex(look.tint(look.accent())), sidebar = hex(look.sidebar()), raised = hex(look.raised()), notice = format!("#{notice:06X}{alpha:02X}"))
}

unsafe fn load_theme(look: Look) { Rtheme_load_from_memory(cstr(&theme_xml(look)).as_ptr(), 0); }

// ---------- what is in the window ----------

fn nav(page: Page, label: &str) -> String {
    let key = page.key();
    format!(r##"
      <Button Name="nav.{key}" Style="Flat" Class="nav" OnClicked="nav.{key}" Tooltip="{label}" Height="44">
        <HBox Spacing="{GAP_CARDS}" Slot.HAlign="Left">
          <Border Name="nav.{key}.bar" CornerRadius="{ROUND_BAR}" Visibility="Hidden" Slot.VAlign="Center"><Spacer Width="3" Height="18"/></Border>
          {icon}
          <Label Name="nav.{key}.label" Text="{label}" TextSize="{TEXT_BODY}" Slot.VAlign="Center"/>
        </HBox>
      </Button>"##, icon = icon(key, 20, ""))
}

/// A number with what it is under it, and an icon before both.
fn stat(name: &str, icon_name: &str, label: &str, bold: &str) -> String {
    format!(r##"
        <Border Name="{name}.card" Class="card" CornerRadius="{ROUND_CARD}" Padding="{PAD_CARD}" Slot.Fill="1">
          <HBox Spacing="{GAP_CARDS}">
            {icon}
            <VBox Spacing="0" Slot.Fill="1">
              <Label Name="{name}" Text="–" TextSize="{TEXT_FIGURE}" {bold}/>
              <Label Name="{name}.label" Text="{label}" Wrap="true" TextSize="{TEXT_CAPTION}" Class="muted"/>
            </VBox>
          </HBox>
        </Border>"##, icon = icon(icon_name, 22, &format!(r#"Name="{name}.icon""#)))
}

/// Primary readings share a baseline, with smaller temperatures below the chart.
fn metric(name: &str, label: &str, bold: &str) -> String {
    let size = if matches!(name, "gpu" | "cpu") { TEXT_FIGURE_SMALL } else { TEXT_FIGURE_LARGE };
    format!(r#"
            <VBox Name="{name}.tile" Spacing="{GAP_FIGURE}" Slot.Fill="1">
              <Label Text="{label}" TextSize="{TEXT_BODY}" Class="muted"/>
              <Label Name="{name}" Text="–" TextSize="{size}" {bold}/>
            </VBox>"#)
}

/// Its picture, or its initials on a colour.
fn cover(name: &str, width: u32, height: u32, text: u32) -> String {
    format!(r##"
          <Overlay Slot.VAlign="Top">
            <Border Name="{name}.tile" CornerRadius="{ROUND_TILE}"><Spacer Width="{width}" Height="{height}"/></Border>
            <Label Name="{name}.initials" Text="" TextSize="{text}" Color="#EBEDF2" Slot.HAlign="Center" Slot.VAlign="Center"/>
            <Image Name="{name}.art" Width="{width}" Height="{height}" CornerRadius="{ROUND_TILE}" Stretch="Cover"/>
          </Overlay>"##)
}

fn game_card(name: &str, bold: &str) -> String {
    let squares: String = (0..SQUARES).map(|i| format!(r##"<Border Name="{name}.{i}" CornerRadius="{ROUND_MARK}" Width="11" Height="11" Visibility="Collapsed"></Border>"##)).collect();
    format!(r##"
      <Border Name="{name}" Class="card" CornerRadius="{ROUND_CARD}" Padding="{PAD_GAME}" Visibility="Collapsed">
        <HBox Spacing="{GAP_COLUMNS}">
          {cover}
          <VBox Spacing="{GAP_LINES}" Slot.Fill="1">
            <HBox Spacing="{GAP_CARDS}">
              <VBox Spacing="{GAP_LINES}" Slot.Fill="1">
                <Label Name="{name}.name" Text="" Wrap="true" TextSize="{TEXT_NAME}" {bold}/>
                <Label Name="{name}.summary" Text="" Wrap="true" TextSize="{TEXT_SMALL}" Class="muted"/>
              </VBox>
              <VBox Name="{name}.fps.box" Spacing="0">
                <Label Name="{name}.fps" Text="" TextSize="{TEXT_FIGURE_GAME}" Slot.HAlign="Right" {bold}/>
                <Label Text="Avg FPS" TextSize="{TEXT_CAPTION}" Class="muted" Slot.HAlign="Right"/>
              </VBox>
            </HBox>
            <WrapBox Spacing="{GAP_FIGURE}" Slot.Padding="0,8,0,0">{squares}</WrapBox>
          </VBox>
        </HBox>
      </Border>"##, cover = cover(name, 48, 72, TEXT_NAME))
}

fn heading(title: &str, lead: &str, bold: &str) -> String {
    format!(r##"
      <VBox Spacing="{GAP_LINES}">
        <Label Text="{title}" TextSize="{TEXT_TITLE}" {bold}/>
        <Label Text="{lead}" TextSize="{TEXT_SMALL}" Class="muted" Wrap="true"/>
      </VBox>"##)
}

fn notices() -> String {
    format!(r##"
      <Border Name="notice" CornerRadius="{ROUND_CARD}" Class="notice" Padding="{PAD_CARD}" Visibility="Collapsed">
        <HBox Spacing="{GAP_CARDS}">
          <Image Source="icons/warning.svg" Width="20" Height="20" Name="notice.icon" Slot.VAlign="Center"/>
          <Label Name="notice.text" Text="" TextSize="{TEXT_SMALL}" Wrap="true" Slot.Fill="1" Slot.VAlign="Center"/>
          <Button Name="notice.fix" Text="Fix FPS" OnClicked="fps.fix" Slot.VAlign="Center"/>
        </HBox>
      </Border>
      <Border Name="outdated" CornerRadius="{ROUND_CARD}" Class="notice" Padding="{PAD_CARD}" Visibility="Collapsed">
        <HBox Spacing="{GAP_CARDS}">
          <Image Source="icons/warning.svg" Width="20" Height="20" Name="outdated.icon" Slot.VAlign="Center"/>
          <Label Name="outdated.text" Text="" TextSize="{TEXT_SMALL}" Wrap="true" Slot.Fill="1" Slot.VAlign="Center"/>
          <Button Text="Open dashboard settings" OnClicked="dashboard.settings" Slot.VAlign="Center"/>
        </HBox>
      </Border>"##)
}

/// Subtle separators keep the targets large without drawing a card around each row.
fn history_rows(prefix: &str, count: usize, bold: &str) -> String {
    let rows: String = (0..count).map(|i| {
        let name = format!("{prefix}{i}");
        format!(r##"
        <VBox Name="{name}" Spacing="0" Visibility="Collapsed">
          <Border Class="line"><Spacer Height="1"/></Border>
          <Button Name="{name}.button" OnClicked="{name}.expand" Style="Flat" Class="nav">
            <HBox Spacing="{GAP_CONTROLS}" Slot.Padding="0,4">
              {cover}
              <Label Name="{name}.game" Text="" TextSize="{TEXT_BODY}" Slot.Fill="1" Slot.VAlign="Center" Wrap="true" {bold}/>
              <Label Name="{name}.when" Text="" Width="108" TextSize="{TEXT_SMALL}" Class="muted" Slot.VAlign="Center" TextAlign="Right"/>
              <Label Name="{name}.duration" Text="" Width="84" TextSize="{TEXT_SMALL}" Class="muted" Slot.VAlign="Center" TextAlign="Right"/>
              <Label Name="{name}.fps" Text="" Width="66" TextSize="{TEXT_BODY}" Slot.VAlign="Center" TextAlign="Right" {bold}/>
              <Label Name="{name}.network" Text="" Width="104" TextSize="{TEXT_SMALL}" Slot.VAlign="Center" TextAlign="Right"/>
            </HBox>
          </Button>
          <Label Name="{name}.detail" Visibility="Collapsed" Text="" TextSize="{TEXT_SMALL}" Class="muted" Wrap="true" Slot.Padding="12,3,12,12"/>
        </VBox>"##, cover = cover(&name, 32, 32, TEXT_CAPTION))
    }).collect();
    format!(r##"
        <HBox Spacing="{GAP_CONTROLS}" Slot.Padding="12,4,12,8">
          <Label Text="Game" TextSize="{TEXT_CAPTION}" Class="muted" Slot.Fill="1"/>
          <Label Text="Started" TextSize="{TEXT_CAPTION}" Class="muted" Width="108" TextAlign="Right"/>
          <Label Text="Duration" TextSize="{TEXT_CAPTION}" Class="muted" Width="84" TextAlign="Right"/>
          <Label Text="Avg FPS" TextSize="{TEXT_CAPTION}" Class="muted" Width="66" TextAlign="Right"/>
          <Label Text="Network" TextSize="{TEXT_CAPTION}" Class="muted" Width="104" TextAlign="Right"/>
        </HBox>
        {rows}"##)
}

fn summary_metric(name: &str, title: &str, bold: &str) -> String {
    format!(r#"
        <VBox Name="last.{name}.card" Slot.Fill="1" Spacing="{GAP_LINES}">
          <Label Name="last.{name}.label" Text="{title}" Class="muted" TextSize="{TEXT_BODY}"/>
          <Label Name="last.{name}" Text="" TextSize="{TEXT_FIGURE_LARGE}" {bold}/>
          <Label Name="last.{name}.note" Text="" Class="muted" TextSize="{TEXT_CAPTION}" Wrap="true"/>
        </VBox>"#)
}

fn overview_xml(bold: &str) -> String {
    format!(r##"
    <ScrollBox Name="page.overview">
     <VBox Spacing="{GAP_PAGE}" Slot.Padding="{PAD_PAGE}">
      <HBox Name="hero" Spacing="{GAP_CARDS}">
        <Label Text="Overview" TextSize="{TEXT_TITLE}" {bold} Slot.Fill="1" Slot.VAlign="Center"/>
        <Border Name="hero.badge" CornerRadius="{ROUND_PILL}" Padding="{PAD_PILL}" Slot.VAlign="Center">
          <HBox Spacing="{GAP_CONTROLS}">
            <Border Name="hero.dot" CornerRadius="{ROUND_DOT}" Slot.VAlign="Center"><Spacer Width="8" Height="8"/></Border>
            <Label Name="hero.title" Text="" TextSize="{TEXT_BODY}" {bold}/>
          </HBox>
        </Border>
      </HBox>
      <Label Name="hero.text" Text="" TextSize="{TEXT_BODY}" Class="muted" Wrap="true"/>
      <VBox Name="live" Spacing="{GAP_COLUMNS}" Visibility="Collapsed">
        <HBox Spacing="{GAP_CARDS}">
          <VBox Spacing="{GAP_LINES}" Slot.Fill="1">
            <Label Name="live.game" Text="" TextSize="{TEXT_TITLE}" Wrap="true" {bold}/>
            <Label Name="live.place" Text="" TextSize="{TEXT_BODY}" Class="muted"/>
          </VBox>
          <Border Name="live.badge" CornerRadius="{ROUND_PILL}" Padding="{PAD_PILL}" Slot.VAlign="Center">
            <HBox Spacing="{GAP_ROW}">
              <Border Name="live.dot" CornerRadius="{ROUND_DOT}" Slot.VAlign="Center"><Spacer Width="8" Height="8"/></Border>
              <Label Name="live.state" Text="" TextSize="{TEXT_BODY}" {bold}/>
              <Label Name="live.time" Text="" TextSize="{TEXT_BODY}" {bold}/>
            </HBox>
          </Border>
        </HBox>
        <HBox Spacing="{GAP_ROW}" Slot.Padding="0,6,0,0">{fps}{low}{ping}{loss}</HBox>
        <Border Name="chart.card" Class="card" CornerRadius="{ROUND_PANEL}" Padding="{PAD_CARD}">
          <VBox Spacing="{GAP_ICON}">
            <HBox><Label Text="Frame rate" TextSize="{TEXT_LEAD}" Slot.Fill="1" {bold}/><Label Text="Last 2 minutes" TextSize="{TEXT_SMALL}" Class="muted"/></HBox>
            <Plot Name="chart" Height="144" Legend="Hidden"/>
            <Label Name="chart.none" Text="Waiting for the first frame samples…" TextSize="{TEXT_SMALL}" Class="muted" Visibility="Collapsed"/>
          </VBox>
        </Border>
        <HBox Spacing="{GAP_WIDE}">
          <VBox Name="spikes.card" Slot.Fill="2" Spacing="{GAP_LABEL}" Slot.VAlign="Center">
            <Label Name="spikes" Text="" TextSize="{TEXT_SECTION}" {bold}/>
            <Label Name="event" Text="" TextSize="{TEXT_SMALL}" Wrap="true" Class="muted"/>
          </VBox>
          {gpu}{cpu}
        </HBox>
      </VBox>
      {notices}
      <Border Name="setup.card" CornerRadius="{ROUND_PANEL}" Class="card" Padding="{PAD_PANEL}" Visibility="Collapsed">
        <VBox Spacing="{GAP_ROW}">
          <Label Text="Where should your history go?" TextSize="{TEXT_PROMPT}" {bold}/>
          <Label Text="This PC keeps 7 days. A dashboard keeps your full history across PCs." TextSize="{TEXT_BODY}" Wrap="true"/>
          <Label Text="To connect an existing dashboard, open it on this PC, create an upload token in its Settings and choose Connect this PC." TextSize="{TEXT_SMALL}" Class="muted" Wrap="true"/>
          <HBox Spacing="{GAP_CONTROLS}">
            <Button Text="Open setup guide" OnClicked="dashboard.open"/>
            <Button Text="Use this PC only" OnClicked="setup.skip"/>
          </HBox>
        </VBox>
      </Border>
      <Border Name="last" Class="card" CornerRadius="{ROUND_PANEL}" Padding="{PAD_SESSION}">
        <VBox Spacing="{GAP_COLUMNS}">
          <HBox Spacing="{GAP_SECTIONS}">
            {cover}
            <VBox Spacing="{GAP_HAIRLINE}" Slot.Fill="1" Slot.VAlign="Center">
              <Label Text="Last session" TextSize="{TEXT_SMALL}" Class="muted"/>
              <Label Name="last.game" Text="" TextSize="{TEXT_SESSION}" Wrap="true" {bold}/>
            </VBox>
            <Label Name="last.when" Text="" TextSize="{TEXT_BODY}" Class="muted" Slot.VAlign="Center"/>
          </HBox>
          <Border Class="line"><Spacer Height="1"/></Border>
          <HBox Spacing="{GAP_PAGE}">
            {last_fps}
            <Border Name="last.spikes.line" Class="line"><Spacer Width="1"/></Border>
            {last_spikes}
            <Border Class="line"><Spacer Width="1"/></Border>
            {last_count}
          </HBox>
        </VBox>
      </Border>
      <VBox Name="played" Spacing="0">
        <HBox Slot.Padding="0,0,0,8">
          <Label Text="Recent activity" TextSize="{TEXT_PROMPT}" Slot.Fill="1" Slot.VAlign="Center" {bold}/>
          <Button Style="Flat" OnClicked="nav.activity">
            <HBox Spacing="{GAP_ICON}"><Label Text="View all" TextSize="{TEXT_BODY}" Class="accent" Slot.VAlign="Center"/>{arrow}</HBox>
          </Button>
        </HBox>
        {rows}
      </VBox>
      <Border Name="overview.empty" Class="card" CornerRadius="{ROUND_PANEL}" Padding="{PAD_PANEL}" Visibility="Collapsed">
        <VBox Spacing="{GAP_CONTROLS}">
          <Label Text="Waiting for your first game" TextSize="{TEXT_SECTION}" {bold}/>
          <Label Text="Start a game to see live readings. Your results will appear here when you finish." TextSize="{TEXT_BODY}" Class="muted" Wrap="true"/>
          <HBox><Button Text="Choose games" OnClicked="settings.games"/></HBox>
        </VBox>
      </Border>
     </VBox>
    </ScrollBox>"##,
        cover = cover("last", 44, 44, TEXT_SECTION), notices = notices(), rows = history_rows("recent", RECENT, bold),
        fps = metric("fps", "FPS", bold), low = metric("low", "1% low", bold), ping = metric("ping", "Ping", bold), loss = metric("loss", "Packet loss", bold),
        gpu = metric("gpu", "GPU", bold), cpu = metric("cpu", "CPU", bold),
        last_fps = summary_metric("fps", "Average FPS", bold), last_spikes = summary_metric("spikes", "Lag spikes", bold),
        last_count = summary_metric("count", "Matches", bold), arrow = icon("arrow", 16, r#"Name="activity.arrow""#))
}

fn activity_xml(bold: &str) -> String {
    let games: String = (0..GAMES).map(|i| game_card(&format!("game{i}"), bold)).collect();
    format!(r##"
    <ScrollBox Name="page.activity">
     <VBox Spacing="{GAP_PAGE}" Slot.Padding="{PAD_PAGE}">
      <HBox>
        <Label Text="Activity" TextSize="{TEXT_TITLE}" {bold} Slot.Fill="1"/>
        <Button Name="activity.live" Text="View live" OnClicked="nav.overview" Slot.VAlign="Center" Visibility="Collapsed"/>
      </HBox>
      <Label Text="Last 7 days on this PC" Class="muted" TextSize="{TEXT_BODY}"/>
      <HBox Name="totals" Spacing="{GAP_CARDS}">{count}{time}{fps}</HBox>
      <Expander Name="games" Title="Games and network history" Expanded="false">
        <VBox Spacing="{GAP_ROW}" Slot.Padding="{PAD_EXPANDER}">
          <Label Name="games.key" Text="" TextSize="{TEXT_SMALL}" Class="muted" Wrap="true"/>
          {games}
        </VBox>
      </Expander>
      <VBox Name="history" Spacing="0">
        <HBox Spacing="{GAP_CONTROLS}" Slot.Padding="0,0,0,10">
          <Label Name="history.title" Text="" TextSize="{TEXT_SECTION}" {bold} Slot.Fill="1" Slot.VAlign="Center"/>
          <ComboBox Name="history.filter" Width="206" Tooltip="Filter recent activity by game"/>
        </HBox>
        {rows}
      </VBox>
      <Border Name="activity.empty" Class="card" CornerRadius="{ROUND_PANEL}" Padding="{PAD_PANEL}" Visibility="Collapsed">
        <VBox Spacing="{GAP_ICON}">
          <Label Text="No activity in the last 7 days" TextSize="{TEXT_SECTION}" {bold}/>
          <Label Text="Matches and play sessions appear here once they end." TextSize="{TEXT_BODY}" Class="muted" Wrap="true"/>
        </VBox>
      </Border>
     </VBox>
    </ScrollBox>"##, rows = history_rows("row", ROWS, bold),
        count = stat("total.count", "gamepad", "Matches", bold), time = stat("total.time", "time", "Play time", bold), fps = stat("total.fps", "fps", "Average FPS", bold))
}

/// A row of a settings group: what it is on the left, its control on the right.
fn setting(title: &str, text: &str, control: &str) -> String {
    let text = if text.is_empty() { String::new() } else { format!(r#"<Label Text="{text}" TextSize="{TEXT_CAPTION}" Class="muted" Wrap="true"/>"#) };
    format!(r##"
        <Border Class="card plain" Padding="{PAD_CARD}">
          <HBox Spacing="{GAP_COLUMNS}">
            <VBox Spacing="{GAP_LINES}" Slot.Fill="1" Slot.VAlign="Center"><Label Text="{title}" TextSize="{TEXT_BODY}" Wrap="true"/>{text}</VBox>
            {control}
          </HBox>
        </Border>"##)
}

fn group(title: &str, rows: &str, bold: &str) -> String {
    format!(r##"
      <VBox Spacing="{GAP_CONTROLS}">
        <Label Text="{title}" TextSize="{TEXT_SECTION}" Slot.Padding="0,6,0,0" {bold}/>
        <Border Class="line" CornerRadius="{ROUND_GROUP}" Padding="1">
          <VBox Spacing="{GAP_HAIRLINE}">{rows}</VBox>
        </Border>
      </VBox>"##)
}

/// A label over the control it names, for the forms on the Recordings page.
fn field(label: &str, control: &str) -> String {
    format!(r##"<VBox Spacing="{GAP_LABEL}" Slot.Fill="1"><Label Text="{label}" TextSize="{TEXT_CAPTION}"/>{control}</VBox>"##)
}

fn recordings_xml(bold: &str) -> String {
    let status = format!(r##"
      <Border Name="rec.hero" Class="card" CornerRadius="{ROUND_CARD}" Padding="{PAD_STATUS}">
        <VBox Spacing="{GAP_SECTIONS}">
          <HBox Spacing="{GAP_PAGE}">
            {icon}
            <VBox Spacing="{GAP_FIGURE}" Slot.Fill="1" Slot.VAlign="Center">
              <Label Name="rec.title" Text="" TextSize="{TEXT_STATUS}" Wrap="true" {bold}/>
              <Label Name="rec.detail" Text="" TextSize="{TEXT_SMALL}" Class="muted" Wrap="true"/>
            </VBox>
            <Border Name="rec.dot" CornerRadius="{ROUND_DOT}" Slot.VAlign="Center"><Spacer Width="10" Height="10"/></Border>
          </HBox>
          <VBox Name="rec.transfer" Spacing="{GAP_ICON}" Visibility="Collapsed">
            <HBox Spacing="{GAP_CARDS}"><Label Name="rec.current" Text="" TextSize="{TEXT_SMALL}" Wrap="true" Slot.Fill="1"/><Label Name="rec.speed" Text="" TextSize="{TEXT_SMALL}" Class="muted"/></HBox>
            <ProgressBar Name="rec.bar" Value="0"/>
          </VBox>
        </VBox>
      </Border>
      <HBox Name="rec.stats" Spacing="{GAP_CARDS}">{pending}{archived}{reclaimed}</HBox>
      <Border Name="rec.problem" CornerRadius="{ROUND_CARD}" Class="notice" Padding="{PAD_CARD}" Visibility="Collapsed">
        <HBox Spacing="{GAP_CARDS}">
          <Image Source="icons/warning.svg" Width="20" Height="20" Name="rec.problem.icon" Slot.VAlign="Center"/>
          <Label Name="rec.problem.text" Text="" TextSize="{TEXT_SMALL}" Wrap="true" Slot.Fill="1" Slot.VAlign="Center"/>
        </HBox>
      </Border>
      <VBox Name="rec.history.box" Spacing="{GAP_CONTROLS}">
        <HBox Spacing="{GAP_CONTROLS}">
          <Label Text="Recent transfers" TextSize="{TEXT_SECTION}" Slot.Fill="1" Slot.VAlign="Center" {bold}/>
          <Button Name="rec.retry" Text="Retry transfers" OnClicked="rec.retry" Slot.VAlign="Center"/>
          <Button Text="Open share" OnClicked="rec.open" Slot.VAlign="Center"/>
        </HBox>
        <ListView Name="rec.history" Height="128"/>
        <Label Name="rec.selected" Text="" Wrap="true" TextSize="{TEXT_SMALL}" Class="muted" Selectable="true" Visibility="Collapsed"/>
        <Label Name="rec.history.none" Text="Nothing has been archived yet." TextSize="{TEXT_CAPTION}" Class="muted"/>
      </VBox>"##,
        icon = icon("recordings", 44, r#"Name="rec.icon""#),
        pending = stat("rec.pending", "time", "Waiting", bold), archived = stat("rec.archived", "recordings", "Archived", bold),
        reclaimed = stat("rec.reclaimed", "bolt", "Space freed", bold));
    let manager = setting("Archive recordings to a network share",
        "Uses your saved settings. Turning this off pauses transfers immediately.",
        r#"<Checkbox Name="rec.enabled" Style="Switch" OnChanged="rec.enabled" Slot.VAlign="Center"/>"#);
    let setup = format!(r##"
        <Border Class="card plain" Padding="{PAD_CARD}">
          <VBox Spacing="{GAP_CONTROLS}">
            <Label Text="Network share" TextSize="{TEXT_BODY}"/>
            <Label Text="Enter a network path or a folder on a mapped drive. PlayScope uses your File Explorer credentials." TextSize="{TEXT_CAPTION}" Class="muted" Wrap="true"/>
            <HBox Spacing="{GAP_CONTROLS}">
              <TextInput Name="rec.dest" Placeholder="\\NAS\Gameplay" MaxLength="260" Height="34" Slot.Fill="1" OnChanged="rec.preview"/>
              <Button Text="Browse…" OnClicked="rec.dest.browse"/>
              <Button Name="rec.test" Text="Test" OnClicked="rec.test"/>
            </HBox>
          </VBox>
        </Border>
        <Border Class="card plain" Padding="{PAD_CARD}">
          <VBox Spacing="{GAP_CONTROLS}">
            <Label Text="Recording folders" TextSize="{TEXT_BODY}"/>
            <Label Text="Where Radeon ReLive, NVIDIA, OBS and Discord save recordings on this PC are added for you. Folders inside them are included, and a recording is copied once its program has finished writing it." TextSize="{TEXT_CAPTION}" Class="muted" Wrap="true"/>
            <ListView Name="rec.sources" Height="72"/>
            <HBox Spacing="{GAP_CONTROLS}">
              <Label Name="rec.sources.none" Text="No recording folders found on this PC." TextSize="{TEXT_CAPTION}" Class="muted" Slot.Fill="1" Slot.VAlign="Center"/>
              <Button Name="rec.source.remove" Text="Remove" OnClicked="rec.source.remove"/>
              <Button Text="Add folder…" OnClicked="rec.source.browse"/>
            </HBox>
            <HBox Name="rec.found.row" Spacing="{GAP_CONTROLS}">
              <ComboBox Name="rec.found" Selected="-1" Slot.Fill="1"/>
              <Button Text="Add found folder" OnClicked="rec.found.add"/>
            </HBox>
          </VBox>
        </Border>
        <Border Class="card plain" Padding="{PAD_CARD}">
          <VBox Spacing="{GAP_CONTROLS}">
            <HBox Spacing="{GAP_COLUMNS}">
              <VBox Spacing="{GAP_LINES}" Slot.Fill="1" Slot.VAlign="Center">
                <Label Text="Names on the share" TextSize="{TEXT_BODY}"/>
                <Label Text="Uses the game and match details available for each video." TextSize="{TEXT_CAPTION}" Class="muted" Wrap="true"/>
              </VBox>
              <ComboBox Name="rec.naming" Items="By game and season|By game|By game, with their original names|Custom" Selected="0" OnChanged="rec.naming" Width="260" Slot.VAlign="Center"/>
            </HBox>
            <VBox Name="rec.custom" Spacing="{GAP_CONTROLS}" Visibility="Collapsed">
              <Label Text="Names in braces are filled in: {{Game}} {{Season}} {{Version}} {{Build}} {{Date}} {{Time}} {{Map}} {{Mode}} {{Driver}} {{GPU}} {{PC}} {{FPS}} {{Original}}. Map and mode come from finals.id through your dashboard, for THE FINALS only." TextSize="{TEXT_CAPTION}" Class="muted" Wrap="true"/>
              <HBox Spacing="{GAP_CONTROLS}">{folders}{file}</HBox>
            </VBox>
            <Border Class="raised" CornerRadius="{ROUND_TILE}" Padding="{PAD_INSET}">
              <VBox Spacing="{GAP_LINES}">
                <Label Text="Preview" TextSize="{TEXT_CAPTION}" Class="muted"/>
                <Label Name="rec.preview" Text="" TextSize="{TEXT_SMALL}" Wrap="true"/>
                <Label Name="rec.preview.unknown" Text="" TextSize="{TEXT_CAPTION}" Class="muted" Wrap="true"/>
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
                &format!(r#"<HBox Spacing="{GAP_CONTROLS}" Slot.VAlign="Center"><SpinBox Name="rec.days" Decimals="0" Min="0" Max="3650" Value="7" Step="1" Width="110"/><Label Text="days" TextSize="{TEXT_SMALL}" Slot.VAlign="Center"/></HBox>"#))),
        ].concat());
    let more = format!(r##"
        <Expander Name="rec.more" Title="More settings" Expanded="false">
          <VBox Spacing="{GAP_FIGURE}" Slot.Padding="0,8,0,0">
            {when}
            <Border Class="card plain" Padding="{PAD_CARD}">
              <VBox Spacing="{GAP_CONTROLS}">
                <Label Text="When the game isn't known" TextSize="{TEXT_BODY}"/>
                <Label Text="Folders and name for recordings PlayScope can't match to a game, as for those made before it was installed. Names in braces work as in Custom." TextSize="{TEXT_CAPTION}" Class="muted" Wrap="true"/>
                <TextInput Name="rec.fallback" MaxLength="200" Height="34" OnChanged="rec.preview"/>
              </VBox>
            </Border>
            <Border Class="card plain" Padding="{PAD_CARD}">
              <VBox Spacing="{GAP_CONTROLS}">
                <Label Text="Seasons and versions" TextSize="{TEXT_BODY}"/>
                <Label Text="For games PlayScope can't tell the season or version of. Each applies to recordings from its date until the next one, and is used instead of what PlayScope finds." TextSize="{TEXT_CAPTION}" Class="muted" Wrap="true"/>
                <HBox Spacing="{GAP_CONTROLS}">
                  {lgame}{lkind}{lfrom}{lname}
                  <Button Text="Add" OnClicked="rec.label.add" Slot.VAlign="Bottom"/>
                </HBox>
                <ListView Name="rec.labels" Height="72"/>
                <HBox Spacing="{GAP_CONTROLS}"><Label Name="rec.labels.none" Text="None entered." TextSize="{TEXT_CAPTION}" Class="muted" Slot.Fill="1" Slot.VAlign="Center"/><Button Name="rec.label.remove" Text="Remove" OnClicked="rec.label.remove"/></HBox>
              </VBox>
            </Border>
          </VBox>
        </Expander>"##,
        when = [
            setting("Wait after an online match", "Transfers pause as soon as a match starts and carry on from where they stopped. In menus and lobbies they run.",
                &format!(r#"<HBox Spacing="{GAP_CONTROLS}" Slot.VAlign="Center"><SpinBox Name="rec.cooldown" Decimals="0" Min="0" Max="60" Value="2" Step="1" Width="110"/><Label Text="minutes" TextSize="{TEXT_SMALL}" Slot.VAlign="Center"/></HBox>"#)),
            setting("Games whose matches PlayScope can't see", "Games added by their program, and Steam games set to play sessions. Their network traffic isn't looked at, so a match in them can't be told apart.",
                r#"<ComboBox Name="rec.undetected" Items="Wait until they close|Transfer anyway" Selected="0" Width="220" Slot.VAlign="Center"/>"#),
            setting("Wait while any game is running", "Also in single-player games and menus.", r#"<Checkbox Name="rec.games" Style="Switch" Slot.VAlign="Center"/>"#),
            setting("Speed limit", "Megabytes a second, for copying and for checking copies. 0 for none.",
                &format!(r#"<HBox Spacing="{GAP_CONTROLS}" Slot.VAlign="Center"><SpinBox Name="rec.limit" Decimals="0" Min="0" Max="10000" Value="0" Step="5" Width="110"/><Label Text="MB/s" TextSize="{TEXT_SMALL}" Slot.VAlign="Center"/></HBox>"#)),
        ].concat(),
        lgame = field("Game", r#"<TextInput Name="rec.label.game" Placeholder="The Finals" MaxLength="64" Height="34"/>"#),
        lkind = field("Kind", r#"<ComboBox Name="rec.label.kind" Items="Season|Version" Selected="0" Width="110"/>"#),
        lfrom = field("From", r#"<TextInput Name="rec.label.from" Placeholder="2026-09-10" MaxLength="10" Height="34" Width="120"/>"#),
        lname = field("Name", r#"<TextInput Name="rec.label.name" Placeholder="Season 12" MaxLength="64" Height="34"/>"#));
    format!(r##"
    <VBox Name="page.recordings" Spacing="0">
     <ScrollBox Slot.Fill="1">
      <VBox Spacing="{GAP_SECTIONS}" Slot.Padding="{PAD_FORM_PAGE}">
       {heading}
       {status}
       {manager}{setup}
       {more}
      </VBox>
     </ScrollBox>
     <Border Name="rec.draft" Class="raised" Padding="{PAD_DRAFT}" Visibility="Collapsed">
       <HBox Spacing="{GAP_ROW}">
         <Label Text="Unsaved archive settings" TextSize="{TEXT_BODY}" Slot.Fill="1" Slot.VAlign="Center"/>
         <Button Text="Discard" OnClicked="rec.discard"/>
         <Button Text="Save" Style="Primary" OnClicked="rec.save"/>
       </HBox>
     </Border>
     <Border Name="rec.message.box" Class="raised" Padding="{PAD_MESSAGE}" Visibility="Collapsed">
       <Label Name="rec.message" Text="" Wrap="true" TextSize="{TEXT_SMALL}"/>
     </Border>
    </VBox>"##,
        heading = heading("Video archive", "Copy gameplay videos to a network share between online matches.", bold),
        manager = group("Recording Manager", &manager, bold), setup = group("Set up", &setup, bold))
}

fn settings_xml(bold: &str) -> String {
    let dashboard = [
        setting("Send matches to my dashboard", "Applies when you save the connection.",
            &format!(r#"<HBox Spacing="{GAP_CARDS}" Slot.VAlign="Center"><Button Name="setup" Text="Open setup guide" OnClicked="dashboard.open" Slot.VAlign="Center"/><Checkbox Name="enabled" Style="Switch" Slot.VAlign="Center"/></HBox>"#)),
        format!(r##"
        <Border Class="card plain" Padding="{PAD_CARD}">
          <HBox Spacing="{GAP_COLUMNS}">
            <VBox Spacing="{GAP_LINES}" Slot.Fill="1" Slot.VAlign="Center">
              <Label Text="Connection" TextSize="{TEXT_BODY}"/>
              <HBox Spacing="{GAP_CONTROLS}"><Border Name="connection.dot" CornerRadius="{ROUND_DOT_SMALL}" Slot.VAlign="Center"><Spacer Width="8" Height="8"/></Border><Label Name="connection" Text="" TextSize="{TEXT_CAPTION}" Class="muted" Wrap="true" Slot.Fill="1"/></HBox>
            </VBox>
            <Button Name="test" Text="Test connection" OnClicked="settings.test" Slot.VAlign="Center"/>
          </HBox>
        </Border>"##),
        setting("Name of this PC", "", r#"<TextInput Name="pc" Placeholder="Windows computer name" MaxLength="64" Width="240" Height="34" Slot.VAlign="Center"/>"#),
        format!(r##"
          <Expander Name="details" Title="Connection details" Expanded="false">
            <VBox Spacing="{GAP_CONTROLS}" Slot.Padding="{PAD_EXPANDER}">
              <Label Text="To fill these in by itself, open your dashboard in a browser on this PC, create an upload token in its Settings and choose Connect this PC." TextSize="{TEXT_CAPTION}" Class="muted" Wrap="true"/>
              <Label Text="Upload address" TextSize="{TEXT_CAPTION}"/>
              <TextInput Name="url" Placeholder="http://192.168.1.10:3060/api/ingest" MaxLength="256" Height="34"/>
              <HBox Spacing="{GAP_CONTROLS}">
                <VBox Spacing="{GAP_LABEL}" Slot.Fill="1"><Label Text="Organization" TextSize="{TEXT_CAPTION}"/><TextInput Name="org" MaxLength="256" Height="34"/></VBox>
                <VBox Spacing="{GAP_LABEL}" Slot.Fill="1"><Label Text="Bucket" TextSize="{TEXT_CAPTION}"/><TextInput Name="bucket" MaxLength="256" Height="34"/></VBox>
              </HBox>
              <Label Text="Write-only token" TextSize="{TEXT_CAPTION}"/>
              <TextInput Name="token" Password="true" MaxLength="4096" Height="34"/>
              <Label Text="Test connection adds one test point to the bucket." TextSize="{TEXT_CAPTION}" Class="muted"/>
            </VBox>
          </Expander>"##),
    ].concat();
    let games = [
        setting("Record single-player Steam games", "For games with both modes, a play session starts after 3 minutes without an online match.",
            r#"<Checkbox Name="auto_play" Style="Switch" OnChanged="settings.auto_play" Slot.VAlign="Center"/>"#),
        format!(r##"
        <Expander Name="steam" Title="Change how a Steam game is recorded" Expanded="false">
          <VBox Spacing="{GAP_CONTROLS}" Slot.Padding="{PAD_EXPANDER}">
            <Label Text="Choose a game to check or change how PlayScope records it." TextSize="{TEXT_CAPTION}" Class="muted" Wrap="true"/>
            <HBox Spacing="{GAP_CONTROLS}">
              <ComboBox Name="steam.game" Searchable="true" Selected="-1" OnChanged="steam.pick" Slot.Fill="1"/>
              <ComboBox Name="steam.mode" Items="Automatic|Play sessions|Online matches only|Don't record" Selected="0" OnChanged="steam.mode" Width="190"/>
            </HBox>
            <Label Name="steam.about" Text="" TextSize="{TEXT_CAPTION}" Class="muted" Wrap="true"/>
            <VBox Name="steam.changed" Spacing="{GAP_CONTROLS}" Slot.Padding="0,4,0,0">
              <Label Text="Changed games" TextSize="{TEXT_CAPTION}"/>
              <ListView Name="steam.list" Height="96"/>
              <HBox Spacing="{GAP_CONTROLS}">
                <Spacer Slot.Fill="1"/>
                <Button Text="Back to automatic" OnClicked="steam.reset"/>
              </HBox>
            </VBox>
          </VBox>
        </Expander>
        <Expander Name="programs" Title="Games from other stores" Expanded="false">
          <VBox Spacing="{GAP_CONTROLS}" Slot.Padding="{PAD_EXPANDER}">
            <Label Text="Recorded as play sessions. Enter the game's program as Task Manager shows it under Details while the game runs." TextSize="{TEXT_CAPTION}" Class="muted" Wrap="true"/>
            <HBox Spacing="{GAP_CONTROLS}">
              <TextInput Name="play.exe" Placeholder="eldenring.exe" MaxLength="64" Height="34" Slot.Fill="1"/>
              <TextInput Name="play.name" Placeholder="Name to show" MaxLength="64" Height="34" Slot.Fill="1"/>
              <Button Text="Add" OnClicked="play.add_program"/>
            </HBox>
            <ListView Name="play.list" Height="80"/>
            <HBox Spacing="{GAP_CONTROLS}">
              <Label Name="play.none" Text="No games added." TextSize="{TEXT_CAPTION}" Class="muted" Slot.Fill="1" Slot.VAlign="Center"/>
              <Spacer Slot.Fill="1"/>
              <Button Name="play.remove" Text="Remove" OnClicked="play.remove"/>
            </HBox>
          </VBox>
        </Expander>"##),
    ].concat();
    let appearance = [
        setting("Theme", "", r#"<ComboBox Name="theme" Items="Follow Windows|Dark|Light" Selected="0" OnChanged="settings.theme" Width="200" Slot.VAlign="Center"/>"#),
        setting("Accent colour", "", r#"<ComboBox Name="accent" Items="Green|Blue|Purple|Rose" Selected="0" OnChanged="settings.accent" Width="200" Slot.VAlign="Center"/>"#),
    ].concat();
    let overlay = [
        setting("Show CPU, GPU, FPS and ping over the game", "Preview the overlay here. Anti-cheat software could flag it.",
            r#"<Checkbox Name="overlay" Style="Switch" Slot.VAlign="Center"/>"#),
        setting("Position", "",
            r#"<ComboBox Name="overlay.pos" Items="Top centre|Top left|Top right|Bottom left|Bottom right" Selected="0" OnChanged="settings.overlay_pos" Width="200" Slot.VAlign="Center"/>"#),
        setting("Shortcut to show or hide it", "Such as Ctrl+Shift+F10. Press Enter or choose Apply.",
            &format!(r#"<HBox Spacing="{GAP_CONTROLS}" Slot.VAlign="Center"><TextInput Name="hotkey" Placeholder="None" MaxLength="32" Width="160" Height="34" OnCommitted="settings.hotkey"/><Button Text="Apply" OnClicked="settings.hotkey"/></HBox>"#)),
    ].concat();
    let application = [
        format!(r#"<VBox Name="autostart.row" Spacing="0">{}</VBox>"#, setting("Start when I sign in", "", r#"<Checkbox Name="autostart" Style="Switch" OnChanged="settings.autostart" Slot.VAlign="Center"/>"#)),
        setting("Install updates when no game is running", "", &format!(r#"<HBox Spacing="{GAP_CARDS}" Slot.VAlign="Center"><Button Name="check" Text="Check for updates" OnClicked="updates.check" Slot.VAlign="Center"/><Checkbox Name="updates" Style="Switch" OnChanged="settings.updates" Slot.VAlign="Center"/></HBox>"#)),
    ].concat();
    let diagnostics = [
        setting("Export diagnostics", "Saves versions, helper status and sensor readings locally. Excludes logs, settings files and match history. Review before sharing.",
            r#"<Button Name="diagnostics.export" Text="Export diagnostics…" OnClicked="diagnostics.export" Slot.VAlign="Center"/>"#),
    ].concat();
    format!(r##"
    <VBox Name="page.settings" Spacing="0">
     <ScrollBox Name="settings.scroll" Slot.Fill="1">
      <VBox Spacing="{GAP_SECTIONS}" Slot.Padding="{PAD_FORM_PAGE}">
       {heading}
       <HBox Spacing="{GAP_ICON}">
         <Button Text="Connection" OnClicked="settings.connection"/>
         <Button Text="Games" OnClicked="settings.games"/>
         <Button Text="Appearance" OnClicked="settings.appearance"/>
         <Button Text="Overlay" OnClicked="settings.overlay"/>
         <Button Text="System" OnClicked="settings.system"/>
       </HBox>
       {dashboard}{games}{appearance}{overlay}{application}{diagnostics}
      </VBox>
     </ScrollBox>
     <Border Name="connection.draft" Class="raised" Padding="{PAD_DRAFT}" Visibility="Collapsed">
       <HBox Spacing="{GAP_ROW}">
         <Label Text="Unsaved connection settings" TextSize="{TEXT_BODY}" Slot.Fill="1" Slot.VAlign="Center"/>
         <Button Text="Discard" OnClicked="settings.discard"/>
         <Button Text="Save" Style="Primary" OnClicked="settings.save"/>
       </HBox>
     </Border>
     <Border Name="message.box" Class="raised" Padding="{PAD_MESSAGE}" Visibility="Collapsed">
       <Label Name="message" Text="" Wrap="true" TextSize="{TEXT_SMALL}"/>
     </Border>
    </VBox>"##,
        heading = heading("Settings", "Save connection edits and apply shortcut changes. Other settings take effect immediately.", bold),
        dashboard = group("Dashboard", &dashboard, bold), games = group("Game detection", &games, bold), appearance = group("Appearance", &appearance, bold),
        overlay = group("In-game overlay", &overlay, bold), application = group("Starting and updating", &application, bold),
        diagnostics = group("Diagnostics", &diagnostics, bold))
}

include!("tuning_ui.rs");

fn main_xml(size: (i32, i32)) -> String {
    let bold = semibold();
    let bold = bold.as_str();
    format!(r##"
<Window Title="PlayScope" Width="{width}" Height="{height}" MinWidth="{min_w}" MinHeight="{min_h}" Theme="PlayScope">
  <Shortcut Keys="Ctrl+1" Action="nav.overview"/>
  <Shortcut Keys="Ctrl+2" Action="nav.activity"/>
  <Shortcut Keys="Ctrl+3" Action="nav.recordings"/>
  <Shortcut Keys="Ctrl+4" Action="nav.settings"/>
  <Shortcut Keys="Ctrl+5" Action="nav.tuning"/>
  <HBox Name="root" Spacing="0">
    <Border Name="sidebar" Class="sidebar" Padding="{PAD_SIDEBAR}">
      <VBox Spacing="{GAP_LABEL}">
        <HBox Name="brand" Spacing="{GAP_ROW}" Slot.Padding="8,0,8,18">
          {logo}
          <Label Name="brand.name" Text="PlayScope" TextSize="{TEXT_SECTION}" Slot.VAlign="Center" {bold}/>
        </HBox>
        {overview}{activity}{recordings}{tuning}{settings}
        <Spacer Slot.Fill="1"/>
        <HBox Name="this-pc" Spacing="{GAP_CARDS}" Slot.Padding="10,0,8,0">
          <Overlay Slot.VAlign="Center">
            {monitor}
            <Border Name="pc.dot" CornerRadius="{ROUND_DOT_SMALL}" Slot.HAlign="Right" Slot.VAlign="Bottom"><Spacer Width="8" Height="8"/></Border>
          </Overlay>
          <VBox Name="this-pc.text" Spacing="0" Slot.VAlign="Center">
            <Label Name="pc.name" Text="" TextSize="{TEXT_SMALL}"/>
            <Label Text="This PC" TextSize="{TEXT_CAPTION}" Class="muted"/>
          </VBox>
        </HBox>
        <Label Name="version" Text="" TextSize="{TEXT_CAPTION}" Class="muted" Slot.Padding="10,10,0,0"/>
        <Spacer Name="sidebar.width" Width="184" Height="0"/>
      </VBox>
    </Border>
    <VBox Spacing="0" Slot.Fill="1">
      <Switcher Name="pages" Index="0" Slot.Fill="1">
        {overview_page}
        {activity_page}
        {recordings_page}
        {tuning_page}
        {settings_page}
      </Switcher>
      <Separator/>
      <HBox Name="statusbar" Spacing="{GAP_ROW}" Slot.Padding="{PAD_STATUS_BAR}">
        <Border Name="link.dot" CornerRadius="{ROUND_DOT}" Slot.VAlign="Center"><Spacer Width="10" Height="10"/></Border>
        <Label Name="link" Text="" TextSize="{TEXT_SMALL}" Slot.VAlign="Center"/>
        <Border Name="link.sep" Class="line" Slot.VAlign="Center" Slot.Padding="6,0,6,0"><Spacer Width="1" Height="18"/></Border>
        {cloud}
        <Label Name="link.detail" Text="" TextSize="{TEXT_SMALL}" Class="muted" Slot.VAlign="Center"/>
        <Spacer Slot.Fill="1"/>
        <Button Name="connection.fix" Text="Check connection" OnClicked="settings.connection" Visibility="Collapsed" Slot.VAlign="Center"/>
        <Button Name="dashboard" OnClicked="dashboard.open" Slot.VAlign="Center">
          <HBox Spacing="{GAP_CONTROLS}"><Label Text="Open dashboard" Slot.VAlign="Center"/>{open}</HBox>
        </Button>
      </HBox>
    </VBox>
  </HBox>
</Window>"##, width = size.0, height = size.1, min_w = MIN_SIZE.0, min_h = MIN_SIZE.1,
        logo = icon("logo", 26, r#"Name="brand.logo""#), monitor = icon("monitor", 20, r#"Name="this-pc.icon""#),
        cloud = icon("cloud", 18, r#"Name="link.icon""#), open = icon("open", 16, ""),
        overview = nav(Page::Overview, "Overview"), activity = nav(Page::Activity, "Activity"), recordings = nav(Page::Recordings, "Video archive"),
        tuning = nav(Page::Tuning, "Tuning"), tuning_page = assistant_xml(bold),
        settings = nav(Page::Settings, "Settings"),
        overview_page = overview_xml(bold), activity_page = activity_xml(bold), recordings_page = recordings_xml(bold), settings_page = settings_xml(bold))
}

// ---------- helpers ----------

pub fn set_label(w: Rid, s: &str) { unsafe { Rlabel_set_text(w, cstr(s).as_ptr()) } }

pub unsafe fn show(widget: Rid, shown: bool) { Rwidget_set_visibility(widget, if shown { R_VISIBLE } else { R_COLLAPSED }) }

fn shorten(text: &str, most: usize) -> String {
    if text.chars().count() <= most { text.into() } else { text.chars().take(most - 1).collect::<String>().trim_end().to_string() + "…" }
}

pub fn clock(seconds: u64) -> String {
    let (h, m, s) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m}:{s:02}") }
}

/// Preserve the filename extension and the end of a timestamp when space is tight.
fn compact_path(text: &str, most: usize) -> String {
    let len = text.chars().count();
    if len <= most { return text.into() }
    let tail = 18;
    let start: String = text.chars().take(most - tail - 1).collect();
    format!("{start}…{}", text.chars().skip(len - tail).collect::<String>())
}

pub fn number(value: Option<f64>, unit: &str) -> String { value.map_or("–".into(), |v| format!("{v:.0}{unit}")) }

// ---------- settings ----------

/// Told when the overlay is turned on or off. It doesn't wait for Save.
pub static OVERLAY_SWITCHED: std::sync::OnceLock<fn(bool)> = std::sync::OnceLock::new();
fn overlay_switched(on: bool) { if let Some(f) = OVERLAY_SWITCHED.get() { f(on) } }

/// The settings page, in the window that has it, made ready once.
fn wire_settings(window: Rid) {
    action_bind("retention.accept", |sender, _| unsafe { Rdialog_close(sender, 1) });
    action_bind("retention.cancel", |sender, _| unsafe { Rdialog_close(sender, 0) });
    action_bind("overlay.accept", |sender, _| unsafe { Rdialog_close(sender, 1) });
    action_bind("overlay.refuse", |sender, _| unsafe { Rdialog_close(sender, 0) });
    unsafe extern "C" fn overlay_changed(switch: Rid, on: i32, _: *mut std::ffi::c_void) {
        if on == 0 { overlay_switched(false); return }
        Rcheckbox_set_checked(switch, 0); // until the warning is accepted
        warn_about_overlay(Rwidget_get_window(switch));
    }
    unsafe { Rcheckbox_set_changed_callback(widget_find(window, "overlay"), Some(overlay_changed), std::ptr::null_mut()) }
}

fn overlay_warning() -> String {
    format!(r##"
<VBox Spacing="{GAP_CARDS}" Width="380">
  <Label Text="Anti-cheat software could flag this" TextSize="{TEXT_SECTION}"/>
  <Label Text="The overlay is a window of PlayScope's own on top of the game, and adds nothing to the game itself. But no anti-cheat maker has approved it." Wrap="true" TextSize="{TEXT_SMALL}"/>
  <Label Text="A game could refuse to run or, at worst, ban your account. Check the rules of the games you play, and use it at your own risk." Wrap="true" TextSize="{TEXT_SMALL}"/>
  <HBox Spacing="{GAP_CONTROLS}" Slot.HAlign="Right">
    <Button Text="Keep it off" Style="Primary" OnClicked="overlay.refuse"/>
    <Button Text="Turn on" OnClicked="overlay.accept"/>
  </HBox>
</VBox>"##)
}

/// Turns the switch on only if the person still wants to. Returns the warning.
pub fn warn_about_overlay(window: Rid) -> Rid {
    unsafe extern "C" fn closed(_: Rid, accepted: i32, window: *mut std::ffi::c_void) {
        if accepted != 1 { return }
        Rcheckbox_set_checked(widget_find(window as usize as Rid, "overlay"), 1);
        overlay_switched(true);
    }
    let warning = widget_from_xml(&overlay_warning());
    unsafe { Rdialog_open(window, warning, Some(closed), window as usize as *mut _) }
    warning
}

/// The delay is a number, never a user-supplied path or template.
pub fn confirm_retention(window: Rid, days: u32, callback: RDialogClosedCallback) -> Rid {
    let when = match days {
        0 => "immediately after verification".into(),
        1 => "one day after archiving".into(),
        n => format!("{n} days after archiving"),
    };
    let dialog = widget_from_xml(&format!(r#"
      <VBox Spacing="{GAP_SECTIONS}" Width="400">
        <Label Text="Delete local videos after archiving?" TextSize="{TEXT_PROMPT}" Wrap="true"/>
        <Label Text="PlayScope will delete original videos from this PC {when}. This also applies to previously archived videos. Those already due may be deleted as soon as the archive runs." TextSize="{TEXT_BODY}" Wrap="true"/>
        <Label Text="The verified copy stays on the network share." TextSize="{TEXT_SMALL}" Class="muted" Wrap="true"/>
        <HBox Spacing="{GAP_CONTROLS}" Slot.HAlign="Right">
          <Button Text="Cancel" Style="Primary" OnClicked="retention.cancel"/>
          <Button Text="Save deletion rule" OnClicked="retention.accept"/>
        </HBox>
      </VBox>"#));
    unsafe { Rdialog_open(window, dialog, callback, std::ptr::null_mut()) }
    dialog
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

pub struct Main {
    pub window: Rid,
    look: Look,
    page: Page,
    compact: bool,
    chart_height: f32,
    shown: Option<View>,
    recordings: Option<Recordings>,
    transfer_selection: i32,
    art: std::collections::HashMap<PathBuf, Rid>,
    games: Vec<String>,
    filter: i32,
}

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
        for (prefix, count) in [("row", ROWS), ("recent", RECENT)] {
            for i in 0..count {
                let detail = widget_find(window, &format!("{prefix}{i}.detail"));
                action_bind(&format!("{prefix}{i}.expand"), move |_, _| unsafe {
                    let opening = Rwidget_get_visibility(detail) != R_VISIBLE;
                    show(detail, opening);
                    if opening { Rwidget_scroll_into_view(detail) }
                });
            }
        }
        unsafe {
            let chart = widget_find(window, "chart");
            let line = Rplot_add_series(chart, cstr("").as_ptr()); // a name would be in front of "42 s ago, 187"
            Rplot_set_series_line(chart, line, R_PLOT_LINE_SOLID, 2.0);
            Rplot_set_series_fill(chart, line, 0.10);
            Rplot_set_axis_visible(chart, R_PLOT_X, 1);
            Rplot_set_axis_grid(chart, R_PLOT_X, 0);
            Rplot_set_axis_format(chart, R_PLOT_Y, cstr("%.0f").as_ptr());
            // X is how long ago, so now is on the right.
            Rplot_set_axis_inverted(chart, R_PLOT_X, 1);
            Rplot_set_axis_format(chart, R_PLOT_X, cstr("%.0f s ago").as_ptr());
            // It only shows the last two minutes: nothing to pan or zoom. Pointing at the line shows that second.
            Rplot_set_axis_locked(chart, R_PLOT_X, 1);
            Rplot_set_axis_locked(chart, R_PLOT_Y, 1);
            Rplot_set_mouse_text(chart, 0);
            let scores = widget_find(window, "t.plot");
            let series = Rplot_add_series(scores, cstr("Score").as_ptr());
            Rplot_set_series_marker(scores, series, R_PLOT_MARKER_CIRCLE, 4.5);
            Rplot_set_series_line(scores, series, R_PLOT_LINE_NONE, 0.);
        }
        let mut main = Main { window, look, page: Page::Overview, compact: false, chart_height: 0.0, shown: None, recordings: None, transfer_selection: -1, art: Default::default(), games: Vec::new(), filter: 0 };
        main.paint();
        main.go(Page::Overview);
        main.adapt();
        main
    }

    pub fn page(&self) -> Page { self.page }

    /// Shows a page. The others keep what was typed in them.
    pub fn go(&mut self, page: Page) {
        if self.page != page {
            unsafe { Rwidget_play_transition(widget_find(self.window, &format!("page.{}", page.key())), R_TRANSITION_FADE, 0.0) }
        }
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

    /// The seven-day totals and game cards stay unfiltered. Only filter the listed entries.
    fn filter_activity(&mut self) {
        unsafe {
            let selected = Rcombo_box_get_selected(widget_find(self.window, "history.filter"));
            if self.filter == selected { return }
            self.filter = selected;
            let game = self.games.get((selected - 1) as usize);
            if let Some(view) = &self.shown {
                let total = view.totals.as_ref().map_or(view.recent.len(), |t| t.count);
                let listed = view.recent.len();
                let title = if let Some(g) = game {
                    let matching = view.recent.iter().filter(|r| r.game == *g).count();
                    format!("{matching} of the latest {listed}")
                } else if total > listed { format!("Latest {listed} of {total}") } else { "Recent activity".into() };
                set_label(widget_find(self.window, "history.title"), &title);
                for (i, row) in view.recent.iter().enumerate() {
                    show(widget_find(self.window, &format!("row{i}")), game.is_none_or(|g| *g == row.game));
                }
            }
        }
    }

    /// With little room, the sidebar shows only its icons. Cheap enough to ask each time the window wakes.
    pub fn adapt(&mut self) {
        if self.page == Page::Activity { self.filter_activity() }
        if self.page == Page::Recordings {
            unsafe {
                let selected = Rlist_view_get_selected(widget_find(self.window, "rec.history"));
                if self.transfer_selection != selected {
                    self.transfer_selection = selected;
                    let label = widget_find(self.window, "rec.selected");
                    let line = self.recordings.as_ref().and_then(|r| r.history.get(selected as usize));
                    if let Some(text) = line { set_label(label, text) }
                    show(label, line.is_some());
                }
            }
        }
        let (mut x, mut y, mut width, mut height) = (0.0, 0.0, 0.0, 0.0);
        unsafe { Rwidget_get_rect(widget_find(self.window, "root"), &mut x, &mut y, &mut width, &mut height) }
        let compact = width > 0.0 && width < COMPACT_BELOW;
        if height > 0.0 {
            let chart_height = (height - 396.0).clamp(80.0, 300.0);
            if self.chart_height != chart_height {
                self.chart_height = chart_height;
                unsafe { Rwidget_set_size(widget_find(self.window, "chart"), 0.0, chart_height) }
            }
        }
        if compact == self.compact { return }
        self.compact = compact;
        unsafe {
            for name in ["brand.name", "this-pc.text", "version", "sidebar.width", "nav.overview.label", "nav.activity.label", "nav.recordings.label", "nav.tuning.label", "nav.settings.label"] {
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
            for name in ["total.fps.icon", "total.count.icon", "total.time.icon", "activity.arrow",
                "rec.pending.icon", "rec.archived.icon", "rec.reclaimed.icon"] { tint(name, look.accent()) }
            for name in ["notice.icon", "outdated.icon", "rec.problem.icon"] { tint(name, look.tone(Tone::Warn)) }
            for name in ["this-pc.icon", "link.icon"] { tint(name, look.muted()) }
            // The quiet outline of every card. The theme can't give a Border one.
            fn outline(widget: Rid, (r, g, b): Rgb) {
                unsafe {
                    if Rwidget_has_class(widget, c"card".as_ptr()) != 0 && Rwidget_has_class(widget, c"plain".as_ptr()) == 0 {
                        Rborder_set_outline(widget, 1.0, r, g, b, 1.0)
                    }
                    for i in 0..Rwidget_get_child_count(widget) { outline(Rwidget_get_child(widget, i), (r, g, b)) }
                }
            }
            outline(widget_find(self.window, "root"), rgb(look.line()));
            let (r, g, b) = rgb(look.tone(Tone::Good));
            Rplot_set_series_color(widget_find(self.window, "chart"), 0, r, g, b, 1.0);
            let (r, g, b) = rgb(look.accent());
            Rplot_set_series_color(widget_find(self.window, "t.plot"), 0, r, g, b, 1.0);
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

    /// Align the requested section close to the top of the settings viewport.
    pub fn jump(&self, control: &str) {
        unsafe {
            let scroll = widget_find(self.window, "settings.scroll");
            Rscroll_box_set_offset(scroll, 0.0, 0.0);
            if control != "enabled" {
                let mut top = 0.0;
                Rwidget_get_rect(widget_find(self.window, control), std::ptr::null_mut(), &mut top, std::ptr::null_mut(), std::ptr::null_mut());
                Rscroll_box_set_offset(scroll, 0.0, (top - 60.0).max(0.0));
            }
        }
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
                set_label(find("rec.current"), &compact_path(file, 46));
                Rwidget_set_tooltip(find("rec.current"), cstr(file).as_ptr());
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
            show(find("rec.history.box"), r.on || !r.history.is_empty());
            show(find("rec.history.none"), r.history.is_empty());
            if old.as_ref().map_or(true, |o| o.history != r.history) {
                let list = find("rec.history");
                Rlist_view_clear_items(list);
                self.transfer_selection = -1;
                show(find("rec.selected"), false);
                for line in &r.history { Rlist_view_add_item(list, cstr(&compact_path(line, 68)).as_ptr()); }
            }
        }
        self.recordings = Some(r);
    }

    unsafe fn picture(&mut self, name: &str, game: &str, art: Option<&PathBuf>) {
        let window = self.window;
        let find = |part: &str| widget_find(window, &format!("{name}{part}"));
        let texture = art.map_or(R_INVALID_ID, |path| *self.art.entry(path.clone())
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
        self.picture(name, &game.name, game.art.as_ref());
        // The newest that fit.
        let shown = &game.matches[game.matches.len().saturating_sub(squares)..];
        for n in 0..squares {
            let square = part(&format!(".{n}"));
            show(square, n < shown.len());
            if let Some((smooth, text)) = shown.get(n) {
                let (r, g, b) = rgb(look.tone(match smooth { Some(true) => Tone::Good, Some(false) => Tone::Warn, None => Tone::Quiet }));
                let radius = if *smooth == Some(true) { 6.0 } else { 1.0 };
                Rborder_set_corner_radius(square, radius, radius, radius, radius);
                Rwidget_set_size(square, 11.0, if smooth.is_none() { 4.0 } else { 11.0 });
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

            // The sidebar and the status bar.
            set_label(find("pc.name"), &shorten(&view.pc, 20));
            dot("pc.dot", if view.connected { Tone::Good } else { Tone::Quiet });
            let status = if view.connected { "Dashboard connected" } else if view.link.tone == Tone::Bad { &view.link.text } else { "No recent dashboard reply" };
            Rwidget_set_tooltip(find("this-pc"), cstr(&format!("{} · {status}", view.pc)).as_ptr());
            dot("link.dot", view.link.tone);
            set_label(find("link"), &view.link.text);
            set_label(find("link.detail"), &view.link.detail);
            for name in ["link.sep", "link.icon", "link.detail"] { show(find(name), !view.link.detail.is_empty()) }
            let problem = view.link.tone == Tone::Bad;
            show(find("dashboard"), view.dashboard && !problem);
            show(find("connection.fix"), problem);
            color("link", if problem { Tone::Bad } else { Tone::Text });
            dot("connection.dot", view.link.tone);
            let why = if view.link.error.is_empty() { &view.link.detail } else { &view.link.error };
            set_label(find("connection"), &if why.is_empty() { view.link.text.clone() } else { format!("{}. {why}", view.link.text.trim_end_matches('…')) });

            // Overview: what is happening now.
            let live = view.live.as_ref();
            show(find("hero"), live.is_none());
            show(find("live"), live.is_some());
            show(find("activity.live"), live.is_some());
            let partial = view.idle && view.fps_notice.as_ref().is_some_and(|(_, fix)| *fix);
            let tone = if partial { Tone::Warn } else { view.dot };
            let title = match tone {
                Tone::Warn if partial => "FPS unavailable",
                Tone::Warn => "Waiting for match",
                Tone::Bad => "Cannot record",
                _ => "Ready to record",
            };
            set_label(find("hero.title"), title);
            show(find("hero.text"), live.is_none() && !view.idle);
            set_label(find("hero.text"), &if !view.idle && view.dot == Tone::Warn {
                format!("{} · {}", view.title, view.subtitle)
            } else { view.subtitle.clone() });
            for (badge, state, tone) in [("hero", "hero.title", tone), ("live", "live.state", Tone::Good)] {
                dot(&format!("{badge}.dot"), tone);
                color(state, tone);
                let (r, g, b) = rgb(look.tint(look.tone(tone)));
                Rborder_set_background(find(&format!("{badge}.badge")), r, g, b, 1.0);
            }
            if old.as_ref().is_some_and(|o| o.live.is_some() != live.is_some()) {
                Rscroll_box_set_offset(find("page.overview"), 0.0, 0.0);
            }
            if let Some(l) = live {
                set_label(find("live.state"), if l.play { "Play session" } else { "Recording match" });
                set_label(find("live.time"), &clock(l.seconds));
                set_label(find("live.game"), &shorten(&view.title, 24));
                Rwidget_set_tooltip(find("live.game"), cstr(&view.title).as_ptr());
                set_label(find("live.place"), &view.place);
                set_label(find("fps"), &number(l.fps, ""));
                color("fps", Tone::Text);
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
                set_label(find("spikes"), &format!("{} lag spike{}", l.spikes, if l.spikes == 1 { "" } else { "s" }));
                color("spikes", if l.spikes > 0 { Tone::Warn } else { Tone::Text });
                set_label(find("event"), &l.event);
                show(find("event"), !l.event.is_empty());
                let chart = find("chart");
                let drawn = l.chart.iter().flatten().count() > 1;
                show(find("chart.card"), drawn || view.fps_notice.is_none());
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
            let notice = view.fps_notice.as_ref();
            show(find("notice"), notice.is_some());
            if let Some((text, fix)) = notice {
                set_label(find("notice.text"), text);
                show(find("notice.fix"), *fix);
            }
            let outdated = view.dashboard_notice.as_ref().filter(|_| !setup && live.is_none() && !problem);
            show(find("outdated"), outdated.is_some());
            if let Some(text) = outdated { set_label(find("outdated.text"), text) }

            // Overview: the latest session and games, while nothing is being recorded.
            let recap = view.recap.as_ref().filter(|_| live.is_none());
            show(find("last"), recap.is_some());
            if let Some(r) = recap {
                let game = view.recent.first().filter(|_| r.games == 1);
                let title = game.map_or_else(|| format!("{} games", r.games), |g| g.game.clone());
                self.picture("last", &title, game.and_then(|g| g.thumbnail.as_ref()));
                set_label(find("last.game"), &shorten(&title, 26));
                Rwidget_set_tooltip(find("last.game"), cstr(&title).as_ptr());
                set_label(find("last.when"), &r.when);
                set_label(find("last.fps"), &number(r.fps, ""));
                set_label(find("last.fps.note"), &r.best.map_or_else(|| "No FPS data".into(), |v| format!("Best average {v:.0} FPS")));
                set_label(find("last.spikes"), &r.spikes.to_string());
                set_label(find("last.spikes.note"), &format!("{} of {} affected", r.affected, r.online));
                color("last.spikes", if r.spikes > 0 { Tone::Warn } else { Tone::Text });
                for name in ["last.spikes.card", "last.spikes.line"] { show(find(name), r.online > 0) }
                set_label(find("last.count"), &r.count.to_string());
                set_label(find("last.count.label"), &r.count_label);
                set_label(find("last.count.note"), &r.started);
            }
            show(find("played"), live.is_none() && !view.recent.is_empty());
            show(find("overview.empty"), live.is_none() && view.recent.is_empty() && view.idle);
            if old.as_ref().is_none_or(|o| o.shelf != view.shelf) {
                for i in 0..GAMES { self.game(&format!("game{i}"), view.shelf.get(i), SQUARES) }
            }

            show(find("totals"), view.totals.is_some());
            if let Some(t) = &view.totals {
                set_label(find("total.count"), &t.count.to_string());
                set_label(find("total.count.label"), &t.count_label);
                set_label(find("total.time"), &t.time);
                set_label(find("total.fps"), &number(t.fps, ""));
            }
            set_label(find("games.key"), &format!("Up to {GAMES} recent games · latest {SQUARES} results per game, newest on the right. Green circle = no spikes, amber square = lag spikes, grey dash = play session."));
            show(find("games"), !view.shelf.is_empty());
            show(find("history"), !view.recent.is_empty());
            show(find("activity.empty"), view.recent.is_empty());
            let changed = old.as_ref().is_none_or(|o| o.recent != view.recent || o.totals != view.totals);
            if changed {
                let combo = find("history.filter");
                let selected = self.games.get((self.filter - 1) as usize).cloned();
                self.games.clear();
                Rcombo_box_clear_items(combo);
                Rcombo_box_add_item(combo, c"All games".as_ptr());
                for row in &view.recent {
                    if !self.games.contains(&row.game) {
                        self.games.push(row.game.clone());
                        Rcombo_box_add_item(combo, cstr(&row.game).as_ptr());
                    }
                }
                let index = self.games.iter().position(|g| Some(g) == selected.as_ref()).map_or(0, |i| i as i32 + 1);
                Rcombo_box_set_selected(combo, index);
                self.filter = -1;
                for (prefix, count) in [("row", ROWS), ("recent", RECENT)] {
                    for i in 0..count {
                        let name = format!("{prefix}{i}");
                        let part = |p: &str| find(&format!("{name}{p}"));
                        let row = view.recent.get(i);
                        show(part(""), row.is_some());
                        show(part(".detail"), false);
                        let Some(row) = row else { continue };
                        set_label(part(".game"), &shorten(&row.game, 21));
                        set_label(part(".when"), &row.when);
                        set_label(part(".duration"), &row.duration);
                        set_label(part(".fps"), &row.fps);
                        set_label(part(".network"), &row.network);
                        set_label(part(".detail"), &format!("{} · {} · {}", row.game, row.day, row.detail));
                        Rwidget_set_tooltip(part(".button"), cstr(&format!("{} · Show or hide details", row.game)).as_ptr());
                        color(&format!("{name}.network"), row.network_color);
                        self.picture(&name, &row.game, row.thumbnail.as_ref());
                    }
                }
            }
        }
        self.shown = Some(view);
        if self.filter == -1 { self.filter_activity() }
    }
}
