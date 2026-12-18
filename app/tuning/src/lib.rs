pub mod control;
pub mod review;
use serde::{Deserialize, Serialize};
use std::{fs, io::Write, path::Path};
pub fn save(path: &Path, value: &impl Serialize) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    let mut f = fs::File::create(&tmp)?;
    f.write_all(&serde_json::to_vec(value)?)?;
    f.sync_all()?;
    drop(f);
    fs::rename(tmp, path)
}
pub fn read<T: for<'a> Deserialize<'a>>(path: &Path) -> Option<T> {
    if path.metadata().ok()?.len() > 16 * 1024 * 1024 {
        return None;
    }
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}

use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap, VecDeque};
pub type Info = HashMap<String, String>;

/// Same sorted, unit-specific v1 schema as web/tuning.py. Driver and range data are context.
pub fn fingerprint(info: &Info) -> Option<String> {
    use serde_json::{json, Value};
    let text = |k: &str| {
        info.get(k)
            .map(|v| {
                v.split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ")
                    .to_lowercase()
            })
            .unwrap_or_default()
    };
    let model = text("gpu");
    let tuned = text("tuning_gpu");
    if model.is_empty()
        || (!tuned.is_empty() && tuned != model)
        || text("tuning_status") != "available"
        || text("tuning_mixed") == "true"
        || text("tuning_incomplete") == "true"
    {
        return None;
    }
    let vendor = if model.contains("radeon") {
        "amd"
    } else if model.contains("geforce") || model.contains("nvidia") {
        "nvidia"
    } else {
        "unknown"
    };
    let mut gpu = json!({"vendor":vendor,"model":model});
    for k in ["device_id", "subsystem_id"] {
        let raw = text(&format!("tuning_{k}"));
        let id = raw.trim_start_matches("0x");
        if !id.is_empty() && id.chars().all(|c| c.is_ascii_hexdigit()) {
            gpu[k] = json!(id)
        }
    }
    let mut settings = BTreeMap::<String, Value>::new();
    let mut known = false;
    for (k, v) in info {
        let Some(key) = k.strip_prefix("tuning_") else {
            continue;
        };
        let value = match key {
            "factory" | "auto_uv" | "auto_oc" | "auto_vram_oc" | "zero_rpm" => {
                let ok = v.parse::<bool>().ok()?;
                known |= ok;
                json!(ok)
            }
            "preset" | "memory_timing" | "fan_curve" => {
                known = true;
                json!(text(k))
            }
            _ if matches!(
                key.trim_start_matches("default_"),
                "voltage_mv"
                    | "min_frequency_mhz"
                    | "max_frequency_mhz"
                    | "vram_max_mhz"
                    | "power_limit_pct"
                    | "power_limit_mw"
                    | "min_fan"
                    | "target_fan"
                    | "acoustic_limit"
            ) =>
            {
                let x = v.parse::<f64>().ok()?;
                if !(-100000.0..=10000000.0).contains(&x) {
                    return None;
                }
                known |= !key.starts_with("default_");
                if x.fract() == 0.0 {
                    json!(x as i64)
                } else {
                    json!(x)
                }
            }
            _ => continue,
        };
        settings.insert(key.into(), value);
    }
    let canonical = json!({"detected":settings,"gpu":gpu,"manual":{},"v":1}).to_string();
    known.then(|| format!("{:x}", Sha256::digest(canonical.as_bytes())))
}

pub fn label(info: &Info) -> String {
    if fingerprint(info).is_none() {
        return "Unknown settings".into();
    }
    if info.get("tuning_factory").is_some_and(|v| v == "true") {
        return "Stock".into();
    }
    let mut parts = vec![];
    for (name, unit) in [
        ("voltage_mv", "mV"),
        ("max_frequency_mhz", "MHz GPU"),
        ("vram_max_mhz", "MHz VRAM"),
        ("power_limit_pct", "% power"),
    ] {
        let val = |prefix: &str| {
            info.get(&format!("tuning_{prefix}{name}"))
                .and_then(|v| v.parse::<i64>().ok())
        };
        if let (Some(x), Some(d)) = (val(""), val("default_")) {
            if x != d {
                parts.push(if name == "vram_max_mhz" {
                    format!("{x} {unit}")
                } else {
                    format!("{:+} {unit}", x - d)
                })
            }
        }
    }
    if let Some(t) = info
        .get("tuning_memory_timing")
        .filter(|s| *s != "default" && *s != "automatic")
    {
        parts.push(format!("{t} timing"))
    }
    if parts.is_empty() {
        "Partial settings".into()
    } else {
        parts.join(" · ")
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Snapshot {
    pub time: i64,
    pub info: Info,
    pub driver: String,
}
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Run {
    pub id: String,
    pub start: i64,
    pub end: i64,
    pub test: String,
    pub version: String,
    pub gpu: String,
    pub score: f64,
    pub graphics: bool,
    pub snapshot: Option<Snapshot>,
    pub power: Option<f64>,
    pub temp: Option<f64>,
    pub peak: Option<f64>,
    pub hotspot: Option<f64>,
    pub load: Option<f64>,
    pub clock: Option<f64>,
    pub outcome: String,
}
impl Run {
    pub fn key(&self) -> Option<String> {
        fingerprint(&self.snapshot.as_ref()?.info)
    }
    pub fn comparable(&self, other: &Self) -> bool {
        self.outcome == "Observed"
            && other.outcome == "Observed"
            && !self.version.is_empty()
            && self.version == other.version
            && self.test == other.test
            && self.graphics == other.graphics
            && self.gpu.eq_ignore_ascii_case(&other.gpu)
            && self
                .snapshot
                .as_ref()
                .zip(other.snapshot.as_ref())
                .is_some_and(|(a, b)| {
                    !a.driver.is_empty()
                        && a.driver == b.driver
                        && ["tuning_device_id", "tuning_subsystem_id", "cpu", "ram_gb"]
                            .iter()
                            .all(|k| a.info.get(*k) == b.info.get(*k))
                })
    }
}
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Session {
    pub started: i64,
    pub objective: usize,
    pub original: Snapshot,
    pub reference: Run,
    pub paused: bool,
    pub finished: bool,
    pub loss: u8,
    #[serde(default)]
    pub windows: Vec<(i64, Option<i64>)>,
}
impl Session {
    pub fn pause(&mut self, now: i64) {
        if let Some((_, end)) = self.windows.last_mut() {
            end.get_or_insert(now);
        }
        self.paused = true
    }
    pub fn resume(&mut self, now: i64) {
        if !self.finished && self.paused {
            self.windows.push((now, None));
            self.paused = false
        }
    }
    pub fn includes(&self, r: &Run) -> bool {
        (r.end <= self.started && r.key() == self.reference.key())
            || self
                .windows
                .iter()
                .any(|(a, b)| r.start >= *a && b.is_none_or(|end| r.end <= end))
    }
}
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Book {
    pub runs: VecDeque<Run>,
    pub sessions: VecDeque<Session>,
    pub snapshots: VecDeque<Snapshot>,
    pub preferences: u8,
    pub snooze: i64,
    pub incidents: VecDeque<Incident>,
    pub gameplay: VecDeque<Game>,
    pub profiles: BTreeMap<String, String>,
    pub saved: BTreeMap<String, Snapshot>,
}
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Incident {
    pub time: i64,
    pub config: Option<String>,
    pub events: String,
    pub interrupted: bool,
    pub game: String,
    pub samples: String,
}
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Game {
    pub time: i64,
    pub config: Option<String>,
    pub game: String,
    pub seconds: u64,
    pub driver: String,
    pub fps: Option<f64>,
    pub power: Option<f64>,
    pub low: Option<f64>,
}
impl Book {
    pub fn observe(&mut self, s: Snapshot) {
        while self.snapshots.len() >= 600 {
            self.snapshots.pop_front();
        }
        self.snapshots.push_back(s);
    }
    pub fn active(&self) -> Option<&Session> {
        self.sessions.back().filter(|s| !s.finished)
    }
    pub fn new_session(
        &mut self,
        now: i64,
        objective: usize,
        original: Snapshot,
        reference: Run,
        loss: u8,
    ) -> bool {
        if self.active().is_some()
            || objective >= 7
            || loss > 10
            || original.driver
                != reference
                    .snapshot
                    .as_ref()
                    .map(|s| s.driver.clone())
                    .unwrap_or_default()
            || !original
                .info
                .get("gpu")
                .is_some_and(|v| v.eq_ignore_ascii_case(&reference.gpu))
        {
            return false;
        }
        if self.sessions.len() >= 64 {
            self.sessions.pop_front();
        }
        self.sessions.push_back(Session {
            started: now,
            windows: vec![(now, None)],
            objective,
            original,
            reference,
            loss,
            ..Session::default()
        });
        true
    }
    /// A delayed file can use retained snapshots, never the settings at discovery.
    pub fn import(&mut self, mut run: Run, now: i64) -> Option<Run> {
        if self.runs.iter().any(|r| {
            !run.id.is_empty() && r.id == run.id || (r.start == run.start && r.test == run.test)
        }) {
            return None;
        }
        run.snapshot = None;
        run.outcome = "Unattributed".into();
        let before = self
            .snapshots
            .iter()
            .rev()
            .find(|s| s.time <= run.start && s.time >= run.start.saturating_sub(45));
        let after = self
            .snapshots
            .iter()
            .find(|s| s.time >= run.end && s.time <= run.end.saturating_add(45));
        if run.start <= 0
            || run.end <= run.start
            || run.end - run.start > 7200
            || run.end > now
            || !run.score.is_finite()
            || run.score <= 0.0
        {
            run.outcome = "Invalid timing or score".into();
        } else if run.id.is_empty() || run.version.is_empty() {
            run.outcome = "Missing run identity".into();
        } else if let Some((a, b)) = before.zip(after) {
            let mut last = a.time;
            let id = fingerprint(&a.info);
            let matched = self
                .snapshots
                .iter()
                .filter(|s| s.time >= a.time && s.time <= b.time)
                .all(|s| {
                    let ok = s.time >= last
                        && s.time - last <= 45
                        && s.driver == a.driver
                        && fingerprint(&s.info) == id;
                    last = s.time;
                    ok
                });
            if matched
                && id.is_some()
                && !a.driver.is_empty()
                && a.info
                    .get("gpu")
                    .is_some_and(|g| g.eq_ignore_ascii_case(&run.gpu))
            {
                run.snapshot = Some(a.clone());
                run.outcome = "Observed".into();
            } else {
                run.outcome = "Mixed or incomplete snapshots".into()
            }
        }
        // A session started before its first score binds only to its original configuration.
        if let Some(s) = self
            .sessions
            .back_mut()
            .filter(|s| !s.paused && !s.finished && s.reference.test.is_empty() && s.includes(&run))
        {
            if run.key().is_some()
                && run.key() == fingerprint(&s.original.info)
                && run
                    .snapshot
                    .as_ref()
                    .is_some_and(|snap| snap.driver == s.original.driver)
            {
                s.reference = run.clone();
            }
        }
        while self.runs.len() >= 512 {
            self.runs.pop_front();
        }
        self.runs.push_back(run.clone());
        self.runs.make_contiguous().sort_by_key(|r| r.start);
        Some(run)
    }
}
pub fn median(mut x: Vec<f64>) -> Option<f64> {
    x.retain(|v| v.is_finite());
    x.sort_by(f64::total_cmp);
    let n = x.len();
    (n > 0).then(|| (x[n / 2] + x[(n - 1) / 2]) / 2.0)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn snapshot(time: i64, v: &str) -> Snapshot {
        Snapshot {
            time,
            driver: "26.1".into(),
            info: [
                ("gpu".into(), "Radeon".into()),
                ("tuning_status".into(), "available".into()),
                ("tuning_voltage_mv".into(), v.into()),
            ]
            .into(),
        }
    }
    fn trial() -> Run {
        Run {
            start: 100,
            end: 156,
            score: 7000.,
            gpu: "Radeon".into(),
            test: "Steel Nomad".into(),
            version: "2".into(),
            id: "unique".into(),
            ..Default::default()
        }
    }
    #[test]
    fn fingerprint_v1() {
        assert_eq!(
            fingerprint(&snapshot(1, "-50").info).unwrap(),
            "097c3ce312e550cfde18d6ede8dc127fb619ea3e5657f354d64a620ad23bd6be"
        );
    }
    #[test]
    fn new_baseline_and_gaps() {
        let mut b = Book::default();
        let original = snapshot(90, "-50");
        assert!(b.new_session(
            90,
            1,
            original.clone(),
            Run {
                gpu: "Radeon".into(),
                snapshot: Some(original),
                ..Run::default()
            },
            1
        ));
        for t in [92, 120, 150, 170] {
            b.observe(snapshot(t, "-50"));
        }
        for miss in ["id", "version", "driver", "gap"] {
            let mut bad = b.clone();
            let mut r = trial();
            match miss {
                "id" => r.id.clear(),
                "version" => r.version.clear(),
                "driver" => bad.snapshots[1].driver = "changed".into(),
                _ => {
                    bad.snapshots.remove(1);
                }
            }
            assert!(bad.import(r, 5000).unwrap().key().is_none());
            assert!(bad.active().unwrap().reference.test.is_empty());
        }
        let r = b.import(trial(), 5000).unwrap();
        assert_eq!(b.active().unwrap().reference.key(), r.key());
        assert_eq!(b.active().unwrap().reference.test, "Steel Nomad");
    }
    #[test]
    fn pause_windows() {
        let mut s = Session {
            windows: vec![(90, None)],
            ..Default::default()
        };
        assert!(s.includes(&trial()));
        s.pause(110);
        assert!(!s.includes(&trial()));
        s.resume(140);
        assert!(!s.includes(&trial()));
        assert!(s.includes(&Run {
            start: 142,
            ..trial()
        }));
    }
    #[test]
    fn attribution() {
        let mut b = Book::default();
        for t in [92, 120, 150, 170] {
            b.observe(snapshot(t, "-50"));
        }
        let r = b.import(trial(), 4000).unwrap();
        assert!(r.key().is_some());
        assert!(b.import(trial(), 4000).is_none());
        assert!(b.new_session(4001, 2, snapshot(4000, "-60"), r, 2));
        let p = std::env::temp_dir().join(format!("ps-local-{}.json", std::process::id()));
        save(&p, &b).unwrap();
        assert_eq!(read::<Book>(&p).unwrap().active().unwrap().objective, 2);
        fs::remove_file(p).unwrap();
        b.runs.clear();
        b.snapshots[1] = snapshot(120, "-60");
        assert!(b.import(trial(), 4000).unwrap().key().is_none());
        let mut b = Book::default();
        assert!(b.import(trial(), 110).unwrap().key().is_none());
    }
}
