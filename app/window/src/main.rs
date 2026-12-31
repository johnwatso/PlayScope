//! A test program for PlayScope's new window, with sample data. Nothing is recorded or sent.
//!
//!   playscope-window                       opens the window
//!   playscope-window --shots FOLDER        saves pictures of it on the screen, then ends
#![cfg_attr(windows, windows_subsystem = "windows")]
#![allow(dead_code)] // what the other pages will need
#[path = "../../src/appearance.rs"]
mod appearance;
mod model;
mod sample;
mod theme;
#[cfg(windows)]
mod views;
#[cfg(windows)]
mod win;

fn main() {
    #[cfg(windows)]
    {
        let mut args = std::env::args().skip(1);
        let shots = args.next().filter(|a| a == "--shots").and_then(|_| args.next()).map(std::path::PathBuf::from);
        if let Some(dir) = &shots { let _ = std::fs::create_dir_all(dir); }
        if let Err(e) = win::run(shots.clone()) {
            match shots {
                Some(dir) => { let _ = std::fs::write(dir.join("error.txt"), format!("{e:?}")); }
                None => win::complain(&format!("PlayScope's window couldn't open.\n\n{e}")),
            }
            std::process::exit(1);
        }
    }
    #[cfg(not(windows))]
    eprintln!("This window only runs on Windows.");
}
