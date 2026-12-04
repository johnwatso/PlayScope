//! Starting when the person signs in. It is a Windows task, because a program that needs administrator rights can't start
//! from the usual Startup list. The installer makes it, and Settings turns it on and off.
//! Pure logic tests run on any OS: rustc --edition 2021 --test app/src/autostart.rs -o /tmp/autostart && /tmp/autostart
use std::path::Path;
use std::process::{Command, Stdio};

const TASK: &str = "PlayScope";
/// The installer's own script, so there is one description of the task.
const SETUP: &str = include_str!("../../installer/setup.ps1");

fn run(cmd: &mut Command) -> Option<std::process::Output> {
    #[cfg(windows)] { use std::os::windows::process::CommandExt; cmd.creation_flags(0x0800_0000); } // CREATE_NO_WINDOW
    cmd.stdin(Stdio::null()).output().ok()
}

/// The task starts programs as administrator without asking, so it must only point where administrators alone can write.
pub fn allowed(dir: &Path, program_files: &str) -> bool {
    let (dir, root) = (dir.to_string_lossy().to_lowercase(), program_files.trim_end_matches('\\').to_lowercase());
    !root.is_empty() && dir.strip_prefix(&root).is_some_and(|rest| rest.starts_with('\\')) && !dir.contains("..")
}

/// A task is on unless it, or what starts it, says otherwise.
fn enabled(xml: &str) -> bool { xml.contains("<Task") && !xml.to_lowercase().contains("<enabled>false</enabled>") }

pub fn is_on() -> bool {
    run(Command::new("schtasks.exe").args(["/Query", "/TN", TASK, "/XML"]))
        .is_some_and(|o| o.status.success() && enabled(&String::from_utf8_lossy(&o.stdout).replace('\0', "")))
}

pub fn set(on: bool, dir: &Path) -> Result<(), String> {
    let done = if on {
        let script = format!("& {{\n{SETUP}\n}} -Action autostart -Dir '{}'", dir.to_string_lossy().replace('\'', "''"));
        // Passed in the environment, because it is long and full of quotes.
        run(Command::new("powershell.exe").env("PLAYSCOPE_SETUP", script)
            .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", "Invoke-Expression $env:PLAYSCOPE_SETUP"]))
    } else {
        // Turned off, not deleted, like switching it off in Task Scheduler. Updates leave it that way.
        run(Command::new("schtasks.exe").args(["/Change", "/TN", TASK, "/DISABLE"]))
    };
    if done.is_some_and(|o| o.status.success()) && is_on() == on { Ok(()) }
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
    fn only_from_program_files() {
        let root = r"C:\Program Files";
        assert!(allowed(Path::new(r"C:\Program Files\PlayScope"), root));
        assert!(allowed(Path::new(r"c:\program files\PlayScope"), root));
        for dir in [r"C:\Users\A\Downloads\playscope", r"C:\Program Files (x86)\PlayScope", r"C:\Program Files Fake\PlayScope", r"C:\Program Files\..\Users\A"] {
            assert!(!allowed(Path::new(dir), root), "{dir}");
        }
        assert!(!allowed(Path::new(r"C:\x"), ""));
    }
}
