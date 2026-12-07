//! Offline provider-declared hosting locations. Both collector and dashboard use the same snapshot.
use std::net::IpAddr;
use std::sync::{Mutex, OnceLock, RwLock};
use std::path::Path;
use std::collections::HashMap;

pub const DATA: &str = include_str!("../../web/regions.tsv");
struct Network { address: u128, mask: u128, bits: u32, prefix: u32, location: String }

fn address(ip: IpAddr) -> (u128, u32) {
    match ip {
        IpAddr::V4(ip) => (u32::from(ip) as u128, 32),
        IpAddr::V6(ip) => match ip.to_ipv4_mapped() {
            Some(ip) => (u32::from(ip) as u128, 32),
            None => (u128::from(ip), 128),
        },
    }
}
fn parse(line: &str) -> Option<Network> {
    if line.starts_with('#') { return None }
    let mut fields = line.split('\t');
    let (ip, prefix) = fields.next()?.split_once('/')?;
    let location = fields.next()?;
    let (address, bits) = address(ip.parse().ok()?);
    let prefix: u32 = prefix.parse().ok()?;
    if prefix > bits || location.is_empty() { return None }
    let mask = if prefix == 0 { 0 } else { u128::MAX << (bits - prefix) };
    Some(Network { address: address & mask, mask, bits, prefix, location: location.to_string() })
}

fn networks() -> &'static RwLock<Vec<Network>> {
    static NETWORKS: OnceLock<RwLock<Vec<Network>>> = OnceLock::new();
    NETWORKS.get_or_init(|| RwLock::new(load(DATA).unwrap_or_default()))
}
fn load(text: &str) -> Option<Vec<Network>> {
    let mut rows: Vec<_> = text.lines().filter_map(parse).collect();
    if rows.len() < 1000 { return None }
    // Keep readable names for known GCP scopes; unknown/new scopes keep the provider's region code.
    let names: HashMap<_,_> = DATA.lines().filter(|l| !l.starts_with('#')).filter_map(|l| {
        let fields: Vec<_> = l.split('\t').collect();
        (fields.len() == 4 && fields[2] == "Google Cloud").then(|| (fields[3], fields[1]))
    }).collect();
    for row in &mut rows { if let Some(name) = names.get(row.location.as_str()) { row.location = name.to_string(); } }
    rows.sort_by_key(|r| std::cmp::Reverse(r.prefix));
    Some(rows)
}

pub fn lookup(ip: IpAddr) -> Option<String> { provider(ip).or_else(|| learned().lock().unwrap().get(&canonical(ip)).cloned()) }

/// Only the provider lists: a server they don't cover is the one to ask the dashboard about.
pub fn provider(ip: IpAddr) -> Option<String> {
    let (ip, bits) = address(ip);
    networks().read().unwrap().iter().find(|n| n.bits == bits && ip & n.mask == n.address).map(|n| n.location.clone())
}

/// Where the dashboard placed servers the provider lists don't cover, for as long as PlayScope runs.
fn learned() -> &'static Mutex<HashMap<IpAddr, String>> {
    static LEARNED: OnceLock<Mutex<HashMap<IpAddr, String>>> = OnceLock::new();
    LEARNED.get_or_init(Default::default)
}
fn canonical(ip: IpAddr) -> IpAddr { match ip { IpAddr::V6(v6) => v6.to_ipv4_mapped().map_or(ip, IpAddr::V4), v4 => v4 } }

/// Remembers the dashboard's answer for a server. Kept small: a few hundred servers is weeks of play.
pub fn learn(ip: IpAddr, location: &str) {
    let mut map = learned().lock().unwrap();
    if map.len() >= 512 { map.clear() }
    map.insert(canonical(ip), location.to_string());
}

/// Cache and refresh bulk feeds on their own thread, never on a capture/sampler thread.
pub fn start_refresh(data: &Path) {
    let cache = data.join("regions.tsv");
    let cached = std::fs::read_to_string(&cache).ok().and_then(|s| load(&s));
    #[cfg(windows)] let valid_cache = cached.is_some();
    if let Some(rows) = cached {
        *networks().write().unwrap() = rows;
    }
    #[cfg(windows)]
    std::thread::spawn(move || {
        use std::time::Duration;
        let mut valid_cache = valid_cache;
        loop {
            let fresh = cache.metadata().and_then(|m| m.modified()).ok()
                .and_then(|m| m.elapsed().ok()).is_some_and(|age| age < Duration::from_secs(86400));
            if !fresh || !valid_cache {
                if let Some(text) = download() {
                    if let Some(rows) = load(&text) {
                        let tmp = cache.with_extension("tmp");
                        if std::fs::write(&tmp, &text).and_then(|_| std::fs::rename(&tmp, &cache)).is_ok() {
                            *networks().write().unwrap() = rows;
                            valid_cache = true;
                        }
                    }
                }
            }
            std::thread::sleep(Duration::from_secs(3600));
        }
    });
}

#[cfg_attr(not(windows), allow(dead_code))]
/// Rows of regions.tsv from Google Cloud's (prefix, scope) pairs and Vultr's geofeed (prefix,country,subdivision,city,postal).
fn feed_rows(google: &[(String, String)], geofeed: &str) -> String {
    let mut out = String::new();
    for (prefix, scope) in google {
        if !scope.is_empty() && scope != "global" { out += &format!("{prefix}\t{scope}\tGoogle Cloud\t{scope}\n") }
    }
    for line in geofeed.lines() {
        if line.trim().is_empty() || line.starts_with('#') { continue }
        let fields: Vec<&str> = line.split(',').map(|f| f.trim().trim_matches('"').trim()).collect();
        let field = |i: usize| fields.get(i).copied().unwrap_or("");
        if !field(3).is_empty() { out += &format!("{}\t{}, {}\tVultr\t{}\n", field(0), field(3), field(1), field(2)) }
    }
    out
}

/// Bulk provider feeds only. No game-server address, telemetry or credentials are sent.
#[cfg(windows)]
fn download() -> Option<String> {
    use crate::agent::Json;
    let how = crate::winhttp::Get { user_agent: "PlayScope-region-data/1.0 (+https://github.com/johnwatso/PlayScope)", accept: "*/*",
        timeout: std::time::Duration::from_secs(30), max: 64 << 20, redirects: true };
    let fetch = |url: &str| crate::winhttp::get(url, &how).filter(|r| r.status == 200).map(|r| String::from_utf8_lossy(&r.body).into_owned());
    let cloud = Json::parse(&fetch("https://www.gstatic.com/ipranges/cloud.json")?)?;
    let geofeed = fetch("https://geofeed.constant.com/")?;
    let Some(Json::Arr(ranges)) = cloud.get("prefixes") else { return None };
    let text = |v: Option<&Json>| match v { Some(Json::Str(s)) => s.clone(), _ => String::new() };
    let google: Vec<(String, String)> = ranges.iter().map(|r| {
        let prefix = text(r.get("ipv4Prefix"));
        (if prefix.is_empty() { text(r.get("ipv6Prefix")) } else { prefix }, text(r.get("scope")))
    }).collect();
    Some(feed_rows(&google, &geofeed))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn provider_feeds_become_rows() {
        let google = [("34.1.0.0/20".to_string(), "asia-southeast1".to_string()), ("8.8.0.0/16".to_string(), "global".to_string()),
            ("2600:1900::/35".to_string(), "us-east4".to_string()), ("1.2.3.0/24".to_string(), String::new())];
        let geofeed = "# comment\n\n45.32.0.0/20,AU,AU-NSW,Sydney,\n\"45.33.0.0/20\",\"US\",\"US-NJ\",\"Piscataway\",\"08854\"\n45.34.0.0/20,US,,,\n";
        assert_eq!(feed_rows(&google, geofeed), "34.1.0.0/20\tasia-southeast1\tGoogle Cloud\tasia-southeast1\n\
2600:1900::/35\tus-east4\tGoogle Cloud\tus-east4\n45.32.0.0/20\tSydney, AU\tVultr\tAU-NSW\n45.33.0.0/20\tPiscataway, US\tVultr\tUS-NJ\n");
    }
    #[test]
    fn captures_missing_from_the_old_prefix_list() {
        for ip in ["34.126.176.219", "34.124.131.205", "34.142.198.52", "34.21.233.214"] {
            assert_eq!(lookup(ip.parse().unwrap()).as_deref(), Some("Singapore"));
        }
        assert_eq!(lookup("34.126.206.155".parse().unwrap()).as_deref(), Some("Melbourne"));
        assert_eq!(lookup("34.81.88.3".parse().unwrap()).as_deref(), Some("Taiwan"));
        assert_eq!(lookup("149.28.165.198".parse().unwrap()).as_deref(), Some("Alexandria, AU"));
    }
    #[test]
    fn ipv6_mapped_ipv4_and_unknown_addresses() {
        assert_eq!(lookup("::ffff:34.126.176.219".parse().unwrap()).as_deref(), Some("Singapore"));
        for ip in ["127.0.0.1", "192.168.1.1", "::1", "2001:db8::1", "203.0.113.1"] {
            assert_eq!(lookup(ip.parse().unwrap()), None);
        }
        let line = DATA.lines().find(|l| !l.starts_with('#') && l.split('\t').next().unwrap().contains(':')).unwrap();
        let network = parse(line).unwrap();
        assert_eq!(lookup(IpAddr::V6((network.address as u128).into())), Some(network.location.clone()));
    }
    #[test]
    fn remembers_where_the_dashboard_placed_a_server_the_lists_miss() {
        let ip: IpAddr = "95.175.141.147".parse().unwrap();
        assert_eq!((provider(ip), lookup(ip)), (None, None));
        learn(ip, "Los Angeles, US");
        assert_eq!(lookup(ip).as_deref(), Some("Los Angeles, US"));
        assert_eq!(lookup("::ffff:95.175.141.147".parse().unwrap()).as_deref(), Some("Los Angeles, US"));
        assert_eq!(provider(ip), None);
        // The provider lists still come first.
        learn("34.126.176.219".parse().unwrap(), "Somewhere else");
        assert_eq!(lookup("34.126.176.219".parse().unwrap()).as_deref(), Some("Singapore"));
    }
    #[test]
    fn snapshot_is_valid_and_specific_cidrs_win() {
        let lines: Vec<_> = DATA.lines().filter(|l| !l.starts_with('#') && !l.is_empty()).collect();
        assert!(lines.len() > 1000);
        assert!(lines.iter().all(|l| parse(l).is_some()));
        // Same /16, different provider regions: never collapse these to an octet prefix.
        assert_ne!(lookup("34.126.176.219".parse().unwrap()), lookup("34.126.206.155".parse().unwrap()));
    }
}
