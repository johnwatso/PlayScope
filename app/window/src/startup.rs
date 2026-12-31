//! Keep the recorder's window selection separate from Raven's UI Automation service.
//! A UI Automation client can be an ordinary desktop tool. Only the Windows
//! screen-reader setting should automatically select the accessible sidebar.
use std::ffi::OsStr;

pub fn classic_reason(arg: Option<&OsStr>, contrast: bool, reader: bool) -> Option<&'static str> {
    match arg.and_then(OsStr::to_str) {
        Some("--classic") => Some("requested with --classic"),
        Some("--glass") => None,
        _ if contrast => Some("Windows high contrast is enabled"),
        _ if reader => Some("Windows reports an active screen reader"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_and_dashboard_connections_open_glass() {
        for arg in [None, Some(OsStr::new("playscope:connect"))] {
            assert_eq!(classic_reason(arg, false, false), None);
            assert!(classic_reason(arg, true, false).is_some());
            assert!(classic_reason(arg, false, true).is_some());
        }
    }

    #[test]
    fn explicit_window_choice_wins_for_that_launch() {
        assert_eq!(classic_reason(Some(OsStr::new("--glass")), true, true), None);
        assert!(classic_reason(Some(OsStr::new("--classic")), false, false).is_some());
    }
}
