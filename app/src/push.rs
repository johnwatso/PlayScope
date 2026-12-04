// Optional live push to InfluxDB 2 (line protocol over plain HTTP, LAN only). Off unless push.ini exists:
//   C:\ProgramData\Hopwatch\push.ini
//     url=http://192.168.1.10:8086
//     org=home
//     bucket=hopwatch
//     token=<write-only token>
//     pc=<name shown in the dashboard; the Windows computer name if empty>
// Re-read before every send, so edits apply without restarting. If the server can't be reached, rows wait
// in push-queue.lp and go out later (Influx overwrites identical points, so a resend never duplicates).
// The CSV files stay the record of truth; this never blocks the sampler.
// Pure logic tests run on any OS: rustc --edition 2021 --test src/push.rs -o /tmp/push && /tmp/push
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const QUEUE_CAP: u64 = 50 << 20; // 50 MB of queued rows (days of play) before new ones are dropped
const BATCH: usize = 5000;

#[derive(Clone, Debug, PartialEq)]
pub struct Config { pub host: String, pub port: u16, pub org: String, pub bucket: String, pub token: String, pub pc: String }

pub fn parse_config(text: &str) -> Option<Config> {
    let get = |k: &str| text.lines().filter_map(|l| l.split_once('=')).find(|(a, _)| a.trim() == k).map(|(_, v)| v.trim().to_string());
    if get("enabled").is_some_and(|v| v == "false" || v == "0") { return None }
    let url = get("url")?;
    let hp = url.strip_prefix("http://")?.trim_end_matches('/');
    let (host, port) = match hp.rsplit_once(':') { Some((h, p)) => (h.to_string(), p.parse().ok()?), None => (hp.to_string(), 80) };
    let token = get("token").filter(|t| !t.is_empty())?;
    Some(Config { host, port, org: get("org")?, bucket: get("bucket")?, token,
        pc: get("pc").filter(|p| !p.is_empty()).unwrap_or_else(computer_name) })
}

/// What this PC is called in the dashboard unless the user picks a name.
pub fn computer_name() -> String { std::env::var("COMPUTERNAME").unwrap_or_default().trim().to_string() }

// ---------- line protocol ----------

fn esc_tag(s: &str) -> String { s.replace('\\', "\\\\").replace(',', "\\,").replace('=', "\\=").replace(' ', "\\ ") }
fn esc_str(s: &str) -> String { s.replace('\\', "\\\\").replace('"', "\\\"") }

/// Adds the pc tag to a finished line, so several PCs can share a bucket without overwriting each other.
/// Done here, once, because every upload passes through and measurement names never contain a comma or space.
fn with_pc(line: &str, pc: &str) -> String {
    let at = line.find([',', ' ']).unwrap_or(line.len());
    if pc.is_empty() { line.to_string() } else { format!("{},pc={}{}", &line[..at], esc_tag(pc), &line[at..]) }
}

pub enum F<'a> { I(i64), N(f64), S(&'a str) }

/// measurement,tag=v,... field=v,... unix_seconds. Empty tags and missing values are left out.
pub fn line(measurement: &str, tags: &[(&str, &str)], fields: &[(&str, Option<F>)], ts: i64) -> Option<String> {
    let mut l = esc_tag(measurement);
    for (k, v) in tags.iter().filter(|t| !t.1.is_empty()) { l += &format!(",{}={}", esc_tag(k), esc_tag(v)) }
    let fs: Vec<String> = fields.iter().filter_map(|(k, v)| Some(format!("{}={}", esc_tag(k), match v.as_ref()? {
        F::I(i) => format!("{i}i"),
        F::N(n) if n.is_finite() => format!("{n:.2}"),
        F::N(_) => return None,
        F::S(s) => format!("\"{}\"", esc_str(s)),
    }))).collect();
    if fs.is_empty() { return None }
    Some(format!("{l} {} {ts}", fs.join(",")))
}

// ---------- sending ----------

fn post(c: &Config, body: &str) -> Result<(), (bool, String)> { // Err((retry later?, why))
    let addr = (c.host.as_str(), c.port).to_socket_addrs().map_err(|e| (true, e.to_string()))?
        .next().ok_or((true, "no address".to_string()))?;
    let mut s = TcpStream::connect_timeout(&addr, Duration::from_secs(3)).map_err(|e| (true, e.to_string()))?;
    let _ = s.set_read_timeout(Some(Duration::from_secs(10)));
    let _ = s.set_write_timeout(Some(Duration::from_secs(10)));
    let q = |v: &str| v.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect::<String>();
    let req = format!("POST /api/v2/write?org={}&bucket={}&precision=s HTTP/1.1\r\nHost: {}:{}\r\nAuthorization: Token {}\r\n\
        Content-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        q(&c.org), q(&c.bucket), c.host, c.port, c.token, body.len());
    s.write_all(req.as_bytes()).and_then(|_| s.write_all(body.as_bytes())).map_err(|e| (true, e.to_string()))?;
    let mut resp = String::new();
    let _ = s.take(4096).read_to_string(&mut resp);
    let code: u16 = resp.split(' ').nth(1).and_then(|c| c.parse().ok()).unwrap_or(0);
    match code {
        200..=299 => Ok(()),
        // 400 = bad rows, 401/403 = wrong token, 404 = no such bucket: resending won't help, so drop them.
        400..=499 if code != 408 && code != 429 => Err((false, format!("HTTP {code}: {}", resp.lines().last().unwrap_or("")))),
        _ => Err((true, if code == 0 { "no response".into() } else { format!("HTTP {code}") })),
    }
}

/// Tests the same write endpoint used for uploads with a separate diagnostic point.
pub fn test_connection(config: &Config) -> Result<(), String> {
    let ts = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs();
    post(config, &format!("playscope_connection_check value=1i {ts}")).map_err(|(_, error)| {
        if error.starts_with("HTTP 401") || error.starts_with("HTTP 403") {
            "Authorization failed. Check your write-only token and bucket permissions.".into()
        } else if error.starts_with("HTTP 404") {
            "Server or bucket not found. Check the InfluxDB URL, organization, and bucket.".into()
        } else {
            format!("Can't reach {}:{} ({error}). Check that the server is on and its firewall allows port {}.", config.host, config.port, config.port)
        }
    })
}

/// What the window shows, e.g. "Live push: on" / "Live push: 1,234 rows queued (server unreachable)".
#[derive(Clone, Default, PartialEq)]
pub struct State { pub enabled: bool, pub queued: u64, pub error: String }

impl State {
    /// The server answered, but said no: a wrong token, organization or bucket.
    pub fn refused(&self) -> bool { ["HTTP 4", "Authorization failed", "Server or bucket"].iter().any(|e| self.error.starts_with(e)) }
}

pub struct Pusher { tx: Sender<String>, pub state: Arc<Mutex<State>> }

impl Pusher {
    pub fn start(data: PathBuf, log: fn(&str)) -> Pusher {
        let (tx, rx) = channel();
        let state: Arc<Mutex<State>> = Default::default();
        let st = state.clone();
        std::thread::spawn(move || run(rx, &data, &st, log));
        Pusher { tx, state }
    }
    pub fn send(&self, line: Option<String>) { if let Some(l) = line { let _ = self.tx.send(l); } }
}

fn queue_len(p: &Path) -> u64 { std::fs::read_to_string(p).map(|t| t.lines().count() as u64).unwrap_or(0) }

fn run(rx: Receiver<String>, data: &Path, state: &Mutex<State>, log: fn(&str)) {
    let (ini, queue) = (data.join("push.ini"), data.join("push-queue.lp"));
    let mut pending: Vec<String> = Vec::new();
    let mut last_err = String::new();
    let mut next_try = Instant::now();
    let mut seen: Option<Config> = None;
    let mut works = false; // these settings have reached the server since the last failure
    let mut last_flush = Instant::now();
    loop {
        // Rows arrive every second during a match, so flush on a 2 s clock, not on a quiet gap.
        let wait = Duration::from_secs(2).saturating_sub(last_flush.elapsed());
        match rx.recv_timeout(wait) {
            Ok(l) => { pending.push(l); if pending.len() < BATCH && last_flush.elapsed() < Duration::from_secs(2) { continue } }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        last_flush = Instant::now();
        let cfg = std::fs::read_to_string(&ini).ok().and_then(|t| parse_config(&t));
        let Some(cfg) = cfg else {
            pending.clear(); // push is off: nothing to keep
            *state.lock().unwrap() = State::default();
            seen = None;
            continue;
        };
        if seen.as_ref() != Some(&cfg) {
            seen = Some(cfg.clone());
            works = false;
            next_try = Instant::now();
        }
        // Tag before sending or parking on disk. Rows already in the queue were tagged when they were parked.
        for l in &mut pending { *l = with_pc(l, &cfg.pc) }
        let mut err = String::new();
        // Older queued rows first, while the server answers; back off 30 s after a failure.
        if Instant::now() >= next_try {
            if let Ok(old) = std::fs::read_to_string(&queue) {
                let lines: Vec<&str> = old.lines().collect();
                let mut sent = 0;
                for chunk in lines.chunks(BATCH) {
                    match post(&cfg, &chunk.join("\n")) {
                        Ok(()) | Err((false, _)) => sent += chunk.len(),
                        Err((true, e)) => { err = e; break }
                    }
                }
                if sent == lines.len() { let _ = std::fs::remove_file(&queue); }
                else if sent > 0 { let _ = std::fs::write(&queue, lines[sent..].join("\n") + "\n"); }
            }
            if err.is_empty() && !pending.is_empty() {
                match post(&cfg, &pending.join("\n")) {
                    Ok(()) => pending.clear(),
                    Err((false, e)) => { err = e; pending.clear() }
                    Err((true, e)) => err = e,
                }
            }
            // Without this, a wrong token or blocked port would look fine until the first match.
            if err.is_empty() && !works { err = test_connection(&cfg).err().unwrap_or_default() }
            works = err.is_empty();
            if !works { next_try = Instant::now() + Duration::from_secs(30) }
        } else {
            err = last_err.clone(); // still backing off: nothing new to report
        }
        if !pending.is_empty() { // couldn't send now: park on disk
            let size = std::fs::metadata(&queue).map(|m| m.len()).unwrap_or(0);
            if size < QUEUE_CAP {
                if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&queue) {
                    let _ = f.write_all((pending.join("\n") + "\n").as_bytes());
                }
            }
            pending.clear();
        }
        if err != last_err {
            log(&if err.is_empty() { "Live push: sending again".to_string() } else { format!("Live push failed: {err}") });
            last_err = err.clone();
        }
        *state.lock().unwrap() = State { enabled: true, queued: queue_len(&queue), error: err };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config() {
        let c = parse_config("url=http://192.168.1.10:8086/\norg=home\nbucket=hopwatch\ntoken=abc==\n").unwrap();
        assert_eq!((c.host.as_str(), c.port, c.token.as_str()), ("192.168.1.10", 8086, "abc=="));
        assert!(parse_config("url=http://x:1\norg=a\nbucket=b\ntoken=t\nenabled=false").is_none());
        assert!(parse_config("url=https://x:1\norg=a\nbucket=b\ntoken=t").is_none()); // https not supported
        assert!(parse_config("org=a").is_none());
    }

    #[test]
    fn pc_name_comes_from_settings_and_is_tagged_once_per_line() {
        let base = "url=http://x:1\norg=a\nbucket=b\ntoken=t\n";
        assert_eq!(parse_config(&format!("{base}pc=Living room\n")).unwrap().pc, "Living room");
        assert_eq!(parse_config(&format!("{base}pc=\n")).unwrap().pc, computer_name());
        assert_eq!(with_pc("hopwatch_match,game=The\\ Finals fps=1 5", "Living room"), "hopwatch_match,pc=Living\\ room,game=The\\ Finals fps=1 5");
        assert_eq!(with_pc("hopwatch_match fps=1 5", "A,b=c"), "hopwatch_match,pc=A\\,b\\=c fps=1 5");
        assert_eq!(with_pc("hopwatch_match fps=1 5", ""), "hopwatch_match fps=1 5");
    }

    #[test]
    fn line_protocol() {
        let l = line("hopwatch_match", &[("game", "Modern Warfare 4"), ("region", "")],
            &[("fps", Some(F::N(241.456))), ("stalls", Some(F::I(3))), ("gpu", Some(F::S("RX \"9070\""))), ("x", None)], 1764300000);
        assert_eq!(l.unwrap(), r#"hopwatch_match,game=Modern\ Warfare\ 4 fps=241.46,stalls=3i,gpu="RX \"9070\"" 1764300000"#);
        assert!(line("m", &[], &[("x", None), ("y", Some(F::N(f64::NAN)))], 1).is_none());
    }
}
