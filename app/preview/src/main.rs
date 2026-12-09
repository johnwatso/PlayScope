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

fn main() {
    let dir = std::env::args().nth(1).expect("a folder to save to");
    // Pictures of games aren't PlayScope's to publish, so they are only used from a second folder, if given: finals.jpg and cod.jpg.
    let art = |file: &str| std::env::args().nth(2).map(|d| std::path::Path::new(&d).join(file)).filter(|p| p.is_file());
    let row = |day: &str, game: &str, when: &str, fps: &str, spikes: u64| Row { day: day.into(), game: game.into(), when: when.into(), fps: fps.into(),
        network: match spikes { 0 => "No lag spikes".into(), 1 => "1 lag spike".into(), n => format!("{n} lag spikes") },
        network_color: if spikes == 0 { Tone::Quiet } else { Tone::Warn },
        art: if game == "The Finals" { art("finals.jpg") } else if game == "Modern Warfare 4" { art("cod.jpg") } else { None } };
    let recent = vec![row("Today", "The Finals", "20:41 · 14 min", "187 fps", 0), row("Today", "The Finals", "20:22 · 12 min", "191 fps", 3),
        row("Yesterday", "Modern Warfare 4", "22:10 · 9 min", "164 fps", 1), row("Yesterday", "Modern Warfare 4", "21:55 · 11 min", "168 fps", 0),
        row("Wednesday 3 December", "A Game With A Very Long Name Indeed: Definitive Edition", "19:30 · 31 min", "143 fps", 12),
        row("Tuesday 2 December", "The Finals", "20:05 · 13 min", "–", 0), row("Monday 1 December", "Modern Warfare 4", "21:40 · 10 min", "171 fps", 0)];
    let game = |name: &str, summary: &str, fps, art, count: usize| Game { name: name.into(), summary: summary.into(), fps, art,
        matches: (0..count).map(|i| (Some(i % 5 != 3), format!("Today 20:{i:02} · 12 min · 187 fps · No lag spikes"))).collect() };
    let shelf = vec![game("The Finals", "36 matches · 7 h 20 min", Some(189.0), art("finals.jpg"), SQUARES), game("Modern Warfare 4", "9 matches · 1 h 24 min", Some(166.0), art("cod.jpg"), 9),
        game("A Game With A Very Long Name Indeed", "3 matches · 28 min", None, None, 3)];
    let link = Link { tone: Tone::Good, text: "Dashboard connected".into(), detail: String::new(), error: String::new() };
    let idle = View { dot: Tone::Good, title: "Ready to record".into(), subtitle: "Waiting for your next game. Online matches are recorded by themselves, and the single-player games chosen in Settings.".into(),
        recent: recent.clone(), shelf: shelf.clone(), link: link.clone(), dashboard: true, idle: true, pc: "LUMI".into(),
        recap: Some(Recap { when: "Today · 46 min".into(), fps: Some(178.0), spikes: 4, count: 4, count_label: "Matches".into(), network: true }),
        totals: Some(Totals { count: 48, count_label: "Matches".into(), time: "9 h 12 min".into(), fps: Some(181.0) }), ..Default::default() };
    let chart = (0..CHART_SECONDS).map(|i| Some(185.0 + 12.0 * (i as f64 / 7.0).sin() - if i % 37 == 5 { 45.0 } else { 0.0 })).collect();
    let playing = View { dot: Tone::Good, title: "The Finals".into(), subtitle: String::new(), place: "Online match · Sydney".into(), art: art("finals.jpg"), idle: false,
        live: Some(Live { seconds: 754, fps: Some(187.0), low: Some(142.0), gpu_temp: Some(71.0), cpu_temp: Some(64.0), ping: Some(18.0), ping_estimated: false, spikes: 2, loss_pct: 0.04,
            event: "Last: 143 ms lag spike at 20:54:27".into(), chart, play: false }),
        link: Link { detail: "Sending matches".into(), ..link.clone() }, ..idle.clone() };
    let missing = Some(("FPS isn't being recorded. PresentMon, the part that measures it, is missing.".to_string(), true));
    let no_fps = View { fps_notice: missing.clone(), live: playing.live.clone().map(|l| Live { fps: None, low: None, chart: vec![None; 60], ..l }), ..playing.clone() };
    let play = View { title: "Microsoft Flight Simulator".into(), place: "Single-player session".into(), art: None,
        live: playing.live.clone().map(|l| Live { seconds: 3725, ping: None, spikes: 0, loss_pct: 0.0, event: String::new(), play: true, ..l }), ..playing.clone() };
    let waiting = View { dot: Tone::Warn, title: "The Finals".into(), subtitle: "The game is running. Recording starts with the next match.".into(), idle: false, ..idle.clone() };
    let first = View { recent: vec![], shelf: vec![], recap: None, totals: None, setup: true, dashboard: false,
        link: Link { tone: Tone::Quiet, text: "Saved on this PC only".into(), detail: String::new(), error: String::new() }, ..idle.clone() };
    let alone = View { setup: false, ..first.clone() };
    let offline = View { link: Link { tone: Tone::Bad, text: "Can't reach the dashboard".into(), detail: "Matches wait on this PC".into(), error: "Can't connect to 192.168.1.10:8086: connection refused".into() },
        dashboard_notice: Some("Your dashboard is out of date. Version 0.13.0 is available.".into()), ..idle.clone() };
    unsafe {
        assert!(Rinit(R_BACKEND_VULKAN) != 0, "no Vulkan");
        let mut main = Main::create(Look { dark: true, accent: Accent::Green }, "0.13.0", SIZE);
        for (name, view) in [("idle", idle.clone()), ("playing", playing.clone()), ("playing-no-fps", no_fps), ("play-session", play), ("waiting", waiting),
            ("first-run", first.clone()), ("without-dashboard", alone), ("offline", offline), ("cant-record", View { dot: Tone::Bad, title: "PlayScope can't record".into(), subtitle: "Close it, then start it again as administrator.".into(), ..idle.clone() })] {
            main.update(view);
            save(main.window, &format!("{dir}/overview-{name}.tga"));
        }
        main.update(idle.clone());
        main.go(Page::Activity);
        save(main.window, &format!("{dir}/activity.tga"));
        Rwindow_inject_mouse_move(main.window, 500.0, 400.0);
        for _ in 0..30 { Rwindow_inject_mouse_wheel(main.window, 0.0, -3.0); Rwait_frame(0.02); }
        save(main.window, &format!("{dir}/activity-scrolled.tga"));
        main.update(first.clone());
        save(main.window, &format!("{dir}/activity-empty.tga"));
        main.update(idle.clone());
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
        let history = vec!["Today 21:58 · The Finals\\Season 12\\2026-12-09 - Monaco - Ranked - 21-42-08.mp4 · 1.4 GB".to_string(),
            "Today 21:31 · The Finals\\Season 12\\2026-12-09 - Kyoto - Quick Cash - 21-12-40.mp4 · 980 MB · deleted from this PC".into(),
            "Yesterday 23:05 · Other recordings\\Replay 2026-12-08 22-50-01.mp4 · 2.1 GB".into()];
        let rec = Recordings { on: true, tone: Tone::Good, title: "Transferring recordings".into(), detail: r"To \\NAS\Gameplay. Transfers pause as soon as an online match starts.".into(),
            transfer: Some((r"The Finals\Season 12\2026-12-09 - Monaco - Ranked - 21-42-08.mp4".into(), 0.42, "1.2 GB of 2.9 GB · 86 MB/s".into())),
            pending: "3".into(), pending_label: "Waiting · 4.2 GB".into(), archived: "128".into(), reclaimed: "96.4 GB".into(), history: history.clone(), ..Default::default() };
        main.update_recordings(rec.clone());
        save(window, &format!("{dir}/recordings-transferring.tga"));
        main.update_recordings(Recordings { tone: Tone::Warn, title: "Waiting for online match to finish".into(), detail: "Transfers pause during online matches so they can't affect ping or frame rate.".into(), transfer: None, ..rec.clone() });
        save(window, &format!("{dir}/recordings-match.tga"));
        main.update_recordings(Recordings { tone: Tone::Bad, title: "Waiting for network share".into(), transfer: None, failed: 1,
            detail: r"\\NAS\Gameplay can't be found. Check that the NAS is on and the share's name is right. PlayScope tries again every minute. Nothing is lost meanwhile.".into(),
            problem: Some("1 recording couldn't be archived. Windows refused access to \\\\NAS\\Gameplay. Retry failed tries it again.".into()), ..rec.clone() });
        save(window, &format!("{dir}/recordings-problem.tga"));
        main.update_recordings(Recordings { on: false, tone: Tone::Quiet, title: "Recording Manager is off".into(), detail: "Turn it on below to archive your recordings to a network share. Until then nothing is copied or deleted.".into(),
            transfer: None, history: vec![], pending: "0".into(), pending_label: "Waiting".into(), archived: "0".into(), reclaimed: "0 MB".into(), ..rec.clone() });
        Rcheckbox_set_checked(widget_find(window, "rec.enabled"), 0);
        save(window, &format!("{dir}/recordings-off.tga"));
        main.update_recordings(rec.clone());
        Rwidget_scroll_into_view(widget_find(window, "rec.naming"));
        save(window, &format!("{dir}/recordings-setup.tga"));
        Rcombo_box_set_selected(widget_find(window, "rec.naming"), 3);
        show_recording_custom(window, true);
        Rwidget_scroll_into_view(widget_find(window, "rec.preview"));
        save(window, &format!("{dir}/recordings-names.tga"));
        Rexpander_set_expanded(widget_find(window, "rec.more"), 1);
        for _ in 0..20 { Rwait_frame(0.02); }
        Rwidget_scroll_into_view(widget_find(window, "rec.labels"));
        save(window, &format!("{dir}/recordings-more.tga"));
        Rwidget_scroll_into_view(widget_find(window, "rec.limit"));
        set_recordings_message(window, "Saved.");
        save(window, &format!("{dir}/recordings-bottom.tga"));
        set_recordings_message(window, "");
        // Narrow: the sidebar keeps only its icons.
        main.go(Page::Overview);
        Rwindow_set_size(window, 740, 600);
        for _ in 0..10 { Rwait_frame(0.02); main.adapt(); }
        save(window, &format!("{dir}/narrow.tga"));
        Rwindow_set_size(window, SIZE.0, SIZE.1);
        for _ in 0..10 { Rwait_frame(0.02); main.adapt(); }
        for (accent, name) in [(Accent::Green, "green"), (Accent::Blue, "blue"), (Accent::Purple, "purple"), (Accent::Rose, "rose")] {
            for dark in [true, false] {
                if name != "green" && name != "purple" { continue }
                LIGHT.store(!dark, std::sync::atomic::Ordering::Relaxed);
                main.set_look(Look { dark, accent });
                let look = format!("{}-{name}", if dark { "dark" } else { "light" });
                for (page, at, view) in [("idle", Page::Overview, &idle), ("playing", Page::Overview, &playing), ("activity", Page::Activity, &idle), ("recordings", Page::Recordings, &idle), ("settings", Page::Settings, &idle)] {
                    main.go(at);
                    main.update(view.clone());
                    save(window, &format!("{dir}/{look}-{page}.tga"));
                }
            }
        }
        Rshutdown();
    }
}
