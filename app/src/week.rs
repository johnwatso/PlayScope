// Per-match stats and the rolling 7-day files. No dependencies, so it tests on any OS:
//   rustc --test src/week.rs -o /tmp/week && /tmp/week

/// A gap this long between packets from the server = a stall the game shows as loss.
/// End-of-round / killcam screens drop to ~15 Hz (steady ~65 ms gaps, under 50 pkt/s), so those only
/// count when the gap is long enough to be a real stall.
// ponytail: fixed thresholds from COD on Vultr (~63 pkt/s); a game with a different tick rate may need its own.
pub fn is_stall(rx: u64, gap_ms: u64) -> bool {
    gap_ms >= 50 && (rx >= 50 || gap_ms >= 90)
}

pub struct Match {
    pub start: String, // "YYYY-MM-DD HH:MM:SS"
    pub game: String,
    pub server: String,
    pub secs: u64,
    pub stalls: u64,
    pub worst_ms: u64,
    pub loss_events: u64,
    pub lost: u64,
    pub rx_packets: u64,
    pub ping_attempts: u64,
    pub ping_samples: u64,
    pub ping_sum_ms: u64,
    /// The server never answered, so the ping numbers are from the last router before it.
    pub ping_estimated: bool,
    pub health_samples: u64,
    pub healthy_samples: u64,
    /// A play session of a chosen game, which has no network numbers.
    pub play: bool,
    /// The game's Steam app id, when the Steam catalog knows it.
    pub steam_app: Option<u32>,
    /// The version in the game's program file, and Steam's build number for it.
    pub game_version: Option<String>,
    pub steam_build: Option<u64>,
    probe_rx: u64,
    probe_lost: u64,
    hist: Vec<u32>,           // per-second rx counts seen, the most common = the server's tick rate
    prev: [Option<(u64, u64)>; 3], // (rx, gap) for the last three seconds
    skip: bool,
}

impl Match {
    pub fn new(start: String, game: &str, server: String) -> Self {
        Match { start, game: game.to_owned(), server, secs: 0, stalls: 0, worst_ms: 0, loss_events: 0, lost: 0,
                rx_packets: 0, ping_attempts: 0, ping_samples: 0, ping_sum_ms: 0, ping_estimated: false,
                health_samples: 0, healthy_samples: 0, play: false, steam_app: None, game_version: None, steam_build: None, probe_rx: 0, probe_lost: 0,
                hist: vec![0; 256], prev: [None; 3], skip: false }
    }
    /// A play session: the server is the "offline" sentinel and there is no network to judge.
    pub fn play(start: String, game: &str) -> Self {
        Match { play: true, ..Match::new(start, game, OFFLINE.into()) }
    }
    /// A second of a play session.
    pub fn add_play(&mut self) { self.secs += 1 }
    /// "play" or "match", as the files and the dashboard call it.
    pub fn kind(&self) -> &'static str { if self.play { "play" } else { "match" } }
    pub fn add(&mut self, rx: u64, gap_ms: u64) {
        self.secs += 1;
        self.rx_packets += rx;
        if is_stall(rx, gap_ms) {
            self.stalls += 1;
            self.worst_ms = self.worst_ms.max(gap_ms);
        }
        // Lost packets: judge the second from two seconds ago once this one is in, so a stall split
        // across a second boundary counts once. Late packets that all arrive (jitter) leave no shortfall.
        // Flow must be at the normal rate the second before and the second after, so killcam,
        // end-of-match and round changes (rate shifts, bursts) are skipped.
        if let [Some((before, _)), Some((mid, mid_gap)), Some((next, _))] = self.prev {
            self.hist[before.min(255) as usize] += 1;
            let exp = (0..256).max_by_key(|&i| self.hist[i]).unwrap() as u64;
            let normal = |x: u64, tol: u64| x + tol >= exp && x <= exp + tol;
            if self.skip {
                self.skip = false;
            } else if mid_gap >= 50 && normal(before, 2) && normal(rx, 3) {
                let short = (2 * exp) as i64 - mid as i64 - next as i64;
                if short >= 3 && short <= exp as i64 / 3 {
                    self.loss_events += 1;
                    self.lost += short as u64;
                    self.skip = true;
                }
            }
        }
        self.prev = [self.prev[1], self.prev[2], Some((rx, gap_ms))];
    }
    /// Health policy v1: <=100 ms ICMP RTT and <=1% estimated game-packet loss.
    /// ICMP failures are missing measurements, never inferred game-packet loss.
    /// Estimated pings (a router near the server) replace the unanswered ones before them and never count for health.
    pub fn add_probe(&mut self, ping: Option<u32>, estimated: bool) {
        if estimated && !self.ping_estimated {
            self.ping_estimated = true;
            (self.ping_attempts, self.ping_samples, self.ping_sum_ms) = (0, 0, 0);
        }
        self.ping_attempts += 1;
        let rx = self.rx_packets - self.probe_rx;
        let lost = self.lost - self.probe_lost;
        self.probe_rx = self.rx_packets;
        self.probe_lost = self.lost;
        if let Some(ms) = ping {
            self.ping_samples += 1;
            self.ping_sum_ms += ms as u64;
            if rx > 0 && !estimated {
                self.health_samples += 1;
                if ms <= 100 && lost as f64 * 100.0 <= (rx + lost) as f64 {
                    self.healthy_samples += 1;
                }
            }
        }
    }

    pub const HEADER: &'static str = "start,game,server,minutes,stalls,worst_stall_ms,loss_events,lost_packets";
    pub fn row(&self) -> String {
        if self.play { return format!("{},{},{},{:.1},,,,", self.start, self.game, self.server, self.secs as f64 / 60.0) }
        format!("{},{},{},{:.1},{},{},{},{}", self.start, self.game, self.server, self.secs as f64 / 60.0,
            self.stalls, self.worst_ms, self.loss_events, self.lost)
    }
}

/// Keeps the header and every line whose leading timestamp is at or after `cutoff`.
/// Timestamps are "YYYY-MM-DD HH:MM:SS", so plain string order is time order.
pub fn prune(text: &str, cutoff: &str) -> String {
    let mut out = String::new();
    for (i, line) in text.lines().enumerate() {
        let dated = line.as_bytes().first().is_some_and(|b| b.is_ascii_digit());
        if (i == 0 && !dated) || (dated && line.get(..19).is_some_and(|t| t >= cutoff)) {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

/// A finished match, as shown in the window.
#[derive(Clone, Debug, PartialEq)]
pub struct Recent { pub start: String, pub game: String, pub minutes: f64, pub stalls: u64, pub lost: u64, pub fps: Option<f64>, pub play: bool }

/// The matches in matches.csv at or after `cutoff`, newest first.
pub fn recent(matches_csv: &str, cutoff: &str) -> Vec<Recent> {
    let mut out: Vec<Recent> = prune(matches_csv, cutoff).lines().filter(|l| l.as_bytes()[0].is_ascii_digit()).filter_map(|line| {
        let f: Vec<&str> = line.split(',').collect();
        let number = |i: usize| f.get(i).and_then(|v| v.parse::<f64>().ok());
        // session_kind is the last column. Older rows, and online matches, are matches.
        let play = f.last() == Some(&"play");
        Some(Recent { start: f.first()?.to_string(), game: f.get(1)?.to_string(), minutes: number(3)?,
            stalls: if play { 0 } else { number(4)? as u64 }, lost: number(7).unwrap_or(0.0) as u64, fps: number(8), play })
    }).collect();
    out.reverse();
    out
}

/// Matches with a longer break than this between them belong to different sessions.
const SESSION_BREAK_MINUTES: f64 = 120.0;

/// The latest session: the newest matches, up to the first long break. `clock` turns a start into minutes.
pub fn session(recent: &[Recent], clock: impl Fn(&str) -> Option<f64>) -> &[Recent] {
    let joined = recent.windows(2).take_while(|pair| match (clock(&pair[0].start), clock(&pair[1].start)) {
        (Some(later), Some(earlier)) => later - (earlier + pair[1].minutes) <= SESSION_BREAK_MINUTES,
        _ => false,
    }).count();
    &recent[..recent.len().min(joined + 1)]
}

/// Each game's matches, the game played last first.
pub fn by_game(recent: &[Recent]) -> Vec<(&str, Vec<&Recent>)> {
    let mut out: Vec<(&str, Vec<&Recent>)> = Vec::new();
    for m in recent {
        match out.iter_mut().find(|(game, _)| *game == m.game) { Some((_, list)) => list.push(m), None => out.push((&m.game, vec![m])) }
    }
    out
}

/// Longer matches count for more. None if no match has a frame rate.
pub fn average_fps<'a>(matches: impl IntoIterator<Item = &'a Recent>) -> Option<f64> {
    let (sum, minutes) = matches.into_iter().filter_map(|m| Some((m.fps?, m.minutes.max(0.1)))).fold((0.0, 0.0), |(s, t), (fps, min)| (s + fps * min, t + min));
    (minutes > 0.0).then(|| sum / minutes)
}

/// What a play session sends and keeps as its server, so it is never mistaken for an address.
pub const OFFLINE: &str = "offline";

/// A chosen game's process.
#[derive(Clone, Debug, PartialEq)]
pub struct Playing { pub pid: u32, pub exe: String, pub game: String, pub steam_app: Option<u32>, pub choice: String }

#[derive(Debug, PartialEq)]
pub enum PlayChange { Started(Playing), Ended(Playing) }

/// One play session at a time. It starts when a chosen game is in front, and lasts while that process runs,
/// whatever is in front meanwhile. It ends when the process closes or the game is no longer chosen,
/// or when another chosen game comes to the front.
#[derive(Default)]
pub struct PlayTracker { pub now: Option<Playing> }

impl PlayTracker {
    /// Once a second. `front`: the chosen game in front, if one is. `running`: whether a process still runs that program.
    /// `chosen`: whether a choice is still in the list.
    pub fn step(&mut self, front: Option<Playing>, running: impl Fn(u32, &str) -> bool, chosen: impl Fn(&str) -> bool) -> Vec<PlayChange> {
        let mut changes = Vec::new();
        if let Some(now) = self.now.take() {
            let other = front.as_ref().is_some_and(|f| f.pid != now.pid);
            if running(now.pid, &now.exe) && chosen(&now.choice) && !other { self.now = Some(now); return changes }
            changes.push(PlayChange::Ended(now));
        }
        if let Some(front) = front.filter(|f| chosen(&f.choice)) {
            self.now = Some(front.clone());
            changes.push(PlayChange::Started(front));
        }
        changes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn estimated_pings_replace_unanswered_ones_and_never_count_for_health() {
        let mut m = Match::new("now".into(), "Test", "1.1.1.1:1".into());
        m.rx_packets = 1000;
        m.add_probe(None, false);
        m.add_probe(None, false);
        m.rx_packets += 1000;
        m.add_probe(Some(150), true);
        m.rx_packets += 1000;
        m.add_probe(None, true);
        m.rx_packets += 1000;
        m.add_probe(Some(160), true);
        assert!(m.ping_estimated);
        assert_eq!((m.ping_attempts, m.ping_samples, m.ping_sum_ms), (3, 2, 310));
        assert_eq!(m.health_samples, 0);
    }

    #[test]
    fn health_uses_both_limits_and_excludes_blocked_ping() {
        let mut m = Match::new("now".into(), "Test", "1.1.1.1:1".into());
        m.rx_packets = 990;
        m.lost = 10; // exactly 1% is healthy
        m.add_probe(Some(100), false);
        assert_eq!((m.health_samples, m.healthy_samples), (1, 1));
        m.rx_packets += 990;
        m.lost += 11;
        m.add_probe(Some(20), false); // loss alone fails
        m.rx_packets += 1000;
        m.add_probe(Some(101), false); // ping alone fails
        m.rx_packets += 1000;
        m.add_probe(None, false); // ICMP failure contributes no unhealthy interval
        assert_eq!((m.health_samples, m.healthy_samples), (3, 1));
        assert_eq!((m.ping_attempts, m.ping_samples, m.ping_sum_ms), (4, 3, 221));
        m.rx_packets += 1000;
        m.add_probe(Some(0), false); // a measured zero is valid
        assert_eq!((m.health_samples, m.healthy_samples), (4, 2));
    }

    #[test]
    fn blocked_intervals_do_not_leak_loss_into_next_sample() {
        let mut m = Match::new("now".into(), "Test", "1.1.1.1:1".into());
        m.rx_packets = 100;
        m.lost = 50;
        m.add_probe(None, false);
        m.rx_packets += 1000;
        m.add_probe(Some(30), false);
        assert_eq!((m.health_samples, m.healthy_samples), (1, 1));
        m.add_probe(Some(30), false); // no new game packets: cannot evaluate loss
        assert_eq!(m.health_samples, 1);
    }

    #[test]
    fn stall_rules() {
        assert!(is_stall(63, 128)); // the 15:24:20 stall
        assert!(is_stall(59, 85));
        assert!(!is_stall(63, 32)); // one late packet: not a stall
        assert!(!is_stall(23, 65)); // killcam ~15 Hz
        assert!(is_stall(42, 120)); // real stall during a low-count second
    }

    #[test]
    fn match_row() {
        let mut m = Match::new("2026-11-21 15:28:00".into(), "Modern Warfare 4", "108.61.213.101:44998".into());
        for (rx, gap) in [(63, 20), (59, 85), (63, 19), (63, 128), (23, 65), (63, 20)] { m.add(rx, gap) }
        assert_eq!(m.row(), "2026-11-21 15:28:00,Modern Warfare 4,108.61.213.101:44998,0.1,2,128,1,4");
    }

    fn finals(secs: &[(u64, u64)]) -> Match {
        let mut m = Match::new("t".into(), "The Finals", "s".into());
        for _ in 0..20 { m.add(30, 34) }
        for &(rx, gap) in secs { m.add(rx, gap) }
        m
    }

    #[test]
    fn lost_vs_late() {
        // 15:57 OCE: 240 ms gaps, 6 packets never arrive -> loss
        let m = finals(&[(30, 34), (24, 245), (30, 34), (30, 34), (23, 67), (30, 34), (30, 34)]);
        assert_eq!((m.loss_events, m.lost), (2, 13));
        // 20:54 OCE: 143 ms gap but the full 30 still arrive -> late, not lost
        let m = finals(&[(31, 34), (30, 143), (32, 34), (30, 100), (29, 34), (31, 34)]);
        assert_eq!((m.loss_events, m.stalls), (0, 2));
        // COD end of match 23:22:31: normal, a dip, then the rate falls away -> not loss
        let mut m = Match::new("t".into(), "MW4", "s".into());
        for _ in 0..20 { m.add(63, 20) }
        for (rx, gap) in [(63, 18), (44, 64), (65, 67), (35, 17), (95, 23)] { m.add(rx, gap) }
        assert_eq!(m.loss_events, 0);
        // killcam rate drop after a burst: not loss
        let m = finals(&[(94, 34), (41, 65), (16, 65), (15, 34), (16, 34)]);
        assert_eq!(m.loss_events, 0);
    }

    #[test]
    fn prune_keeps_header_and_recent() {
        let t = "time,x\n2026-11-14 10:00:00,old\n2026-11-15 09:00:00,edge\n2026-11-21 16:00:00,new\n";
        assert_eq!(prune(t, "2026-11-15 09:00:00"), "time,x\n2026-11-15 09:00:00,edge\n2026-11-21 16:00:00,new\n");
        assert_eq!(prune("2026-11-01 10:00:00  log line\n", "2026-11-15 00:00:00"), ""); // headerless log
    }

    #[test]
    fn sessions_games_and_averages() {
        let m = |start: &str, game: &str, minutes: f64, fps: Option<f64>| Recent { start: start.into(), game: game.into(), minutes, stalls: 0, lost: 0, fps, play: false };
        let clock = |s: &str| s.parse::<f64>().ok();
        // 60 minutes' break, then 120 (still the same session), then 121.
        let list = [m("1000", "A", 10.0, Some(100.0)), m("920", "B", 20.0, None), m("790", "A", 10.0, Some(200.0)), m("659", "A", 10.0, Some(50.0))];
        assert_eq!(session(&list, clock).len(), 3);
        assert_eq!(session(&list[..1], clock).len(), 1);
        assert!(session(&[], clock).is_empty());
        assert_eq!(session(&[m("bad", "A", 1.0, None), m("1", "A", 1.0, None)], clock).len(), 1);
        let games = by_game(&list);
        assert_eq!(games.iter().map(|(g, l)| (*g, l.len())).collect::<Vec<_>>(), [("A", 3), ("B", 1)]);
        assert_eq!(average_fps(&list[..3]), Some(150.0));
        assert_eq!(average_fps([&m("1", "A", 30.0, Some(100.0)), &m("2", "A", 10.0, Some(200.0))]), Some(125.0));
        assert_eq!(average_fps(&list[1..2]), None);
    }

    #[test]
    fn recent_matches_newest_first() {
        let csv = format!("{},fps_avg\n2026-11-10 10:00:00,Old,1.1.1.1:1,9.0,1,60,0,0,100.0\n\
            2026-11-20 10:00:00,Finals,1.1.1.1:1,12.5,3,143,1,4,187.4\n2026-11-21 10:00:00,COD,1.1.1.1:1,8.0,0,0,0,0,\n2026-11-21 11:00:00,cut off", Match::HEADER);
        let r = recent(&csv, "2026-11-14 00:00:00");
        assert_eq!(r.iter().map(|m| m.game.as_str()).collect::<Vec<_>>(), ["COD", "Finals"]);
        assert_eq!((r[0].fps, r[1].fps, r[1].minutes, r[1].stalls, r[1].lost), (None, Some(187.4), 12.5, 3, 4));
        assert!(recent(&csv, "2026-11-22 00:00:00").is_empty() && recent("", "").is_empty());
    }

    #[test]
    fn play_rows_are_read_back_as_play_sessions() {
        let mut m = Match::play("2026-12-05 10:00:00".into(), "Elden Ring");
        for _ in 0..90 { m.add_play() }
        assert_eq!((m.server.as_str(), m.kind(), m.row().as_str()), (OFFLINE, "play", "2026-12-05 10:00:00,Elden Ring,offline,1.5,,,,"));
        let csv = format!("{}\n{},60.0,,play\n2026-12-05 11:00:00,COD,1.1.1.1:1,8.0,2,90,0,0,120.0,match\n2026-12-05 12:00:00,Old,1.1.1.1:1,8.0,0,0,0,0,99.0", Match::HEADER, m.row());
        let r = recent(&csv, "2026-12-01 00:00:00");
        assert_eq!(r.iter().map(|m| (m.game.as_str(), m.play, m.stalls)).collect::<Vec<_>>(), [("Old", false, 0), ("COD", false, 2), ("Elden Ring", true, 0)]);
        assert_eq!(r[2].fps, Some(60.0));
    }

    fn playing(pid: u32, choice: &str) -> Playing {
        Playing { pid, exe: format!("{pid}.exe"), game: choice.into(), steam_app: None, choice: choice.into() }
    }

    #[test]
    fn a_play_session_lasts_while_its_process_runs() {
        let mut t = PlayTracker::default();
        let chosen = |c: &str| c == "a" || c == "b";
        assert!(t.step(None, |_, _| true, chosen).is_empty()); // nothing in front
        assert_eq!(t.step(Some(playing(1, "a")), |_, _| true, chosen), [PlayChange::Started(playing(1, "a"))]);
        // Alt-tab to anything else, or back again: the same session.
        assert!(t.step(None, |_, _| true, chosen).is_empty());
        assert!(t.step(Some(playing(1, "a")), |_, _| true, chosen).is_empty());
        // Another chosen game comes to the front: one ends and the other starts.
        assert_eq!(t.step(Some(playing(2, "b")), |_, _| true, chosen), [PlayChange::Ended(playing(1, "a")), PlayChange::Started(playing(2, "b"))]);
        // The process closes, or a new one took its number.
        assert_eq!(t.step(None, |pid, exe| pid != 2 || exe != "2.exe", chosen), [PlayChange::Ended(playing(2, "b"))]);
        assert!(t.now.is_none());
    }

    #[test]
    fn opting_out_ends_the_session_and_does_not_start_another() {
        let mut t = PlayTracker::default();
        t.step(Some(playing(1, "a")), |_, _| true, |_| true);
        assert_eq!(t.step(Some(playing(1, "a")), |_, _| true, |c| c != "a"), [PlayChange::Ended(playing(1, "a"))]);
        assert!(t.step(Some(playing(1, "a")), |_, _| true, |c| c != "a").is_empty());
        // Unchosen games in front never start one.
        assert!(t.step(Some(playing(3, "c")), |_, _| true, |c| c == "a").is_empty() && t.now.is_none());
    }
}
