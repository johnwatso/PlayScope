//! Offline provider-declared hosting locations. Both collector and dashboard use the same snapshot.
use std::net::IpAddr;
use std::sync::{OnceLock, RwLock};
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

pub fn lookup(ip: IpAddr) -> Option<String> {
    let (ip, bits) = address(ip);
    networks().read().unwrap().iter().find(|n| n.bits == bits && ip & n.mask == n.address).map(|n| n.location.clone())
}

/// Cache and refresh bulk feeds on a separate, low-priority helper, never on a capture/sampler thread.
pub fn start_refresh(data: &Path) {
    let cache = data.join("regions.tsv");
    let cached = std::fs::read_to_string(&cache).ok().and_then(|s| load(&s));
    #[cfg(windows)] let valid_cache = cached.is_some();
    if let Some(rows) = cached {
        *networks().write().unwrap() = rows;
    }
    #[cfg(windows)]
    std::thread::spawn(move || {
        use std::os::windows::process::CommandExt;
        use std::process::{Command, Stdio};
        use std::time::Duration;
        let mut valid_cache = valid_cache;
        loop {
            let fresh = cache.metadata().and_then(|m| m.modified()).ok()
                .and_then(|m| m.elapsed().ok()).is_some_and(|age| age < Duration::from_secs(86400));
            if !fresh || !valid_cache {
                let script = include_str!("region-refresh.ps1");
                if let Ok(output) = Command::new("powershell.exe")
                    .args(["-NoProfile", "-NonInteractive", "-Command", script])
                    .creation_flags(0x08004000).stdin(Stdio::null()).stderr(Stdio::null()).output() {
                    if output.status.success() {
                        if let Ok(text) = String::from_utf8(output.stdout) {
                            if let Some(rows) = load(&text) {
                                let tmp = cache.with_extension("tmp");
                                if std::fs::write(&tmp, &text).and_then(|_| std::fs::rename(&tmp, &cache)).is_ok() {
                                    *networks().write().unwrap() = rows;
                                    valid_cache = true;
                                }
                            }
                        }
                    }
                }
            }
            std::thread::sleep(Duration::from_secs(3600));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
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
    fn snapshot_is_valid_and_specific_cidrs_win() {
        let lines: Vec<_> = DATA.lines().filter(|l| !l.starts_with('#') && !l.is_empty()).collect();
        assert!(lines.len() > 1000);
        assert!(lines.iter().all(|l| parse(l).is_some()));
        // Same /16, different provider regions: never collapse these to an octet prefix.
        assert_ne!(lookup("34.126.176.219".parse().unwrap()), lookup("34.126.206.155".parse().unwrap()));
    }
}
