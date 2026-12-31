//! Made-up readings and history.
use crate::appearance::Tone;
use crate::model::*;

fn row(day: &str, game: &str, time: &str, minutes: u32, fps: Option<u32>, spikes: u32) -> Row {
    let short = if day.len() > 9 { &day[..3] } else { day };
    Row { day: day.into(), game: game.into(), when: format!("{short} {time}"), duration: format!("{minutes} min"), detail: "Online match · 0 lost packets".into(),
        fps: fps.map_or("–".into(), |f| f.to_string()),
        network: match spikes { 0 => "No lag spikes".into(), 1 => "1 lag spike".into(), n => format!("{n} lag spikes") },
        network_color: if spikes == 0 { Tone::Quiet } else { Tone::Warn }, thumbnail: None }
}

pub fn idle() -> View {
    let mut recent = vec![row("Today", "The Finals", "20:34", 14, Some(187), 0), row("Today", "The Finals", "20:22", 12, Some(191), 3), row("Today", "The Finals", "20:11", 11, Some(162), 1),
        row("Today", "The Finals", "20:02", 9, Some(166), 0), row("Yesterday", "Modern Warfare 4", "22:10", 9, Some(164), 1), row("Yesterday", "Modern Warfare 4", "21:55", 11, Some(168), 0),
        row("Wednesday 3 December", "A Game With A Very Long Name Indeed: Definitive Edition", "19:30", 31, Some(143), 12), row("Tuesday 2 December", "The Finals", "20:05", 13, None, 0)];
    for i in recent.len() as u32..40 { recent.push(row("Monday 1 December", "The Finals", &format!("{:02}:00", 20 - i / 2), 12, Some(179), i % 3)) }
    let game = |name: &str, summary: &str, fps, count: usize| Game { name: name.into(), summary: summary.into(), fps, art: None,
        matches: (0..count).map(|i| (Some(i % 5 != 3), format!("Today 20:{i:02} · 12 min · 187 fps"))).collect() };
    View { dot: Tone::Good, title: "Ready to record".into(),
        subtitle: "Waiting for your next game. Online matches are recorded by themselves, and the single-player games chosen in Settings.".into(),
        shelf: vec![game("The Finals", "36 matches · 7 h 20 min", Some(189.0), SQUARES), game("Modern Warfare 4", "9 matches · 1 h 24 min", Some(166.0), 9), game("A Game With A Very Long Name Indeed", "3 matches · 28 min", None, 3)],
        recent, link: Link { tone: Tone::Good, text: "Dashboard connected".into(), detail: String::new(), error: String::new() },
        dashboard: true, connected: true, idle: true, pc: "This PC".into(),
        recap: Some(Recap { games: 1, best: Some(191.0), affected: 2, online: 4, started: "Started at 20:02".into(), when: "Today · 46 min".into(), fps: Some(178.0), spikes: 4, count: 4, count_label: "Matches".into() }),
        totals: Some(Totals { count: 48, count_label: "Matches".into(), time: "9 h 12 min".into(), fps: Some(181.0) }), ..Default::default() }
}

/// A match that has been going on for so many seconds.
pub fn playing(seconds: u64) -> View {
    let fps = |i: u64| 185.0 + 12.0 * (i as f64 / 7.0).sin() - if i % 37 == 5 { 45.0 } else { 0.0 };
    let base = idle();
    View { title: "The Finals".into(), subtitle: String::new(), place: "Online match · Sydney".into(), idle: false,
        live: Some(Live { seconds, fps: Some(fps(seconds)), low: Some(142.0), gpu_temp: Some(71.0), cpu_temp: Some(64.0), ping: Some(18.0), ping_estimated: false, spikes: 2, loss_pct: 0.04,
            event: "Last: 183 ms lag spike at 20:54:27".into(), chart: (0..CHART_SECONDS as u64).map(|i| Some(fps(seconds + 1 + i - CHART_SECONDS as u64))).collect(), play: false }),
        link: Link { detail: "Sending matches".into(), ..base.link.clone() }, ..base }
}

pub fn offline() -> View {
    View { connected: false, link: Link { tone: Tone::Bad, text: "Can't reach the dashboard".into(), detail: "Matches wait on this PC".into(), error: "Can't connect to 192.168.1.10:8086: connection refused".into() }, ..idle() }
}
