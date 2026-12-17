//! OS directory discovery.

use h5jive_data::canonical_path;
use std::path::{Path, PathBuf};

pub(crate) fn user_home_directory() -> Option<PathBuf> {
    let home = if cfg!(windows) {
        std::env::var_os("USERPROFILE")
            .or_else(|| std::env::var_os("HOME"))
            .or_else(|| {
                let drive = std::env::var_os("HOMEDRIVE")?;
                let path = std::env::var_os("HOMEPATH")?;
                let mut home = PathBuf::from(drive);
                home.push(path);
                Some(home.into_os_string())
            })
    } else {
        std::env::var_os("HOME")
    };
    home.map(PathBuf::from).filter(|path| path.is_dir())
}

#[cfg(target_os = "linux")]
pub(crate) fn system_pictures_directory(home: Option<&Path>) -> Option<PathBuf> {
    let home = home?;
    if let Some(value) = std::env::var_os("XDG_PICTURES_DIR").filter(|value| !value.is_empty()) {
        let path = resolve_xdg_directory(&value.to_string_lossy(), home);
        if path.is_dir() {
            return Some(canonical_path(&path));
        }
    }
    let config_root = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .unwrap_or_else(|| home.join(".config"));
    let user_dirs = std::fs::read_to_string(config_root.join("user-dirs.dirs")).ok()?;
    user_dirs.lines().find_map(|line| {
        let value = line
            .trim()
            .strip_prefix("XDG_PICTURES_DIR=")?
            .trim()
            .trim_matches('"');
        let path = resolve_xdg_directory(value, home);
        path.is_dir().then(|| canonical_path(&path))
    })
}

#[cfg(target_os = "linux")]
fn resolve_xdg_directory(value: &str, home: &Path) -> PathBuf {
    if matches!(value, "~" | "$HOME" | "${HOME}") {
        return home.to_path_buf();
    }
    for prefix in ["~/", "~\\", "$HOME/", "$HOME\\", "${HOME}/", "${HOME}\\"] {
        if let Some(remainder) = value.strip_prefix(prefix) {
            return home.join(remainder);
        }
    }
    let path = PathBuf::from(value);
    if path.is_absolute() {
        path
    } else {
        home.join(path)
    }
}

#[cfg(target_os = "windows")]
pub(crate) fn system_pictures_directory(home: Option<&Path>) -> Option<PathBuf> {
    let home = std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .or_else(|| home.map(Path::to_path_buf))?;
    let pictures = home.join("Pictures");
    pictures.is_dir().then(|| canonical_path(&pictures))
}

#[cfg(not(any(target_os = "linux", target_os = "windows")))]
pub(crate) fn system_pictures_directory(home: Option<&Path>) -> Option<PathBuf> {
    let pictures = home?.join("Pictures");
    pictures.is_dir().then(|| canonical_path(&pictures))
}
