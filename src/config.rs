//! `shiftopen.conf`: one `.ext = program` per line, in `%APPDATA%\ShiftOpen` for the copy
//! the installer put in place, or next to shiftopen.exe for any other copy.

use std::{
    ffi::OsString,
    fmt::Write as _,
    fs, io,
    os::windows::ffi::OsStringExt,
    path::{Path, PathBuf},
};

use windows::{
    Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegGetValueW},
    core::w,
};

const HEADER: &str = "\
# ShiftOpen opens each file type below with its program when you press Shift+Enter in
# Explorer. Each line names a file type and its program, like the example below. Use \".\"
# for files without an extension.
# .md = C:\\Program Files\\Notepad2\\Notepad2.exe
";

pub struct Config {
    entries: Vec<(String, String)>,
}

impl Config {
    pub fn path() -> PathBuf {
        if let Some(dir) = exe_dir()
            && !is_installed(&dir)
        {
            return dir.join("shiftopen.conf");
        }
        let appdata = std::env::var_os("APPDATA").map_or_else(|| PathBuf::from("."), PathBuf::from);
        appdata.join("ShiftOpen").join("shiftopen.conf")
    }

    pub fn load() -> Self {
        let text = fs::read_to_string(Self::path()).unwrap_or_default();
        Self::parse(&text)
    }

    fn parse(text: &str) -> Self {
        let entries = text
            .trim_start_matches('\u{feff}') // Notepad can save a byte-order mark.
            .lines()
            .map(str::trim)
            .filter(|line| !line.starts_with('#'))
            .filter_map(|line| line.split_once('='))
            .map(|(ext, program)| (normalize(ext), program.trim().trim_matches('"').to_owned()))
            .filter(|(_, program)| !program.is_empty())
            .collect();
        Self { entries }
    }

    pub fn save(&self) -> io::Result<()> {
        let path = Self::path();
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let mut out = String::from(HEADER);
        for (ext, program) in &self.entries {
            let _ = writeln!(out, "{ext} = {program}");
        }
        fs::write(path, out)
    }

    pub fn get(&self, ext: &str) -> Option<&str> {
        self.entries
            .iter()
            .find(|(key, _)| key == ext)
            .map(|(_, program)| program.as_str())
    }

    pub fn set(&mut self, ext: &str, program: &str) {
        match self.entries.iter_mut().find(|(key, _)| key == ext) {
            Some((_, existing)) => program.clone_into(existing),
            None => self.entries.push((ext.to_owned(), program.to_owned())),
        }
    }
}

fn exe_dir() -> Option<PathBuf> {
    Some(std::env::current_exe().ok()?.parent()?.to_owned())
}

/// Whether `dir` is where the installer put ShiftOpen, going by the install location it
/// records for Settings > Apps.
fn is_installed(dir: &Path) -> bool {
    let mut buf = [0u16; 1024];
    let mut size = size_of_val(&buf) as u32;
    let found = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\ShiftOpen"),
            w!("InstallLocation"),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    if found.is_err() {
        return false;
    }
    // `size` is in bytes and counts the terminating null.
    let len = (size as usize / 2).saturating_sub(1);
    let location = PathBuf::from(OsString::from_wide(&buf[..len]));
    match (fs::canonicalize(location), fs::canonicalize(dir)) {
        (Ok(location), Ok(dir)) => location == dir,
        _ => false,
    }
}

/// `--config`: open the list in a text editor, creating it first if needed.
pub fn edit() -> crate::Result {
    let path = Config::path();
    if !path.exists() {
        Config::load().save()?;
    }
    Ok(crate::shell::edit_text(&path)?)
}

/// The key for a file: its lowercase extension with the dot, or "." if it has none.
pub fn extension_key(file: &Path) -> String {
    file.extension()
        .map_or_else(|| ".".to_owned(), |ext| normalize(&ext.to_string_lossy()))
}

fn normalize(key: &str) -> String {
    format!(".{}", key.trim().trim_start_matches('.').to_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys() {
        assert_eq!(extension_key(Path::new("dir/README.MD")), ".md");
        assert_eq!(extension_key(Path::new("dir/Makefile")), ".");
        assert_eq!(normalize(" md "), ".md");
        assert_eq!(normalize(".Txt"), ".txt");
    }

    #[test]
    fn portable() {
        // The test binary isn't where the installer puts ShiftOpen, so it counts as portable.
        let dir = exe_dir().unwrap();
        assert!(!is_installed(&dir));
        assert_eq!(Config::path(), dir.join("shiftopen.conf"));
    }

    #[test]
    fn parse() {
        let config = Config::parse(
            "\u{feff}.MD = \"C:\\a b\\x.exe\"\n# .txt = no\n.log =\n  txt=C:\\y.exe\n",
        );
        assert_eq!(config.get(".md"), Some("C:\\a b\\x.exe"));
        assert_eq!(config.get(".txt"), Some("C:\\y.exe"));
        assert_eq!(config.get(".log"), None);
    }
}
