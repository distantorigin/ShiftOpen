//! ShiftOpen: Shift+Enter in Windows Explorer opens the selected files with a second
//! program, chosen once per file type. Enter keeps opening them the usual way.

#![windows_subsystem = "windows"]

#[cfg(not(windows))]
compile_error!("ShiftOpen runs only on Windows.");

mod config;
mod hook;
mod open;
mod shell;

use std::path::PathBuf;

use windows::{
    Win32::UI::WindowsAndMessaging::{
        MB_ICONINFORMATION, MB_ICONWARNING, MB_OK, MESSAGEBOX_STYLE, MessageBoxW,
    },
    core::{HSTRING, w},
};

pub type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

const USAGE: &str = "\
Usage: shiftopen [option]

  (no option)       Run ShiftOpen in the background.
  --quiet           The same, without the notice that it has started.
  --open FILE...    Open the files with their second program, asking for one if needed.
  --choose FILE...  Pick a new second program for these files' types, then open them.
  --config          Edit the list of programs.
  --quit            Stop ShiftOpen until you next sign in.";

fn main() {
    let mut args = std::env::args_os().skip(1);
    let command = args.next().map(|a| a.to_string_lossy().into_owned());
    let files: Vec<PathBuf> = args.map(PathBuf::from).collect();
    let result = match command.as_deref() {
        None => hook::run(false),
        Some("--quiet") => hook::run(true),
        Some("--open") => open::open_paths(&files, false),
        Some("--choose") => open::open_paths(&files, true),
        Some("--config") => config::edit(),
        Some("--quit") => {
            hook::quit_running();
            Ok(())
        }
        Some("--help" | "-h" | "/?") => {
            notice(USAGE);
            Ok(())
        }
        Some(other) => Err(format!("ShiftOpen doesn't have a {other} option.\n\n{USAGE}").into()),
    };
    if let Err(e) = result {
        warn(&e.to_string());
        std::process::exit(1);
    }
}

pub fn notice(text: &str) {
    message_box(text, MB_ICONINFORMATION);
}

pub fn warn(text: &str) {
    message_box(text, MB_ICONWARNING);
}

fn message_box(text: &str, icon: MESSAGEBOX_STYLE) {
    unsafe { MessageBoxW(None, &HSTRING::from(text), w!("ShiftOpen"), MB_OK | icon) };
}
