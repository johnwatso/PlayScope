//! Deterministic review of matched runs. Never supplies instructions to a hardware writer.
use crate::{label, median, Book, Run};
use std::collections::BTreeMap;

pub fn spread(rows: &[&Run]) -> f64 {
    let (min, max) = rows.iter().fold((f64::INFINITY, 0_f64), |(a, b), r| {
        (a.min(r.score), b.max(r.score))
    });
    if max > 0. {
        100. * (max - min) / max
    } else {
        0.
    }
}

fn efficiency(r: &Run) -> Option<f64> {
    Some(r.score / r.power.filter(|w| *w > 0.)?)
}

pub fn compare(rows: &[&Run], tests: &[&Run], objective: usize, loss: u8) -> String {
    let effect = |field: fn(&Run) -> Option<f64>| {
        let values = |rs: &[&Run]| {
            rs.iter()
                .filter_map(|r| field(r))
                .filter(|x| x.is_finite())
                .collect::<Vec<_>>()
        };
        let a = values(rows);
        let b = values(tests);
        if a.len() < 3 || b.len() < 3 {
            return None;
        }
        let separated =
            |left: &Vec<f64>, right: &Vec<f64>| left.iter().all(|x| right.iter().all(|y| x < y));
        let clear = separated(&a, &b) || separated(&b, &a);
        let x = median(a)?;
        (x > 0.).then_some((100. * (median(b)? / x - 1.), clear))
    };
    let Some((delta, distinct)) = effect(|r| Some(r.score)) else {
        return "Repeat the same preset until each configuration has three comparable scores."
            .into();
    };
    if spread(rows).max(spread(tests)) > 3. {
        return "Scores vary too much. Warm up, close background applications and repeat the preset.".into();
    }
    if delta < -f64::from(loss) {
        return if distinct {
            "Score loss exceeds your limit. Retest the previous configuration."
        } else {
            "Possible loss beyond your limit. Repeat both configurations."
        }
        .into();
    }
    if rows
        .iter()
        .chain(tests)
        .any(|r| r.load.is_some_and(|v| v < 80.))
    {
        return "Low average GPU load. Check the workload and frame limits before judging the result.".into();
    }
    let power = effect(|r| r.power);
    let efficiency = effect(efficiency);
    let heat = effect(|r| r.temp);
    let better = |v: Option<(f64, bool)>| v.is_some_and(|(x, sep)| sep && x >= 2.);
    let lower = |v: Option<(f64, bool)>| v.is_some_and(|(x, sep)| sep && x <= -2.);
    if objective == 5 || objective == 6 {
        return "Continue testing through gameplay. A score alone cannot validate stability or frame consistency.".into();
    }
    if objective == 4 {
        return if lower(heat) {"Lower observed temperature within your score limit. Check fan behaviour in gameplay. Noise is unmeasured."}else{"No clear thermal improvement. Check temperature coverage and repeat at the same ambient temperature."}.into();
    }
    if objective == 2 {
        let voltage = |rs: &[&Run]| {
            rs.first()?
                .snapshot
                .as_ref()?
                .info
                .get("tuning_voltage_mv")?
                .parse::<i32>()
                .ok()
        };
        if !voltage(rows)
            .zip(voltage(tests))
            .is_some_and(|(a, b)| b < a)
        {
            return "Check whether the configured voltage was reduced. Live voltage varies with load.".into();
        }
        return if lower(power) {
            "Lower measured power within your score limit. Validate in longer gameplay."
        } else {
            "No clear power saving yet. Repeat both settings with power monitoring."
        }
        .into();
    }
    if objective == 3 && !better(efficiency) {
        return "No clear efficiency gain. Repeat both settings with GPU power monitoring.".into();
    }
    if objective != 1 && better(efficiency) {
        return format!("Score per watt improved {:+.1}% within your score limit. Validate during normal gameplay.",efficiency.unwrap().0);
    }
    if distinct && delta >= 2. {
        return if better(power) || better(heat) {
            "Higher score with more power or heat. Review this trade-off before keeping the change."
        } else {
            "Higher observed score. Check power, temperatures and gameplay before keeping it."
        }
        .into();
    }
    "No clear gain. Repeat the baseline before deciding.".into()
}

pub fn summary(book: &Book, runs: &[&Run]) -> String {
    let mut groups = BTreeMap::<String, Vec<&Run>>::new();
    for r in runs {
        if let Some(key) = r.key() {
            groups.entry(key).or_default().push(r);
        }
    }
    let mut score = Vec::new();
    let mut ratios = Vec::new();
    for (key, rs) in groups {
        if rs.len() < 3
            || spread(&rs) > 3.
            || book
                .incidents
                .iter()
                .any(|i| i.config.as_ref() == Some(&key))
        {
            continue;
        }
        let name = label(&rs[0].snapshot.as_ref().unwrap().info);
        score.push((
            median(rs.iter().map(|r| r.score).collect()).unwrap(),
            name.clone(),
        ));
        let watts: Vec<_> = rs.into_iter().filter_map(efficiency).collect();
        if watts.len() >= 3 {
            ratios.push((median(watts).unwrap(), name));
        }
    }
    let best = |mut items: Vec<(f64, String)>| {
        items.sort_by(|a, b| b.0.total_cmp(&a.0));
        if items.len() < 2 {
            "insufficient data".into()
        } else if items[0].0 < items[1].0 * 1.02 {
            "too close".into()
        } else {
            items[0].1.clone()
        }
    };
    format!("{} matched runs. Highest median score · {}. Highest score/W · {}. Validate through gameplay.",runs.len(),best(score),best(ratios))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn loss_limit_and_efficiency() {
        let rows = |score, power| Run {
            score,
            power,
            ..Default::default()
        };
        let a = rows(7000., Some(300.));
        let b = rows(6910., Some(250.));
        let c = rows(6910., None);
        assert!(compare(&[&a; 3], &[&b; 3], 3, 2).contains("per watt improved"));
        assert!(compare(&[&a; 3], &[&b; 3], 3, 1).contains("loss exceeds"));
        assert!(compare(&[&a; 3], &[&c; 3], 3, 2).contains("No clear"));
        assert!(compare(&[&a; 3], &[&b; 2], 3, 2).contains("three comparable"));
        assert!(compare(&[&a; 3], &[&a; 3], 1, 2).contains("No clear"));
    }
}
