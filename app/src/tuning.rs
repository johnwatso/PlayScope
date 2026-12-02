//! Classify driver-reported GPU settings, never live voltage or installed tools.
use std::collections::HashMap;

pub fn detected(info: &HashMap<String, String>) -> String {
    if info.get("tuning_status").map(String::as_str) != Some("available") { return "unknown".into() }
    if let (Some(gpu), Some(tuned)) = (info.get("gpu"), info.get("tuning_gpu")) {
        if !gpu.eq_ignore_ascii_case(tuned) { return "unknown".into() }
    }
    let flag = |key| info.get(key).is_some_and(|v| v == "true");
    // Factory state is authoritative; inactive manual interfaces can retain saved values.
    if flag("tuning_factory") { return "stock".into() }
    let difference = |current, default| -> Option<i64> {
        let c: i64 = info.get(current)?.parse().ok()?;
        let d: i64 = info.get(default)?.parse().ok()?;
        c.checked_sub(d)
    };
    let uv = flag("tuning_auto_uv") || difference("tuning_voltage_mv", "tuning_default_voltage_mv").is_some_and(|d| d < 0);
    let oc = flag("tuning_auto_oc") || flag("tuning_auto_vram_oc")
        || difference("tuning_max_frequency_mhz", "tuning_default_max_frequency_mhz").is_some_and(|d| d > 0)
        || difference("tuning_vram_max_mhz", "tuning_default_vram_max_mhz").is_some_and(|d| d > 0);
    match (oc, uv) {
        (true, true) => "overclock + undervolt".into(),
        (true, false) => "overclock".into(),
        (false, true) => "undervolt".into(),
        _ => info.get("tuning_preset").map(|p| format!("preset: {p}"))
            .unwrap_or_else(|| if info.get("tuning_factory").is_some_and(|v| v == "false") { "custom tuning" } else { "unknown" }.into()),
    }
}

pub fn profile(configured: &str, info: &HashMap<String, String>) -> String {
    if configured.is_empty() || configured.eq_ignore_ascii_case("auto") { detected(info) }
    else { configured.replace([',', '"'], " ") }
}

/// Runs before UI/ETW initialization; the parent captures stdout and imposes a deadline.
#[cfg(windows)]
pub fn probe() {
    extern "C" { fn playscope_amd_snapshot(buf: *mut u8, cap: usize); }
    let mut buf = [0u8; 8192];
    unsafe { playscope_amd_snapshot(buf.as_mut_ptr(), buf.len()); }
    let end = buf.iter().position(|b| *b == 0).unwrap_or(buf.len());
    println!("{}", String::from_utf8_lossy(&buf[..end]));
}

#[cfg(test)]
mod tests {
    use super::*;
    fn info(fields: &[(&str, &str)]) -> HashMap<String, String> {
        std::iter::once(("tuning_status", "available")).chain(fields.iter().copied()).map(|(k,v)| (k.into(),v.into())).collect()
    }
    #[test]
    fn distinguishes_factory_auto_and_combined_tuning() {
        for (fields, expected) in [
            (vec![("tuning_factory", "true")], "stock"),
            (vec![("tuning_auto_uv", "true")], "undervolt"),
            (vec![("tuning_auto_vram_oc", "true")], "overclock"),
            (vec![("tuning_auto_oc", "true"), ("tuning_auto_uv", "true")], "overclock + undervolt"),
            (vec![("tuning_factory", "false")], "custom tuning"),
        ] { assert_eq!(detected(&info(&fields)), expected); }
    }
    #[test]
    fn compares_manual_settings_to_reported_defaults_including_offsets() {
        for (voltage, default) in [("1050", "1150"), ("-80", "0")] {
            let mut data = info(&[("tuning_voltage_mv", voltage), ("tuning_default_voltage_mv", default)]);
            assert_eq!(detected(&data), "undervolt");
            data.extend(info(&[("tuning_max_frequency_mhz", "3100"), ("tuning_default_max_frequency_mhz", "2900")]));
            assert_eq!(detected(&data), "overclock + undervolt");
        }
    }
    #[test]
    fn never_guesses_from_low_voltage_or_a_running_tool() {
        let data = info(&[("gpu_voltage", "0.7"), ("tools_running", "MSI Afterburner"), ("tuning_voltage_mv", "900")]);
        assert_eq!(detected(&data), "unknown");
        assert_eq!(profile("auto", &HashMap::new()), "unknown");
        assert_eq!(profile("my UV", &data), "my UV");
        assert_eq!(profile("AUTO", &data), "unknown");
    }
    #[test]
    fn ignores_inactive_manual_values_and_other_gpu_settings() {
        let data = info(&[("tuning_factory", "true"), ("tuning_voltage_mv", "-80"), ("tuning_default_voltage_mv", "0")]);
        assert_eq!(detected(&data), "stock");
        assert_eq!(detected(&info(&[("gpu", "GeForce"), ("tuning_gpu", "Radeon"), ("tuning_auto_oc", "true")])), "unknown");
    }
    #[test]
    fn custom_fan_or_preset_does_not_prove_overclock() {
        assert_eq!(detected(&info(&[("tuning_factory", "false"), ("tuning_preset", "rage")])), "preset: rage");
        assert_eq!(detected(&info(&[("tuning_max_frequency_mhz", "2500"), ("tuning_default_max_frequency_mhz", "2900")])), "unknown");
    }
}
