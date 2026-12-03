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
    pub health_samples: u64,
    pub healthy_samples: u64,
    probe_rx: u64,
    probe_lost: u64,
    hist: Vec<u32>,           // per-second rx counts seen, the most common = the server's tick rate
    prev: [Option<(u64, u64)>; 3], // (rx, gap) for the last three seconds
    skip: bool,
}

impl Match {
    pub fn new(start: String, game: &str, server: String) -> Self {
        Match { start, game: game.to_owned(), server, secs: 0, stalls: 0, worst_ms: 0, loss_events: 0, lost: 0,
                rx_packets: 0, ping_attempts: 0, ping_samples: 0, ping_sum_ms: 0,
                health_samples: 0, healthy_samples: 0, probe_rx: 0, probe_lost: 0,
                hist: vec![0; 256], prev: [None; 3], skip: false }
    }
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
    pub fn add_probe(&mut self, ping: Option<u32>) {
        self.ping_attempts += 1;
        let rx = self.rx_packets - self.probe_rx;
        let lost = self.lost - self.probe_lost;
        self.probe_rx = self.rx_packets;
        self.probe_lost = self.lost;
        if let Some(ms) = ping {
            self.ping_samples += 1;
            self.ping_sum_ms += ms as u64;
            if rx > 0 {
                self.health_samples += 1;
                if ms <= 100 && lost as f64 * 100.0 <= (rx + lost) as f64 {
                    self.healthy_samples += 1;
                }
            }
        }
    }

    pub const HEADER: &'static str = "start,game,server,minutes,stalls,worst_stall_ms,loss_events,lost_packets";
    pub fn row(&self) -> String {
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

/// One line per game from matches.csv rows at or after `cutoff`.
pub fn summary(matches_csv: &str, cutoff: &str) -> String {
    let mut games: Vec<(String, u64, f64, u64, u64, u64)> = Vec::new(); // game, matches, minutes, stalls, worst, loss events
    for line in prune(matches_csv, cutoff).lines().filter(|l| l.as_bytes()[0].is_ascii_digit()) {
        let f: Vec<&str> = line.split(',').collect();
        if f.len() < 6 { continue }
        let (mins, stalls, worst) = (f[3].parse().unwrap_or(0.0), f[4].parse().unwrap_or(0), f[5].parse().unwrap_or(0));
        let losses: u64 = f.get(6).and_then(|x| x.parse().ok()).unwrap_or(0);
        match games.iter_mut().find(|g| g.0 == f[1]) {
            Some(g) => { g.1 += 1; g.2 += mins; g.3 += stalls; g.4 = g.4.max(worst); g.5 += losses }
            None => games.push((f[1].to_string(), 1, mins, stalls, worst, losses)),
        }
    }
    if games.is_empty() { return "No matches in the last 7 days".into() }
    games.iter().map(|(g, n, mins, stalls, _worst, losses)| {
        let hr = |x: u64| if *mins > 0.0 { x as f64 * 60.0 / mins } else { 0.0 };
        format!("{g}: {n} matches · {:.0} lag spikes/h · {:.0} losses/h", hr(*stalls), hr(*losses))
    }).collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn health_uses_both_limits_and_excludes_blocked_ping() {
        let mut m = Match::new("now".into(), "Test", "1.1.1.1:1".into());
        m.rx_packets = 990;
        m.lost = 10; // exactly 1% is healthy
        m.add_probe(Some(100));
        assert_eq!((m.health_samples, m.healthy_samples), (1, 1));
        m.rx_packets += 990;
        m.lost += 11;
        m.add_probe(Some(20)); // loss alone fails
        m.rx_packets += 1000;
        m.add_probe(Some(101)); // ping alone fails
        m.rx_packets += 1000;
        m.add_probe(None); // ICMP failure contributes no unhealthy interval
        assert_eq!((m.health_samples, m.healthy_samples), (3, 1));
        assert_eq!((m.ping_attempts, m.ping_samples, m.ping_sum_ms), (4, 3, 221));
        m.rx_packets += 1000;
        m.add_probe(Some(0)); // a measured zero is valid
        assert_eq!((m.health_samples, m.healthy_samples), (4, 2));
    }

    #[test]
    fn blocked_intervals_do_not_leak_loss_into_next_sample() {
        let mut m = Match::new("now".into(), "Test", "1.1.1.1:1".into());
        m.rx_packets = 100;
        m.lost = 50;
        m.add_probe(None);
        m.rx_packets += 1000;
        m.add_probe(Some(30));
        assert_eq!((m.health_samples, m.healthy_samples), (1, 1));
        m.add_probe(Some(30)); // no new game packets: cannot evaluate loss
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
    fn summary_per_game() {
        let csv = format!("{}\n\
            2026-11-10 10:00:00,Modern Warfare 4,a,30.0,99,500\n\
            2026-11-20 10:00:00,Modern Warfare 4,a,30.0,4,128\n\
            2026-11-21 10:00:00,Modern Warfare 4,b,30.0,2,85\n\
            2026-11-21 11:00:00,The Finals,c,20.0,0,0,10,60\n", Match::HEADER);
        assert_eq!(summary(&csv, "2026-11-14 16:00:00"),
            "Modern Warfare 4: 2 matches · 6 lag spikes/h · 0 losses/h\nThe Finals: 1 matches · 0 lag spikes/h · 30 losses/h");
        assert_eq!(summary(&csv, "2026-11-22 00:00:00"), "No matches in the last 7 days");
    }
}
