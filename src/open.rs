//! Opening files with their second program, asking for one when needed.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

use windows::Win32::{Foundation::HWND, UI::Shell::IShellWindows};

use crate::{
    Result,
    config::{Config, extension_key},
    shell,
};

/// `--open` and `--choose`.
pub fn open_paths(files: &[PathBuf], choose: bool) -> Result {
    let _com = shell::Com::init()?;
    let explorer = shell::shell_windows().ok();
    open_files(None, explorer.as_ref(), files, choose)
}

/// Opens each file with the second program for its type. It asks for a program once per
/// type when there's none yet, or when `choose` is set. The dialog belongs to `owner`, and
/// programs start through Explorer when `explorer` is given.
pub fn open_files(
    owner: Option<HWND>,
    explorer: Option<&IShellWindows>,
    files: &[PathBuf],
    choose: bool,
) -> Result {
    let mut config = Config::load();
    // This run's answer per type: a program, or None if the dialog was cancelled.
    let mut decided: HashMap<String, Option<String>> = HashMap::new();
    for file in files.iter().filter(|f| f.is_file()) {
        let ext = extension_key(file);
        let program = match decided.get(&ext) {
            Some(decision) => decision.clone(),
            None => {
                let known = config.get(&ext).filter(|p| Path::new(p).exists());
                let decision = match known {
                    Some(program) if !choose => Some(program.to_owned()),
                    _ => {
                        let picked = shell::pick_program(owner, &prompt(&ext))?;
                        if let Some(program) = &picked {
                            config.set(&ext, program);
                            config.save()?;
                        }
                        picked
                    }
                };
                decided.insert(ext, decision.clone());
                decision
            }
        };
        if let Some(program) = program {
            shell::launch(explorer, &program, file)?;
        }
    }
    Ok(())
}

fn prompt(ext: &str) -> String {
    let what = if ext == "." {
        "files without an extension".to_owned()
    } else {
        format!("{ext} files")
    };
    format!("Which program should ShiftOpen use for {what}?")
}
