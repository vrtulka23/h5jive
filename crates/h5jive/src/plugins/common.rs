use super::*;

pub(super) fn default_output_path(
    home: Option<PathBuf>,
    preferred_subdirectory: Option<&str>,
    filename: &str,
) -> String {
    home.map(|home| {
        let directory = preferred_subdirectory
            .map(|name| home.join(name))
            .filter(|path| path.is_dir())
            .unwrap_or(home);
        display_path(&directory.join(filename))
    })
    .unwrap_or_else(|| filename.into())
}

pub(super) fn resolve_output_path(output: &str, home: Option<PathBuf>) -> PathBuf {
    let output = PathBuf::from(output.trim());
    if output.is_absolute() {
        canonical_path(&output)
    } else {
        match home {
            Some(home) => canonical_path(&home.join(output)),
            None => canonical_path(&output),
        }
    }
}
