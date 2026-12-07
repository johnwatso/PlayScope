//! The two windows: what they contain and how a View is shown. It knows nothing about capturing, so that
//! scripts/preview-ui.sh can draw it on any computer.
use raven::*;
use crate::appearance::{Look, Tone};

type Rgb = (f32, f32, f32);
fn rgb(c: u32) -> Rgb { let part = |shift: u32| (c >> shift & 255) as f32 / 255.0; (part(16), part(8), part(0)) }

/// How many recent matches fit: in their own pane, under the header, and with a match or the setup card there too.
pub const ROWS: usize = 10;
const ROWS_HEADER: usize = 7;
/// How many games fit on the shelf, and the matches shown as squares for each.
pub const GAMES: usize = 6;
pub const SQUARES: usize = 34; // two rows
const ROWS_PLAYING: usize = 2;
const ROWS_SETUP: usize = 4;
pub const CHART_SECONDS: usize = 120;

#[derive(Clone, PartialEq)]
pub struct View {
    pub dot: Tone,
    pub title: String,
    pub subtitle: String,
    pub live: Option<Live>,
    pub recent: Vec<Row>, // newest first
    pub recap: Option<Recap>, // with the recent matches open
    pub shelf: Vec<Game>,     // the same
    pub week: String,
    pub upload: (Tone, String),
    pub dashboard: bool, // there is one to open
    pub idle: bool, // no game is running and nothing is wrong
    pub history: bool, // the recent matches are open, also during a match
    pub fps_notice: Option<(String, bool)>, // why FPS isn't recorded, and whether to offer to fix it
    pub dashboard_notice: Option<String>, // the dashboard is out of date
    pub setup: bool, // nobody has connected one yet, or chosen to do without
}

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

#[derive(Clone, PartialEq)]
pub struct Row { pub game: String, pub when: String, pub fps: String, pub network: String, pub network_color: Tone }

/// The latest session.
#[derive(Clone, PartialEq)]
pub struct Recap { pub when: String, pub summary: String, pub fps: Option<f64>, pub spikes: u64, pub smooth: usize, pub network: bool } // network: it had online matches

/// A game and its matches in the last 7 days.
#[derive(Clone, PartialEq)]
pub struct Game {
    pub name: String,
    pub summary: String,
    pub fps: Option<f64>,
    pub art: Option<std::path::PathBuf>,
    pub matches: Vec<(Option<bool>, String)>, // oldest first, at most SQUARES: without lag spikes (None for a play session), and what it says when pointed at
}

/// Behind the initials of a game without a picture.
const TILES: [Rgb; 5] = [(0.36, 0.16, 0.10), (0.15, 0.22, 0.29), (0.24, 0.20, 0.54), (0.03, 0.31, 0.25), (0.44, 0.17, 0.07)];

fn initials(name: &str) -> String { name.split_whitespace().filter_map(|w| w.chars().find(|c| c.is_alphanumeric())).take(2).collect::<String>().to_uppercase() }

/// Windows 11's look, light or dark, with PlayScope's colours. Loading it again changes the windows that are open.
/// What is in the XML below takes its colours from the classes here. update() sets those that say something.
fn theme_xml(look: Look) -> String {
    let (card, notice, recap) = (look.card(), look.notice(), look.recap());
    let see_through = |(color, alpha): (u32, u8)| format!("#{color:06X}{alpha:02X}");
    format!(r##"
<Theme Name="PlayScope" Look="{name}" Accent="#{accent:06X}">
  <Colors AccentText="#{on_accent:06X}" Text="#{text:06X}"/>
  <Style Widget="Label" Class="muted" Text="#{muted:06X}"/>
  <Style Widget="Label" Class="accent" Text="#{accent:06X}"/>
  <Style Widget="Border" Class="card" Panel="{card}"/>
  <Style Widget="Border" Class="notice" Panel="{notice}"/>
  <Style Widget="Border" Class="recap" Panel="{recap}"/>
</Theme>"##, name = if look.dark { "WindowsDark" } else { "WindowsLight" }, accent = look.accent(), on_accent = look.on_accent(),
        text = look.tone(Tone::Text), muted = look.muted(), card = see_through(card), notice = see_through(notice), recap = see_through(recap))
}

unsafe fn load_theme(look: Look) { Rtheme_load_from_memory(cstr(&theme_xml(look)).as_ptr(), 0); }

fn tile(name: &str, label: &str) -> String {
    format!(r##"<VBox Name="{name}.tile" Spacing="0" Slot.Fill="1"><Label Name="{name}" Text="–" TextSize="24"/><Label Text="{label}" TextSize="12" Class="muted"/></VBox>"##)
}

fn main_xml() -> String {
    let rows: String = (0..ROWS).map(|i| format!(r##"
      <HBox Name="row{i}" Spacing="8" Visibility="Collapsed" Appear="Fade" AppearDelay="{delay:.2}">
        <VBox Spacing="1" Slot.Fill="1"><Label Name="row{i}.game" Text="" TextSize="14"/><Label Name="row{i}.when" Text="" TextSize="12" Class="muted"/></VBox>
        <VBox Spacing="1"><Label Name="row{i}.fps" Text="" TextSize="14" Slot.HAlign="Right"/><Label Name="row{i}.network" Text="" TextSize="12" Slot.HAlign="Right"/></VBox>
      </HBox>"##, delay = i as f64 * 0.04)).collect();
    let squares = |game: usize| (0..SQUARES).map(|i| format!(r##"<Border Name="game{game}.{i}" CornerRadius="3" Visibility="Collapsed"><Spacer Width="12" Height="12"/></Border>"##)).collect::<String>();
    let shelf: String = (0..GAMES).map(|i| format!(r##"
      <Border Name="game{i}" CornerRadius="8" Class="card" Padding="12" Visibility="Collapsed" Appear="FlyUp" AppearDelay="{delay:.2}">
        <HBox Spacing="14">
          <Overlay Slot.VAlign="Top">
            <Border Name="game{i}.tile" CornerRadius="6"><Spacer Width="72" Height="108"/></Border>
            <Label Name="game{i}.initials" Text="" TextSize="24" Color="#EBEDF2" Slot.HAlign="Center" Slot.VAlign="Center"/>
            <Image Name="game{i}.art" Width="72" Height="108" CornerRadius="6" Stretch="Fill"/>
          </Overlay>
          <VBox Spacing="2" Slot.Fill="1">
            <Label Name="game{i}.name" Text="" TextSize="16"/>
            <Label Name="game{i}.summary" Text="" TextSize="12" Class="muted"/>
            <HBox Spacing="6"><Label Name="game{i}.fps" Text="" TextSize="20"/><Label Name="game{i}.unit" Text="average fps" TextSize="12" Class="muted" Slot.VAlign="Center"/></HBox>
            <WrapBox Spacing="4" Slot.Padding="0,4,0,0">{squares}</WrapBox>
          </VBox>
        </HBox>
      </Border>"##, delay = 0.06 + i as f64 * 0.06, squares = squares(i))).collect();
    format!(r##"
<Window Title="PlayScope" Width="440" Height="640" Resizable="false" Theme="PlayScope" Backdrop="Mica">
  <VBox Spacing="16" Slot.Padding="20">
    <HBox Name="header" Spacing="12">
      <Border Name="dot" CornerRadius="5" Background="#8A909C" Slot.VAlign="Center"><Spacer Width="10" Height="10"/></Border>
      <VBox Spacing="1" Slot.Fill="1">
        <Label Name="title" Text="PlayScope" TextSize="20"/>
        <Label Name="subtitle" Text="" TextSize="13" Class="muted" Wrap="true"/>
      </VBox>
      <Label Name="time" Text="" TextSize="20" Slot.VAlign="Center"/>
    </HBox>
    <VBox Name="home" Spacing="6" Slot.Fill="1" Visibility="Collapsed">
      <Spacer Slot.Fill="1"/>
      <Label Text="😴" TextSize="72" Slot.HAlign="Center" Appear="Pop"/>
      <Label Name="home.title" Text="" TextSize="24" Slot.HAlign="Center"/>
      <Label Name="home.subtitle" Text="" TextSize="13" Class="muted" Slot.HAlign="Center"/>
      <VBox Name="home.recent" Spacing="10" Slot.HAlign="Center" Slot.Padding="0,14,0,0">
        <Button Text="Recent matches" OnClicked="history.open" Slot.HAlign="Center"/>
        <Label Name="home.week" Text="" TextSize="12" Class="muted" Slot.HAlign="Center"/>
      </VBox>
      <Spacer Slot.Fill="1"/>
    </VBox>
    <VBox Name="live" Spacing="10" Visibility="Collapsed">
      <Border CornerRadius="8" Class="card" Padding="16" Appear="FlyUp">
        <VBox Spacing="12">
          <HBox Spacing="8">{fps}{low}{gpu}{cpu}</HBox>
          <Plot Name="chart" Height="112" Visibility="Collapsed" Legend="Hidden"/>
        </VBox>
      </Border>
      <Border Name="network" CornerRadius="8" Class="card" Padding="16" Appear="FlyUp" AppearDelay="0.08">
        <VBox Spacing="10">
          <HBox Spacing="8">{ping}{spikes}{loss}</HBox>
          <Label Name="event" Text="" TextSize="12" Class="muted"/>
        </VBox>
      </Border>
    </VBox>
    <Border Name="notice" CornerRadius="8" Class="notice" Padding="16,12" Visibility="Collapsed" Appear="FlyUp">
      <HBox Spacing="12">
        <Label Name="notice.text" Text="" TextSize="13" Wrap="true" Slot.Fill="1" Slot.VAlign="Center"/>
        <Button Name="notice.fix" Text="Fix" OnClicked="fps.fix" Slot.VAlign="Center"/>
      </HBox>
    </Border>
    <Border Name="outdated" CornerRadius="8" Class="notice" Padding="16,12" Visibility="Collapsed" Appear="FlyUp">
      <HBox Spacing="12">
        <Label Name="outdated.text" Text="" TextSize="13" Wrap="true" Slot.Fill="1" Slot.VAlign="Center"/>
        <Button Text="Open dashboard settings" OnClicked="dashboard.settings" Slot.VAlign="Center"/>
      </HBox>
    </Border>
    <Border Name="setup" CornerRadius="8" Class="card" Padding="16" Visibility="Collapsed" Appear="FlyUp">
      <VBox Spacing="12">
        <Label Text="Connect your dashboard" TextSize="16"/>
        <Label Text="It keeps every match, and compares drivers, tuning and PCs. This PC only keeps the last 7 days." TextSize="13" Wrap="true"/>
        <Label Text="Already have one? Open it in a browser on this PC, go to PCs and choose Connect this PC." TextSize="13" Wrap="true"/>
        <HBox Spacing="8">
          <Button Text="Set up a dashboard" Style="Primary" OnClicked="dashboard.open"/>
          <Button Text="Use without one" OnClicked="setup.skip"/>
        </HBox>
      </VBox>
    </Border>
    <HBox Name="recent" Spacing="8">
      <Button Name="back" Text="Back" OnClicked="history.close"/>
      <Label Text="Recent" TextSize="14" Slot.Fill="1" Slot.VAlign="Center"/>
      <Label Name="week" Text="" TextSize="12" Class="muted" Slot.VAlign="Center"/>
      <Button Name="all" Text="See all" OnClicked="history.open"/>
    </HBox>
    <ScrollBox Name="list" Slot.Fill="1">
      <VBox Spacing="10">
        <Border Name="recap" CornerRadius="8" Class="recap" Padding="16" Visibility="Collapsed" Appear="FlyUp">
          <VBox Spacing="2">
            <Label Name="recap.when" Text="" TextSize="12" Class="accent"/>
            <Label Name="recap.summary" Text="" TextSize="22"/>
            <HBox Spacing="8" Slot.Padding="0,8,0,0">{recap_fps}{recap_spikes}{recap_smooth}</HBox>
          </VBox>
        </Border>
        {shelf}
        <Label Name="latest" Text="Latest" TextSize="14" Slot.Padding="0,6,0,0" Visibility="Collapsed"/>
        <Border Name="rows" CornerRadius="8" Class="card" Padding="16,12"><VBox Spacing="10">{rows}</VBox></Border>
        <Label Name="empty" Text="Matches and play sessions from the last 7 days appear here." TextSize="13" Class="muted" Wrap="true"/>
      </VBox>
    </ScrollBox>
    <HBox Spacing="8">
      <Border Name="upload.dot" CornerRadius="4" Background="#8A909C" Slot.VAlign="Center"><Spacer Width="8" Height="8"/></Border>
      <Label Name="upload" Text="" TextSize="12" Class="muted" Slot.Fill="1" Slot.VAlign="Center"/>
      <Button Text="Settings" OnClicked="settings.open"/>
      <Button Name="dashboard" Text="Open dashboard" Style="Primary" OnClicked="dashboard.open"/>
    </HBox>
  </VBox>
</Window>"##, fps = tile("fps", "FPS"), low = tile("low", "1% low"), gpu = tile("gpu", "GPU"), cpu = tile("cpu", "CPU"),
        ping = tile("ping", "Ping"), spikes = tile("spikes", "Lag spikes"), loss = tile("loss", "Packet loss"),
        recap_fps = tile("recap.fps", "Average FPS"), recap_spikes = tile("recap.spikes", "Lag spikes"), recap_smooth = tile("recap.smooth", "Smooth matches"))
}

const SETTINGS_SIZE: (i32, i32, i32) = (500, 784, 974); // width, height, height with the connection details open, which scrolls: 1080p has no room for more
const SETTINGS_XML: &str = r##"
<Window Title="PlayScope settings" Width="500" Height="784" Resizable="false" Theme="PlayScope" Backdrop="Mica">
  <VBox Spacing="12" Slot.Padding="20">
  <ScrollBox Slot.Fill="1"><VBox Spacing="12">
    <Label Text="Dashboard" TextSize="16"/>
    <Label Text="It keeps every match. To connect this PC, open your dashboard in a browser on it, go to PCs and choose Connect this PC." Wrap="true" TextSize="12" Class="muted"/>
    <HBox Spacing="8">
      <Checkbox Name="enabled" Text="Send matches to my dashboard" Style="Switch" Slot.Fill="1" Slot.VAlign="Center"/>
      <Button Name="setup" Text="Set up a dashboard" OnClicked="dashboard.open"/>
    </HBox>
    <VBox Spacing="4">
      <Label Text="Name of this PC" TextSize="12"/>
      <TextInput Name="pc" Placeholder="Windows computer name" MaxLength="64" Height="34"/>
    </VBox>
    <Expander Name="details" Title="Connection details" Expanded="false">
      <VBox Spacing="8" Slot.Padding="4,8">
        <Label Text="InfluxDB address (port 8086, not the dashboard's)" TextSize="12"/>
        <TextInput Name="url" Placeholder="http://192.168.1.10:8086" MaxLength="256" Height="34"/>
        <HBox Spacing="8">
          <VBox Spacing="4" Slot.Fill="1"><Label Text="Organization" TextSize="12"/><TextInput Name="org" MaxLength="256" Height="34"/></VBox>
          <VBox Spacing="4" Slot.Fill="1"><Label Text="Bucket" TextSize="12"/><TextInput Name="bucket" MaxLength="256" Height="34"/></VBox>
        </HBox>
        <Label Text="Write-only token" TextSize="12"/>
        <TextInput Name="token" Password="true" MaxLength="4096" Height="34"/>
        <HBox Spacing="10">
          <Button Name="test" Text="Test connection" OnClicked="settings.test"/>
          <Label Text="Adds one test point to the bucket." TextSize="12" Class="muted" Slot.VAlign="Center"/>
        </HBox>
      </VBox>
    </Expander>
    <Separator/>
    <Label Text="Single-player games" TextSize="16"/>
    <Checkbox Name="auto_play" Text="Record Steam games without an online match" Style="Switch"/>
    <Label Text="Online matches are found by themselves. Games Steam lists as single-player are recorded as play sessions. Games with both get a play session after 3 minutes in the game without a match." Wrap="true" TextSize="12" Class="muted"/>
    <Label Text="Choose other games to record as play sessions: a play session starts when the game is in front, and lasts until it closes." Wrap="true" TextSize="12" Class="muted"/>
    <Label Text="Installed on Steam" TextSize="12"/>
    <HBox Spacing="8">
      <ComboBox Name="play.steam" Searchable="true" Selected="-1" Slot.Fill="1"/>
      <Button Text="Add" OnClicked="play.add_steam"/>
    </HBox>
    <Label Text="From Xbox, Epic or another store" TextSize="12"/>
    <Label Text="The game's program, as Task Manager shows it under Details while the game runs." Wrap="true" TextSize="12" Class="muted"/>
    <HBox Spacing="8">
      <TextInput Name="play.exe" Placeholder="eldenring.exe" MaxLength="64" Height="34" Slot.Fill="1"/>
      <TextInput Name="play.name" Placeholder="Name to show" MaxLength="64" Height="34" Slot.Fill="1"/>
      <Button Text="Add" OnClicked="play.add_program"/>
    </HBox>
    <ListView Name="play.list" Height="96"/>
    <HBox Spacing="8">
      <Label Name="play.none" Text="No games chosen." TextSize="12" Class="muted" Slot.Fill="1" Slot.VAlign="Center"/>
      <Button Name="play.remove" Text="Remove" OnClicked="play.remove"/>
    </HBox>
    <Separator/>
    <Label Text="Appearance" TextSize="16"/>
    <HBox Spacing="8">
      <Label Text="Theme" Slot.VAlign="Center"/>
      <ComboBox Name="theme" Items="Follow Windows|Dark|Light" Selected="0" Slot.Fill="1"/>
      <Label Text="Accent" Slot.VAlign="Center" Slot.Padding="8,0,0,0"/>
      <ComboBox Name="accent" Items="Green|Blue|Purple|Rose" Selected="0" Slot.Fill="1"/>
    </HBox>
    <Separator/>
    <Label Text="In-game overlay" TextSize="16"/>
    <Checkbox Name="overlay" Text="Show CPU, GPU and FPS over the game" Style="Switch"/>
    <HBox Spacing="8">
      <Label Text="Shortcut to show or hide it" Slot.Fill="1" Slot.VAlign="Center"/>
      <TextInput Name="hotkey" Placeholder="None" MaxLength="32" Width="160" Height="34"/>
    </HBox>
    <Label Text="It shows while a game is running, also outside a match. With Settings open, an example shows where it goes. Anti-cheat software could flag it." Wrap="true" TextSize="12" Class="muted"/>
    <Separator/>
    <Label Text="Starting and updating" TextSize="16"/>
    <Checkbox Name="autostart" Text="Start when I sign in" Style="Switch"/>
    <HBox Spacing="8">
      <Checkbox Name="updates" Text="Install updates when no game is running" Style="Switch" Slot.Fill="1" Slot.VAlign="Center"/>
      <Button Name="check" Text="Check for updates" OnClicked="updates.check"/>
    </HBox>
  </VBox></ScrollBox>
    <Label Name="message" Text="" Wrap="true" TextSize="12"/>
    <HBox Spacing="8">
      <Label Name="version" Text="" TextSize="12" Class="muted" Slot.Fill="1" Slot.VAlign="Center"/>
      <Button Text="Close" OnClicked="settings.close"/>
      <Button Text="Save" Style="Primary" OnClicked="settings.save"/>
    </HBox>
  </VBox>
</Window>"##;

pub fn set_label(w: Rid, s: &str) { unsafe { Rlabel_set_text(w, cstr(s).as_ptr()) } }

unsafe fn show(widget: Rid, shown: bool) { Rwidget_set_visibility(widget, if shown { R_VISIBLE } else { R_COLLAPSED }) }

/// Told when the overlay is turned on or off. It doesn't wait for Save.
pub static OVERLAY_SWITCHED: std::sync::OnceLock<fn(bool)> = std::sync::OnceLock::new();
fn overlay_switched(on: bool) { if let Some(f) = OVERLAY_SWITCHED.get() { f(on) } }

pub fn create_settings(version: &str) -> Rid {
    let window = window_from_xml(SETTINGS_XML);
    set_label(widget_find(window, "version"), &format!("PlayScope {version}"));
    action_bind("overlay.accept", |sender, _| unsafe { Rdialog_close(sender, 1) });
    action_bind("overlay.refuse", |sender, _| unsafe { Rdialog_close(sender, 0) });
    unsafe extern "C" fn resized(expander: Rid, expanded: i32, _: *mut std::ffi::c_void) {
        let (width, closed, open) = SETTINGS_SIZE;
        Rwindow_set_size(Rwidget_get_window(expander), width, if expanded != 0 { open } else { closed });
    }
    unsafe extern "C" fn overlay_changed(switch: Rid, on: i32, _: *mut std::ffi::c_void) {
        if on == 0 { overlay_switched(false); return }
        Rcheckbox_set_checked(switch, 0); // until the warning is accepted
        warn_about_overlay(Rwidget_get_window(switch));
    }
    unsafe {
        Rexpander_set_changed_callback(widget_find(window, "details"), Some(resized), std::ptr::null_mut());
        Rcheckbox_set_changed_callback(widget_find(window, "overlay"), Some(overlay_changed), std::ptr::null_mut());
    }
    window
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
pub fn warn_about_overlay(settings: Rid) -> Rid {
    unsafe extern "C" fn closed(_: Rid, accepted: i32, window: *mut std::ffi::c_void) {
        if accepted != 1 { return }
        Rcheckbox_set_checked(widget_find(window as usize as Rid, "overlay"), 1);
        overlay_switched(true);
    }
    let warning = widget_from_xml(OVERLAY_WARNING);
    unsafe { Rdialog_open(settings, warning, Some(closed), settings as usize as *mut _) }
    warning
}

/// None if this copy can't start by itself.
pub fn show_autostart(settings: Rid, on: Option<bool>) {
    let switch = widget_find(settings, "autostart");
    unsafe {
        show(switch, on.is_some());
        Rcheckbox_set_checked(switch, on.unwrap_or(false) as i32);
    }
}

/// The Steam games to choose from, and the games chosen.
pub fn show_play(settings: Rid, steam: &[String], chosen: &[String]) {
    unsafe {
        let combo = widget_find(settings, "play.steam");
        Rcombo_box_clear_items(combo);
        for name in steam { Rcombo_box_add_item(combo, cstr(name).as_ptr()); }
        Rcombo_box_set_selected(combo, -1);
        Rwidget_set_enabled(combo, (!steam.is_empty()) as i32);
        let list = widget_find(settings, "play.list");
        Rlist_view_clear_items(list);
        for label in chosen { Rlist_view_add_item(list, cstr(label).as_ptr()); }
        show(list, !chosen.is_empty());
        show(widget_find(settings, "play.remove"), !chosen.is_empty());
        show(widget_find(settings, "play.none"), chosen.is_empty());
    }
}

/// Offers the guide to someone who has no dashboard.
pub fn show_setup(settings: Rid, shown: bool) { unsafe { show(widget_find(settings, "setup"), shown) } }

pub fn show_details(settings: Rid, open: bool) {
    let (width, closed, opened) = SETTINGS_SIZE;
    unsafe {
        Rexpander_set_expanded(widget_find(settings, "details"), open as i32);
        Rwindow_set_size(settings, width, if open { opened } else { closed });
    }
}

fn shorten(text: &str, most: usize) -> String {
    if text.chars().count() <= most { text.into() } else { text.chars().take(most - 1).collect::<String>().trim_end().to_string() + "…" }
}

pub fn clock(seconds: u64) -> String {
    let (h, m, s) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m}:{s:02}") }
}

pub struct Main { pub window: Rid, look: Look, shown: Option<View>, art: std::collections::HashMap<std::path::PathBuf, Rid> }

impl Main {
    pub fn create(look: Look) -> Self {
        unsafe {
            load_theme(look);
            // Raven only does this by itself for the theme of the whole application.
            let mut system: RAccessibilitySettings = std::mem::zeroed();
            Raccessibility_get_system_settings(&mut system);
            Raccessibility_set_reduce_motion(system.reduce_motion);
        }
        let window = window_from_xml(&main_xml());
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
        let mut main = Main { window, look, shown: None, art: Default::default() };
        main.color_chart();
        main
    }

    fn color_chart(&mut self) {
        let (r, g, b) = rgb(self.look.tone(Tone::Good));
        unsafe { Rplot_set_series_color(widget_find(self.window, "chart"), 0, r, g, b, 1.0) }
    }

    /// Also changes Settings, if it is open.
    pub fn set_look(&mut self, look: Look) {
        if look == self.look { return }
        self.look = look;
        unsafe { load_theme(look) }
        self.color_chart();
        if let Some(view) = self.shown.take() { self.update(view) }
    }

    pub fn update(&mut self, view: View) {
        if self.shown.as_ref() == Some(&view) { return }
        let look = self.look;
        let find = |name: &str| widget_find(self.window, name);
        let number = |name: &str, value: Option<f64>, unit: &str| set_label(find(name), &value.map_or("–".into(), |v| format!("{v:.0}{unit}")));
        unsafe {
            let dot = |name: &str, tone: Tone| { let (r, g, b) = rgb(look.tone(tone)); Rborder_set_background(find(name), r, g, b, 1.0) };
            let color = |name: &str, tone: Tone| { let (r, g, b) = rgb(look.tone(tone)); Rlabel_set_color(find(name), r, g, b, 1.0) };
            let home = view.idle && !view.history;
            show(find("header"), !view.idle);
            show(find("home"), home);
            show(find("list"), !home);
            set_label(find("home.title"), &view.title);
            set_label(find("home.subtitle"), &view.subtitle);
            set_label(find("home.week"), &view.week);
            show(find("home.recent"), !view.recent.is_empty());
            show(find("recent"), !home);
            show(find("back"), view.history);
            show(find("all"), !view.history && !view.recent.is_empty());
            dot("dot", view.dot);
            set_label(find("title"), &shorten(&view.title, 26));
            set_label(find("subtitle"), &view.subtitle);
            set_label(find("time"), &view.live.as_ref().map(|l| clock(l.seconds)).unwrap_or_default());
            show(find("live"), view.live.is_some() && !view.history);
            show(find("network"), view.live.as_ref().is_some_and(|l| !l.play));
            if let Some(l) = &view.live {
                number("fps", l.fps, "");
                number("low", l.low, "");
                number("gpu", l.gpu_temp, "°");
                number("cpu", l.cpu_temp, "°");
                set_label(find("ping"), &l.ping.map_or("–".into(), |v| format!("{}{v:.0} ms", if l.ping_estimated { "~" } else { "" })));
                set_label(find("spikes"), &l.spikes.to_string());
                color("spikes", if l.spikes > 0 { Tone::Warn } else { Tone::Text });
                set_label(find("loss"), &if l.loss_pct > 0.0 && l.loss_pct < 0.1 { "<0.1%".into() } else { format!("{:.1}%", l.loss_pct) });
                color("loss", if l.loss_pct >= 1.0 { Tone::Bad } else if l.loss_pct >= 0.1 { Tone::Warn } else { Tone::Text });
                set_label(find("event"), &l.event);
                let chart = find("chart");
                show(chart, l.chart.iter().flatten().count() > 1);
                let x: Vec<f64> = (0..l.chart.len()).map(|ago| ago as f64).collect();
                let y: Vec<f64> = l.chart.iter().rev().map(|fps| fps.unwrap_or(f64::NAN)).collect(); // NaN leaves a gap
                Rplot_set_series_data(chart, 0, x.as_ptr(), y.as_ptr(), y.len() as i32);
                Rplot_set_axis_range(chart, R_PLOT_X, 0.0, (CHART_SECONDS - 1) as f64);
                Rplot_set_axis_range(chart, R_PLOT_Y, 0.0, (l.chart.iter().flatten().cloned().fold(0.0, f64::max) * 1.15).max(30.0));
            }
            show(find("recap"), view.recap.is_some());
            if let Some(r) = &view.recap {
                set_label(find("recap.when"), &r.when);
                set_label(find("recap.summary"), &r.summary);
                number("recap.fps", r.fps, "");
                set_label(find("recap.spikes"), &r.spikes.to_string());
                color("recap.spikes", if r.spikes > 0 { Tone::Warn } else { Tone::Text });
                set_label(find("recap.smooth"), &r.smooth.to_string());
                show(find("recap.spikes.tile"), r.network);
                show(find("recap.smooth.tile"), r.network);
            }
            let same_shelf = self.shown.as_ref().is_some_and(|old| old.shelf == view.shelf); // as in each second of a match
            for i in if same_shelf { 0..0 } else { 0..GAMES } {
                let part = |name: &str| find(&format!("game{i}{name}"));
                let game = view.shelf.get(i);
                show(part(""), game.is_some());
                let Some(game) = game else { continue };
                set_label(part(".name"), &shorten(&game.name, 28));
                set_label(part(".summary"), &game.summary);
                show(part(".fps"), game.fps.is_some());
                show(part(".unit"), game.fps.is_some());
                set_label(part(".fps"), &game.fps.map_or(String::new(), |f| format!("{f:.0}")));
                let art = game.art.as_ref().map_or(R_INVALID_ID, |path| *self.art.entry(path.clone())
                    .or_insert_with(|| Rtexture_create_from_file(cstr(&path.to_string_lossy()).as_ptr())));
                show(part(".art"), art != R_INVALID_ID);
                if art != R_INVALID_ID { Rimage_set_texture(part(".art"), art) }
                set_label(part(".initials"), &initials(&game.name));
                let (r, g, b) = TILES[game.name.bytes().map(usize::from).sum::<usize>() % TILES.len()];
                Rborder_set_background(part(".tile"), r, g, b, 1.0);
                for n in 0..SQUARES {
                    let square = part(&format!(".{n}"));
                    show(square, n < game.matches.len());
                    if let Some((smooth, text)) = game.matches.get(n) {
                        let (r, g, b) = rgb(look.tone(match smooth { Some(true) => Tone::Good, Some(false) => Tone::Warn, None => Tone::Quiet }));
                        Rborder_set_background(square, r, g, b, 1.0);
                        Rwidget_set_tooltip(square, cstr(text).as_ptr());
                    }
                }
            }
            show(find("latest"), view.history && !view.recent.is_empty());
            let setup = view.setup && view.live.is_none() && !view.history;
            show(find("setup"), setup);
            let notice = view.fps_notice.as_ref().filter(|_| !setup && !view.history);
            show(find("notice"), notice.is_some());
            if let Some((text, fix)) = notice {
                set_label(find("notice.text"), text);
                show(find("notice.fix"), *fix);
            }
            let outdated = view.dashboard_notice.as_ref().filter(|_| !setup && !view.history && view.live.is_none());
            show(find("outdated"), outdated.is_some());
            if let Some(text) = outdated { set_label(find("outdated.text"), text) }
            let fits = if home { 0 } else if view.history { ROWS } else if view.live.is_some() { ROWS_PLAYING } else if setup { ROWS_SETUP } else { ROWS_HEADER };
            // A notice takes the room of about a row and a half.
            let notices = notice.is_some() as usize + outdated.is_some() as usize;
            let fits = if view.history || notices == 0 { fits } else { fits.saturating_sub(2 * notices - 1) };
            for i in 0..ROWS {
                let row = view.recent.get(i).filter(|_| i < fits);
                show(find(&format!("row{i}")), row.is_some());
                if let Some(row) = row {
                    set_label(find(&format!("row{i}.game")), &shorten(&row.game, 34));
                    set_label(find(&format!("row{i}.when")), &row.when);
                    set_label(find(&format!("row{i}.fps")), &row.fps);
                    set_label(find(&format!("row{i}.network")), &row.network);
                    color(&format!("row{i}.network"), row.network_color);
                }
            }
            show(find("rows"), !home && !view.recent.is_empty());
            show(find("empty"), !home && view.recent.is_empty());
            set_label(find("week"), &view.week);
            dot("upload.dot", view.upload.0);
            set_label(find("upload"), &view.upload.1);
            show(find("dashboard"), view.dashboard);
        }
        self.shown = Some(view);
    }
}
