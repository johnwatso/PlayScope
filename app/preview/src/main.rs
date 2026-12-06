//! Saves a picture of each window, with made-up data, to the folder given.
#[path = "../../src/appearance.rs"]
#[allow(dead_code)]
mod appearance;
#[path = "../../src/ui.rs"]
#[allow(dead_code)]
mod ui;
use appearance::{Accent, Look, Tone};
use raven::*;
use std::io::Write;
use ui::*;

/// As an uncompressed TGA, over the grey that Windows 11 would show behind the window.
static LIGHT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

unsafe fn save(window: Rid, path: &str) {
    for _ in 0..40 { Rwait_frame(0.02); }
    capture(window, path);
}

unsafe fn capture(window: Rid, path: &str) {
    let (mut w, mut h) = (0, 0);
    let pixels = Rwindow_capture(window, &mut w, &mut h);
    assert!(!pixels.is_null(), "this computer can't capture the window");
    let behind = if LIGHT.load(std::sync::atomic::Ordering::Relaxed) { 0xF3 } else { 0x20 };
    let mut out = vec![0u8, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, w as u8, (w >> 8) as u8, h as u8, (h >> 8) as u8, 24, 0x20];
    for p in std::slice::from_raw_parts(pixels, (w * h * 4) as usize).chunks(4) {
        let over = |c: u8| (c as u32 + behind * (255 - p[3] as u32) / 255).min(255) as u8;
        out.extend([over(p[2]), over(p[1]), over(p[0])]);
    }
    Rpixels_free(pixels);
    std::fs::File::create(path).unwrap().write_all(&out).unwrap();
}

fn main() {
    let dir = std::env::args().nth(1).expect("a folder to save to");
    let row = |game: &str, when: &str, fps: &str, spikes: u64| Row { game: game.into(), when: when.into(), fps: fps.into(),
        network: match spikes { 0 => "No lag spikes".into(), 1 => "1 lag spike".into(), n => format!("{n} lag spikes") },
        network_color: if spikes == 0 { Tone::Quiet } else { Tone::Warn } };
    let recent = vec![row("The Finals", "Today 20:41 · 14 min", "187 fps", 0), row("The Finals", "Today 20:22 · 12 min", "191 fps", 3),
        row("Modern Warfare 4", "Yesterday 22:10 · 9 min", "164 fps", 1), row("Modern Warfare 4", "Yesterday 21:55 · 11 min", "168 fps", 0),
        row("A Game With A Very Long Name Indeed: Definitive Edition", "Wed 19:30 · 31 min", "143 fps", 12), row("The Finals", "Tue 20:05 · 13 min", "–", 0), row("Modern Warfare 4", "Mon 21:40 · 10 min", "171 fps", 0)];
    let idle = View { dot: Tone::Quiet, title: "Ready".into(), subtitle: "Play an online match and it is recorded here.".into(), live: None,
        recent: recent.clone(), week: "6 matches in 7 days · 1 h 30 min".into(), upload: (Tone::Good, "Connected".into()), dashboard: true, fps_notice: None, dashboard_notice: None, setup: false, idle: true, history: false, recap: None, shelf: vec![] };
    let chart = (0..CHART_SECONDS).map(|i| Some(185.0 + 12.0 * (i as f64 / 7.0).sin() - if i % 37 == 5 { 45.0 } else { 0.0 })).collect();
    let playing = View { dot: Tone::Good, title: "The Finals".into(), subtitle: "Playing in Sydney".into(),
        live: Some(Live { seconds: 754, fps: Some(187.0), low: Some(142.0), gpu_temp: Some(71.0), cpu_temp: Some(64.0), ping: Some(18.0), spikes: 2, loss_pct: 0.04, event: "Last: 143 ms lag spike at 20:54:27".into(), chart, play: false }), idle: false,
        ..idle.clone() };
    let missing = Some(("FPS isn't being recorded. PresentMon, the part that measures it, is missing.".to_string(), true));
    let no_fps = View { fps_notice: missing.clone(), live: playing.live.clone().map(|l| Live { fps: None, low: None, chart: vec![None; 60], ..l }), ..playing.clone() };
    let idle_no_fps = View { fps_notice: missing, ..idle.clone() };
    let full: Vec<Row> = recent.iter().cycle().take(ROWS).cloned().collect();
    // Pictures of games aren't PlayScope's to publish, so they are only used from a second folder, if given: finals.jpg and cod.jpg.
    let art = |file: &str| std::env::args().nth(2).map(|d| std::path::Path::new(&d).join(file)).filter(|p| p.is_file());
    let game = |name: &str, summary: &str, fps, art, count: usize| Game { name: name.into(), summary: summary.into(), fps, art,
        matches: (0..count).map(|i| (Some(i % 5 != 3), format!("Today 20:{i:02} · 12 min · 187 fps · No lag spikes"))).collect() };
    let history = View { history: true, recent: full, week: "48 matches in 7 days · 9 h 12 min".into(),
        recap: Some(Recap { when: "Last session · Today".into(), summary: "4 matches, 46 min".into(), fps: Some(178.0), spikes: 4, smooth: 2, network: true }),
        shelf: vec![game("The Finals", "36 matches · 7 h 20 min", Some(189.0), art("finals.jpg"), SQUARES), game("Modern Warfare 4", "9 matches · 1 h 24 min", Some(166.0), art("cod.jpg"), 9),
            game("A Game With A Very Long Name Indeed", "3 matches · 28 min", None, None, 3)], ..idle.clone() };
    let history_playing = View { history: true, recent: history.recent.clone(), recap: history.recap.clone(), shelf: history.shelf.clone(), week: history.week.clone(), ..playing.clone() };
    // A chosen single-player game: no network card, and play sessions in the lists.
    let play = View { title: "Microsoft Flight Simulator".into(), subtitle: "Play session".into(),
        live: playing.live.clone().map(|l| Live { seconds: 3725, ping: None, spikes: 0, loss_pct: 0.0, event: String::new(), play: true, ..l }), ..playing.clone() };
    let mut play_rows = recent.clone();
    play_rows.insert(0, Row { game: "Microsoft Flight Simulator".into(), when: "Today 18:02 · 1 h 12 min".into(), fps: "62 fps".into(), network: "Play session".into(), network_color: Tone::Quiet });
    let play_history = View { recent: play_rows.clone(), week: "1 match, 1 play session in 7 days · 1 h 26 min".into(),
        recap: Some(Recap { when: "Last session · Today".into(), summary: "1 play session, 1 h 12 min".into(), fps: Some(62.0), spikes: 0, smooth: 0, network: false }),
        shelf: vec![Game { name: "Microsoft Flight Simulator".into(), summary: "1 play session · 1 h 12 min".into(), fps: Some(62.0), art: None,
            matches: vec![(None, "Today 18:02 · 1 h 12 min · 62 fps · Play session".into())] }], ..history.clone() };
    let outdated = View { dashboard_notice: Some("Your dashboard is out of date. Version 0.10.0 is available.".into()), ..idle.clone() };
    let waiting = View { dot: Tone::Warn, title: "The Finals".into(), subtitle: "Waiting for a match to start".into(), idle: false, ..idle.clone() };
    let outdated_waiting = View { dashboard_notice: outdated.dashboard_notice.clone(), ..waiting.clone() };
    let first = View { recent: vec![], week: String::new(), upload: (Tone::Quiet, "Saved on this PC".into()), dashboard: false, setup: true, ..idle.clone() };
    let not_connected = View { recent: recent.clone(), week: idle.week.clone(), ..first.clone() };
    let alone = View { setup: false, ..first.clone() };
    unsafe {
        assert!(Rinit(R_BACKEND_VULKAN) != 0, "no Vulkan");
        let mut main = Main::create(Look { dark: true, accent: Accent::Green });
        for (name, view) in [("playing", playing.clone()), ("playing-no-fps", no_fps.clone()), ("idle", idle.clone()), ("idle-no-fps", idle_no_fps.clone()), ("recent-matches", history.clone()), ("recent-matches-playing", history_playing), ("play-session", play), ("recent-play-sessions", play_history), ("playing-again", playing.clone()), ("waiting", waiting), ("dashboard-out-of-date", outdated), ("waiting-both-notices", View { fps_notice: idle_no_fps.fps_notice.clone(), ..outdated_waiting }), ("first-run", first.clone()), ("not-connected", not_connected), ("without-dashboard", alone)] {
            main.update(view);
            if name == "playing" {
                for _ in 0..6 { Rwait_frame(0.02); }
                capture(main.window, &format!("{dir}/playing-appearing.tga"));
            }
            save(main.window, &format!("{dir}/{name}.tga"));
            if name == "recent-matches" {
                Rwindow_inject_mouse_move(main.window, 200.0, 300.0);
                for _ in 0..40 { Rwindow_inject_mouse_wheel(main.window, 0.0, -3.0); Rwait_frame(0.02); }
                save(main.window, &format!("{dir}/recent-matches-scrolled.tga"));
                Rwindow_inject_mouse_move(main.window, 1.0, 1.0);
            }
            if name == "playing" {
                let (mut x, mut y, mut w, mut h, mut px, mut py) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
                let chart = widget_find(main.window, "chart");
                Rwidget_get_rect(chart, &mut x, &mut y, &mut w, &mut h);
                Rplot_data_to_point(chart, 40.0, 185.0 + 12.0 * (79.0f64 / 7.0).sin() - 45.0, &mut px, &mut py);
                Rwindow_inject_mouse_move(main.window, x + px, y + py);
                save(main.window, &format!("{dir}/playing-pointing.tga"));
                Rwindow_inject_mouse_move(main.window, 1.0, 1.0);
            }
        }
        let settings = create_settings("0.8.0");
        for (name, value) in [("pc", "Living room"), ("url", "http://192.168.1.10:8086"), ("org", "home"), ("bucket", "hopwatch"), ("token", "example-token"), ("hotkey", "Ctrl+Shift+F10")] {
            Rtext_input_set_text(widget_find(settings, name), cstr(value).as_ptr());
        }
        Rcheckbox_set_checked(widget_find(settings, "enabled"), 1);
        Rcheckbox_set_checked(widget_find(settings, "updates"), 1);
        show_autostart(settings, Some(true));
        show_play(settings, &["Cyberpunk 2077".into(), "Elden Ring".into(), "Hades II".into()], &["Microsoft Flight Simulator (Steam)".into(), "Forza Horizon 5 (forzahorizon5.exe)".into()]);
        let warning = warn_about_overlay(settings);
        save(settings, &format!("{dir}/settings-overlay-warning.tga"));
        Rdialog_close(warning, 1);
        for _ in 0..40 { Rwait_frame(0.02); }
        assert!(Rcheckbox_is_checked(widget_find(settings, "overlay")) != 0, "accepting the warning turns the overlay on");
        Rcheckbox_set_checked(widget_find(settings, "overlay"), 0);
        set_label(widget_find(settings, "message"), "Filled in from your dashboard. If http://192.168.1.10:8086 is your server, check the name of this PC and choose Save.");
        save(settings, &format!("{dir}/settings.tga"));
        let scroll = widget_find(settings, "play.steam");
        Rwidget_scroll_into_view(scroll);
        for _ in 0..20 { Rwait_frame(0.02); }
        save(settings, &format!("{dir}/settings-single-player.tga"));
        show_play(settings, &[], &[]);
        save(settings, &format!("{dir}/settings-single-player-empty.tga"));
        show_setup(settings, false);
        save(settings, &format!("{dir}/settings-connected.tga"));
        show_details(settings, true);
        save(settings, &format!("{dir}/settings-details.tga"));
        show_details(settings, false);
        // Changed while both windows are open, as Save does.
        for (accent, name) in [(Accent::Green, "green"), (Accent::Blue, "blue"), (Accent::Purple, "purple"), (Accent::Rose, "rose")] {
            for dark in [true, false] {
                LIGHT.store(!dark, std::sync::atomic::Ordering::Relaxed);
                main.set_look(Look { dark, accent });
                let name = format!("{}-{name}", if dark { "dark" } else { "light" });
                for (page, view) in [("playing", &no_fps), ("recent-matches", &history), ("first-run", &first), ("idle", &idle)] {
                    main.update(view.clone());
                    save(main.window, &format!("{dir}/{name}-{page}.tga"));
                }
                Rcombo_box_set_selected(widget_find(settings, "theme"), if dark { 1 } else { 2 });
                save(settings, &format!("{dir}/{name}-settings.tga"));
            }
        }
        // The chart and its numbers were drawn in the other theme before.
        main.update(playing.clone());
        save(main.window, &format!("{dir}/light-playing-again.tga"));
        main.set_look(Look { dark: true, accent: Accent::Green });
        LIGHT.store(false, std::sync::atomic::Ordering::Relaxed);
        save(main.window, &format!("{dir}/dark-playing-again.tga"));
        Rshutdown();
    }
}
