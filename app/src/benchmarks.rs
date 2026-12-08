// 3DMark results. 3DMark saves every run it finishes as Documents\3DMark\3DMark-<Test>-<score>-<time>.3dmark-result,
// a zip file. Result.xml in it has the scores and each test's frame rate; Arielle.xml has when it ran, the graphics
// card and 3DMark's version. Only those values are read and sent: Arielle.xml also holds 3DMark's licence keys.
// Stress tests and feature tests have no score and are skipped.
// Pure logic tests run on any OS: rustc --edition 2021 --test src/benchmarks.rs -o /tmp/benchmarks && /tmp/benchmarks
#![allow(dead_code)]

/// 3DMark's Steam app. Its runs are benchmarks, never recorded as a play session.
pub const STEAM_APP: u32 = 223850;

#[derive(Debug, Default, PartialEq)]
pub struct Run {
    /// "Steel Nomad", "Time Spy Extreme", "Port Royal"; " (Vulkan)" is added for the Vulkan version of a test.
    pub test: String,
    pub score: f64,
    pub graphics_score: Option<f64>,
    pub cpu_score: Option<f64>,
    /// ("graphics_test_1_fps", 70.93), ("cpu_test_fps", 25.1)
    pub test_fps: Vec<(String, f64)>,
    pub start_unix: i64,
    pub end_unix: Option<i64>,
    pub gpu: String,
    pub version: String,
    pub run_id: String,
}

/// The test named in a result's file name, or None for a stress test, feature test or another file.
pub fn test_of(file_name: &str) -> Option<String> {
    let rest = file_name.strip_prefix("3DMark-")?.strip_suffix(".3dmark-result")?;
    let test = rest.split('-').next()?;
    if test.is_empty() || !test.chars().all(|c| c.is_ascii_alphanumeric()) || test.ends_with("StressTest") || test.ends_with("FeatureTest") { return None }
    Some(spaced(test))
}

/// "TimeSpyExtreme" as "Time Spy Extreme".
fn spaced(name: &str) -> String {
    let mut out = String::new();
    let mut prev: Option<char> = None;
    for c in name.chars() {
        if c.is_ascii_uppercase() && prev.is_some_and(|p| p.is_ascii_lowercase()) { out.push(' ') }
        out.push(c);
        prev = Some(c);
    }
    out
}

/// `<Name>value</Name>` pairs in one block of text, outermost tags skipped.
fn elements(block: &str) -> Vec<(&str, &str)> {
    let mut out = vec![];
    let mut at = block;
    while let Some(open) = at.find('<') {
        at = &at[open + 1..];
        let Some(end) = at.find('>') else { break };
        let name = &at[..end];
        if name.starts_with(['/', '?', '!']) || name.ends_with('/') || name.contains(' ') { at = &at[end + 1..]; continue }
        let body = &at[end + 1..];
        let close = format!("</{name}>");
        match body.find(&close) {
            Some(stop) if !body[..stop].contains('<') => { out.push((name, body[..stop].trim())); at = &body[stop + close.len()..] }
            _ => at = body,
        }
    }
    out
}

/// The scores in Result.xml: the run's own block has passIndex -1, the first pass has each test's frame rate.
fn scores(result_xml: &str, run: &mut Run) -> bool {
    let mut found = false;
    for block in result_xml.split("<result>").skip(1) {
        let block = block.split("</result>").next().unwrap_or_default();
        let els = elements(block);
        let pass = els.iter().find(|e| e.0 == "passIndex").map(|e| e.1);
        for (name, value) in els.iter().copied() {
            let Ok(v) = value.parse::<f64>() else { continue };
            if !v.is_finite() { continue }
            if name.contains("Vulkan") && !run.test.ends_with("(Vulkan)") { run.test += " (Vulkan)" }
            match pass {
                Some("-1") if name.ends_with("3DMarkScore") => { run.score = v; found = true }
                Some("-1") if name.ends_with("GraphicsScore") => run.graphics_score = Some(v),
                Some("-1") if name.ends_with("CPUScore") => run.cpu_score = Some(v),
                Some("0") if name.contains("GraphicsTest") => {
                    let n: u32 = name.rsplit("GraphicsTest").next().unwrap_or_default().parse().unwrap_or(1);
                    if (1..=4).contains(&n) { run.test_fps.push((format!("graphics_test_{n}_fps"), v)) }
                }
                // Time Spy calls it TimeSpyPerformanceCpuSection2.
                Some("0") if (name.contains("CpuSection") || name.contains("CPUTest")) && !run.test_fps.iter().any(|t| t.0 == "cpu_test_fps") =>
                    run.test_fps.push(("cpu_test_fps".into(), v)),
                _ => {}
            }
        }
    }
    found && run.score > 0.0
}

/// The value after `<name>key</name>` in Arielle.xml's name and value lists.
fn info<'a>(arielle: &'a str, key: &str) -> Option<&'a str> {
    let at = arielle.find(&format!("<name>{key}</name>"))?;
    let rest = &arielle[at..];
    let v = rest.find("<value>")? + "<value>".len();
    let end = rest[v..].find("</value>")?;
    Some(rest[v..v + end].trim())
}

/// "2026-07-21T22:43:40.331917300+12:00" as Unix seconds.
pub fn unix_time(t: &str) -> Option<i64> {
    let (date, time) = t.split_once('T')?;
    let mut d = date.split('-').map(|x| x.parse::<i64>());
    let (y, m, day) = (d.next()?.ok()?, d.next()?.ok()?, d.next()?.ok()?);
    let zone_at = time.rfind(['+', '-']).filter(|i| *i >= 8);
    let (clock, offset) = match zone_at { Some(i) => (&time[..i], &time[i..]), None => (time.trim_end_matches('Z'), "") };
    let mut c = clock.split(':');
    let (h, mi) = (c.next()?.parse::<i64>().ok()?, c.next()?.parse::<i64>().ok()?);
    let s = c.next()?.split('.').next()?.parse::<i64>().ok()?;
    let offset_secs = if offset.is_empty() { 0 } else {
        let sign = if offset.starts_with('-') { -1 } else { 1 };
        let (oh, om) = offset[1..].split_once(':')?;
        sign * (oh.parse::<i64>().ok()? * 3600 + om.parse::<i64>().ok()? * 60)
    };
    if !(1..=12).contains(&m) || !(1..=31).contains(&day) || h > 23 || mi > 59 || s > 60 { return None }
    // Days since 1970-01-01, from Howard Hinnant's days_from_civil.
    let y2 = if m <= 2 { y - 1 } else { y };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + doe - 719468;
    Some(days * 86400 + h * 3600 + mi * 60 + s - offset_secs)
}

/// One finished run, or None when it has no score, failed, or its file isn't a 3DMark result.
pub fn parse(file_name: &str, result_xml: &str, arielle_xml: &str) -> Option<Run> {
    let mut run = Run { test: test_of(file_name)?, ..Default::default() };
    // A failed or cancelled test has a non-zero status.
    if arielle_xml.split("<status code=\"").skip(1).any(|s| !s.starts_with("0\"")) { return None }
    if !scores(result_xml, &mut run) { return None }
    run.start_unix = unix_time(info(arielle_xml, "benchmark_start_time")?)?;
    run.end_unix = info(arielle_xml, "benchmark_finish_time").and_then(unix_time);
    let clean = |s: Option<&str>| s.unwrap_or_default().chars().filter(|c| !c.is_control()).take(128).collect::<String>();
    run.gpu = clean(info(arielle_xml, "adapter_name"));
    run.version = clean(info(arielle_xml, "application_version"));
    run.run_id = clean(info(arielle_xml, "benchmark_run_id"));
    Some(run)
}

/// The list of result files already sent, one file name a line, without the ones that are gone.
pub fn sent_list(text: &str, present: &[String]) -> Vec<String> {
    text.lines().map(str::trim).filter(|l| present.iter().any(|p| p == l)).map(String::from).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const RESULT: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<benchmark>
    <results>
        <result>
            <name/>
            <description/>
            <passIndex>-1</passIndex>
            <SteelNomadDx12GraphicsScore>7093</SteelNomadDx12GraphicsScore>
            <SteelNomadDx123DMarkScore>7093</SteelNomadDx123DMarkScore>
            <benchmarkRunId>52fa31a0-a768-4333-b772-a30ec93483dc</benchmarkRunId>
        </result>
        <result>
            <name/>
            <description/>
            <passIndex>0</passIndex>
            <SteelNomadDx12GraphicsScoreForPass>7093</SteelNomadDx12GraphicsScoreForPass>
            <SteelNomadDx123DMarkScoreForPass>7093</SteelNomadDx123DMarkScoreForPass>
            <SteelNomadDx12GraphicsTest>70.93</SteelNomadDx12GraphicsTest>
            <benchmarkRunId>52fa31a0-a768-4333-b772-a30ec93483dc</benchmarkRunId>
        </result>
    </results>
</benchmark>"#;

    const ARIELLE: &str = r#"<benchmark>
    <application_info>
        <info><name>application_version</name><value>2.32.8874 s64</value></info>
        <info><name>upgrade_key</name><value>not-a-real-key</value></info>
        <info><name>benchmark_run_id</name><value>52fa31a0-a768-4333-b772-a30ec93483dc</value></info>
        <info><name>benchmark_start_time</name><value>2026-10-31T12:46:02.100000000+13:00</value></info>
        <info><name>benchmark_finish_time</name><value>2026-10-31T12:48:48.142610300+13:00</value></info>
    </application_info>
    <results><result pass_index="0"><primary_result result_type="SteelNomadGt1" unit="fps">70.93</primary_result><status code="0"/></result></results>
    <settings><setting><name>adapter_name</name><value>AMD Radeon RX 9070 XT</value></setting></settings>
</benchmark>"#;

    #[test]
    fn reads_a_steel_nomad_run() {
        let run = parse("3DMark-SteelNomad-7093-20261031124848.3dmark-result", RESULT, ARIELLE).unwrap();
        assert_eq!(run.test, "Steel Nomad");
        assert_eq!(run.score, 7093.0);
        assert_eq!(run.graphics_score, Some(7093.0));
        assert_eq!(run.cpu_score, None);
        assert_eq!(run.test_fps, vec![("graphics_test_1_fps".to_string(), 70.93)]);
        assert_eq!(run.start_unix, unix_time("2026-10-30T23:46:02Z").unwrap());
        assert_eq!(run.end_unix.unwrap() - run.start_unix, 166);
        assert_eq!(run.gpu, "AMD Radeon RX 9070 XT");
        assert_eq!(run.version, "2.32.8874 s64");
        assert_eq!(run.run_id, "52fa31a0-a768-4333-b772-a30ec93483dc");
    }

    #[test]
    fn reads_time_spy_cpu_and_two_graphics_tests() {
        // As 3DMark 2.32 writes it.
        let result = r#"<results><result><passIndex>-1</passIndex><TimeSpyPerformanceGraphicsScore>25306</TimeSpyPerformanceGraphicsScore>
            <TimeSpyPerformance3DMarkScore>22721</TimeSpyPerformance3DMarkScore><TimeSpyPerformanceCPUScore>14392</TimeSpyPerformanceCPUScore></result>
            <result><passIndex>0</passIndex><TimeSpyPerformanceCPUScoreForPass>14392</TimeSpyPerformanceCPUScoreForPass>
            <TimeSpyPerformanceGraphicsTest1>159.47</TimeSpyPerformanceGraphicsTest1><TimeSpyPerformanceGraphicsTest2>149.59</TimeSpyPerformanceGraphicsTest2>
            <TimeSpyPerformanceCpuSection2>48.35</TimeSpyPerformanceCpuSection2></result></results>"#;
        let run = parse("3DMark-TimeSpy-22721-20260720201055.3dmark-result", result, ARIELLE).unwrap();
        assert_eq!(run.test, "Time Spy");
        assert_eq!((run.score, run.graphics_score, run.cpu_score), (22721.0, Some(25306.0), Some(14392.0)));
        assert_eq!(run.test_fps, vec![("graphics_test_1_fps".into(), 159.47), ("graphics_test_2_fps".into(), 149.59), ("cpu_test_fps".into(), 48.35)]);
    }

    #[test]
    fn marks_vulkan_runs() {
        let result = RESULT.replace("Dx12", "Vulkan");
        assert_eq!(parse("3DMark-SteelNomad-7000-20261031124848.3dmark-result", &result, ARIELLE).unwrap().test, "Steel Nomad (Vulkan)");
    }

    #[test]
    fn skips_stress_tests_failures_and_other_files() {
        assert_eq!(test_of("3DMark-SteelNomadStressTest-98-20261031124848.3dmark-result"), None);
        assert_eq!(test_of("3DMark-PCIExpressFeatureTest-55-20261029225301.3dmark-result"), None);
        assert_eq!(test_of("notes.txt"), None);
        assert_eq!(test_of("3DMark-TimeSpyExtreme-9000-20261031124848.3dmark-result").as_deref(), Some("Time Spy Extreme"));
        let failed = ARIELLE.replace("<status code=\"0\"/>", "<status code=\"3\"/>");
        assert!(parse("3DMark-SteelNomad-7093-20261031124848.3dmark-result", RESULT, &failed).is_none());
        assert!(parse("3DMark-SteelNomad-7093-20261031124848.3dmark-result", "<results></results>", ARIELLE).is_none());
        let no_time = ARIELLE.replace("benchmark_start_time", "other");
        assert!(parse("3DMark-SteelNomad-7093-20261031124848.3dmark-result", RESULT, &no_time).is_none());
    }

    #[test]
    fn never_reads_the_licence_key() {
        let run = parse("3DMark-SteelNomad-7093-20261031124848.3dmark-result", RESULT, ARIELLE).unwrap();
        assert!(!format!("{run:?}").contains("not-a-real-key"));
    }

    #[test]
    fn converts_times() {
        assert_eq!(unix_time("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(unix_time("2026-07-21T22:43:40.331917300+12:00"), Some(1784630620));
        assert_eq!(unix_time("2026-07-21T05:43:40-05:00"), Some(1784630620));
        assert_eq!(unix_time("yesterday"), None);
    }

    #[test]
    fn forgets_files_that_are_gone() {
        let present = vec!["a.3dmark-result".to_string()];
        assert_eq!(sent_list("a.3dmark-result\nb.3dmark-result\n", &present), present);
    }
}
