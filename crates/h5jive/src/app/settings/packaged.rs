pub(super) fn packaged_settings_project(
    executable: &std::path::Path,
) -> Result<Option<std::path::PathBuf>, Box<dyn std::error::Error>> {
    use std::path::{Path, PathBuf};

    let package = if cfg!(target_os = "linux") {
        std::env::var_os("APPDIR").map(|dir| PathBuf::from(dir).join("usr/share/h5jive/settings"))
    } else if cfg!(target_os = "macos") {
        executable
            .parent()
            .and_then(Path::parent)
            .map(|contents| contents.join("Resources/settings"))
    } else {
        None
    };
    let Some(package) = package.filter(|dir| dir.join("runtime/DIPfile").is_file()) else {
        return Ok(None);
    };
    let home = std::env::var_os("HOME").ok_or("HOME is needed for packaged settings")?;
    let destination = if cfg!(target_os = "macos") {
        PathBuf::from(home).join("Library/Application Support/H5Jive/settings")
    } else {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .filter(|dir| dir.is_absolute())
            .unwrap_or_else(|| PathBuf::from(home).join(".local/share"))
            .join("h5jive/settings")
    };
    copy_packaged_settings(&package, &destination)?;
    std::fs::create_dir_all(destination.join("user"))?;
    Ok(Some(destination.join("runtime/DIPfile")))
}

pub(super) fn adjacent_bundle_project(executable: &std::path::Path) -> Option<std::path::PathBuf> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    let app = executable.parent()?.parent()?.parent()?;
    if !app.extension().is_some_and(|extension| extension == "app") {
        return None;
    }
    app.parent()
        .map(|directory| directory.join("settings/runtime/DIPfile"))
}

pub(super) fn copy_packaged_settings(
    source: &std::path::Path,
    destination: &std::path::Path,
) -> std::io::Result<()> {
    std::fs::create_dir_all(destination)?;
    for entry in std::fs::read_dir(source)? {
        let entry = entry?;
        let name = entry.file_name();
        if name == "overrides.dip" || name == ".cache" || name == "user" {
            continue;
        }
        let target = destination.join(name);
        if entry.file_type()?.is_dir() {
            copy_packaged_settings(&entry.path(), &target)?;
        } else if entry.file_type()?.is_file() {
            std::fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}
