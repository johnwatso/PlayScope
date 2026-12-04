//! The two windows: what they contain and how a View is shown. It knows nothing about capturing, so that
//! scripts/preview-ui.sh can draw it on any computer.
use raven::*;

pub const GREEN: Rgb = (0.24, 0.84, 0.55);
pub const AMBER: Rgb = (0.91, 0.70, 0.23);
pub const RED: Rgb = (0.94, 0.36, 0.36);
pub const GREY: Rgb = (0.54, 0.56, 0.61);
const WHITE: Rgb = (0.92, 0.93, 0.95);
pub type Rgb = (f32, f32, f32);

/// How many recent matches fit: in their own pane, under the header, and with a match or the setup card there too.
pub const ROWS: usize = 10;
const ROWS_HEADER: usize = 7;
const ROWS_PLAYING: usize = 2;
const ROWS_SETUP: usize = 4;
pub const CHART_SECONDS: usize = 120;

#[derive(Clone, PartialEq)]
pub struct View {
    pub dot: Rgb,
    pub title: String,
    pub subtitle: String,
    pub live: Option<Live>,
    pub recent: Vec<Row>, // newest first
    pub week: String,
    pub upload: (Rgb, String),
    pub dashboard: bool, // there is one to open
    pub idle: bool, // no game is running and nothing is wrong
    pub history: bool, // the recent matches were opened from the Ready screen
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
    pub spikes: u64,
    pub loss_pct: f64,
    pub event: String,
    pub chart: Vec<Option<f64>>, // frames in each second, oldest first, at most CHART_SECONDS
}

#[derive(Clone, PartialEq)]
pub struct Row { pub game: String, pub when: String, pub fps: String, pub network: String, pub network_color: Rgb }

const MUTED: &str = "#A6ADB9";

/// Windows 11's dark look, with PlayScope's green (GREEN) for buttons and switches instead of blue.
const THEME: &str = r##"<Theme Name="PlayScope" Look="WindowsDark" Accent="#3DD68C"/>"##;

fn tile(name: &str, label: &str) -> String {
    format!(r##"<VBox Spacing="0" Slot.Fill="1"><Label Name="{name}" Text="–" TextSize="24"/><Label Text="{label}" TextSize="12" Color="{MUTED}"/></VBox>"##)
}

fn main_xml() -> String {
    let rows: String = (0..ROWS).map(|i| format!(r##"
      <HBox Name="row{i}" Spacing="8" Visibility="Collapsed" Appear="Fade" AppearDelay="{delay:.2}">
        <VBox Spacing="1" Slot.Fill="1"><Label Name="row{i}.game" Text="" TextSize="14"/><Label Name="row{i}.when" Text="" TextSize="12" Color="{MUTED}"/></VBox>
        <VBox Spacing="1"><Label Name="row{i}.fps" Text="" TextSize="14" Slot.HAlign="Right"/><Label Name="row{i}.network" Text="" TextSize="12" Slot.HAlign="Right"/></VBox>
      </HBox>"##, delay = i as f64 * 0.04)).collect();
    format!(r##"
<Window Title="PlayScope" Width="440" Height="640" Resizable="false" Theme="PlayScope" Backdrop="Mica">
  <VBox Spacing="16" Slot.Padding="20">
    <HBox Name="header" Spacing="12">
      <Border Name="dot" CornerRadius="5" Background="#8A909C" Slot.VAlign="Center"><Spacer Width="10" Height="10"/></Border>
      <VBox Spacing="1" Slot.Fill="1">
        <Label Name="title" Text="PlayScope" TextSize="20"/>
        <Label Name="subtitle" Text="" TextSize="13" Color="{MUTED}" Wrap="true"/>
      </VBox>
      <Label Name="time" Text="" TextSize="20" Slot.VAlign="Center"/>
    </HBox>
    <VBox Name="home" Spacing="6" Slot.Fill="1" Visibility="Collapsed">
      <Spacer Slot.Fill="1"/>
      <Label Text="😴" TextSize="72" Slot.HAlign="Center" Appear="Pop"/>
      <Label Name="home.title" Text="" TextSize="24" Slot.HAlign="Center"/>
      <Label Name="home.subtitle" Text="" TextSize="13" Color="{MUTED}" Slot.HAlign="Center"/>
      <VBox Name="home.recent" Spacing="10" Slot.HAlign="Center" Slot.Padding="0,14,0,0">
        <Button Text="Recent matches" OnClicked="history.open" Slot.HAlign="Center"/>
        <Label Name="home.week" Text="" TextSize="12" Color="{MUTED}" Slot.HAlign="Center"/>
      </VBox>
      <Spacer Slot.Fill="1"/>
    </VBox>
    <VBox Name="live" Spacing="10" Visibility="Collapsed">
      <Border CornerRadius="8" Background="#FFFFFF0D" Padding="16" Appear="FlyUp">
        <VBox Spacing="12">
          <HBox Spacing="8">{fps}{low}{gpu}{cpu}</HBox>
          <Plot Name="chart" Height="112" Visibility="Collapsed" Legend="Hidden"/>
        </VBox>
      </Border>
      <Border CornerRadius="8" Background="#FFFFFF0D" Padding="16" Appear="FlyUp" AppearDelay="0.08">
        <VBox Spacing="10">
          <HBox Spacing="8">{ping}{spikes}{loss}</HBox>
          <Label Name="event" Text="" TextSize="12" Color="{MUTED}"/>
        </VBox>
      </Border>
    </VBox>
    <Border Name="setup" CornerRadius="8" Background="#FFFFFF0D" Padding="16" Visibility="Collapsed" Appear="FlyUp">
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
      <Label Text="Recent matches" TextSize="14" Slot.Fill="1" Slot.VAlign="Center"/>
      <Label Name="week" Text="" TextSize="12" Color="{MUTED}" Slot.VAlign="Center"/>
    </HBox>
    <Border Name="rows" CornerRadius="8" Background="#FFFFFF0D" Padding="16,12"><VBox Spacing="10">{rows}</VBox></Border>
    <Label Name="empty" Text="Matches from the last 7 days appear here." TextSize="13" Color="{MUTED}" Wrap="true"/>
    <Spacer Name="space" Slot.Fill="1"/>
    <HBox Spacing="8">
      <Border Name="upload.dot" CornerRadius="4" Background="#8A909C" Slot.VAlign="Center"><Spacer Width="8" Height="8"/></Border>
      <Label Name="upload" Text="" TextSize="12" Color="{MUTED}" Slot.Fill="1" Slot.VAlign="Center"/>
      <Button Text="Settings" OnClicked="settings.open"/>
      <Button Name="dashboard" Text="Open dashboard" Style="Primary" OnClicked="dashboard.open"/>
    </HBox>
  </VBox>
</Window>"##, fps = tile("fps", "FPS"), low = tile("low", "1% low"), gpu = tile("gpu", "GPU"), cpu = tile("cpu", "CPU"),
        ping = tile("ping", "Ping"), spikes = tile("spikes", "Lag spikes"), loss = tile("loss", "Packet loss"))
}

const SETTINGS_SIZE: (i32, i32, i32) = (480, 632, 932); // width, height, height with the connection details open
const SETTINGS_XML: &str = r##"
<Window Title="PlayScope settings" Width="480" Height="632" Resizable="false" Theme="PlayScope" Backdrop="Mica">
  <VBox Spacing="12" Slot.Padding="20">
    <Label Text="Dashboard" TextSize="16"/>
    <Label Text="It keeps every match. To connect this PC, open your dashboard in a browser on it, go to PCs and choose Connect this PC." Wrap="true" TextSize="12" Color="#A6ADB9"/>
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
          <Label Text="Adds one test point to the bucket." TextSize="12" Color="#A6ADB9" Slot.VAlign="Center"/>
        </HBox>
      </VBox>
    </Expander>
    <Separator/>
    <Label Text="In-game overlay" TextSize="16"/>
    <Checkbox Name="overlay" Text="Show CPU, GPU and FPS over the game" Style="Switch"/>
    <Label Text="Anti-cheat software could flag it. An example shows at the top of the screen while this is on and Settings is open." Wrap="true" TextSize="12" Color="#A6ADB9"/>
    <Separator/>
    <Label Text="Starting and updating" TextSize="16"/>
    <Checkbox Name="autostart" Text="Start when I sign in" Style="Switch"/>
    <HBox Spacing="8">
      <Checkbox Name="updates" Text="Install updates when no game is running" Style="Switch" Slot.Fill="1" Slot.VAlign="Center"/>
      <Button Name="check" Text="Check for updates" OnClicked="updates.check"/>
    </HBox>
    <Label Name="message" Text="" Wrap="true" TextSize="12" Slot.Fill="1"/>
    <HBox Spacing="8">
      <Label Name="version" Text="" TextSize="12" Color="#A6ADB9" Slot.Fill="1" Slot.VAlign="Center"/>
      <Button Text="Close" OnClicked="settings.close"/>
      <Button Text="Save" Style="Primary" OnClicked="settings.save"/>
    </HBox>
  </VBox>
</Window>"##;

pub fn set_label(w: Rid, s: &str) { unsafe { Rlabel_set_text(w, cstr(s).as_ptr()) } }

unsafe fn show(widget: Rid, shown: bool) { Rwidget_set_visibility(widget, if shown { R_VISIBLE } else { R_COLLAPSED }) }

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
        if on == 0 { return }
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
        if accepted == 1 { Rcheckbox_set_checked(widget_find(window as usize as Rid, "overlay"), 1) }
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

pub struct Main { pub window: Rid, shown: Option<View> }

impl Main {
    pub fn create() -> Self {
        unsafe {
            Rtheme_load_from_memory(cstr(THEME).as_ptr(), 0);
            // Raven only does this by itself for the theme of the whole application.
            let mut system: RAccessibilitySettings = std::mem::zeroed();
            Raccessibility_get_system_settings(&mut system);
            Raccessibility_set_reduce_motion(system.reduce_motion);
        }
        let window = window_from_xml(&main_xml());
        unsafe {
            let chart = widget_find(window, "chart");
            let line = Rplot_add_series(chart, cstr("").as_ptr()); // a name would be in front of "42 s ago, 187"
            Rplot_set_series_color(chart, line, GREEN.0, GREEN.1, GREEN.2, 1.0);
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
        Main { window, shown: None }
    }

    pub fn update(&mut self, view: View) {
        if self.shown.as_ref() == Some(&view) { return }
        let find = |name: &str| widget_find(self.window, name);
        let number = |name: &str, value: Option<f64>, unit: &str| set_label(find(name), &value.map_or("–".into(), |v| format!("{v:.0}{unit}")));
        unsafe {
            let dot = |name: &str, (r, g, b): Rgb| Rborder_set_background(find(name), r, g, b, 1.0);
            let color = |name: &str, (r, g, b): Rgb| Rlabel_set_color(find(name), r, g, b, 1.0);
            let home = view.idle && !view.history;
            show(find("header"), !view.idle);
            show(find("home"), home);
            show(find("space"), !home);
            set_label(find("home.title"), &view.title);
            set_label(find("home.subtitle"), &view.subtitle);
            set_label(find("home.week"), &view.week);
            show(find("home.recent"), !view.recent.is_empty());
            show(find("recent"), !home);
            show(find("back"), view.history);
            dot("dot", view.dot);
            set_label(find("title"), &shorten(&view.title, 26));
            set_label(find("subtitle"), &view.subtitle);
            set_label(find("time"), &view.live.as_ref().map(|l| clock(l.seconds)).unwrap_or_default());
            show(find("live"), view.live.is_some());
            if let Some(l) = &view.live {
                number("fps", l.fps, "");
                number("low", l.low, "");
                number("gpu", l.gpu_temp, "°");
                number("cpu", l.cpu_temp, "°");
                number("ping", l.ping, " ms");
                set_label(find("spikes"), &l.spikes.to_string());
                color("spikes", if l.spikes > 0 { AMBER } else { WHITE });
                set_label(find("loss"), &if l.loss_pct > 0.0 && l.loss_pct < 0.1 { "<0.1%".into() } else { format!("{:.1}%", l.loss_pct) });
                color("loss", if l.loss_pct >= 1.0 { RED } else if l.loss_pct >= 0.1 { AMBER } else { WHITE });
                set_label(find("event"), &l.event);
                let chart = find("chart");
                show(chart, l.chart.iter().flatten().count() > 1);
                let x: Vec<f64> = (0..l.chart.len()).map(|ago| ago as f64).collect();
                let y: Vec<f64> = l.chart.iter().rev().map(|fps| fps.unwrap_or(f64::NAN)).collect(); // NaN leaves a gap
                Rplot_set_series_data(chart, 0, x.as_ptr(), y.as_ptr(), y.len() as i32);
                Rplot_set_axis_range(chart, R_PLOT_X, 0.0, (CHART_SECONDS - 1) as f64);
                Rplot_set_axis_range(chart, R_PLOT_Y, 0.0, (l.chart.iter().flatten().cloned().fold(0.0, f64::max) * 1.15).max(30.0));
            }
            let setup = view.setup && view.live.is_none() && !view.history;
            show(find("setup"), setup);
            let fits = if home { 0 } else if view.history { ROWS } else if view.live.is_some() { ROWS_PLAYING } else if setup { ROWS_SETUP } else { ROWS_HEADER };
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
