// Heartbeat to the dashboard. Every 5 s, GET /api/agent?pc=<name> asks whether someone has this PC's Live page open,
// so uploads go out every 2 s then and every 15 s otherwise, and whether the dashboard has an update waiting.
// Sends PC name, collector version, pending row count and last successful upload time when available,
// plus the server address when a location is needed. Never sends the InfluxDB token.
// An old, unreachable or confused dashboard means uploads every
// 2 s, as before this existed, and no update notice.
// http:// is asked directly. https:// goes through WinHTTP, so Windows checks the certificate.
// Pure logic tests run on any OS: rustc --edition 2021 --test src/agent.rs -o /tmp/agent && /tmp/agent
use std::io::{Read, Write};
use std::net::{IpAddr, TcpStream, ToSocketAddrs};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const EVERY: Duration = Duration::from_secs(5);
/// Upload interval while someone watches, and when the dashboard can't say.
pub const FAST: u64 = 2;
pub const SLOW: u64 = 15;

/// What the dashboard answered.
#[derive(Clone, Debug, PartialEq)]
pub struct Reply { pub watching: bool, pub upload_secs: u64, pub version: String, pub update: Option<String>, pub location: Option<String> }

/// What the rest of the app goes by: how often to upload, and the version the dashboard could update to.
#[derive(Clone, Debug, PartialEq)]
/// `location` is where the dashboard says the server asked about is.
pub struct State { pub replied_at: Option<Instant>, pub upload_secs: u64, pub dashboard_version: Option<String>, pub dashboard_update: Option<String>, pub location: Option<(IpAddr, String)> }

impl Default for State {
    fn default() -> Self { State { replied_at: None, upload_secs: FAST, dashboard_version: None, dashboard_update: None, location: None } }
}

impl State {
    pub fn connected(&self) -> bool {
        self.replied_at.is_some_and(|t| t.elapsed() < Duration::from_secs(30))
    }

    /// No answer, or none that makes sense, is the same as no dashboard.
    pub fn from_reply(reply: Option<Reply>, server: Option<IpAddr>) -> State {
        reply.map_or_else(State::default, |r| State {
            replied_at: Some(Instant::now()), upload_secs: r.upload_secs,
            dashboard_version: (!r.version.is_empty()).then_some(r.version),
            dashboard_update: r.update,
            location: server.zip(r.location),
        })
    }
}

/// What to ask with: the dashboard's address, this PC's name, and the server to place, if any.
pub type Ask = (String, String, Option<IpAddr>);

fn query(pc: &str, server: Option<IpAddr>) -> String {
    let mut q = format!("pc={}", percent(pc));
    if let Some(ip) = server { q += &format!("&server={}", percent(&ip.to_string())) }
    q
}

/// Host and port of an http:// dashboard address, which settings has already checked is only an origin.
pub fn target(origin: &str) -> Option<(String, u16)> {
    let rest = origin.strip_prefix("http://")?.trim_end_matches('/');
    let (host, port) = match rest.rsplit_once(':') { Some((h, p)) => (h, p.parse().ok().filter(|p| *p > 0)?), None => (rest, 80) };
    (!host.is_empty() && host.bytes().all(|b| b.is_ascii_alphanumeric() || b".-".contains(&b))).then(|| (host.to_string(), port))
}

fn percent(v: &str) -> String {
    v.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

/// The address an https:// dashboard is asked at. None for anything that isn't a plain origin.
pub fn https_url(origin: &str, pc: &str, server: Option<IpAddr>) -> Option<String> {
    let rest = origin.strip_prefix("https://")?.trim_end_matches('/');
    let (host, port) = rest.rsplit_once(':').map_or((rest, None), |(h, p)| (h, Some(p)));
    let ok = !host.is_empty() && host.bytes().all(|b| b.is_ascii_alphanumeric() || b".-".contains(&b)) && port.map_or(true, |p| p.parse::<u16>().is_ok_and(|p| p > 0));
    ok.then(|| format!("https://{rest}/api/agent?{}", query(pc, server)))
}

/// HTTP/1.0, so the answer is never chunked and ends when the dashboard closes the connection.
pub fn request(host: &str, port: u16, pc: &str, server: Option<IpAddr>) -> String {
    format!("GET /api/agent?{} HTTP/1.0\r\nHost: {host}:{port}\r\nAccept: application/json\r\nConnection: close\r\n\r\n", query(pc, server))
}

/// A whole HTTP response. None unless it is a 200 with the protocol this app speaks.
pub fn parse_response(raw: &str) -> Option<Reply> {
    let code: u16 = raw.split(' ').nth(1)?.parse().ok()?;
    if code != 200 { return None }
    parse_reply(raw.split_once("\r\n\r\n")?.1)
}

/// The dashboard's own version: anything short, since a build from source may have none.
fn any_version(v: &Json) -> Option<String> {
    match v { Json::Str(s) if s.len() <= 40 && !s.chars().any(char::is_control) => Some(s.clone()), _ => None }
}

/// A released version, such as 0.10.0: only this is ever shown.
fn version_text(v: &Json) -> Option<String> {
    let Json::Str(s) = v else { return None };
    let ok = !s.is_empty() && s.len() <= 20 && s.split('.').all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()));
    ok.then(|| s.clone())
}

/// {protocol:1, watching:bool, upload_interval_s:2|15, version:string, update:{version,url}|null, location?:string|null}
/// The update's url is never used: the notice opens the dashboard this PC already knows.
/// Older dashboards send no location; an odd one is ignored without losing the rest.
pub fn parse_reply(body: &str) -> Option<Reply> {
    let json = Json::parse(body)?;
    if json.get("protocol")? != &Json::Num(1.0) { return None }
    let Json::Bool(watching) = *json.get("watching")? else { return None };
    let upload_secs = match json.get("upload_interval_s")? { Json::Num(n) if *n == FAST as f64 => FAST, Json::Num(n) if *n == SLOW as f64 => SLOW, _ => return None };
    let version = any_version(json.get("version")?)?;
    let update = match json.get("update")? {
        Json::Null => None,
        u @ Json::Obj(_) => Some(version_text(u.get("version")?)?),
        _ => return None,
    };
    let location = match json.get("location") {
        Some(Json::Str(s)) if !s.trim().is_empty() && s.chars().count() <= 80 && !s.chars().any(char::is_control) => Some(s.trim().to_string()),
        _ => None,
    };
    Some(Reply { watching, upload_secs, version, update, location })
}

fn fetch(host: &str, port: u16, pc: &str, server: Option<IpAddr>, status: &str) -> Option<Reply> {
    let addr = (host, port).to_socket_addrs().ok()?.next()?;
    let mut s = TcpStream::connect_timeout(&addr, Duration::from_secs(2)).ok()?;
    let _ = s.set_read_timeout(Some(Duration::from_secs(3)));
    let _ = s.set_write_timeout(Some(Duration::from_secs(3)));
    let req = request(host, port, pc, server).replacen(" HTTP/1.0", &format!("{status} HTTP/1.0"), 1);
    s.write_all(req.as_bytes()).ok()?;
    let mut raw = Vec::new();
    s.take(64 << 10).read_to_end(&mut raw).ok()?;
    parse_response(&String::from_utf8_lossy(&raw))
}

/// Asks once: `dashboard` is the saved or guessed dashboard address, this PC's name and a server to place, or None without one.
#[cfg(test)]
fn ask(dashboard: Option<Ask>) -> State { ask_with_status(dashboard, "") }

fn ask_with_status(dashboard: Option<Ask>, status: &str) -> State {
    let server = dashboard.as_ref().and_then(|d| d.2);
    State::from_reply(dashboard.and_then(|(origin, pc, server)| match target(&origin) {
        Some((host, port)) => fetch(&host, port, &pc, server, status),
        None => fetch_https(&(https_url(&origin, &pc, server)? + status)),
    }), server)
}

// ---------- recording details, for the Recording Manager ----------

/// What the dashboard knows about a recording of THE FINALS from finals.id: its round's arena, mode and season.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Details { pub on: bool, pub map: Option<String>, pub mode: Option<String>, pub season: Option<String>, pub synced: Option<i64> }

/// {on:bool, details:{map,mode,season}|null, synced:number|null}. Only short single-line names are taken.
pub fn parse_details(body: &str) -> Option<Details> {
    let json = Json::parse(body)?;
    let Json::Bool(on) = *json.get("on")? else { return None };
    let name = |v: Option<&Json>| match v { Some(Json::Str(s)) if !s.trim().is_empty() && s.chars().count() <= 60 && !s.chars().any(char::is_control) => Some(s.trim().to_string()), _ => None };
    let d = json.get("details");
    let synced = match json.get("synced") { Some(Json::Num(n)) if *n > 0.0 => Some(*n as i64), _ => None };
    Some(Details { on, map: name(d.and_then(|d| d.get("map"))), mode: name(d.and_then(|d| d.get("mode"))), season: name(d.and_then(|d| d.get("season"))), synced })
}

/// Asks the dashboard at `origin` about a recording from `start` to `end` (unix seconds). None if it can't answer,
/// as an old dashboard can't. The upload credential authorizes this PC without a dashboard browser session.
pub fn recording_details(origin: &str, token: &str, pc: &str, start: i64, end: i64) -> Option<Details> {
    let token = token.trim();
    if token.is_empty() || token.chars().any(char::is_control) { return None }
    let authorization = format!("Authorization: Token {token}\r\n");
    let path = format!("/api/recording-details?start={start}&end={end}&pc={}", percent(pc));
    let body = match target(origin) {
        Some((host, port)) => {
            let addr = (host.as_str(), port).to_socket_addrs().ok()?.next()?;
            let mut s = TcpStream::connect_timeout(&addr, Duration::from_secs(2)).ok()?;
            let _ = s.set_read_timeout(Some(Duration::from_secs(4)));
            let _ = s.set_write_timeout(Some(Duration::from_secs(3)));
            s.write_all(format!("GET {path} HTTP/1.0\r\nHost: {host}:{port}\r\nAccept: application/json\r\n{authorization}Connection: close\r\n\r\n").as_bytes()).ok()?;
            let mut raw = Vec::new();
            s.take(64 << 10).read_to_end(&mut raw).ok()?;
            let raw = String::from_utf8_lossy(&raw).to_string();
            if raw.split(' ').nth(1)? != "200" { return None }
            raw.split_once("\r\n\r\n")?.1.to_string()
        }
        None => get_https(&format!("{}{path}", https_url(origin, "", None)?.split_once("/api/")?.0), &authorization)?,
    };
    parse_details(&body)
}

#[cfg(windows)]
fn get_https(url: &str, headers: &str) -> Option<String> {
    let how = crate::winhttp::Get { user_agent: "PlayScope", accept: "application/json", timeout: Duration::from_secs(4), max: 64 << 10, redirects: false };
    let r = crate::winhttp::get_with_headers(url, &how, headers)?;
    (r.status == 200).then(|| String::from_utf8_lossy(&r.body).to_string())
}
#[cfg(not(windows))]
fn get_https(_: &str, _: &str) -> Option<String> { None }

/// Redirects aren't followed, and the body is cut at 64 KB.
#[cfg(windows)]
pub fn fetch_https(url: &str) -> Option<Reply> {
    let how = crate::winhttp::Get { user_agent: "PlayScope", accept: "application/json",
        timeout: Duration::from_secs(4), max: 64 << 10, redirects: false };
    let r = crate::winhttp::get(url, &how)?;
    if r.status != 200 { return None }
    parse_reply(&String::from_utf8_lossy(&r.body))
}

#[cfg(not(windows))]
pub fn fetch_https(_: &str) -> Option<Reply> { None }

/// Asks every 5 s in the background. `apply` hears every answer, also a fallback, so nothing stays stale.
pub fn start(dashboard: impl Fn() -> Option<Ask> + Send + 'static,
             uploads: impl Fn() -> Option<(u64, Option<u64>)> + Send + 'static, apply: impl Fn(&State) + Send + 'static) -> Arc<Mutex<State>> {
    let state: Arc<Mutex<State>> = Default::default();
    let shared = state.clone();
    std::thread::spawn(move || loop {
        let started = Instant::now();
        let mut status = format!("&collector={}", percent(option_env!("CARGO_PKG_VERSION").unwrap_or("dev")));
        if let Some((queued, last)) = uploads() {
            status += &format!("&queued={queued}");
            if let Some(t) = last { status += &format!("&uploaded={t}") }
        }
        let now = ask_with_status(dashboard(), &status);
        *shared.lock().unwrap() = now.clone();
        apply(&now);
        std::thread::sleep(EVERY.saturating_sub(started.elapsed()));
    });
    state
}

// ---------- just enough JSON ----------

#[derive(Clone, Debug, PartialEq)]
pub enum Json { Null, Bool(bool), Num(f64), Str(String), Arr(Vec<Json>), Obj(Vec<(String, Json)>) }

impl Json {
    pub fn parse(text: &str) -> Option<Json> {
        let mut p = JsonParser { s: text.as_bytes(), i: 0 };
        let v = p.value(0)?;
        p.ws();
        (p.i == p.s.len()).then_some(v)
    }
    pub fn get(&self, key: &str) -> Option<&Json> {
        match self { Json::Obj(fields) => fields.iter().find(|(k, _)| k == key).map(|(_, v)| v), _ => None }
    }
}

struct JsonParser<'a> { s: &'a [u8], i: usize }

impl JsonParser<'_> {
    fn ws(&mut self) { while self.s.get(self.i).is_some_and(|b| b" \t\r\n".contains(b)) { self.i += 1 } }
    fn eat(&mut self, word: &str) -> bool {
        let ok = self.s[self.i..].starts_with(word.as_bytes());
        if ok { self.i += word.len() }
        ok
    }
    fn value(&mut self, depth: usize) -> Option<Json> {
        if depth > 16 { return None }
        self.ws();
        match *self.s.get(self.i)? {
            b'n' => self.eat("null").then_some(Json::Null),
            b't' => self.eat("true").then_some(Json::Bool(true)),
            b'f' => self.eat("false").then_some(Json::Bool(false)),
            b'"' => self.string().map(Json::Str),
            b'[' => {
                self.i += 1;
                let mut items = Vec::new();
                self.ws();
                if self.eat("]") { return Some(Json::Arr(items)) }
                loop {
                    items.push(self.value(depth + 1)?);
                    self.ws();
                    if self.eat("]") { return Some(Json::Arr(items)) }
                    if !self.eat(",") { return None }
                }
            }
            b'{' => {
                self.i += 1;
                let mut fields = Vec::new();
                self.ws();
                if self.eat("}") { return Some(Json::Obj(fields)) }
                loop {
                    self.ws();
                    let key = self.string()?;
                    self.ws();
                    if !self.eat(":") { return None }
                    fields.push((key, self.value(depth + 1)?));
                    self.ws();
                    if self.eat("}") { return Some(Json::Obj(fields)) }
                    if !self.eat(",") { return None }
                }
            }
            _ => {
                let start = self.i;
                while self.s.get(self.i).is_some_and(|b| b"+-.eE".contains(b) || b.is_ascii_digit()) { self.i += 1 }
                std::str::from_utf8(&self.s[start..self.i]).ok()?.parse().ok().filter(|n: &f64| n.is_finite()).map(Json::Num)
            }
        }
    }
    fn string(&mut self) -> Option<String> {
        if !self.eat("\"") { return None }
        let mut out = Vec::new();
        loop {
            let b = *self.s.get(self.i)?;
            self.i += 1;
            match b {
                b'"' => return String::from_utf8(out).ok(),
                b'\\' => {
                    let e = *self.s.get(self.i)?;
                    self.i += 1;
                    let c = match e {
                        b'"' => '"', b'\\' => '\\', b'/' => '/', b'b' => '\u{8}', b'f' => '\u{c}', b'n' => '\n', b'r' => '\r', b't' => '\t',
                        b'u' => {
                            let hex = |p: &mut Self| -> Option<u32> {
                                let h = std::str::from_utf8(p.s.get(p.i..p.i + 4)?).ok()?;
                                p.i += 4;
                                u32::from_str_radix(h, 16).ok()
                            };
                            let mut code = hex(self)?;
                            if (0xD800..0xDC00).contains(&code) && self.eat("\\u") {
                                let low = hex(self)?;
                                code = 0x10000 + ((code - 0xD800) << 10) + (low.checked_sub(0xDC00)? & 0x3FF);
                            }
                            char::from_u32(code).unwrap_or('\u{FFFD}')
                        }
                        _ => return None,
                    };
                    out.extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes());
                }
                b if b < 0x20 => return None,
                b => out.push(b),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    const WATCHING: &str = r#"{"protocol": 1, "watching": true, "upload_interval_s": 2, "version": "0.9.3", "update": null}"#;

    /// A dashboard on this machine that answers one request with `response`, and hands back the request it got.
    fn dashboard(response: &'static str) -> (u16, std::thread::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let thread = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            let mut got = Vec::new();
            while !got.ends_with(b"\r\n\r\n") {
                let mut b = [0u8; 256];
                let n = s.read(&mut b).unwrap();
                assert!(n > 0);
                got.extend_from_slice(&b[..n]);
            }
            s.write_all(response.as_bytes()).unwrap();
            String::from_utf8(got).unwrap()
        });
        (port, thread)
    }

    #[test]
    fn asks_with_the_pc_name_and_nothing_else() {
        let r = request("nas", 3060, "Living room/PC&x=1", None);
        assert_eq!(r, "GET /api/agent?pc=Living%20room%2FPC%26x%3D1 HTTP/1.0\r\nHost: nas:3060\r\nAccept: application/json\r\nConnection: close\r\n\r\n");
        assert!(!r.to_lowercase().contains("token") && !r.contains("Authorization"));
        assert_eq!(request("h", 1, "Zoë", None).split(' ').nth(1).unwrap(), "/api/agent?pc=Zo%C3%AB");
    }

    #[test]
    fn names_a_server_only_when_there_is_one_to_place() {
        let ip: IpAddr = "95.175.141.147".parse().unwrap();
        assert_eq!(request("h", 1, "PC", Some(ip)).split(' ').nth(1).unwrap(), "/api/agent?pc=PC&server=95.175.141.147");
        assert_eq!(https_url("https://g.example", "PC", Some("2001:db8::1".parse().unwrap())).unwrap(), "https://g.example/api/agent?pc=PC&server=2001%3Adb8%3A%3A1");
        let reply = parse_reply(&WATCHING.replace("null}", r#"null, "location": "Los Angeles, US"}"#)).unwrap();
        assert_eq!(reply.location.as_deref(), Some("Los Angeles, US"));
        assert_eq!(State::from_reply(Some(reply.clone()), Some(ip)).location, Some((ip, "Los Angeles, US".into())));
        assert_eq!(State::from_reply(Some(reply), None).location, None); // nothing was asked about
        // An old dashboard, or an odd answer, keeps the rest of the reply and places nothing.
        for odd in [r#""location": null"#, r#""location": 5"#, r#""location": "  ""#, r#""location": "a\nb""#, &format!(r#""location": "{}""#, "x".repeat(81))] {
            let r = parse_reply(&WATCHING.replace("null}", &format!("null, {odd}}}"))).unwrap();
            assert_eq!((r.location, r.upload_secs), (None, FAST), "{odd}");
        }
        assert_eq!(parse_reply(WATCHING).unwrap().location, None);
    }

    #[test]
    fn an_https_dashboard_is_asked_at_its_own_address_only() {
        assert_eq!(https_url("https://games.example.com", "Living room", None).unwrap(), "https://games.example.com/api/agent?pc=Living%20room");
        assert_eq!(https_url("https://games.example.com:8443/", "a\nb", None).unwrap(), "https://games.example.com:8443/api/agent?pc=a%0Ab");
        for bad in ["http://x", "https://", "https://user@host", "https://host/path", "https://host:0", "https://host\r\nx"] {
            assert_eq!(https_url(bad, "PC", None), None, "{bad}");
        }
    }

    #[test]
    fn a_dashboard_built_from_source_still_sets_the_interval_but_never_shows_an_odd_version() {
        let dev = r#"{"protocol":1,"watching":false,"upload_interval_s":15,"version":"","update":null}"#;
        assert_eq!(parse_reply(dev).unwrap(), Reply { watching: false, upload_secs: SLOW, version: String::new(), update: None, location: None });
        assert_eq!(parse_reply(&dev.replace(r#""version":"""#, r#""version":"dev""#)).unwrap().upload_secs, SLOW);
        assert_eq!(parse_reply(&dev.replace("null", r#"{"version":"","url":""}"#)), None);
    }

    #[test]
    fn only_a_plain_http_dashboard_is_asked_directly() {
        assert_eq!(target("http://192.168.1.10:3060"), Some(("192.168.1.10".into(), 3060)));
        assert_eq!(target("http://games.lan/"), Some(("games.lan".into(), 80)));
        for bad in ["https://games.example.com", "http://", "http://host:0", "http://host:x", "http://user@host", "file:///C:/x", ""] {
            assert_eq!(target(bad), None, "{bad}");
        }
    }

    #[test]
    fn reads_the_reply() {
        assert_eq!(parse_reply(WATCHING), Some(Reply { watching: true, upload_secs: 2, version: "0.9.3".into(), update: None, location: None }));
        let idle = r#"{"protocol":1,"watching":false,"upload_interval_s":15,"version":"0.9.3",
            "update":{"version":"0.10.0","url":"http://evil.example/x.exe","notes":"A \"quoted\" line\nand \u00e9 \ud83d\ude00"},"extra":[1,{"a":null}]}"#;
        assert_eq!(parse_reply(idle), Some(Reply { watching: false, upload_secs: 15, version: "0.9.3".into(), update: Some("0.10.0".into()), location: None }));
    }

    #[test]
    fn a_reply_that_is_off_in_any_way_is_ignored() {
        for bad in [
            "", "null", "[]", "<html>Not found</html>", r#"{"error":"Not a valid PC name"}"#,
            r#"{"protocol":2,"watching":true,"upload_interval_s":2,"version":"1.0.0","update":null}"#,
            r#"{"protocol":1,"watching":"yes","upload_interval_s":2,"version":"1.0.0","update":null}"#,
            r#"{"protocol":1,"watching":true,"upload_interval_s":1,"version":"1.0.0","update":null}"#,
            r#"{"protocol":1,"watching":true,"upload_interval_s":"2","version":"1.0.0","update":null}"#,
            r#"{"protocol":1,"watching":true,"upload_interval_s":2,"version":1,"update":null}"#,
            r#"{"protocol":1,"watching":true,"upload_interval_s":2,"version":"1.0.0"}"#,
            r#"{"protocol":1,"watching":true,"upload_interval_s":2,"version":"1.0.0","update":"1.1.0"}"#,
            r#"{"protocol":1,"watching":true,"upload_interval_s":2,"version":"1.0.0","update":{"url":"x"}}"#,
            r#"{"protocol":1,"watching":true,"upload_interval_s":2,"version":"1.0.0","update":{"version":"<b>soon</b>"}}"#,
            r#"{"protocol":1,"watching":true,"upload_interval_s":2,"version":"1.0.0","update":null} trailing"#,
            r#"{"protocol":1,"watching":true,"upload_interval_s":2,"version":"1.0.0","update":null"#,
        ] {
            assert_eq!(parse_reply(bad), None, "{bad}");
        }
        assert_eq!(Json::parse(&"[".repeat(100)), None);
    }

    #[test]
    fn only_a_200_counts() {
        let ok = format!("HTTP/1.0 200 OK\r\nContent-Type: application/json\r\n\r\n{WATCHING}");
        assert!(parse_response(&ok).is_some());
        assert_eq!(parse_response(&ok.replace("200 OK", "404 Not Found")), None);
        assert_eq!(parse_response("HTTP/1.0 200 OK\r\n"), None);
        assert_eq!(parse_response("garbage"), None);
    }

    #[test]
    fn falls_back_to_every_two_seconds_and_clears_the_notice() {
        let stale = State { replied_at: Some(Instant::now()), upload_secs: SLOW, dashboard_version: Some("0.9.3".into()), dashboard_update: Some("0.10.0".into()), location: None };
        assert_eq!(State::from_reply(None, None), State::default());
        assert_eq!(State::default(), State { replied_at: None, upload_secs: FAST, dashboard_version: None, dashboard_update: None, location: None });
        assert_ne!(State::from_reply(None, None), stale);
        assert_eq!(ask(None), State::default()); // no dashboard
        assert_eq!(ask(Some(("https://playscope.invalid".into(), "PC".into(), None))), State::default()); // never resolves
        // Nothing listening.
        let port = { let l = TcpListener::bind("127.0.0.1:0").unwrap(); l.local_addr().unwrap().port() };
        assert_eq!(ask(Some((format!("http://127.0.0.1:{port}"), "PC".into(), None))), State::default());
    }

    #[test]
    fn asks_a_real_dashboard() {
        let (port, got) = dashboard("HTTP/1.0 200 OK\r\nContent-Type: application/json\r\n\r\n{\"protocol\": 1, \"watching\": false, \"upload_interval_s\": 15, \"version\": \"0.9.3\", \"update\": {\"version\": \"0.9.4\", \"url\": \"https://github.com/x\"}}");
        let state = ask(Some((format!("http://127.0.0.1:{port}"), "Living room".into(), None)));
        assert!(state.connected());
        assert!(!State { replied_at: Some(Instant::now() - Duration::from_secs(30)), ..state.clone() }.connected());
        assert_eq!(state, State { replied_at: state.replied_at, upload_secs: SLOW, dashboard_version: Some("0.9.3".into()), dashboard_update: Some("0.9.4".into()), location: None });
        let got = got.join().unwrap();
        assert!(got.starts_with("GET /api/agent?pc=Living%20room HTTP/1.0\r\n"), "{got}");

        // A dashboard from before this existed.
        let (port, got) = dashboard("HTTP/1.0 404 Not Found\r\nContent-Type: application/json\r\n\r\n{\"error\": \"Not found\"}");
        assert_eq!(ask(Some((format!("http://127.0.0.1:{port}"), "PC".into(), None))), State::default());
        got.join().unwrap();
    }

    #[test]
    fn asks_the_dashboard_about_a_recording_with_its_upload_identity() {
        let (port, got) = dashboard("HTTP/1.0 200 OK\r\n\r\n{\"on\": true, \"details\": {\"map\": \"Monaco\", \"mode\": \"Ranked\", \"season\": \"Season 12\"}, \"synced\": 1765300000}");
        let d = recording_details(&format!("http://127.0.0.1:{port}"), "upload-token", "Living room", 1765290000, 1765290600).unwrap();
        assert_eq!(d, Details { on: true, map: Some("Monaco".into()), mode: Some("Ranked".into()), season: Some("Season 12".into()), synced: Some(1765300000) });
        let request = got.join().unwrap();
        assert!(request.starts_with("GET /api/recording-details?start=1765290000&end=1765290600&pc=Living%20room HTTP/1.0\r\n"));
        assert!(request.contains("\r\nAuthorization: Token upload-token\r\n"));
        assert!(!request.lines().next().unwrap().contains("upload-token"));
        let (port, got) = dashboard("HTTP/1.0 404 Not Found\r\n\r\n{}");
        assert_eq!(recording_details(&format!("http://127.0.0.1:{port}"), "upload-token", "Living room", 1, 2), None);
        got.join().unwrap();
        assert_eq!(recording_details("http://invalid", "", "Living room", 1, 2), None);
        assert_eq!(recording_details("http://invalid", "bad\r\nX-Injected: yes", "Living room", 1, 2), None);
        assert_eq!(parse_details("{\"on\": false, \"details\": null, \"synced\": null}"), Some(Details::default()));
        assert_eq!(parse_details("{\"on\": true, \"details\": {\"map\": \"a\\nb\", \"mode\": 3}}").unwrap().map, None);
        assert_eq!(parse_details("[]"), None);
    }

    #[test]
    fn keeps_asking_and_hands_on_every_answer() {
        let (port, got) = dashboard("HTTP/1.0 200 OK\r\n\r\n{\"protocol\":1,\"watching\":true,\"upload_interval_s\":2,\"version\":\"0.9.3\",\"update\":null}");
        let (tx, rx) = std::sync::mpsc::channel();
        let state = start(move || Some((format!("http://127.0.0.1:{port}"), "PC".into(), None)), || Some((7, Some(123))), move |s| { let _ = tx.send(s.clone()); });
        let first = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(first.connected());
        assert_eq!(first, State { replied_at: first.replied_at, upload_secs: FAST, dashboard_version: Some("0.9.3".into()), dashboard_update: None, location: None });
        assert!(got.join().unwrap().contains("&queued=7&uploaded=123 HTTP/1.0"));
        // The listener is gone, so the next answer, 5 s later, is the fallback.
        let started = Instant::now();
        assert_eq!(rx.recv_timeout(Duration::from_secs(10)).unwrap(), State::default());
        assert!(started.elapsed() >= Duration::from_secs(4), "asked again too soon");
        // The callback sends to rx before the worker updates shared state.
        // Receiving the fallback does not guarantee the worker has acquired the lock yet.
        let deadline = Instant::now() + Duration::from_secs(1);
        loop {
            let observed = state.lock().unwrap().clone();
            if observed == State::default() { break; }
            assert!(Instant::now() < deadline, "fallback was not published: {observed:?}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}
