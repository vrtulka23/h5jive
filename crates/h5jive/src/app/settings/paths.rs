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
