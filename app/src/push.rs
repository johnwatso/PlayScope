// Optional live push to InfluxDB 2 (line protocol over HTTPS, or HTTP on this PC). Off unless push.ini exists:
//   C:\ProgramData\Hopwatch\push.ini
//     url=https://playscope.example.com/api/ingest
//     org=home
//     bucket=hopwatch
//     token_dpapi=<DPAPI-protected write-only token>
//     pc=<name shown in the dashboard; the Windows computer name if empty>
// Re-read before every send, so edits apply without restarting. If the server can't be reached, rows wait
// in push-queue.lp and go out later (Influx overwrites identical points, so a resend never duplicates).
// Rows go out every 2 s while someone watches this PC on the dashboard, and every 15 s otherwise (see agent.rs).
// Rows are written to the queue before each upload, and waiting rows are parked there on quit, so the longer gap
// never loses a second.
// The CSV files stay the record of truth; this never blocks the sampler.
// Pure logic tests run on any OS: rustc --edition 2021 --test src/push.rs -o /tmp/push && /tmp/push
use std::io::{Read, Write};
use std::net::{IpAddr, TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const QUEUE_CAP: u64 = 50 << 20; // 50 MB of queued rows (days of play) before new ones are dropped
const BATCH: usize = 5000;

/// Seconds between uploads, set by the dashboard's heartbeat. 2 until it says otherwise.
static UPLOAD_SECS: AtomicU64 = AtomicU64::new(2);
pub fn set_upload_every(secs: u64) { UPLOAD_SECS.store(clamp_secs(secs), Ordering::Relaxed) }
fn clamp_secs(secs: u64) -> u64 { secs.clamp(2, 15) }
fn upload_every() -> Duration { Duration::from_secs(UPLOAD_SECS.load(Ordering::Relaxed)) }

/// Time to send what has piled up: the interval has passed, or there is a full batch.
fn due(since_last: Duration, every: Duration, pending: usize) -> bool { pending >= BATCH || since_last >= every }

/// How long to wait before looking again. At most 1 s, so a change from 15 s to 2 s applies at once.
fn wait_for(since_last: Duration, every: Duration) -> Duration { every.saturating_sub(since_last).min(Duration::from_secs(1)) }

#[derive(Clone, Debug, PartialEq)]
pub struct Config { pub secure: bool, pub host: String, pub port: u16, pub path: String, pub org: String, pub bucket: String, pub token: String, pub pc: String }

impl Config {
    /// Plain HTTP to another computer, which versions before 0.17 set up. Nothing is ever sent there: rows wait in its
    /// queue until an address that works replaces it.
    pub fn remote_http(&self) -> bool { !self.secure && !is_loopback_host(&self.host) }

    /// Only the scoped upload endpoint can receive its token for recording lookups.
    /// A dashboard link may point at a different host, and direct database keys stay private.
    pub fn recording_origin(&self) -> Option<String> {
        if self.path != "/api/ingest" || self.remote_http() { return None }
        let scheme = if self.secure { "https" } else { "http" };
        Some(format!("{scheme}://{}:{}", self.host, self.port))
    }
}

#[test]
fn recording_credentials_are_bound_to_the_upload_origin() {
    let cfg = parse_config("url=https://example.org/api/ingest\ntoken=test").unwrap();
    assert_eq!(cfg.recording_origin().as_deref(), Some("https://example.org:443"));
    assert_eq!(Config { path: String::new(), ..cfg.clone() }.recording_origin(), None);
    assert_eq!(Config { secure: false, ..cfg }.recording_origin(), None);
}

pub const REMOTE_HTTP_ERROR: &str = "Use HTTPS for uploads to another computer. HTTP is only allowed for loopback addresses.";
/// The same, for an address saved before that rule: what happens to the recordings, and what to do.
pub const HELD_ERROR: &str = "The saved address uses HTTP, which PlayScope no longer sends to another computer. Recordings wait on this PC. Save your dashboard's HTTPS address to send them.";

/// A name or literal address that can only be used for an HTTP connection back to this PC.
pub fn is_loopback_host(host: &str) -> bool {
    host.eq_ignore_ascii_case("localhost") || host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

fn setting(text: &str, key: &str) -> Option<String> {
    text.lines()
        .filter_map(|line| line.split_once('='))
        .find(|(name, _)| name.trim() == key)
        .map(|(_, value)| value.trim().to_string())
}

/// The protected token is tied to its destination, so changing the visible endpoint invalidates it.
fn credential_scope(text: &str) -> Vec<u8> {
    format!(
        "PlayScope push credentials v1\n{}\n{}\n{}",
        setting(text, "url").unwrap_or_default(),
        setting(text, "org").unwrap_or_default(),
        setting(text, "bucket").unwrap_or_default()
    )
    .into_bytes()
}

pub(crate) fn stored_token(text: &str) -> Option<String> {
    if let Some(encoded) = setting(text, "token_dpapi") {
        let protected = decode_hex(&encoded)?;
        let clear = dpapi::unprotect(&protected, &credential_scope(text)).ok()?;
        return String::from_utf8(clear).ok().filter(|token| !token.is_empty());
    }
    // Read old files only so startup can immediately replace them with DPAPI-protected storage.
    setting(text, "token").filter(|token| !token.is_empty())
}

/// Replaces a legacy plaintext token while retaining the rest of the settings file.
pub(crate) fn protect_legacy_token(text: &str) -> Result<Option<String>, String> {
    if setting(text, "token_dpapi").is_some() {
        return Ok(None);
    }
    let Some(token) = setting(text, "token").filter(|token| !token.is_empty()) else {
        return Ok(None);
    };
    let protected = dpapi::protect(token.as_bytes(), &credential_scope(text))?;
    let encoded = encode_hex(&protected);
    let mut replaced = false;
    let mut lines = Vec::new();
    for line in text.lines() {
        if line.split_once('=').is_some_and(|(key, _)| key.trim() == "token") {
            if !replaced {
                lines.push(format!("token_dpapi={encoded}"));
                replaced = true;
            }
        } else {
            lines.push(line.to_string());
        }
    }
    Ok(Some(lines.join("\r\n") + "\r\n"))
}

fn encode_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn decode_hex(text: &str) -> Option<Vec<u8>> {
    let bytes = text.as_bytes();
    if bytes.len() % 2 != 0 {
        return None;
    }
    let nibble = |byte| match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    };
    bytes
        .chunks_exact(2)
        .map(|pair| Some(nibble(pair[0])? << 4 | nibble(pair[1])?))
        .collect()
}

#[cfg(windows)]
mod dpapi {
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };

    fn blob(bytes: &[u8]) -> CRYPT_INTEGER_BLOB {
        CRYPT_INTEGER_BLOB {
            cbData: bytes.len() as u32,
            pbData: bytes.as_ptr() as *mut u8,
        }
    }

    fn output(result: i32, blob: CRYPT_INTEGER_BLOB, action: &str) -> Result<Vec<u8>, String> {
        if result == 0 {
            return Err(format!(
                "Could not {action} the upload token: {}",
                std::io::Error::last_os_error()
            ));
        }
        let bytes = unsafe { std::slice::from_raw_parts(blob.pbData, blob.cbData as usize) }.to_vec();
        unsafe { LocalFree(blob.pbData.cast()) };
        Ok(bytes)
    }

    pub fn protect(clear: &[u8], entropy: &[u8]) -> Result<Vec<u8>, String> {
        let input = blob(clear);
        let entropy = blob(entropy);
        let entropy_pointer = if entropy.cbData == 0 {
            std::ptr::null()
        } else {
            &entropy
        };
        let mut protected = unsafe { std::mem::zeroed() };
        let result = unsafe {
            CryptProtectData(
                &input,
                std::ptr::null(),
                entropy_pointer,
                std::ptr::null(),
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut protected,
            )
        };
        output(result, protected, "protect")
    }

    pub fn unprotect(protected: &[u8], entropy: &[u8]) -> Result<Vec<u8>, String> {
        let input = blob(protected);
        let entropy = blob(entropy);
        let entropy_pointer = if entropy.cbData == 0 {
            std::ptr::null()
        } else {
            &entropy
        };
        let mut clear = unsafe { std::mem::zeroed() };
        let result = unsafe {
            CryptUnprotectData(
                &input,
                std::ptr::null_mut(),
                entropy_pointer,
                std::ptr::null(),
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut clear,
            )
        };
        output(result, clear, "read")
    }
}

// The executable is Windows-only. This deterministic substitute keeps the pure source tests portable.
#[cfg(not(windows))]
mod dpapi {
    pub fn protect(clear: &[u8], entropy: &[u8]) -> Result<Vec<u8>, String> {
        let mut protected = (entropy.len() as u32).to_le_bytes().to_vec();
        protected.extend_from_slice(entropy);
        protected.extend_from_slice(clear);
        Ok(protected)
    }

    pub fn unprotect(protected: &[u8], entropy: &[u8]) -> Result<Vec<u8>, String> {
        let length = protected
            .get(..4)
            .and_then(|bytes| <[u8; 4]>::try_from(bytes).ok())
            .map(u32::from_le_bytes)
            .ok_or_else(|| "invalid protected token".to_string())? as usize;
        let end = 4usize
            .checked_add(length)
            .ok_or_else(|| "invalid protected token".to_string())?;
        let saved_entropy = protected
            .get(4..end)
            .ok_or_else(|| "invalid protected token".to_string())?;
        if saved_entropy != entropy {
            return Err("protected token belongs to another destination".into());
        }
        Ok(protected[end..].to_vec())
    }
}

pub fn parse_config(text: &str) -> Option<Config> { parse_destination(text).filter(|c| !c.remote_http()) }

/// Also accepts plain HTTP to another computer, which can only hold rows. See Config::remote_http.
pub fn parse_destination(text: &str) -> Option<Config> {
    let get = |key: &str| setting(text, key);
    if get("enabled").is_some_and(|v| v == "false" || v == "0") { return None }
    let url = get("url")?;
    let (secure, rest) = if let Some(r) = url.strip_prefix("https://") { (true, r) }
        else if let Some(r) = url.strip_prefix("http://") { (false, r) }
        else { return None };
    let (hp, raw_path) = match rest.find('/') { Some(i) => (&rest[..i], &rest[i..]), None => (rest, "") };
    let path = raw_path.trim_end_matches('/').to_string();
    let default_port = if secure { 443 } else { 80 };
    let (host, port) = match hp.rsplit_once(':') { Some((h, p)) => (h.to_string(), p.parse().ok().filter(|p| *p > 0)?), None => (hp.to_string(), default_port) };
    if host.is_empty() || !host.bytes().all(|b| b.is_ascii_alphanumeric() || b".-".contains(&b)) { return None }
    let token = stored_token(text)?;
    let org = get("org").unwrap_or_default();
    let bucket = get("bucket").unwrap_or_default();
    // Direct InfluxDB URLs (no path) require org and bucket; proxied /api/ingest URLs don't need them.
    if path.is_empty() && (org.is_empty() || bucket.is_empty()) { return None }
    Some(Config { secure, host, port, path, org, bucket, token,
        pc: get("pc").filter(|p| !p.is_empty()).unwrap_or_else(computer_name) })
}

/// Configuration read from disk must have passed DPAPI; plaintext is accepted only for migration and form validation.
/// Its rows may only be queued if it is remote_http.
pub fn parse_saved_config(text: &str) -> Option<Config> {
    setting(text, "token_dpapi")?;
    parse_destination(text)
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

fn write_target(c: &Config) -> String {
    let q = |v: &str| v.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect::<String>();
    if c.path.is_empty() {
        format!("/api/v2/write?org={}&bucket={}&precision=s", q(&c.org), q(&c.bucket))
    } else {
        format!("{}?precision=s", c.path)
    }
}

#[derive(Debug, PartialEq)]
enum Failure { Retry, Settings, Split }

type Upload = Result<(), (Failure, String)>;

fn classify_status(code: u16, detail: &str) -> Upload {
    let kind = match code {
        200..=299 => return Ok(()),
        400 | 413 | 422 => Failure::Split,
        401 | 403 | 404 => Failure::Settings,
        _ => Failure::Retry,
    };
    Err((kind, if code == 0 { "no response".into() } else { format!("HTTP {code}: {detail}") }))
}

fn post(c: &Config, body: &str) -> Upload {
    let target = write_target(c);
    if c.secure {
        #[cfg(all(windows, not(test)))]
        {
            let url = format!("https://{}:{}{target}", c.host, c.port);
            let headers = format!("Authorization: Token {}\r\nContent-Type: text/plain; charset=utf-8\r\n", c.token);
            let resp = crate::winhttp::post(&url, &headers, body.as_bytes(), Duration::from_secs(10))
                .ok_or((Failure::Retry, "no response".to_string()))?;
            let text = String::from_utf8_lossy(&resp.body);
            return classify_status(resp.status, text.lines().last().unwrap_or(""));
        }
        #[cfg(not(all(windows, not(test))))]
        return Err((Failure::Retry, "HTTPS upload requires Windows WinHTTP".to_string()));
    }
    if c.remote_http() { return Err((Failure::Settings, REMOTE_HTTP_ERROR.into())) }
    let addr = (c.host.as_str(), c.port).to_socket_addrs().map_err(|e| (Failure::Retry, e.to_string()))?
        .find(|addr| addr.ip().is_loopback()).ok_or((Failure::Settings, REMOTE_HTTP_ERROR.into()))?;
    let mut s = TcpStream::connect_timeout(&addr, Duration::from_secs(3)).map_err(|e| (Failure::Retry, e.to_string()))?;
    let _ = s.set_read_timeout(Some(Duration::from_secs(10)));
    let _ = s.set_write_timeout(Some(Duration::from_secs(10)));
    let req = format!("POST {target} HTTP/1.1\r\nHost: {}:{}\r\nAuthorization: Token {}\r\n\
        Content-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        c.host, c.port, c.token, body.len());
    s.write_all(req.as_bytes()).and_then(|_| s.write_all(body.as_bytes())).map_err(|e| (Failure::Retry, e.to_string()))?;
    let mut resp = String::new();
    let _ = s.take(4096).read_to_string(&mut resp);
    let code: u16 = resp.split(' ').nth(1).and_then(|c| c.parse().ok()).unwrap_or(0);
    classify_status(code, resp.lines().last().unwrap_or(""))
}

/// Tests the same write endpoint used for uploads with a separate diagnostic point.
pub fn test_connection(config: &Config) -> Result<(), String> {
    if config.remote_http() { return Err(REMOTE_HTTP_ERROR.into()) }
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
pub struct State { pub enabled: bool, pub queued: u64, pub last_upload: Option<u64>, pub nearly_full: bool, pub error: String }

impl State {
    /// The server answered, but said no: a wrong token, organization or bucket.
    pub fn refused(&self) -> bool { ["HTTP 4", "Authorization failed", "Server or bucket"].iter().any(|e| self.error.starts_with(e)) }
    /// Rows are waiting for an HTTPS address to replace the saved one.
    pub fn held(&self) -> bool { self.error.starts_with(HELD_ERROR) }
}

/// Rows waiting for the next upload, and the lock every change to the queue on disk takes. Shared with park(),
/// so quitting never waits for an upload that is stuck on the network.
#[derive(Default)]
struct Shared { rows: Mutex<Vec<String>>, queue: Mutex<()> }

pub struct Pusher { shared: Arc<Shared>, data: PathBuf, pub state: Arc<Mutex<State>> }

impl Pusher {
    pub fn start(data: PathBuf, log: fn(&str)) -> Pusher {
        let state: Arc<Mutex<State>> = Default::default();
        let shared: Arc<Shared> = Default::default();
        let (st, sh, d) = (state.clone(), shared.clone(), data.clone());
        std::thread::spawn(move || run(&sh, &d, &st, log));
        Pusher { shared, data, state }
    }
    pub fn send(&self, line: Option<String>) { if let Some(l) = line { self.shared.rows.lock().unwrap().push(l) } }
    /// For imports with their own checkpoint, acknowledge only a row saved to the destination's disk queue.
    pub fn persist(&self, cfg: &Config, row: String) -> std::io::Result<()> {
        let queue = queue_path(&self.shared, &self.data, cfg)?;
        let _lock = self.shared.queue.lock().unwrap();
        append_rows(&queue, &cfg.pc, &[row])
    }
    /// Before quitting: rows still waiting for the next upload go to the queue on disk and are sent next time.
    pub fn park(&self) {
        match std::fs::read_to_string(self.data.join("push.ini")).ok().and_then(|t| parse_saved_config(&t)) {
            Some(cfg) => {
                if let Ok(queue) = queue_path(&self.shared, &self.data, &cfg) {
                    let _ = park_rows(&self.shared, &queue, &cfg.pc);
                }
            }
            None => self.shared.rows.lock().unwrap().clear(), // push is off: nothing to keep
        }
    }
}

/// What a queue's marker says it is for. The token is deliberately excluded so rotating it resumes the same queue.
fn queue_target(cfg: &Config) -> String {
    format!("{}://{}:{}{}", if cfg.secure { "https" } else { "http" }, cfg.host.to_ascii_lowercase(), cfg.port, write_target(cfg))
}

fn queue_file(data: &Path, index: usize) -> PathBuf {
    data.join(if index == 0 { "push-queue.lp".into() } else { format!("push-queue-{index}.lp") })
}

/// Never send a backlog to a different server, except one held for its replacement (see adopt_held).
/// Adopt pre-upgrade queues for the first configured destination.
fn queue_path(shared: &Shared, data: &Path, cfg: &Config) -> std::io::Result<PathBuf> {
    let _lock = shared.queue.lock().unwrap();
    let target = queue_target(cfg);
    for index in 0.. {
        let queue = queue_file(data, index);
        let marker = queue.with_extension("target");
        match std::fs::read_to_string(&marker) {
            Ok(saved) if saved == target => return Ok(queue),
            Ok(_) => continue,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                std::fs::write(&marker, &target)?;
                return Ok(queue)
            }
            Err(e) => return Err(e),
        }
    }
    unreachable!()
}

/// Remembers which address rows are held for, so that only its queue moves to the address that replaces it.
fn note_held(data: &Path, cfg: &Config) -> std::io::Result<()> {
    let (note, target) = (data.join("push-held.txt"), queue_target(cfg));
    if std::fs::read_to_string(&note).is_ok_and(|saved| saved == target) { return Ok(()) }
    std::fs::write(note, target)
}

/// Moves the rows held for a plain HTTP address to the queue of the one that replaced it, once that one has accepted
/// a test. Queues for any other server stay where they are. The note stays too: an import that began under the old
/// address may still add a row to its queue, which then moves the next time this address connects.
fn adopt_held(shared: &Shared, data: &Path, queue: &Path) -> std::io::Result<()> {
    let missing = |e: std::io::Error| if e.kind() == std::io::ErrorKind::NotFound { Ok(String::new()) } else { Err(e) };
    let target = std::fs::read_to_string(data.join("push-held.txt")).or_else(missing)?;
    if target.is_empty() { return Ok(()) }
    let _lock = shared.queue.lock().unwrap();
    for index in 0.. {
        let held = queue_file(data, index);
        match std::fs::read_to_string(held.with_extension("target")) {
            Ok(marker) if marker == target && held != queue => {
                let rows = std::fs::read_to_string(&held).or_else(missing)?;
                if rows.is_empty() { break }
                append_text(queue, &rows)?;
                return std::fs::remove_file(&held) // stopping before this sends the rows twice, which changes nothing
            }
            Ok(_) => continue,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => break,
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

fn queue_len(p: &Path) -> u64 { std::fs::read_to_string(p).map(|t| t.lines().count() as u64).unwrap_or(0) }

/// Called with the queue lock held.
fn append_rows(queue: &Path, pc: &str, rows: &[String]) -> std::io::Result<()> {
    if std::fs::metadata(queue).is_ok_and(|m| m.len() >= QUEUE_CAP) {
        return Err(std::io::Error::other("Upload queue full. New rows will be dropped."))
    }
    append_text(queue, &(rows.iter().map(|l| with_pc(l, pc)).collect::<Vec<_>>().join("\n") + "\n"))
}

/// Called with the queue lock held.
fn append_text(queue: &Path, text: &str) -> std::io::Result<()> {
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(queue)?;
    let size = f.metadata()?.len();
    if let Err(e) = f.write_all(text.as_bytes()) {
        f.set_len(size)?; // don't leave a partial line in front of the retry
        return Err(e)
    }
    Ok(())
}

/// Moves the waiting rows, tagged with the PC, to the end of the queue on disk, unless it is full.
/// Under the queue lock from taking to writing, so park() can't return while the uploader holds rows not yet written.
fn park_rows(shared: &Shared, queue: &Path, pc: &str) -> std::io::Result<()> {
    let _lock = shared.queue.lock().unwrap();
    let mut rows = std::mem::take(&mut *shared.rows.lock().unwrap());
    if rows.is_empty() { return Ok(()) }
    if let Err(e) = append_rows(queue, pc, &rows) {
        // Keep a bounded buffer during a temporary disk failure. Never wait
        // on the filesystem while holding the sampler's lock.
        let mut waiting = shared.rows.lock().unwrap();
        rows.append(&mut waiting);
        rows.truncate(BATCH);
        *waiting = rows;
        return Err(e)
    }
    Ok(())
}

/// A rejected row stays on disk. Only successful requests are acknowledged.
/// Limit the number of probes if a misconfigured proxy rejects every row.
fn send_batch<'a>(lines: &[&'a str], send: &mut impl FnMut(&str) -> Upload,
                  kept: &mut Vec<&'a str>, budget: &mut usize) -> Upload {
    match send(&lines.join("\n")) {
        Ok(()) => Ok(()),
        Err((Failure::Split, reason)) if *budget > 0 => {
            *budget -= 1;
            if lines.len() == 1 {
                kept.push(lines[0]);
                return Err((Failure::Split, reason))
            }
            let (left, right) = lines.split_at(lines.len() / 2);
            let first = send_batch(left, send, kept, budget);
            if matches!(first, Err((Failure::Retry | Failure::Settings, _))) {
                kept.extend_from_slice(right);
                return first
            }
            send_batch(right, send, kept, budget).and(first)
        }
        Err((kind, reason)) => {
            kept.extend_from_slice(lines);
            Err((if kind == Failure::Split { Failure::Retry } else { kind }, reason))
        }
    }
}

/// Replace the acknowledged prefix atomically, preserving anything park()
/// appended while the network request was in flight.
fn flush_queue(shared: &Shared, queue: &Path, mut send: impl FnMut(&str) -> Upload) -> Upload {
    let io = |e| (Failure::Retry, format!("Cannot update the upload queue: {e}"));
    let old = {
        let _lock = shared.queue.lock().unwrap();
        match std::fs::read_to_string(queue) {
            Ok(s) => s,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(io(e)),
        }
    };
    let lines: Vec<_> = old.lines().collect();
    let mut kept = Vec::new();
    let mut result = Ok(());
    let mut budget = 32;
    let mut batches = lines.chunks(BATCH);
    while let Some(batch) = batches.next() {
        if let Err(failure) = send_batch(batch, &mut send, &mut kept, &mut budget) {
            let stop = failure.0 != Failure::Split;
            result = Err(failure);
            if stop {
                kept.extend(batches.flatten().copied());
                break
            }
        }
    }
    if kept.len() < lines.len() {
        let _lock = shared.queue.lock().unwrap();
        let now = std::fs::read_to_string(queue).map_err(io)?;
        let Some(tail) = now.strip_prefix(&old) else {
            return Err((Failure::Retry, "Upload queue changed during upload".into()))
        };
        if kept.is_empty() && tail.is_empty() {
            std::fs::remove_file(queue).map_err(io)?;
        } else {
            let tmp = queue.with_extension("tmp");
            let mut pending = kept.join("\n");
            if !pending.is_empty() { pending.push('\n') }
            pending.push_str(tail);
            std::fs::write(&tmp, pending).map_err(io)?;
            std::fs::rename(tmp, queue).map_err(io)?;
        }
    }
    result
}

fn run(shared: &Shared, data: &Path, state: &Mutex<State>, log: fn(&str)) {
    let ini = data.join("push.ini");
    let mut last_err = String::new();
    let mut next_try = Instant::now();
    let mut seen: Option<Config> = None;
    let mut last_upload = None;
    let mut works = false; // these settings have reached the server since the last failure
    let mut last_flush = Instant::now();
    loop {
        // Rows arrive every second during a match, so flush on a clock, not on a quiet gap.
        let every = upload_every();
        std::thread::sleep(wait_for(last_flush.elapsed(), every));
        if !due(last_flush.elapsed(), every, shared.rows.lock().unwrap().len()) { continue }
        last_flush = Instant::now();
        let cfg = std::fs::read_to_string(&ini).ok().and_then(|t| parse_saved_config(&t));
        let Some(cfg) = cfg else {
            shared.rows.lock().unwrap().clear(); // push is off: nothing to keep
            *state.lock().unwrap() = State::default();
            seen = None;
            continue;
        };
        if seen.as_ref() != Some(&cfg) {
            seen = Some(cfg.clone());
            last_upload = None;
            works = false;
            next_try = Instant::now();
        }
        let queue = match queue_path(shared, data, &cfg) {
            Ok(q) => q,
            Err(e) => {
                let queued = {
                    let mut rows = shared.rows.lock().unwrap();
                    rows.truncate(BATCH);
                    rows.len() as u64
                };
                *state.lock().unwrap() = State { enabled: true, queued, error: format!("Cannot open upload queue: {e}"), ..State::default() };
                continue
            }
        };
        let mut disk_error = park_rows(shared, &queue, &cfg.pc).err();
        let nearly_full = || std::fs::metadata(&queue).is_ok_and(|m| m.len() >= QUEUE_CAP * 9 / 10);
        let mut err = String::new();
        if cfg.remote_http() {
            err = HELD_ERROR.into();
            if nearly_full() {
                // A new address is what empties a full queue, so that stays the message.
                err += " The upload queue is almost full. Once it is, new rows are dropped.";
                disk_error = None;
            }
            disk_error = disk_error.or_else(|| note_held(data, &cfg).err());
        } else if Instant::now() >= next_try {
            let mut delay = 30;
            if let Err((kind, reason)) = flush_queue(shared, &queue, |body| {
                post(&cfg, body)?;
                last_upload = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok().map(|d| d.as_secs());
                Ok(())
            }) {
                if kind == Failure::Settings { delay = 300 }
                err = reason;
            }
            if err.is_empty() && !works {
                err = test_connection(&cfg).and_then(|_| adopt_held(shared, data, &queue).map_err(|e| format!("Cannot move waiting uploads: {e}")))
                    .err().unwrap_or_default()
            }
            works = err.is_empty();
            if !works { next_try = Instant::now() + Duration::from_secs(delay) }
        } else {
            err = last_err.clone(); // still backing off: nothing new to report
        }
        if let Some(error) = disk_error { err = format!("Cannot save queued uploads: {error}") }
        if err != last_err {
            log(&if err.is_empty() { "Live push: sending again".to_string() } else { format!("Live push failed: {err}") });
            last_err = err.clone();
        }
        let queued = queue_len(&queue) + shared.rows.lock().unwrap().len() as u64;
        *state.lock().unwrap() = State { enabled: true, queued, last_upload, nearly_full: nearly_full(), error: err };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config() {
        let c = parse_config("url=https://192.168.1.10:8086/\norg=home\nbucket=hopwatch\ntoken=abc==\n").unwrap();
        assert_eq!((c.secure, c.host.as_str(), c.port, c.path.as_str(), c.token.as_str()), (true, "192.168.1.10", 8086, "", "abc=="));
        assert_eq!(write_target(&c), "/api/v2/write?org=home&bucket=hopwatch&precision=s");
        let p = parse_config("url=https://playscope.example.com/api/ingest\ntoken=ps_abc\n").unwrap();
        assert_eq!((p.secure, p.host.as_str(), p.port, p.path.as_str()), (true, "playscope.example.com", 443, "/api/ingest"));
        assert_eq!(write_target(&p), "/api/ingest?precision=s");
        for host in ["127.0.0.1", "127.42.0.1", "localhost", "LOCALHOST"] {
            assert!(parse_config(&format!("url=http://{host}:8086\norg=a\nbucket=b\ntoken=t\n")).is_some(), "{host}");
        }
        for host in ["192.168.1.10", "server", "127.0.0.1.example"] {
            assert!(parse_config(&format!("url=http://{host}:8086\norg=a\nbucket=b\ntoken=t\n")).is_none(), "{host}");
        }
        // Saved before HTTPS was required: known, so its rows can wait, but never a place to send them.
        let old = parse_destination("url=http://192.168.1.10:8086\norg=a\nbucket=b\ntoken=t\n").unwrap();
        assert!(old.remote_http() && !c.remote_http() && !p.remote_http());
        assert_eq!(test_connection(&old), Err(REMOTE_HTTP_ERROR.into()));
        assert!(parse_config("url=http://x:1\norg=a\nbucket=b\ntoken=t\nenabled=false").is_none());
        assert!(parse_config("url=ftp://x:1\norg=a\nbucket=b\ntoken=t").is_none());
        assert!(parse_config("org=a").is_none());
    }

    #[test]
    fn plaintext_post_never_reaches_a_remote_address() {
        let config = Config { secure: false, host: "192.0.2.1".into(), port: 8086, path: String::new(),
            org: "home".into(), bucket: "hopwatch".into(), token: "secret".into(), pc: "PC".into() };
        assert_eq!(post(&config, "telemetry"), Err((Failure::Settings, REMOTE_HTTP_ERROR.into())));
    }

    #[test]
    fn protected_token_is_hidden_and_bound_to_the_destination() {
        let legacy = "url=https://playscope.example.com/api/ingest\ntoken=secret-token\n";
        let protected = protect_legacy_token(legacy).unwrap().unwrap();
        assert!(protected.contains("token_dpapi=") && !protected.contains("secret-token"));
        assert_eq!(stored_token(&protected).as_deref(), Some("secret-token"));
        assert!(parse_saved_config(&protected).is_some());
        assert!(parse_saved_config(legacy).is_none());
        let redirected = protected.replace("playscope.example.com", "attacker.example.com");
        assert!(stored_token(&redirected).is_none());
        assert!(parse_config(&format!("{redirected}token=secret-token\n")).is_none());
        assert!(stored_token("token_dpapi=€€").is_none());
    }

    #[test]
    fn pc_name_comes_from_settings_and_is_tagged_once_per_line() {
        let base = "url=https://x:1\norg=a\nbucket=b\ntoken=t\n";
        assert_eq!(parse_config(&format!("{base}pc=Living room\n")).unwrap().pc, "Living room");
        assert_eq!(parse_config(&format!("{base}pc=\n")).unwrap().pc, computer_name());
        assert_eq!(with_pc("hopwatch_match,game=The\\ Finals fps=1 5", "Living room"), "hopwatch_match,pc=Living\\ room,game=The\\ Finals fps=1 5");
        assert_eq!(with_pc("hopwatch_match fps=1 5", "A,b=c"), "hopwatch_match,pc=A\\,b\\=c fps=1 5");
        assert_eq!(with_pc("hopwatch_match fps=1 5", ""), "hopwatch_match fps=1 5");
    }

    #[test]
    fn uploads_every_two_or_fifteen_seconds_and_never_waits_long_for_a_change() {
        let (s, two, fifteen) = (Duration::from_secs, Duration::from_secs(2), Duration::from_secs(15));
        assert!(!due(s(1), two, 1) && due(two, two, 1));
        assert!(!due(s(14), fifteen, 14) && due(fifteen, fifteen, 15));
        assert!(due(s(0), fifteen, BATCH)); // a full batch goes at once
        assert!(due(s(3), two, 0)); // with nothing new, the queue is still retried and the state refreshed
        // Watching starts 10 s into a 15 s wait: the rows go within a second.
        assert_eq!(wait_for(s(10), fifteen), s(1));
        assert!(due(s(10), two, 10));
        assert_eq!(wait_for(Duration::from_millis(1500), two), Duration::from_millis(500));
        assert_eq!(wait_for(s(20), two), s(0));
        assert_eq!((clamp_secs(0), clamp_secs(15), clamp_secs(60)), (2, 15, 15));
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("playscope-push-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn save_config(path: &Path, text: &str) {
        let protected = protect_legacy_token(text).unwrap().unwrap();
        std::fs::write(path, protected).unwrap();
    }

    #[test]
    fn every_second_is_kept_when_the_app_quits_during_a_stuck_upload() {
        // A server that accepts the connection and then never answers, as a stuck upload does.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || { let held: Vec<_> = listener.incoming().collect(); drop(held) });
        let dir = temp_dir("keep");
        save_config(&dir.join("push.ini"), &format!("url=http://127.0.0.1:{port}\norg=a\nbucket=b\ntoken=t\npc=Den\n"));
        let p = Pusher::start(dir.clone(), |_| {});
        for n in 0..BATCH as i64 { p.send(line("s", &[], &[("n", Some(F::I(n)))], n)) } // a full batch goes at once
        std::thread::sleep(Duration::from_millis(1500)); // now stuck sending it
        for n in BATCH as i64..BATCH as i64 + 30 { p.send(line("s", &[], &[("n", Some(F::I(n)))], n)) }
        let started = Instant::now();
        p.park();
        assert!(started.elapsed() < Duration::from_secs(1), "quitting waited for the upload");
        let queued = std::fs::read_to_string(dir.join("push-queue.lp")).unwrap();
        let expected: Vec<String> = (0..BATCH as i64 + 30).map(|n| format!("s,pc=Den n={n}i {n}")).collect();
        assert_eq!(queued.lines().collect::<Vec<_>>(), expected);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn imported_rows_are_saved_before_acknowledgement() {
        let dir = temp_dir("import");
        let p = Pusher { shared: Default::default(), data: dir.clone(), state: Default::default() };
        let cfg = parse_config("url=https://example.com/api/ingest\ntoken=t\npc=Desk").unwrap();
        p.persist(&cfg, "m score=42 1".into()).unwrap();
        assert_eq!(std::fs::read_to_string(dir.join("push-queue.lp")).unwrap(), "m,pc=Desk score=42 1\n");
        std::fs::remove_dir_all(dir).unwrap();
        assert!(p.persist(&cfg, "m score=43 2".into()).is_err());
    }

    #[test]
    fn only_sent_lines_leave_the_queue() {
        let dir = temp_dir("unqueue");
        let (shared, queue) = (Shared::default(), dir.join("q.lp"));
        shared.rows.lock().unwrap().extend(["a x=1 1".to_string(), "a x=2 2".to_string()]);
        park_rows(&shared, &queue, "").unwrap();
        flush_queue(&shared, &queue, |_| {
            shared.rows.lock().unwrap().push("a x=3 3".into());
            park_rows(&shared, &queue, "PC").unwrap();
            Ok(())
        }).unwrap();
        assert_eq!(std::fs::read_to_string(&queue).unwrap(), "a,pc=PC x=3 3\n");
        flush_queue(&shared, &queue, |_| Ok(())).unwrap();
        assert!(!queue.exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn temporary_disk_failure_keeps_pending_rows() {
        let dir = temp_dir("disk");
        let shared = Shared::default();
        let queue = dir.join("pending/q.lp");
        shared.rows.lock().unwrap().push("m x=1 1".into());
        assert!(park_rows(&shared, &queue, "Desk").is_err());
        std::fs::create_dir(dir.join("pending")).unwrap();
        park_rows(&shared, &queue, "Desk").unwrap();
        assert_eq!(std::fs::read_to_string(&queue).unwrap(), "m,pc=Desk x=1 1\n");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn refused_rows_survive_a_token_change_without_crossing_destinations() {
        let dir = temp_dir("refused");
        let shared = Shared::default();
        let mut cfg = parse_config("url=https://example.com/api/ingest\ntoken=old\npc=Desk").unwrap();
        let queue = queue_path(&shared, &dir, &cfg).unwrap();
        let rows = "m,pc=Desk x=1 1\nm,pc=Desk x=2 2\n";
        std::fs::write(&queue, rows).unwrap();
        for code in [401, 403, 404, 408, 429, 503] {
            let mut calls = 0;
            assert!(flush_queue(&shared, &queue, |_| { calls += 1; classify_status(code, "refused") }).is_err());
            assert_eq!(calls, 1);
            assert_eq!(std::fs::read_to_string(&queue).unwrap(), rows);
        }
        cfg.host = "other.example.com".into();
        assert_ne!(queue_path(&shared, &dir, &cfg).unwrap(), queue);
        cfg.host = "example.com".into();
        cfg.token = "new".into();
        assert_eq!(queue_path(&shared, &dir, &cfg).unwrap(), queue);
        flush_queue(&shared, &queue, |body| { assert_eq!(body, rows.trim_end()); Ok(()) }).unwrap();
        assert!(!queue.exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Answers every upload with `code` and hands over the bodies.
    fn server(code: u16) -> (u16, std::sync::mpsc::Receiver<String>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let (mut request, mut chunk) = (String::new(), [0u8; 4096]);
            let body = loop {
                let n = stream.read(&mut chunk).unwrap();
                request += std::str::from_utf8(&chunk[..n]).unwrap();
                let Some((headers, body)) = request.split_once("\r\n\r\n") else { assert!(n > 0); continue };
                let length: usize = headers.lines().find_map(|l| l.strip_prefix("Content-Length: ")).unwrap().parse().unwrap();
                if body.len() >= length { break body.to_string() }
            };
            write!(stream, "HTTP/1.1 {code} Test\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
            if tx.send(body).is_err() { break }
        });
        (port, rx)
    }

    #[test]
    fn rows_for_an_old_http_address_wait_for_the_https_one_that_replaces_it() {
        let dir = temp_dir("held");
        let ini = dir.join("push.ini");
        // What 0.16.0 left behind: rows for another server, and some this one hadn't taken yet.
        for (queue, target, row) in [("push-queue", "http://192.0.2.9:8086/api/v2/write?org=home&bucket=friend&precision=s", "m,pc=Den x=9 9"),
                                     ("push-queue-1", "http://192.0.2.1:8086/api/v2/write?org=home&bucket=hopwatch&precision=s", "m,pc=Den x=1 1")] {
            std::fs::write(dir.join(format!("{queue}.target")), target).unwrap();
            std::fs::write(dir.join(format!("{queue}.lp")), format!("{row}\n")).unwrap();
        }
        save_config(&ini, "url=http://192.0.2.1:8086\norg=home\nbucket=hopwatch\ntoken=t\npc=Den\n");
        let p = Pusher::start(dir.clone(), |_| {});
        let wait = |good: &dyn Fn(&State) -> bool| (0..100).any(|_| { std::thread::sleep(Duration::from_millis(100)); good(&p.state.lock().unwrap()) });
        p.send(Some("m x=2 2".into()));
        assert!(wait(&|s| s.held() && s.queued == 2 && s.enabled && s.last_upload.is_none()));
        assert_eq!(std::fs::read_to_string(dir.join("push-queue-1.lp")).unwrap(), "m,pc=Den x=1 1\nm,pc=Den x=2 2\n");

        // An address that turns out not to work gets none of them.
        let (refuses, refused) = server(401);
        save_config(&ini, &format!("url=http://127.0.0.1:{refuses}\norg=home\nbucket=hopwatch\ntoken=t\npc=Den\n"));
        assert!(wait(&|s| s.refused()));
        assert!(refused.try_iter().all(|body| body.starts_with("playscope_connection_check")));
        assert_eq!(std::fs::read_to_string(dir.join("push-queue-1.lp")).unwrap().lines().count(), 2);

        // The one that works gets them all, and nothing meant for the other server.
        let (accepts, sent) = server(204);
        save_config(&ini, &format!("url=http://127.0.0.1:{accepts}/api/ingest\ntoken=new\npc=Den\n"));
        assert!(wait(&|s| s.error.is_empty() && s.queued == 0 && s.last_upload.is_some()));
        let sent: Vec<_> = sent.try_iter().filter(|body| !body.starts_with("playscope_connection_check")).collect();
        assert_eq!(sent, ["m,pc=Den x=1 1\nm,pc=Den x=2 2"]);
        assert!(!dir.join("push-queue-1.lp").exists());
        assert_eq!(std::fs::read_to_string(dir.join("push-queue.lp")).unwrap(), "m,pc=Den x=9 9\n");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn oversized_batches_split_and_only_bad_rows_wait() {
        let dir = temp_dir("split");
        let queue = dir.join("q.lp");
        let shared = Shared::default();
        std::fs::write(&queue, "first\nbad\nthird\nfourth\n").unwrap();
        let mut accepted = Vec::new();
        let result = flush_queue(&shared, &queue, |body| {
            if body.lines().count() > 2 { return classify_status(413, "") }
            if body.contains("bad") { return classify_status(422, "") }
            accepted.extend(body.lines().map(str::to_string));
            Ok(())
        });
        assert!(result.is_err());
        assert_eq!(accepted, ["first", "third", "fourth"]);
        assert_eq!(std::fs::read_to_string(&queue).unwrap(), "bad\n");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn rows_are_not_kept_with_uploads_off() {
        let dir = temp_dir("off");
        let p = Pusher::start(dir.clone(), |_| {});
        p.send(line("m", &[], &[("x", Some(F::I(1)))], 1));
        p.park();
        assert!(!dir.join("push-queue.lp").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn line_protocol() {
        let l = line("hopwatch_match", &[("game", "Modern Warfare 4"), ("region", "")],
            &[("fps", Some(F::N(241.456))), ("stalls", Some(F::I(3))), ("gpu", Some(F::S("RX \"9070\""))), ("x", None)], 1764300000);
        assert_eq!(l.unwrap(), r#"hopwatch_match,game=Modern\ Warfare\ 4 fps=241.46,stalls=3i,gpu="RX \"9070\"" 1764300000"#);
        assert!(line("m", &[], &[("x", None), ("y", Some(F::N(f64::NAN)))], 1).is_none());
    }
}
