// The frame reader never touches the journal or the Windows Event Log.
// A recording window is the checkpoint. Completed windows are removed after durable enqueue.
use std::{collections::VecDeque, fs, io::Write, path::Path};

const LIMIT: usize = 64 * 1024;

fn checksum(data: &[u8]) -> u64 {
    data.iter().fold(14695981039346656037, |h, b| {
        (h ^ *b as u64).wrapping_mul(1099511628211)
    })
}

#[derive(Default)]
struct Journal {
    start: i64,
    last: i64,
    pid: u32,
    destination: u64,
    clean: bool,
    metadata: String,
    samples: VecDeque<String>,
}

impl Journal {
    fn add(&mut self, t: i64, sample: String) {
        self.last = t;
        if self.samples.len() == 90 {
            self.samples.pop_front();
        }
        self.samples.push_back(sample);
    }
    fn save(&self, path: &Path) -> std::io::Result<()> {
        let body = format!(
            "v1 {} {} {} {} {}\n{}\n{}",
            self.start,
            self.last,
            self.pid,
            self.destination,
            self.clean,
            self.metadata,
            self.samples.iter().cloned().collect::<Vec<_>>().join("|")
        );
        if body.len() > LIMIT - 32 {
            return Err(std::io::ErrorKind::InvalidData.into());
        }
        let tmp = path.with_extension("tmp");
        let mut file = fs::File::create(&tmp)?;
        write!(file, "{}\n{}", checksum(body.as_bytes()), body)?;
        file.sync_all()?;
        drop(file);
        fs::rename(tmp, path)
    }
    fn load(path: &Path) -> Option<Self> {
        if path.metadata().ok()?.len() > LIMIT as u64 {
            return None;
        }
        let text = fs::read_to_string(path).ok()?;
        let (crc, body) = text.split_once('\n')?;
        if crc.parse::<u64>().ok()? != checksum(body.as_bytes()) {
            return None;
        }
        let (header, data) = body.split_once('\n')?;
        let (metadata, rows) = data.split_once('\n')?;
        let mut it = header.strip_prefix("v1 ")?.split(' ');
        let j = Self {
            start: it.next()?.parse().ok()?,
            last: it.next()?.parse().ok()?,
            pid: it.next()?.parse().ok()?,
            destination: it.next()?.parse().ok()?,
            clean: it.next()?.parse().ok()?,
            metadata: metadata.into(),
            samples: rows.split('|').map(String::from).collect(),
        };
        (j.start > 0
            && j.last >= j.start
            && j.last - j.start <= 86400
            && j.samples.len() <= 90
            && !rows.contains(['\r', '\n']))
        .then_some(j)
    }
}

#[cfg(windows)]
mod monitor {
    use super::*;
    use crate::{data_dir, perf, push, pusher};
    use std::{
        process::{Command, Stdio},
        sync::{
            mpsc::{self, SyncSender},
            OnceLock,
        },
        time::{Duration, Instant},
    };

    enum Message {
        Tick(i64, i64, u32, String, String),
        Finish(i64, bool),
        Flush(mpsc::Sender<()>),
    }
    static TX: OnceLock<SyncSender<Message>> = OnceLock::new();

    fn config() -> Option<(push::Config, u64)> {
        let dir = data_dir();
        if dir.join("disable-stability").exists() {
            return None;
        }
        let cfg = push::parse_saved_config(&fs::read_to_string(dir.join("push.ini")).ok()?)?;
        let id = checksum(
            format!(
                "{:?}",
                (
                    &cfg.host,
                    cfg.port,
                    &cfg.path,
                    &cfg.org,
                    &cfg.bucket,
                    &cfg.pc
                )
            )
            .as_bytes(),
        );
        Some((cfg, id))
    }

    fn event_log(j: &Journal, end: i64) -> (String, bool) {
        let Some(exe) = crate::system::system32_file("WindowsPowerShell/v1.0/powershell.exe")
        else {
            return Default::default();
        };
        let mut cmd = Command::new(exe);
        perf::hidden(&mut cmd)
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                include_str!("stability.ps1"),
            ])
            .env("PS_BEGIN", j.start.to_string())
            .env("PS_END", end.to_string())
            .env("PS_GAME", j.pid.to_string())
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let Ok(mut child) = cmd.spawn() else {
            return Default::default();
        };
        let Some(out) = child.stdout.take() else {
            return Default::default();
        };
        let reader = std::thread::spawn(move || {
            use std::io::Read;
            let mut text = String::new();
            let _ = out.take(32768).read_to_string(&mut text);
            text
        });
        let timer = Instant::now();
        while matches!(child.try_wait(), Ok(None)) && timer.elapsed() < Duration::from_secs(15) {
            std::thread::sleep(Duration::from_millis(100));
        }
        let _ = child.kill();
        let _ = child.wait();
        let text = reader.join().unwrap_or_default();
        let events: Vec<_> = text
            .lines()
            .filter(|s| {
                s.len() < 64
                    && s.matches(',').count() == 2
                    && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b',')
            })
            .collect();
        (
            events
                .iter()
                .take(128)
                .copied()
                .collect::<Vec<_>>()
                .join("|"),
            events.len() <= 128 && text.lines().any(|s| s == "complete"),
        )
    }

    fn process(path: &Path) {
        let Some(j) = Journal::load(path) else {
            let _ = fs::remove_file(path);
            return;
        };
        let now = chrono::Utc::now().timestamp();
        if data_dir().join("disable-stability").exists() {
            let _ = fs::remove_file(path);
            return;
        };
        if now < j.start || now - j.last > 7 * 86400 {
            let _ = fs::remove_file(path);
            return;
        }
        let end = if j.clean {
            j.last
        } else {
            now.min(j.last + 3600)
        };
        let (events, complete) = event_log(&j, end);
        let meta = perf::kv(&j.metadata);
        let samples = j.samples.into_iter().collect::<Vec<_>>().join("|");
        crate::assistant::incident(j.start, &meta, &events, !j.clean, &samples);
        let Some((cfg, destination)) = config().filter(|(_, id)| *id == j.destination) else {
            let _ = fs::remove_file(path);
            return;
        };
        let _ = destination;
        use push::F::*;
        let mut fields = vec![
            ("last_unix", Some(I(j.last))),
            ("recovered", Some(I((!j.clean) as i64))),
            ("covered", Some(I(complete as i64))),
            ("events", Some(S(&events))),
        ];
        let diagnostics = perf::diagnostic_fields(&meta);
        if !j.clean {
            fields.push(("samples", Some(S(&samples))));
            for k in ["game", "gpu", "gpu_driver"] {
                fields.push((k, meta.get(k).map(|v| S(v))));
            }
            for (k, v) in &diagnostics {
                if k.starts_with("tuning_") {
                    fields.push((k, Some(S(v))));
                }
            }
        }
        if let Some(row) = push::line("playscope_stability", &[], &fields, j.start) {
            if config().is_some_and(|(current, _)| current == cfg)
                && pusher().persist(&cfg, row).is_ok()
            {
                let _ = fs::remove_file(path);
            }
        }
    }

    pub fn start() {
        let (tx, rx) = mpsc::sync_channel(32);
        if TX.set(tx).is_err() {
            return;
        }
        std::thread::spawn(move || {
            let dir = data_dir().join("stability");
            if fs::create_dir_all(&dir).is_err() {
                return;
            }
            let (work, jobs) = mpsc::sync_channel::<std::path::PathBuf>(16);
            std::thread::spawn(move || {
                for file in jobs {
                    process(&file)
                }
            });
            let mut files: Vec<_> = fs::read_dir(&dir)
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|x| x == "journal"))
                .collect();
            files.sort();
            let mut pending = VecDeque::from(files);
            while pending.len() > 12 {
                let _ = fs::remove_file(pending.pop_front().unwrap());
            }
            for file in &pending {
                let _ = work.try_send(file.clone());
            }
            let mut j = Journal::default();
            let path = |ts| dir.join(format!("{ts}.journal"));
            for msg in rx {
                match msg {
                    Message::Tick(start, t, pid, meta, row) => {
                        if start != j.start {
                            j = Journal {
                                start,
                                destination: if data_dir().join("disable-stability").exists() {
                                    0
                                } else {
                                    config().map(|c| c.1).unwrap_or(1)
                                },
                                ..Default::default()
                            };
                        }
                        if j.destination == 0 {
                            continue;
                        }
                        if j.pid != 0 && j.pid != pid {
                            j.pid = u32::MAX
                        } else {
                            j.pid = pid
                        }
                        j.metadata = meta;
                        j.add(t, row);
                        if j.samples.len() == 1 || (t - start) % 10 == 0 {
                            let _ = j.save(&path(start));
                        }
                    }
                    Message::Finish(start, keep) if start == j.start && j.destination != 0 => {
                        let file = path(start);
                        j.clean = true;
                        if keep && j.save(&file).is_ok() {
                            pending.push_back(file.clone());
                            while pending.len() > 12 {
                                let _ = fs::remove_file(pending.pop_front().unwrap());
                            }
                            let _ = work.try_send(file);
                        } else {
                            let _ = fs::remove_file(file);
                        }
                        j = Journal::default();
                    }
                    Message::Flush(ack) => {
                        let _ = ack.send(());
                    }
                    _ => {}
                }
            }
        });
    }
    pub fn tick(start: i64, game: &str, p: &perf::Session, second: &perf::Second) {
        let Some(tx) = TX.get() else { return };
        let info = p.info();
        let scrub = |s: &str| {
            s.chars()
                .filter(|c| !c.is_control())
                .take(128)
                .collect::<String>()
        };
        let mut meta = format!(
            "game={}\tgpu={}\tgpu_driver={}",
            scrub(game),
            scrub(info.get("gpu").map_or("", String::as_str)),
            scrub(&perf::driver_version(&info))
        );
        for (k, v) in perf::diagnostic_fields(&info) {
            if k.starts_with("tuning_") {
                meta.push_str(&format!("\t{k}={v}"));
            }
        }
        let t = chrono::Utc::now().timestamp();
        let mut row = t.to_string();
        for v in [second.fps, second.max_ms.map(f64::from)]
            .into_iter()
            .chain(
                [
                    "gpu_load",
                    "gpu_temp",
                    "gpu_hotspot",
                    "gpu_memory_temp",
                    "gpu_power",
                    "gpu_clock",
                    "gpu_mem_clock",
                    "gpu_voltage",
                    "cpu_temp",
                    "cpu_power",
                    "cpu_load",
                    "gpu_fan_rpm",
                    "gpu_fan_pct",
                ]
                .iter()
                .map(|k| second.sensors.get(*k).copied()),
            )
        {
            row.push(',');
            if let Some(x) = v.filter(|x| x.is_finite() && x.abs() < 1e6) {
                row.push_str(&format!("{x:.3}"));
            }
        }
        let _ = tx.try_send(Message::Tick(start, t, p.pid, meta, row));
    }
    pub fn finish(start: i64, keep: bool) {
        if let Some(tx) = TX.get() {
            let _ = tx.send(Message::Finish(start, keep));
        }
    }
    pub fn flush() {
        let (ack, rx) = mpsc::channel();
        if let Some(tx) = TX.get() {
            let _ = tx.send(Message::Flush(ack));
            let _ = rx.recv_timeout(Duration::from_secs(2));
        }
    }
}
#[cfg(windows)]
pub use monitor::*;

#[test]
fn bounded_recovery_and_clean_close() {
    let path = std::env::temp_dir().join(format!("ps-recovery-{}.journal", std::process::id()));
    let mut j = Journal {
        start: 100,
        pid: 12,
        ..Default::default()
    };
    for i in 100..210 {
        j.add(i, i.to_string());
    }
    j.save(&path).unwrap();
    let mut recovered = Journal::load(&path).unwrap();
    assert!(!recovered.clean);
    assert_eq!(recovered.samples.len(), 90);
    assert_eq!(recovered.samples[0], "120");
    recovered.clean = true;
    recovered.save(&path).unwrap();
    assert!(Journal::load(&path).unwrap().clean);
    let mut bytes = fs::read(&path).unwrap();
    bytes[10] ^= 1;
    fs::write(&path, &bytes).unwrap();
    assert!(Journal::load(&path).is_none());
    fs::write(&path, &bytes[..9]).unwrap();
    assert!(Journal::load(&path).is_none());
    fs::remove_file(path).unwrap();
}
