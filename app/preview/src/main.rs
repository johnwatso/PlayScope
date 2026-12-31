//! Saves a picture of each page of the window, with made-up data, to the folder given.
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

static LIGHT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

unsafe fn save(window: Rid, path: &str) {
    // Finish any scroll at once, so the picture is the same on every run. Changing the look turns animations back on.
    Rset_animations_enabled(0);
    for _ in 0..40 { Rwait_frame(0.02); }
    capture(window, path);
}

/// As an uncompressed TGA.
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

unsafe fn click(window: Rid, name: &str, offset: f32) {
    let (mut x, mut y, mut w, mut h) = (0.0, 0.0, 0.0, 0.0);
    Rwidget_get_rect(widget_find(window, name), &mut x, &mut y, &mut w, &mut h);
    assert!(w > 0.0 && h > 0.0, "missing {name}");
    Rwindow_inject_mouse_move(window, x + w * 0.5, y + offset);
    Rwindow_inject_mouse_button(window, R_MOUSE_LEFT, 1);
    Rwindow_inject_mouse_button(window, R_MOUSE_LEFT, 0);
    for _ in 0..8 { Rwait_frame(0.02); }
    Rwindow_inject_mouse_move(window, 5.0, 5.0);
}

fn main() {
    let dir = std::env::args().nth(1).expect("a folder to save to");
    // Keep Steam artwork local. Use optional posters and square icons from a second folder.
    let art = |file: &str| std::env::args().nth(2).map(|d| std::path::Path::new(&d).join(file)).filter(|p| p.is_file());
    let row = |day: &str, game: &str, when: &str, fps: &str, spikes: u64| Row { day: day.into(), game: game.into(), when: format!("{} {}", if day.len() > 9 { &day[..3] } else { day }, when.split(" · ").next().unwrap()), duration: when.split(" · ").nth(1).unwrap().into(),
        detail: "Online match · 0 lost packets".into(), fps: fps.trim_end_matches(" fps").into(),
        network: match spikes { 0 => "No lag spikes".into(), 1 => "1 lag spike".into(), n => format!("{n} lag spikes") },
        network_color: if spikes == 0 { Tone::Quiet } else { Tone::Warn },
        thumbnail: if game == "The Finals" { art("finals-icon.jpg") } else if game == "Modern Warfare 4" { art("cod-icon.jpg") } else { None } };
    let mut recent = vec![row("Today", "The Finals", "20:34 · 14 min", "187 fps", 0), row("Today", "The Finals", "20:22 · 12 min", "191 fps", 3),
        row("Today", "The Finals", "20:11 · 11 min", "162 fps", 1), row("Today", "The Finals", "20:02 · 9 min", "166 fps", 0),
        row("Yesterday", "Modern Warfare 4", "22:10 · 9 min", "164 fps", 1), row("Yesterday", "Modern Warfare 4", "21:55 · 11 min", "168 fps", 0),
        row("Wednesday 3 December", "A Game With A Very Long Name Indeed: Definitive Edition", "19:30 · 31 min", "143 fps", 12),
        row("Tuesday 2 December", "The Finals", "20:05 · 13 min", "–", 0), row("Monday 1 December", "Modern Warfare 4", "21:40 · 10 min", "171 fps", 0)];
    for i in recent.len()..ROWS {
        recent.push(row("Monday 1 December", "The Finals", &format!("{:02}:00 · 12 min", 20 - i / 2), "179 fps", (i % 3) as u64));
    }
    let game = |name: &str, summary: &str, fps, art, count: usize| Game { name: name.into(), summary: summary.into(), fps, art,
        matches: (0..count).map(|i| (Some(i % 5 != 3), format!("Today 20:{i:02} · 12 min · 187 fps · No lag spikes"))).collect() };
    let shelf = vec![game("The Finals", "36 matches · 7 h 20 min", Some(189.0), art("finals.jpg"), SQUARES), game("Modern Warfare 4", "9 matches · 1 h 24 min", Some(166.0), art("cod.jpg"), 9),
        game("A Game With A Very Long Name Indeed", "3 matches · 28 min", None, None, 3)];
    let link = Link { tone: Tone::Good, text: "Dashboard connected".into(), detail: String::new(), error: String::new() };
    let idle = View { dot: Tone::Good, title: "Ready to record".into(), subtitle: "Waiting for your next game. Online matches are recorded by themselves, and the single-player games chosen in Settings.".into(),
        recent: recent.clone(), shelf: shelf.clone(), link: link.clone(), dashboard: true, connected: true, idle: true, pc: "LUMI".into(),
        recap: Some(Recap { games: 1, best: Some(191.0), affected: 2, online: 4, started: "Started at 20:02".into(), when: "Today · 46 min".into(), fps: Some(178.0), spikes: 4, count: 4, count_label: "Matches".into() }),
        totals: Some(Totals { count: 48, count_label: "Matches".into(), time: "9 h 12 min".into(), fps: Some(181.0) }), ..Default::default() };
    let chart = (0..CHART_SECONDS).map(|i| Some(185.0 + 12.0 * (i as f64 / 7.0).sin() - if i % 37 == 5 { 45.0 } else { 0.0 })).collect();
    let playing = View { dot: Tone::Good, title: "The Finals".into(), subtitle: String::new(), place: "Online match · Sydney".into(), idle: false,
        live: Some(Live { seconds: 754, fps: Some(187.0), low: Some(142.0), gpu_temp: Some(71.0), cpu_temp: Some(64.0), ping: Some(18.0), ping_estimated: false, spikes: 2, loss_pct: 0.04,
            event: "Last: 183 ms lag spike at 20:54:27".into(), chart, play: false }),
        link: Link { detail: "Sending matches".into(), ..link.clone() }, ..idle.clone() };
    let missing = Some(("FPS isn't being recorded. PresentMon, the part that measures it, is missing.".to_string(), true));
    let no_fps = View { fps_notice: missing.clone(), live: playing.live.clone().map(|l| Live { fps: None, low: None, chart: vec![None; 60], ..l }), ..playing.clone() };
    let play = View { title: "Microsoft Flight Simulator".into(), place: "Single-player session".into(),
        live: playing.live.clone().map(|l| Live { seconds: 3725, ping: None, spikes: 0, loss_pct: 0.0, event: String::new(), play: true, ..l }), ..playing.clone() };
    let waiting = View { dot: Tone::Warn, title: "The Finals".into(), subtitle: "The game is running. Recording starts with the next match.".into(), idle: false, ..idle.clone() };
    let first = View { recent: vec![], shelf: vec![], recap: None, totals: None, setup: true, dashboard: false, connected: false,
        link: Link { tone: Tone::Quiet, text: "Saved on this PC only".into(), detail: String::new(), error: String::new() }, ..idle.clone() };
    let alone = View { setup: false, ..first.clone() };
    let offline = View { connected: false, link: Link { tone: Tone::Bad, text: "Can't reach the dashboard".into(), detail: "Matches wait on this PC".into(), error: "Can't connect to 192.168.1.10:8086: connection refused".into() },
        dashboard_notice: Some("Your dashboard is out of date. Version 0.13.0 is available.".into()), ..idle.clone() };
    unsafe {
        assert!(Rinit(R_BACKEND_VULKAN) != 0, "no Vulkan");
        let mut main = Main::create(Look { dark: true, accent: Accent::Green }, "0.16.0", SIZE);
        for _ in 0..8 { Rwait_frame(0.02); main.adapt(); }
        for (name, view) in [("idle", idle.clone()), ("playing", playing.clone()), ("playing-no-fps", no_fps), ("play-session", play), ("waiting", waiting),
            ("first-run", first.clone()), ("without-dashboard", alone), ("first-no-fps", View { fps_notice: missing.clone(), ..first.clone() }), ("offline", offline), ("cant-record", View { dot: Tone::Bad, title: "PlayScope can't record".into(), subtitle: "Close it, then start it again as administrator.".into(), ..idle.clone() })] {
            main.update(view);
            if name == "first-no-fps" {
                assert_eq!(Rwidget_get_visibility(widget_find(main.window, "notice")), R_VISIBLE);
                assert_eq!(Rwidget_get_visibility(widget_find(main.window, "notice.fix")), R_VISIBLE);
            }
            if name == "offline" {
                assert_eq!(Rwidget_get_visibility(widget_find(main.window, "connection.fix")), R_VISIBLE);
                assert_eq!(Rwidget_get_visibility(widget_find(main.window, "dashboard")), R_COLLAPSED);
            }
            save(main.window, &format!("{dir}/overview-{name}.tga"));
        }
        main.update(idle.clone());
        for (slot, file) in [("last", "finals-icon.jpg"), ("recent0", "finals-icon.jpg"), ("row4", "cod-icon.jpg"), ("game0", "finals.jpg")] {
            let expected = if art(file).is_some() { R_VISIBLE } else { R_COLLAPSED };
            assert_eq!(Rwidget_get_visibility(widget_find(main.window, &format!("{slot}.art"))), expected, "{slot}");
        }
        assert_eq!(Rwidget_get_visibility(widget_find(main.window, "row6.art")), R_COLLAPSED);
        main.go(Page::Activity);
        save(main.window, &format!("{dir}/activity.tga"));
        let window = main.window;
        click(window, "row0.button", 20.0);
        assert_eq!(Rwidget_get_visibility(widget_find(window, "row0.detail")), R_VISIBLE);
        click(window, "row0.button", 20.0);
        assert_eq!(Rwidget_get_visibility(widget_find(window, "row0.detail")), R_COLLAPSED);
        Rcombo_box_set_selected(widget_find(window, "history.filter"), 2);
        main.adapt();
        assert_eq!(Rwidget_get_visibility(widget_find(window, "row0")), R_COLLAPSED);
        assert_eq!(Rwidget_get_visibility(widget_find(window, "row4")), R_VISIBLE);
        save(window, &format!("{dir}/activity-filtered.tga"));
        Rcombo_box_set_selected(widget_find(window, "history.filter"), 0);
        main.adapt();
        Rexpander_set_expanded(widget_find(main.window, "games"), 1);
        save(main.window, &format!("{dir}/activity-games.tga"));
        Rwindow_inject_mouse_move(main.window, 500.0, 400.0);
        for _ in 0..30 { Rwindow_inject_mouse_wheel(main.window, 0.0, -3.0); Rwait_frame(0.02); }
        save(main.window, &format!("{dir}/activity-scrolled.tga"));
        main.update(first.clone());
        save(main.window, &format!("{dir}/activity-empty.tga"));
        main.update(idle.clone());
        Rwindow_inject_mouse_move(main.window, 5.0, 5.0);
        main.go(Page::Settings);
        let window = main.window;
        for (name, value) in [("pc", "Living room"), ("url", "http://192.168.1.10:8086"), ("org", "home"), ("bucket", "hopwatch"), ("token", "example-token"), ("hotkey", "Ctrl+Shift+F10")] {
            Rtext_input_set_text(widget_find(window, name), cstr(value).as_ptr());
        }
        Rcheckbox_set_checked(widget_find(window, "enabled"), 1);
        Rcheckbox_set_checked(widget_find(window, "updates"), 1);
        Rcheckbox_set_checked(widget_find(window, "auto_play"), 1);
        show_setup(window, false);
        show_autostart(window, Some(true));
        show_play(window, &["Counter-Strike 2".into(), "Cyberpunk 2077".into(), "Elden Ring".into(), "Hades II".into()],
            &["Microsoft Flight Simulator · Play sessions".into(), "Cyberpunk 2077 · Not recorded".into()], &["Forza Horizon 5 (forzahorizon5.exe)".into()]);
        show_steam_game(window, Some(3), 0, "Steam lists it as single-player, so it is recorded as play sessions.");
        save(window, &format!("{dir}/settings.tga"));
        main.jump("auto_play");
        save(window, &format!("{dir}/settings-jump.tga"));
        Rexpander_set_expanded(widget_find(window, "steam"), 1);
        Rwidget_scroll_into_view(widget_find(window, "theme"));
        save(window, &format!("{dir}/settings-games.tga"));
        Rexpander_set_expanded(widget_find(window, "steam"), 0);
        Rexpander_set_expanded(widget_find(window, "programs"), 1);
        Rwidget_scroll_into_view(widget_find(window, "theme"));
        save(window, &format!("{dir}/settings-other-stores.tga"));
        Rexpander_set_expanded(widget_find(window, "programs"), 0);
        set_message(window, "Filled in from your dashboard. If http://192.168.1.10:8086 is your server, check the name of this PC and choose Save.");
        show_details(window, true);
        show(widget_find(window, "connection.draft"), true);
        save(window, &format!("{dir}/settings-details.tga"));
        Rwidget_scroll_into_view(widget_find(window, "autostart"));
        save(window, &format!("{dir}/settings-bottom.tga"));
        let warning = warn_about_overlay(window);
        save(window, &format!("{dir}/settings-overlay-warning.tga"));
        Rdialog_close(warning, 1);
        for _ in 0..40 { Rwait_frame(0.02); }
        assert!(Rcheckbox_is_checked(widget_find(window, "overlay")) != 0, "accepting the warning turns the overlay on");
        set_message(window, "");
        // Recordings: idle, transferring, waiting for a match, and with a problem.
        show(widget_find(window, "connection.draft"), false);
        main.go(Page::Recordings);
        show_recording_lists(window, &[r"C:\Users\John\Videos\Radeon ReLive".into(), r"D:\OBS".into()], &[r"NVIDIA · C:\Users\John\Videos\NVIDIA".into()],
            &["The Finals · Season from 2026-09-10 · Season 12".into()]);
        for (name, value) in [("rec.dest", r"\\NAS\Gameplay"), ("rec.folders", "{Game}/{Season}"), ("rec.file", "{Date} - {Map} - {Mode} - {Time}"), ("rec.fallback", "Other recordings/{Original}")] {
            Rtext_input_set_text(widget_find(window, name), cstr(value).as_ptr());
        }
        Rcheckbox_set_checked(widget_find(window, "rec.enabled"), 1);
        show_recording_days(window, false);
        show_recording_preview(window, r"A Ranked match of The Finals on Monaco: \\NAS\Gameplay\The Finals\Season 12\2026-12-09 - Monaco - Ranked - 21-42-08.mp4",
            r"A recording whose game isn't known: \\NAS\Gameplay\Other recordings\The Finals_replay_2026.12.09-21.42.mp4");
        let history = vec!["Archived · Today 21:58 · 1.4 GB · The Finals\\Season 12\\2026-12-09 - Monaco - Ranked - 21-42-08.mp4".to_string(),
            "Local copy deleted · Today 21:31 · 980 MB · The Finals\\Season 12\\2026-12-09 - Kyoto - Quick Cash - 21-12-40.mp4".into(),
            "Archived · Yesterday 23:05 · 2.1 GB · Other recordings\\Replay 2026-12-08 22-50-01.mp4".into()];
        let rec = Recordings { on: true, tone: Tone::Good, title: "Transferring recordings".into(), detail: r"To \\NAS\Gameplay. Transfers pause as soon as an online match starts.".into(),
            transfer: Some((r"The Finals\Season 12\2026-12-09 - Monaco - Ranked - 21-42-08.mp4".into(), 0.42, "1.2 GB of 2.9 GB · 86 MB/s · 1 min left".into())),
            pending: "3".into(), pending_label: "Waiting · 4.2 GB".into(), archived: "128".into(), reclaimed: "96.4 GB".into(), history: history.clone(), ..Default::default() };
        main.update_recordings(rec.clone());
        save(window, &format!("{dir}/recordings-transferring.tga"));
        click(window, "rec.history", 46.0);
        main.adapt();
        assert_eq!(Rwidget_get_visibility(widget_find(window, "rec.selected")), R_VISIBLE);
        save(window, &format!("{dir}/recordings-selected.tga"));
        main.update_recordings(Recordings { tone: Tone::Warn, title: "Waiting for online match to finish".into(), detail: "Transfers pause during online matches so they can't affect ping or frame rate.".into(), transfer: None, ..rec.clone() });
        save(window, &format!("{dir}/recordings-match.tga"));
        main.update_recordings(Recordings { tone: Tone::Bad, title: "Waiting for network share".into(), transfer: None, failed: 1,
            detail: r"\\NAS\Gameplay can't be found. Check that the NAS is on and the share's name is right. PlayScope tries again every minute. Nothing is lost meanwhile.".into(),
            problem: Some("1 recording couldn't be archived. Windows refused access to \\\\NAS\\Gameplay. Choose Retry transfers to try again.".into()), ..rec.clone() });
        save(window, &format!("{dir}/recordings-problem.tga"));
        main.update_recordings(Recordings { on: false, tone: Tone::Quiet, title: "Video archive is off".into(), detail: "Set up the destination and save your settings before turning it on. No files are being copied or deleted.".into(),
            transfer: None, history: vec![], pending: "0".into(), pending_label: "Waiting".into(), archived: "0".into(), reclaimed: "0 MB".into(), ..rec.clone() });
        Rcheckbox_set_checked(widget_find(window, "rec.enabled"), 0);
        save(window, &format!("{dir}/recordings-off.tga"));
        main.update_recordings(rec.clone());
        show(widget_find(window, "rec.draft"), true);
        Rwidget_scroll_into_view(widget_find(window, "rec.naming"));
        save(window, &format!("{dir}/recordings-setup.tga"));
        Rcombo_box_set_selected(widget_find(window, "rec.after"), 1);
        show_recording_days(window, true);
        Rspin_box_set_value(widget_find(window, "rec.days"), 0.0);
        let warning = confirm_retention(window, 0, None);
        save(window, &format!("{dir}/recordings-confirm.tga"));
        Rdialog_close(warning, 0);
        Rcombo_box_set_selected(widget_find(window, "rec.after"), 0);
        show_recording_days(window, false);
        for _ in 0..30 { Rwait_frame(0.02); }
        Rcombo_box_set_selected(widget_find(window, "rec.naming"), 3);
        show_recording_custom(window, true);
        Rwidget_scroll_into_view(widget_find(window, "rec.preview"));
        save(window, &format!("{dir}/recordings-names.tga"));
        Rexpander_set_expanded(widget_find(window, "rec.more"), 1);
        for _ in 0..20 { Rwait_frame(0.02); }
        Rwidget_scroll_into_view(widget_find(window, "rec.labels"));
        save(window, &format!("{dir}/recordings-more.tga"));
        Rwidget_scroll_into_view(widget_find(window, "rec.limit"));
        show(widget_find(window, "rec.draft"), false);
        set_recordings_message(window, "Saved.");
        save(window, &format!("{dir}/recordings-bottom.tga"));
        set_recordings_message(window, "");
        // Narrow: the sidebar keeps only its icons.
        main.go(Page::Overview);
        Rwindow_set_size(window, 740, 600);
        for _ in 0..10 { Rwait_frame(0.02); main.adapt(); }
        main.update(idle.clone());
        save(window, &format!("{dir}/narrow.tga"));
        Rwindow_set_size(window, 720, 540);
        for _ in 0..10 { Rwait_frame(0.02); main.adapt(); }
        main.update(playing.clone());
        save(window, &format!("{dir}/minimum-live.tga"));
        let mut rect = [0.0; 4];
        Rwidget_get_rect(widget_find(window, "event"), &mut rect[0], &mut rect[1], &mut rect[2], &mut rect[3]);
        assert!(rect[3] > 0.0 && rect[1] + rect[3] < 490.0, "event below status bar: {rect:?}");
        Rwindow_set_size(window, SIZE.0, SIZE.1);
        for _ in 0..10 { Rwait_frame(0.02); main.adapt(); }
        Rexpander_set_expanded(widget_find(window, "games"), 0);
        Rscroll_box_set_offset(widget_find(window, "page.activity"), 0.0, 0.0);
        main.jump("enabled");
        for (accent, name) in [(Accent::Green, "green"), (Accent::Blue, "blue"), (Accent::Purple, "purple"), (Accent::Rose, "rose")] {
            for dark in [true, false] {
                if name != "green" && name != "purple" { continue }
                LIGHT.store(!dark, std::sync::atomic::Ordering::Relaxed);
                main.set_look(Look { dark, accent });
                let look = format!("{}-{name}", if dark { "dark" } else { "light" });
                for (page, at, view) in [("idle", Page::Overview, &idle), ("playing", Page::Overview, &playing), ("activity", Page::Activity, &idle), ("recordings", Page::Recordings, &idle), ("tuning", Page::Tuning, &idle), ("settings", Page::Settings, &idle)] {
                    main.go(at);
                    if at==Page::Tuning {
                        for (k,v) in [("gpu","AMD Radeon RX 9070 XT   ·   Driver 26.11.1"),("settings","−50 mV   ·   2714 MHz VRAM   ·   61 °C   ·   281 W"),
                            ("stage","Manual   /   Balanced   ·   Repeat the test"),("next","Run Steel Nomad once more with the same preset. Two results are too few to separate a gain from normal variation."),
                            ("test","Steel Nomad   ·   Graphics score"),("score0","7,042"),("score1","7,198"),("score2","7,211"),
                            ("delta","3 baseline runs   ·   2 trials   ·   +2.3% score   ·   −15 W   ·   −3 °C"),
                            ("validation","4 matches   ·   72 min of gameplay   ·   No incidents recorded")] {
                            set_label(widget_find(window,&format!("t.{k}")),v);
                        }
                        show(widget_find(window,"t.setup"),false);show(widget_find(window,"t.base"),false);
                        show(widget_find(window,"t.active"),true);
                        tuning_plot(window,&[7036.,7045.,7042.,7211.,7198.]);
                    }
                    main.update(view.clone());
                    save(window, &format!("{dir}/{look}-{page}.tga"));
                }
            }
        }
        Rshutdown();
    }
}
