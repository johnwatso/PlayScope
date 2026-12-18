//! No network, shell, driver handle or persisted authorisation. The only enabled writer is a simulator.
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};
pub type Values = BTreeMap<String, i32>;
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Device {
    pub id: String,
    pub driver: String,
    pub values: Values,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Capability {
    pub range: Option<(i32, i32, Option<i32>)>,
    pub unit: &'static str,
    pub current: Option<i32>,
    pub default: Option<i32>,
    pub writable: bool,
    pub restorable: bool,
    pub dependency: &'static str,
}
pub fn discover(info: &std::collections::HashMap<String, String>) -> BTreeMap<String, Capability> {
    let mut out = BTreeMap::new();
    for (key, unit) in [
        ("voltage_mv", "mV"),
        ("min_frequency_mhz", "MHz"),
        ("max_frequency_mhz", "MHz"),
        ("vram_max_mhz", "MHz"),
        ("power_limit_pct", "%"),
        ("power_limit_mw", "mW"),
        ("min_fan", "driver units"),
        ("target_fan", "driver units"),
        ("acoustic_limit", "driver units"),
    ] {
        let range = info.get(&format!("range_{key}")).and_then(|v| {
            let mut fields = v.split(':');
            let lo = fields.next()?.parse::<i32>().ok()?;
            let hi = fields.next()?.parse::<i32>().ok()?;
            let step = fields.next()?.parse::<i32>().ok().filter(|s| *s > 0);
            (lo <= hi && fields.next().is_none()).then_some((lo, hi, step))
        });
        let read = |prefix: &str| {
            info.get(&format!("tuning_{prefix}{key}"))
                .and_then(|v| v.parse().ok())
        };
        out.insert(
            key.into(),
            Capability {
                range,
                current: read(""),
                default: read("default_"),
                unit,
                writable: false,
                restorable: false,
                dependency: "Driver mode and rollback require physical validation",
            },
        );
    }
    out
}

pub struct Health {
    pub at: u64,
    pub temperature: Option<f64>,
    pub power: Option<f64>,
    pub rendering: bool,
    pub healthy: bool,
}
pub trait Provider {
    fn snapshot(&self) -> Device;
    fn capability(&self, key: &str) -> Option<Capability>;
    fn health(&self) -> Health;
    fn set(&mut self, key: &str, value: i32) -> bool;
    fn restore(&mut self, device: &Device) -> bool;
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mode {
    Manual,
    Assisted,
    Automatic,
}
pub struct Consent {
    pub mode: Mode,
    pub key: String,
    pub limits: (i32, i32),
    pub deadline: u64,
    pub tests: u32,
    pub max_temp: f64,
    pub max_power: f64,
    pub allow_power_raise: bool,
}
#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Stage {
    Ready,
    AwaitingRun,
    Paused,
    Stopped,
    Recovery,
}
#[derive(Serialize, Deserialize)]
pub struct Recovery {
    pub original: Device,
    pub before: Device,
    pub proposed: Device,
}
pub struct Controller<P: Provider> {
    pub provider: P,
    pub stage: Stage,
    pub original: Device,
    pub verified: Device,
    consent: Consent,
    capability: Capability,
    seen: BTreeSet<i32>,
    run_ids: BTreeSet<String>,
}
type Result<T> = std::result::Result<T, &'static str>;
impl<P: Provider> Controller<P> {
    pub fn authorize(provider: P, consent: Consent, now: u64) -> Result<Self> {
        let d = provider.snapshot();
        let cap = provider
            .capability(&consent.key)
            .ok_or("Unavailable control")?;
        let (lo, hi, step) = cap.range.ok_or("No supported range")?;
        let (a, b) = consent.limits;
        if !cap.restorable
            || !cap.writable
            || consent.mode == Mode::Manual
            || consent.tests == 0
            || consent.deadline <= now
            || d.id.is_empty()
            || d.driver.is_empty()
            || !d.values.contains_key(&consent.key)
            || a > b
            || a < lo
            || b > hi
            || !step.is_some_and(|s| s > 0)
            || !consent.max_temp.is_finite()
            || !consent.max_power.is_finite()
            || consent.max_temp <= 0.0
            || consent.max_power <= 0.0
        {
            return Err("Unsupported or invalid authorisation");
        }
        let seen = BTreeSet::from([d.values[&consent.key]]);
        let c = Self {
            provider,
            stage: Stage::Ready,
            original: d.clone(),
            verified: d,
            consent,
            capability: cap,
            seen,
            run_ids: Default::default(),
        };
        c.check(now)?;
        Ok(c)
    }
    fn check(&self, now: u64) -> Result<()> {
        let h = self.provider.health();
        let c = &self.consent;
        if now >= c.deadline
            || !h.healthy
            || h.rendering
            || h.at > now
            || now - h.at > 3
            || !h.temperature.is_some_and(|v| v > 0.0 && v < c.max_temp)
            || !h.power.is_some_and(|v| v > 0.0 && v < c.max_power)
        {
            return Err("Health, rendering or time guard");
        }
        let mut cap = self
            .provider
            .capability(&c.key)
            .ok_or("Missing capability")?;
        cap.current = self.capability.current;
        if self.provider.snapshot() != self.verified || cap != self.capability {
            return Err("External change");
        }
        Ok(())
    }
    pub fn apply(&mut self, value: i32, now: u64, confirmed: bool, path: &Path) -> Result<()> {
        if self.stage != Stage::Ready || path.exists() && self.verified == self.original {
            return Err("Not ready or outstanding recovery");
        }
        if let Err(e) = self.check(now) {
            self.stage = Stage::Paused;
            return Err(e);
        }
        let c = &self.consent;
        let (lo, _, step) = self.capability.range.unwrap();
        if c.tests == 0
            || (c.mode == Mode::Assisted && !confirmed)
            || !(c.limits.0..=c.limits.1).contains(&value)
            || (i64::from(value) - i64::from(lo)) % i64::from(step.unwrap()) != 0
            || self.seen.contains(&value)
        {
            return Err("Outside consent, duplicate or unsupported increment");
        }
        let default = self.capability.default.ok_or("Missing default")?;
        if c.key == "voltage_mv" && value > default
            || c.key.starts_with("power_limit") && value > default && !c.allow_power_raise
        {
            return Err("Above default");
        }
        let mut proposed = self.verified.clone();
        proposed.values.insert(c.key.clone(), value);
        let recovery = Recovery {
            original: self.original.clone(),
            before: self.verified.clone(),
            proposed: proposed.clone(),
        };
        crate::save(path, &recovery).map_err(|_| "Journal unavailable")?;
        self.seen.insert(value);
        if !self.provider.set(&c.key, value) || self.provider.snapshot() != proposed {
            self.rollback(path)?;
            return Err("Write failed verification");
        }
        self.verified = proposed;
        self.stage = Stage::AwaitingRun;
        Ok(())
    }
    pub fn completed(&mut self, run_id: &str, now: u64, attributed: bool) -> Result<()> {
        if self.stage != Stage::AwaitingRun
            || run_id.is_empty()
            || !attributed
            || !self.run_ids.insert(run_id.into())
        {
            return Err("No new attributable result");
        }
        if let Err(e) = self.check(now) {
            self.stage = Stage::Paused;
            return Err(e);
        }
        self.consent.tests -= 1;
        self.stage = if self.consent.tests == 0 {
            Stage::Stopped
        } else {
            Stage::Ready
        };
        Ok(())
    }
    pub fn rollback(&mut self, path: &Path) -> Result<()> {
        self.stage = Stage::Recovery;
        let d = self.provider.snapshot();
        if d.id != self.original.id
            || d.driver != self.original.driver
            || self.provider.health().rendering
        {
            return Err("Recovery requires local review");
        }
        if d != self.original
            && (!self.provider.restore(&self.original) || self.provider.snapshot() != self.original)
        {
            return Err("Rollback could not be verified");
        }
        self.verified = self.original.clone();
        if path.exists() {
            std::fs::remove_file(path).map_err(|_| "Journal cleanup failed")?;
        }
        self.stage = Stage::Stopped;
        Ok(())
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Fault {
    None,
    FailedWrite,
    PartialWrite,
    Clamp,
    DriverReset,
    Timeout,
    Rollback,
    Hot,
    Stale,
    Missing,
    Rendering,
    DriverUpdate,
    External,
}
pub struct Sim {
    pub device: Device,
    pub fault: Fault,
    pub now: u64,
    pub writable: bool,
}
impl Sim {
    pub fn radeon() -> Self {
        Self {
            device: Device {
                id: "SIM RX 9070 XT".into(),
                driver: "simulation".into(),
                values: [
                    ("voltage_mv".into(), 0),
                    ("vram_max_mhz".into(), 2500),
                    ("power_limit_pct".into(), 0),
                ]
                .into(),
            },
            fault: Fault::None,
            now: 10,
            writable: true,
        }
    }
    pub fn partial() -> Self {
        let mut sim = Self::radeon();
        sim.device.id = "SIM partial power only".into();
        sim.device.values.retain(|k, _| k == "power_limit_pct");
        sim
    }
    pub fn monitoring_only() -> Self {
        let mut sim = Self::partial();
        sim.device.id = "SIM GeForce".into();
        sim.writable = false;
        sim
    }
    pub fn benchmark(&self) -> (f64, f64) {
        let v = -f64::from(*self.device.values.get("voltage_mv").unwrap_or(&0));
        let mem = f64::from(*self.device.values.get("vram_max_mhz").unwrap_or(&2500)) - 2500.;
        (
            7000.0 + v.min(40.0) * 3.5 - (v - 60.0).max(0.0) * 15.0 + mem.min(100.0)
                - (mem - 100.0).max(0.0) * 3.0,
            300.0 - v * 0.4,
        )
    }
}
impl Provider for Sim {
    fn snapshot(&self) -> Device {
        let mut d = self.device.clone();
        if self.fault == Fault::DriverUpdate {
            d.driver = "changed".into()
        }
        if self.fault == Fault::External {
            d.values.insert("power_limit_pct".into(), -1);
        }
        d
    }
    fn capability(&self, k: &str) -> Option<Capability> {
        self.device.values.get(k)?;
        let (range, default, unit) = match k {
            "voltage_mv" => ((-100, 10, Some(5)), 0, "mV"),
            "vram_max_mhz" => ((2500, 2800, Some(10)), 2500, "MHz"),
            "power_limit_pct" => ((-10, 10, Some(1)), 0, "%"),
            _ => return None,
        };
        Some(Capability {
            range: Some(range),
            default: Some(default),
            current: self.device.values.get(k).copied(),
            unit,
            writable: self.writable,
            restorable: self.writable,
            dependency: "simulation only",
        })
    }
    fn health(&self) -> Health {
        Health {
            at: if self.fault == Fault::Stale {
                0
            } else {
                self.now
            },
            temperature: match self.fault {
                Fault::Missing => None,
                Fault::Hot => Some(105.0),
                _ => Some(65.0),
            },
            power: Some(260.0),
            rendering: self.fault == Fault::Rendering,
            healthy: self.fault != Fault::Timeout,
        }
    }
    fn set(&mut self, k: &str, v: i32) -> bool {
        if !self.writable || self.capability(k).is_none() || self.fault == Fault::FailedWrite {
            return false;
        }
        if self.fault == Fault::PartialWrite {
            self.device.values.insert("vram_max_mhz".into(), 2450);
        }
        self.device.values.insert(
            k.into(),
            match self.fault {
                Fault::Clamp => v + 1,
                Fault::DriverReset => 0,
                _ => v,
            },
        );
        true
    }
    fn restore(&mut self, d: &Device) -> bool {
        if self.fault == Fault::Rollback {
            return false;
        }
        self.device = d.clone();
        true
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn grant() -> Consent {
        Consent {
            mode: Mode::Automatic,
            key: "voltage_mv".into(),
            limits: (-70, 5),
            deadline: 90,
            tests: 2,
            max_temp: 85.,
            max_power: 330.,
            allow_power_raise: false,
        }
    }
    fn path(label: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("sim-{}-{label}.json", std::process::id()))
    }
    #[test]
    fn consent_and_rollback() {
        let p = path("consent");
        let mut c = Controller::authorize(
            Sim::radeon(),
            Consent {
                mode: Mode::Assisted,
                ..grant()
            },
            10,
        )
        .unwrap();
        for (v, ok) in [(-20, false), (-11, true), (-80, true), (5, true)] {
            assert!(c.apply(v, 10, ok, &p).is_err());
        }
        c.apply(-20, 10, true, &p).unwrap();
        assert_eq!(crate::read::<Recovery>(&p).unwrap().original, c.original);
        assert!(c.completed("invalid", 10, false).is_err());
        c.completed("1", 10, true).unwrap();
        c.apply(-30, 10, true, &p).unwrap();
        assert!(c.completed("1", 10, true).is_err());
        c.completed("2", 10, true).unwrap();
        assert_eq!(c.stage, Stage::Stopped);
        c.provider.fault = Fault::Rollback;
        assert!(c.rollback(&p).is_err());
        assert!(p.exists());
        c.provider.fault = Fault::None;
        c.rollback(&p).unwrap();
        assert!(!p.exists());
    }
    #[test]
    fn capability_scoping() {
        let power = || Consent {
            key: "power_limit_pct".into(),
            limits: (-5, 0),
            ..grant()
        };
        assert!(Controller::authorize(Sim::partial(), grant(), 10).is_err());
        assert!(Controller::authorize(Sim::monitoring_only(), power(), 10).is_err());
        let mut controller = Controller::authorize(Sim::partial(), power(), 10).unwrap();
        let p = path("partial");
        controller.apply(-1, 10, false, &p).unwrap();
        controller.rollback(&p).unwrap();
        assert_eq!(controller.verified, controller.original);
    }
    #[test]
    fn fail_closed() {
        for f in [
            Fault::External,
            Fault::DriverUpdate,
            Fault::Missing,
            Fault::Hot,
            Fault::Rendering,
            Fault::Timeout,
            Fault::Stale,
            Fault::Clamp,
            Fault::PartialWrite,
            Fault::FailedWrite,
            Fault::DriverReset,
        ] {
            let mut c = Controller::authorize(Sim::radeon(), grant(), 10).unwrap();
            c.provider.fault = f;
            assert!(c.apply(-20, 10, false, &path("failure")).is_err());
            assert_eq!(c.provider.device, c.original);
        }
        let mut limited = Sim::radeon();
        limited.writable = false;
        assert!(Controller::authorize(limited, grant(), 10).is_err());
        assert!(Controller::authorize(
            Sim::radeon(),
            Consent {
                mode: Mode::Manual,
                ..grant()
            },
            10
        )
        .is_err());
        assert!(Controller::authorize(Sim::radeon(), grant(), 90).is_err());
        let mut c = Controller::authorize(
            Sim::radeon(),
            Consent {
                key: "power_limit_pct".into(),
                limits: (0, 10),
                ..grant()
            },
            10,
        )
        .unwrap();
        assert!(c.apply(1, 10, true, &path("power")).is_err());
    }
}

/// Deterministic lab workload. These bounds belong to the synthetic device only.
pub struct Lab {
    controller: Controller<Sim>,
    pub history: Vec<(i32, f64, f64)>,
    pub next: Option<i32>,
    pub paused: bool,
    pub automatic: bool,
    pub message: String,
    stride: i32,
    path: std::path::PathBuf,
}
impl Lab {
    pub fn begin(automatic: bool, now: u64, path: std::path::PathBuf) -> Result<Self> {
        if path.exists() {
            return Err("Previous simulation interrupted. Discard its simulated journal first.");
        }
        let mut sim = Sim::radeon();
        sim.now = now;
        let controller = Controller::authorize(
            sim,
            Consent {
                mode: if automatic {
                    Mode::Automatic
                } else {
                    Mode::Assisted
                },
                key: "voltage_mv".into(),
                limits: (-70, 0),
                deadline: now + 300,
                tests: 8,
                max_temp: 85.,
                max_power: 330.,
                allow_power_raise: false,
            },
            now,
        )?;
        Ok(Self {
            controller,
            history: vec![(0, 7000., 300.)],
            next: Some(-10),
            paused: false,
            automatic,
            message: "Baseline measured. Reduce simulated power while retaining the score.".into(),
            stride: 10,
            path,
        })
    }
    pub fn stop(&mut self) -> Result<()> {
        self.next = None;
        self.controller.rollback(&self.path)?;
        self.message = "Stopped. Original simulation settings restored and verified.".into();
        Ok(())
    }
    pub fn advance(&mut self, now: u64, clicked: bool) -> Result<()> {
        if self.paused {
            return Err("Paused");
        }
        let v = self.next.ok_or("Complete")?;
        self.controller.provider.now = now;
        if !self.automatic && !clicked {
            return Err("Explicit confirmation required");
        }
        if let Err(e) = self.controller.apply(v, now, clicked, &self.path) {
            self.next = None;
            if self.controller.stage != Stage::Paused {
                self.controller.rollback(&self.path)?;
            }
            return Err(e);
        }
        let (score, power) = self.controller.provider.benchmark();
        self.controller.completed(&format!("lab-{v}"), now, true)?;
        let (_, old, w) = *self.history.last().unwrap();
        self.history.push((v, score, power));
        let gain = (score / power) / (old / w) - 1.;
        let step = self.controller.capability.range.unwrap().2.unwrap();
        self.stride = if gain > 0.015 { 2 * step * 2 } else { step };
        let next = v - self.stride;
        if score < old * 0.99
            || gain < 0.005
            || next < self.controller.consent.limits.0
            || self.controller.stage == Stage::Stopped
        {
            self.stop()?;
            let best = self
                .history
                .iter()
                .max_by(|a, b| (a.1 / a.2).total_cmp(&(b.1 / b.2)))
                .unwrap();
            self.message=format!("Simulation complete. Best measured efficiency at {} mV. Original settings restored.",best.0);
        } else {
            self.next = Some(next);
            self.message=format!("{v} mV verified. Score {score:.0}, power {power:.0} W. Efficiency {:+.1}%. Next {next} mV.",gain*100.);
        }
        Ok(())
    }
}
#[cfg(test)]
mod scenarios {
    use super::*;
    #[test]
    fn bounded_search() {
        for automatic in [false, true] {
            let p = std::env::temp_dir().join(format!(
                "sim-search-{}-{automatic}.json",
                std::process::id()
            ));
            let mut lab = Lab::begin(automatic, 0, p.clone()).unwrap();
            if !automatic {
                assert!(lab.advance(1, false).is_err());
            }
            lab.paused = true;
            assert!(lab.advance(1, true).is_err());
            lab.paused = false;
            lab.advance(1, true).unwrap();
            assert!(Lab::begin(true, 2, p.clone()).is_err());
            while lab.next.is_some() {
                lab.advance(2, !automatic).unwrap();
            }
            assert!(lab.history.len() <= 9 && !p.exists());
            assert!(lab.history.iter().all(|(v, _, _)| *v >= -70));
            assert_eq!(lab.controller.provider.device, lab.controller.original);
        }
    }
    #[test]
    fn performance_is_not_monotone() {
        let mut s = Sim::radeon();
        let base = s.benchmark();
        s.set("voltage_mv", -40);
        let undervolt = s.benchmark();
        assert!(undervolt.1 < base.1 && undervolt.0 > base.0);
        s.set("voltage_mv", -50);
        assert_eq!(s.benchmark().0, undervolt.0);
        s.set("voltage_mv", -90);
        assert!(s.benchmark().0 < base.0);
        s.set("vram_max_mhz", 2600);
        let best = s.benchmark();
        s.set("vram_max_mhz", 2700);
        assert!(s.benchmark().0 < best.0);
    }
}
