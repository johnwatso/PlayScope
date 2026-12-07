//! One ICMP echo every five seconds, only while a match is actively sampled.
//! Never runs on the capture/UI thread. Replies are scoped to a match generation.
//!
//! Many game servers never answer ping. When the first three pings of a match go unanswered, the worker
//! traces the route to the server once and, from then on, pings the last router before it that answers.
//! Those replies are marked as estimates, and a match never mixes them with real ones.
use std::net::{IpAddr, Ipv4Addr};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

/// One ping: its round trip, if answered, and whether it went to a router near the server instead.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reply { pub ms: Option<u32>, pub estimated: bool }

pub struct Probe {
    target: Arc<Mutex<Option<(u64, IpAddr, Instant)>>>,
    replies: mpsc::Receiver<(u64, Reply)>,
    generation: u64,
}

/// Unanswered pings to the server before looking for a router near it.
const TRIES_BEFORE_STAND_IN: u32 = 3;

/// What one match has learned about its server's pings.
#[derive(Default)]
struct Plan { unanswered: u32, answered: bool, searched: bool, stand_in: Option<IpAddr> }

impl Plan {
    /// Counts a ping to the server, and says whether it is time to look for a stand-in (once per match).
    fn note(&mut self, ms: Option<u32>) -> bool {
        if ms.is_some() { self.answered = true } else { self.unanswered += 1 }
        let search = !self.answered && !self.searched && self.unanswered >= TRIES_BEFORE_STAND_IN;
        if search { self.searched = true }
        search
    }
}

impl Probe {
    pub fn new() -> Self {
        let target = Arc::new(Mutex::new(None::<(u64, IpAddr, Instant)>));
        let state = target.clone();
        let (send, replies) = mpsc::sync_channel(2);
        std::thread::spawn(move || {
            let mut last: Option<(u64, Instant)> = None;
            let mut plan = Plan::default();
            loop {
                std::thread::sleep(Duration::from_millis(250));
                let t = *state.lock().unwrap();
                let Some((id, ip, active)) = t else { continue };
                if active.elapsed() > Duration::from_secs(3) { continue }
                // Allow a full traffic interval before the first probe of a new match.
                if last.map_or(true, |(old, _)| old != id) {
                    last = Some((id, Instant::now()));
                    plan = Plan::default();
                    continue
                }
                if last.is_some_and(|(old, at)| old == id && at.elapsed() < Duration::from_secs(5)) { continue }
                let reply = match plan.stand_in {
                    Some(hop) => Reply { ms: echo(hop), estimated: true },
                    None => {
                        let ms = echo(ip);
                        if plan.note(ms) { plan.stand_in = last_hop(ip) }
                        Reply { ms, estimated: false }
                    }
                };
                last = Some((id, Instant::now()));
                // A busy sampler must never block this worker or accumulate an unbounded queue.
                match send.try_send((id, reply)) {
                    Err(mpsc::TrySendError::Disconnected(_)) => break,
                    _ => {}
                }
            }
        });
        Self { target, replies, generation: 0 }
    }

    pub fn start(&mut self, ip: IpAddr) {
        self.generation += 1;
        *self.target.lock().unwrap() = Some((self.generation, ip, Instant::now()));
    }

    pub fn stop(&self) { *self.target.lock().unwrap() = None; }

    pub fn poll(&self) -> Vec<Reply> {
        if let Some(t) = self.target.lock().unwrap().as_mut() { t.2 = Instant::now(); }
        self.replies.try_iter().filter_map(|(id, r)| (id == self.generation).then_some(r)).collect()
    }
}

/// What came back from a ping sent with a short time-to-live.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Hop { Silent, Router(Ipv4Addr), Reached }

/// The last router on the way to `ip` that answers. IPv4 only; one trace per match, at most about 15 seconds.
fn last_hop(ip: IpAddr) -> Option<IpAddr> {
    let IpAddr::V4(v4) = ip else { return None };
    let mut hops = Vec::new();
    for ttl in 1..=30u8 {
        let h = hop(v4, ttl);
        hops.push(h);
        // Five quiet hops in a row: the rest of the route is filtered.
        if h == Hop::Reached || hops.iter().rev().take(5).filter(|h| **h == Hop::Silent).count() == 5 { break }
    }
    pick(&hops).map(IpAddr::V4)
}

/// The last public router in a trace. None when the server itself answered, since then it can be pinged directly.
fn pick(hops: &[Hop]) -> Option<Ipv4Addr> {
    if hops.contains(&Hop::Reached) { return None }
    hops.iter().rev().find_map(|h| match h { Hop::Router(a) if is_public(*a) => Some(*a), _ => None })
}

/// Home routers and carrier-grade NAT sit next to the player, not the server.
fn is_public(a: Ipv4Addr) -> bool {
    let [x, y, ..] = a.octets();
    !(a.is_private() || a.is_loopback() || a.is_link_local() || a.is_broadcast() || a.is_unspecified()
        || a.is_multicast() || a.is_documentation() || (x == 100 && (64..128).contains(&y)))
}

#[cfg(windows)]
fn echo(ip: IpAddr) -> Option<u32> {
    use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
    use windows_sys::Win32::NetworkManagement::IpHelper::*;
    use windows_sys::Win32::Networking::WinSock::{SOCKADDR_IN6, AF_INET6};
    unsafe {
        let handle = if ip.is_ipv4() { IcmpCreateFile() } else { Icmp6CreateFile() };
        if handle == INVALID_HANDLE_VALUE || handle.is_null() { return None }
        // u64 storage provides alignment for either Windows reply structure plus payload/error bytes.
        let mut reply = [0u64; 64];
        let data = b"PlayScope";
        let buffer = reply.as_mut_ptr().cast();
        let size = std::mem::size_of_val(&reply) as u32;
        let result = match ip {
            IpAddr::V4(a) => {
                let n = IcmpSendEcho(handle, u32::from_ne_bytes(a.octets()), data.as_ptr().cast(), data.len() as u16,
                    std::ptr::null(), buffer, size, 750);
                let r = &*(buffer as *const ICMP_ECHO_REPLY);
                (n > 0 && r.Status == 0).then_some(r.RoundTripTime)
            }
            IpAddr::V6(a) => {
                let mut source: SOCKADDR_IN6 = std::mem::zeroed();
                source.sin6_family = AF_INET6;
                let mut dest = source;
                dest.sin6_addr.u.Byte = a.octets();
                let n = Icmp6SendEcho2(handle, std::ptr::null_mut(), None, std::ptr::null(), &source, &dest,
                    data.as_ptr().cast(), data.len() as u16, std::ptr::null(), buffer, size, 750);
                let r = &*(buffer as *const ICMPV6_ECHO_REPLY_LH);
                (n > 0 && r.Status == 0).then_some(r.RoundTripTime)
            }
        };
        IcmpCloseHandle(handle);
        result
    }
}

/// A ping that expires after `ttl` routers, as tracert sends.
#[cfg(windows)]
fn hop(ip: Ipv4Addr, ttl: u8) -> Hop {
    use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
    use windows_sys::Win32::NetworkManagement::IpHelper::*;
    unsafe {
        let handle = IcmpCreateFile();
        if handle == INVALID_HANDLE_VALUE || handle.is_null() { return Hop::Silent }
        let mut reply = [0u64; 64];
        let data = b"PlayScope";
        let buffer = reply.as_mut_ptr().cast();
        let options = IP_OPTION_INFORMATION { Ttl: ttl, Tos: 0, Flags: 0, OptionsSize: 0, OptionsData: std::ptr::null_mut() };
        let n = IcmpSendEcho(handle, u32::from_ne_bytes(ip.octets()), data.as_ptr().cast(), data.len() as u16,
            &options, buffer, std::mem::size_of_val(&reply) as u32, 500);
        let r = &*(buffer as *const ICMP_ECHO_REPLY);
        let result = match (n > 0, r.Status) {
            (true, 0) => Hop::Reached,
            (true, IP_TTL_EXPIRED_TRANSIT) => Hop::Router(Ipv4Addr::from(r.Address.to_ne_bytes())),
            _ => Hop::Silent,
        };
        IcmpCloseHandle(handle);
        result
    }
}

#[cfg(not(windows))]
fn echo(_: IpAddr) -> Option<u32> { None }

#[cfg(not(windows))]
fn hop(_: Ipv4Addr, _: u8) -> Hop { Hop::Silent }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn late_replies_from_previous_matches_are_discarded() {
        let (send, replies) = mpsc::sync_channel(4);
        let mut probe = Probe { target: Arc::new(Mutex::new(None)), replies, generation: 0 };
        let real = |ms| Reply { ms, estimated: false };
        probe.start("1.1.1.1".parse().unwrap());
        send.send((1, real(Some(10)))).unwrap();
        probe.stop();
        probe.start("8.8.8.8".parse().unwrap());
        send.send((2, real(Some(0)))).unwrap();
        send.send((2, real(None))).unwrap();
        assert_eq!(probe.poll(), vec![real(Some(0)), real(None)]);
        assert!(probe.poll().is_empty());
        probe.stop();
        assert!(probe.target.lock().unwrap().is_none());
    }

    #[test]
    fn looks_for_a_stand_in_once_after_three_unanswered_pings() {
        let mut plan = Plan::default();
        assert!(!plan.note(None) && !plan.note(None));
        assert!(plan.note(None));
        assert!(!plan.note(None), "one trace per match");
    }

    #[test]
    fn a_server_that_answered_once_keeps_real_pings() {
        let mut plan = Plan::default();
        plan.note(Some(30));
        assert!((0..5).all(|_| !plan.note(None)));
    }

    #[test]
    fn stand_in_is_the_last_public_router() {
        let r = |s: &str| Hop::Router(s.parse().unwrap());
        assert_eq!(pick(&[r("192.168.1.1"), r("100.70.0.1"), r("203.0.114.9"), r("62.115.1.1"), Hop::Silent, Hop::Silent]),
            Some("62.115.1.1".parse().unwrap()));
        assert_eq!(pick(&[r("62.115.1.1"), r("10.0.0.1"), Hop::Silent]), Some("62.115.1.1".parse().unwrap()));
        assert_eq!(pick(&[r("192.168.1.1"), Hop::Silent]), None, "only the home router answered");
        assert_eq!(pick(&[r("62.115.1.1"), Hop::Reached]), None, "the server answered after all");
    }

    #[test]
    fn traces_give_up_off_windows() {
        assert_eq!(last_hop("62.115.1.1".parse().unwrap()), None);
    }
}
