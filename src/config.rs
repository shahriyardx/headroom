use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Serialize, Deserialize, Default, Debug)]
pub struct Config {
    #[serde(default)]
    pub ignored_projects: Vec<PathBuf>,
    /// macOS login items Headroom switched off: (name, app path), to switch them on again.
    #[serde(default)]
    pub disabled_login_items: Vec<(String, String)>,
    /// Linux user services from packages that Headroom switched off, so they stay listed.
    #[serde(default)]
    pub disabled_units: Vec<String>,
}

pub fn path(home: &Path) -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".config"))
        .join("headroom/config.json")
}

/// Missing or invalid file means an empty config.
pub fn load(file: &Path) -> Config {
    fs::read_to_string(file)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save(file: &Path, c: &Config) -> std::io::Result<()> {
    if let Some(dir) = file.parent() {
        fs::create_dir_all(dir)?;
    }
    fs::write(file, serde_json::to_string_pretty(c).expect("config serializes"))
}

pub fn add_ignored(file: &Path, project: &Path) -> std::io::Result<()> {
    let mut c = load(file);
    if !c.ignored_projects.iter().any(|p| p == project) {
        c.ignored_projects.push(project.to_path_buf());
    }
    save(file, &c)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_or_broken_file_is_empty() {
        let t = tempfile::tempdir().unwrap();
        assert!(load(&t.path().join("nope.json")).ignored_projects.is_empty());
        fs::write(t.path().join("bad.json"), "{{{").unwrap();
        assert!(load(&t.path().join("bad.json")).ignored_projects.is_empty());
    }

    #[test]
    fn add_ignored_creates_file_and_skips_duplicates() {
        let t = tempfile::tempdir().unwrap();
        let file = t.path().join("headroom/config.json");
        add_ignored(&file, Path::new("/home/u/dev/keep")).unwrap();
        add_ignored(&file, Path::new("/home/u/dev/keep")).unwrap();
        assert_eq!(load(&file).ignored_projects, vec![PathBuf::from("/home/u/dev/keep")]);
    }
}
