//! `shiftopen.conf`: one `.ext = program` per line, in `%APPDATA%\ShiftOpen`.

use std::{
    fmt::Write as _,
    fs, io,
    path::{Path, PathBuf},
};

const HEADER: &str = "\
# ShiftOpen opens each file type below with its program when you press Shift+Enter in
# Explorer. Each line names a file type and its program, like the example below. Use \".\"
# for files without an extension.
# .md = C:\\Program Files\\Notepad3\\Notepad3.exe
";

pub struct Config {
    entries: Vec<(String, String)>,
}

impl Config {
    pub fn path() -> PathBuf {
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
    fn parse() {
        let config = Config::parse(
            "\u{feff}.MD = \"C:\\a b\\x.exe\"\n# .txt = no\n.log =\n  txt=C:\\y.exe\n",
        );
        assert_eq!(config.get(".md"), Some("C:\\a b\\x.exe"));
        assert_eq!(config.get(".txt"), Some("C:\\y.exe"));
        assert_eq!(config.get(".log"), None);
    }
}
