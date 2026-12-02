//! One ICMP echo every five seconds, only while a match is actively sampled.
//! Never runs on the capture/UI thread. Replies are scoped to a match generation.
use std::net::IpAddr;
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

pub struct Probe {
    target: Arc<Mutex<Option<(u64, IpAddr, Instant)>>>,
    replies: mpsc::Receiver<(u64, Option<u32>)>,
    generation: u64,
}

impl Probe {
    pub fn new() -> Self {
        let target = Arc::new(Mutex::new(None::<(u64, IpAddr, Instant)>));
        let state = target.clone();
        let (send, replies) = mpsc::sync_channel(2);
        std::thread::spawn(move || {
            let mut last: Option<(u64, Instant)> = None;
            loop {
                std::thread::sleep(Duration::from_millis(250));
                let t = *state.lock().unwrap();
                let Some((id, ip, active)) = t else { continue };
                if active.elapsed() > Duration::from_secs(3) { continue }
                // Allow a full traffic interval before the first probe of a new match.
                if last.map_or(true, |(old, _)| old != id) {
                    last = Some((id, Instant::now()));
                    continue
                }
                if last.is_some_and(|(old, at)| old == id && at.elapsed() < Duration::from_secs(5)) { continue }
                last = Some((id, Instant::now()));
                let result = echo(ip);
                // A busy sampler must never block this worker or accumulate an unbounded queue.
                match send.try_send((id, result)) {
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

    pub fn poll(&self) -> Vec<Option<u32>> {
        if let Some(t) = self.target.lock().unwrap().as_mut() { t.2 = Instant::now(); }
        self.replies.try_iter().filter_map(|(id, r)| (id == self.generation).then_some(r)).collect()
    }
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

#[cfg(not(windows))]
fn echo(_: IpAddr) -> Option<u32> { None }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn late_replies_from_previous_matches_are_discarded() {
        let (send, replies) = mpsc::sync_channel(4);
        let mut probe = Probe { target: Arc::new(Mutex::new(None)), replies, generation: 0 };
        probe.start("1.1.1.1".parse().unwrap());
        send.send((1, Some(10))).unwrap();
        probe.stop();
        probe.start("8.8.8.8".parse().unwrap());
        send.send((2, Some(0))).unwrap();
        send.send((2, None)).unwrap();
        assert_eq!(probe.poll(), vec![Some(0), None]);
        assert!(probe.poll().is_empty());
        probe.stop();
        assert!(probe.target.lock().unwrap().is_none());
    }
}
