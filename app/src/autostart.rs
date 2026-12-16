//! Starting when the person signs in. It is a Windows task, because a program that needs administrator rights can't start
//! from the usual Startup list. The installer makes it, and Settings turns it on and off.
//! Pure logic tests run on any OS: rustc --edition 2021 --test app/src/autostart.rs -o /tmp/autostart && /tmp/autostart
use std::path::Path;
use std::process::{Command, Stdio};

const TASK: &str = "PlayScope";
/// The installer's own script, installed beside playscope.exe, so there is one description of the task.
/// Run as a file: antivirus software treats PowerShell run from text as malware.
const SETUP: &str = "setup.ps1";

fn run(cmd: &mut Command) -> Option<std::process::Output> {
    #[cfg(windows)] { use std::os::windows::process::CommandExt; cmd.creation_flags(0x0800_0000); } // CREATE_NO_WINDOW
    cmd.stdin(Stdio::null()).output().ok()
}

/// The task starts programs as administrator without asking, so it must only point where administrators alone can write.
pub fn allowed(dir: &Path, program_files: &Path) -> bool {
    let (dir, root) = (dir.to_string_lossy().to_lowercase(), program_files.to_string_lossy().trim_end_matches('\\').to_lowercase());
    !root.is_empty() && dir.strip_prefix(&root).is_some_and(|rest| rest.starts_with('\\')) && !dir.contains("..")
}

/// A task is on unless it, or what starts it, says otherwise.
fn enabled(xml: &str) -> bool { xml.contains("<Task") && !xml.to_lowercase().contains("<enabled>false</enabled>") }

fn schtasks(system32: &Path) -> Command { Command::new(system32.join("schtasks.exe")) }
fn powershell(system32: &Path) -> Command { Command::new(system32.join("WindowsPowerShell/v1.0/powershell.exe")) }

pub fn is_on(system32: &Path) -> bool {
    run(schtasks(system32).args(["/Query", "/TN", TASK, "/XML"]))
        .is_some_and(|o| o.status.success() && enabled(&String::from_utf8_lossy(&o.stdout).replace('\0', "")))
}

/// Does one of the installer's steps.
fn setup(action: &str, dir: &Path, system32: &Path) -> Option<std::process::Output> {
    let script = dir.join(SETUP);
    if !script.is_file() { return None }
    run(powershell(system32).args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File"])
        .arg(script).arg("-Action").arg(action).arg("-Dir").arg(dir))
}

/// What went wrong, from what the script printed.
fn failure(output: &str) -> String {
    output.lines().rev().find_map(|l| l.trim().strip_prefix("failed: ")).unwrap_or("Windows didn't run the repair. If it keeps failing, install PlayScope again.").chars().take(200).collect()
}

/// Puts PresentMon back if it is missing or damaged.
pub fn repair_presentmon(dir: &Path, system32: &Path) -> Result<(), String> {
    match setup("presentmon", dir, system32) {
        Some(o) if o.status.success() => Ok(()),
        Some(o) => Err(failure(&String::from_utf8_lossy(&o.stdout))),
        None => Err(failure("")),
    }
}

pub fn set(on: bool, dir: &Path, system32: &Path) -> Result<(), String> {
    let done = if on {
        setup("autostart", dir, system32)
    } else {
        // Turned off, not deleted, like switching it off in Task Scheduler. Updates leave it that way.
        run(schtasks(system32).args(["/Change", "/TN", TASK, "/DISABLE"]))
    };
    if done.is_some_and(|o| o.status.success()) && is_on(system32) == on { Ok(()) }
    else { Err(format!("Windows didn't let PlayScope turn {} starting when you sign in.", if on { "on" } else { "off" })) }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_whether_the_task_is_on() {
        assert!(enabled("<Task version=\"1.3\"><Triggers><LogonTrigger><UserId>PC\\A</UserId></LogonTrigger></Triggers></Task>"));
        assert!(enabled("<Task><Settings><Enabled>true</Enabled></Settings></Task>"));
        assert!(!enabled("<Task><Settings><Enabled>false</Enabled></Settings></Task>"));
        assert!(!enabled(""));
    }
    #[test]
    fn passes_on_why_a_repair_failed() {
        assert_eq!(failure("starting\r\nfailed: No internet.\r\n"), "No internet.");
        assert_eq!(failure(""), "Windows didn't run the repair. If it keeps failing, install PlayScope again.");
    }
    #[test]
    fn only_from_program_files() {
        let root = Path::new(r"C:\Program Files");
        assert!(allowed(Path::new(r"C:\Program Files\PlayScope"), root));
        assert!(allowed(Path::new(r"c:\program files\PlayScope"), root));
        for dir in [r"C:\Users\A\Downloads\playscope", r"C:\Program Files (x86)\PlayScope", r"C:\Program Files Fake\PlayScope", r"C:\Program Files\..\Users\A"] {
            assert!(!allowed(Path::new(dir), root), "{dir}");
        }
        assert!(!allowed(Path::new(r"C:\x"), Path::new("")));
    }
    #[test]
    fn system_tools_stay_under_the_supplied_directory() {
        let root = Path::new(r"C:\Windows\System32");
        let task = root.join("schtasks.exe");
        let shell = root.join("WindowsPowerShell/v1.0/powershell.exe");
        assert_eq!(schtasks(root).get_program(), task.as_os_str());
        assert_eq!(powershell(root).get_program(), shell.as_os_str());
    }
}
