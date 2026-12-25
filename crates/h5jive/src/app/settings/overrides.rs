pub(super) fn write_tutorial_tip_override(
    path: &std::path::Path,
    enabled: bool,
) -> std::io::Result<()> {
    const KEY: &str = "viewer.application.tutorial_tips";
    write_dipl_override(path, KEY, &enabled.to_string())
}

pub(super) fn write_update_check_override(
    path: &std::path::Path,
    enabled: bool,
) -> std::io::Result<()> {
    const KEY: &str = "viewer.application.update_check_on_startup";
    write_dipl_override(path, KEY, &enabled.to_string())
}

pub(super) fn write_show_hidden_files_override(
    path: &std::path::Path,
    enabled: bool,
) -> std::io::Result<()> {
    const KEY: &str = "viewer.application.show_hidden_files";
    write_dipl_override(path, KEY, &enabled.to_string())
}

pub(super) fn write_globe_satellite_speed_override(
    path: &std::path::Path,
    speed: f32,
) -> std::io::Result<()> {
    write_dipl_override(
        path,
        "viewer.views.globe.satellite_playback_speed",
        &format!("{speed:?}"),
    )
}

pub(super) fn write_globe_satellite_loop_override(
    path: &std::path::Path,
    enabled: bool,
) -> std::io::Result<()> {
    const KEY: &str = "viewer.views.globe.satellite_loop";
    write_dipl_override(path, KEY, &enabled.to_string())
}

pub(super) fn write_profile_override(path: &std::path::Path, name: &str) -> std::io::Result<()> {
    write_dipl_override(path, "viewer.appearance.profile", &format!("\"{name}\""))
}

pub(super) fn write_color_range_preference_override(
    path: &std::path::Path,
    range_mode: &str,
    quartile_range: Option<&str>,
) -> std::io::Result<()> {
    let range_mode = format!("\"{range_mode}\"");
    if let Some(quartile_range) = quartile_range {
        let quartile_range = format!("\"{quartile_range}\"");
        write_dipl_overrides(
            path,
            &[
                ("viewer.views.slice_2d.range_mode", &range_mode),
                ("viewer.views.slice_2d.quartile_range", &quartile_range),
            ],
        )
    } else {
        write_dipl_override(path, "viewer.views.slice_2d.range_mode", &range_mode)
    }
}

pub(super) fn write_data_color_profile_override(
    path: &std::path::Path,
    name: &str,
) -> std::io::Result<()> {
    write_dipl_override(path, "viewer.data_colors.profile", &format!("\"{name}\""))
}

pub(super) fn write_earth_background_enabled_override(
    path: &std::path::Path,
    enabled: bool,
) -> std::io::Result<()> {
    write_dipl_override(
        path,
        "viewer.views.earth_background.enabled",
        &enabled.to_string(),
    )
}

pub(super) fn earth_background_path_dipl_value(background_path: &std::path::Path) -> String {
    let mut value = background_path.to_string_lossy().into_owned();
    #[cfg(windows)]
    {
        value = value.replace('\\', "/");
    }
    value = value.replace('"', "\\\"");
    format!("\"{value}\"")
}

pub(super) fn write_earth_background_selection_override(
    path: &std::path::Path,
    background_path: &std::path::Path,
) -> std::io::Result<()> {
    let value = earth_background_path_dipl_value(background_path);
    write_dipl_overrides(
        path,
        &[
            ("viewer.views.earth_background.path", &value),
            ("viewer.views.earth_background.enabled", "true"),
        ],
    )
}

pub(super) fn write_dipl_override(
    path: &std::path::Path,
    key: &str,
    value: &str,
) -> std::io::Result<()> {
    write_dipl_overrides(path, &[(key, value)])
}

pub(super) fn write_dipl_overrides(
    path: &std::path::Path,
    overrides: &[(&str, &str)],
) -> std::io::Result<()> {
    use std::io::Write;

    let existing = std::fs::read_to_string(path)?;
    let mut lines = existing
        .lines()
        .filter(|line| {
            line.split_once('=')
                .is_none_or(|(name, _)| !overrides.iter().any(|(key, _)| name.trim() == *key))
        })
        .map(str::to_owned)
        .collect::<Vec<_>>();
    lines.extend(
        overrides
            .iter()
            .map(|(key, value)| format!("{key} = {value}")),
    );
    let contents = format!("{}\n", lines.join("\n"));

    let parent = path.parent().unwrap_or_else(|| std::path::Path::new("."));
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let temporary = parent.join(format!(".{name}.{}.tmp", std::process::id()));
    let write_result = (|| {
        let mut file = std::fs::File::create(&temporary)?;
        file.write_all(contents.as_bytes())?;
        file.sync_all()?;
        std::fs::rename(&temporary, path)
    })();
    if write_result.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
    write_result
}
