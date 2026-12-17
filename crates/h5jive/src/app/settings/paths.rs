use super::super::*;

pub(super) fn expand_home_prefix(value: &str, home: Option<&std::path::Path>) -> PathBuf {
    let Some(home) = home else {
        return PathBuf::from(value);
    };
    if matches!(value, "~" | "$HOME" | "${HOME}") {
        return home.to_path_buf();
    }
    for prefix in ["~/", "~\\", "$HOME/", "$HOME\\", "${HOME}/", "${HOME}\\"] {
        if let Some(remainder) = value.strip_prefix(prefix) {
            return home.join(remainder);
        }
    }
    PathBuf::from(value)
}

pub(super) fn resolve_configured_directory(value: &str, home: Option<&std::path::Path>) -> PathBuf {
    let path = expand_home_prefix(value, home);
    match home {
        Some(home) if !path.is_absolute() => home.join(path),
        _ => path,
    }
}

pub(super) fn resolve_configured_file(
    value: &str,
    home: Option<&std::path::Path>,
) -> Option<PathBuf> {
    let value = value.trim();
    if value.is_empty() {
        return None;
    }
    Some(canonical_path(&resolve_configured_directory(value, home)))
}

pub(super) fn resolve_export_directory(
    configured: &str,
    home: Option<&std::path::Path>,
    pictures: Option<&std::path::Path>,
) -> PathBuf {
    let configured = configured.trim();
    if !configured.is_empty() {
        return canonical_path(&resolve_configured_directory(configured, home));
    }
    pictures
        .filter(|path| path.is_dir())
        .or_else(|| home.filter(|path| path.is_dir()))
        .map(canonical_path)
        .unwrap_or_else(|| canonical_path(std::path::Path::new(".")))
}

#[cfg(target_os = "linux")]
pub(super) fn system_pictures_directory(home: Option<&std::path::Path>) -> Option<PathBuf> {
    let home = home?;
    if let Some(value) = std::env::var_os("XDG_PICTURES_DIR").filter(|value| !value.is_empty()) {
        let path = resolve_configured_directory(&value.to_string_lossy(), Some(home));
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
        let path = resolve_configured_directory(value, Some(home));
        path.is_dir().then(|| canonical_path(&path))
    })
}

#[cfg(target_os = "windows")]
pub(super) fn system_pictures_directory(home: Option<&std::path::Path>) -> Option<PathBuf> {
    let home = std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .or_else(|| home.map(std::path::Path::to_path_buf))?;
    let pictures = home.join("Pictures");
    pictures.is_dir().then(|| canonical_path(&pictures))
}

#[cfg(not(any(target_os = "linux", target_os = "windows")))]
pub(super) fn system_pictures_directory(home: Option<&std::path::Path>) -> Option<PathBuf> {
    let pictures = home?.join("Pictures");
    pictures.is_dir().then(|| canonical_path(&pictures))
}
