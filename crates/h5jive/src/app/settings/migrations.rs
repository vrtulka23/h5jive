use super::{initial_user_overrides, USER_OVERRIDE};

const RENAMED_OVERRIDE_PATHS: &[(&str, &str)] = &[
    (
        "viewer.graphics.forwarded_x11_redraw_hz",
        "viewer.graphics.forwarded_x11_redraw_rate",
    ),
    (
        "viewer.labels.hover_tooltip_delay_ms",
        "viewer.labels.hover_tooltip_delay",
    ),
    (
        "viewer.views.globe.texture_error_pixels",
        "viewer.views.globe.texture_error",
    ),
    (
        "viewer.views.profiles_1d.fixed_resolution_percent",
        "viewer.views.profiles_1d.fixed_resolution",
    ),
    (
        "viewer.views.profiles_1d.box_zoom_min_pixels",
        "viewer.views.profiles_1d.box_zoom_min",
    ),
    (
        "viewer.views.profiles_1d.refinement_delay_ms",
        "viewer.views.profiles_1d.refinement_delay",
    ),
    (
        "viewer.views.slice_2d.fixed_resolution_percent",
        "viewer.views.slice_2d.fixed_resolution",
    ),
    (
        "viewer.views.spatial_3d.fixed_resolution_percent",
        "viewer.views.spatial_3d.fixed_resolution",
    ),
    (
        "viewer.views.world_map.fixed_resolution_percent",
        "viewer.views.world_map.fixed_resolution",
    ),
    (
        "viewer.views.slice_2d.spectral.green_wavelength",
        "viewer.rgb.presets[true_color].green_wavelength",
    ),
    (
        "viewer.views.slice_2d.spectral.blue_wavelength",
        "viewer.rgb.presets[true_color].blue_wavelength",
    ),
    ("viewer.views.slice_2d.spectral", "viewer.spectral"),
    ("viewer.spectral.rgb_presets", "viewer.rgb.presets"),
    ("viewer.spectral.spectrum_width", "viewer.spectrum.width"),
    ("viewer.spectral.spectrum_height", "viewer.spectrum.height"),
    (
        "viewer.spectral.spectrum_opacity",
        "viewer.spectrum.opacity",
    ),
    (
        "viewer.spectral.spectrum_max_cells",
        "viewer.spectrum.max_cells",
    ),
    (
        "viewer.spectral.spectrum_max_bands",
        "viewer.spectrum.max_bands",
    ),
    (
        "viewer.spectral.spectrum_pick_radius",
        "viewer.spectrum.pick_radius",
    ),
    ("viewer.spectral", "viewer.rgb"),
    ("usable_km_1", "usable_width"),
    ("usable_km_2", "usable_height"),
    ("altitude_m", "altitude"),
];

pub(super) fn migrate_renamed_override_paths(
    user_directory: &std::path::Path,
) -> std::io::Result<()> {
    let path = user_directory.join(USER_OVERRIDE);
    if !path.is_file() {
        return Ok(());
    }
    let original = std::fs::read_to_string(&path)?;
    let migrated = migrate_override_source(&original);
    if migrated != original {
        std::fs::write(path, migrated)?;
    }
    Ok(())
}

fn migrate_override_path(path: &str) -> String {
    let mut migrated = path.to_owned();
    for (old, new) in RENAMED_OVERRIDE_PATHS {
        if old.starts_with("viewer.") {
            if let Some(suffix) = migrated.strip_prefix(old) {
                if suffix.is_empty() || suffix.starts_with(['.', '[']) {
                    migrated = format!("{new}{suffix}");
                }
            }
        } else {
            migrated = migrated
                .split('.')
                .map(|part| if part == *old { *new } else { part })
                .collect::<Vec<_>>()
                .join(".");
        }
    }
    migrated
}

/// Keep value continuations opaque while resolving indented declaration paths.
#[derive(Default)]
struct OverrideValueSyntax {
    triple: bool,
    quote: Option<u8>,
    depth: usize,
}

impl OverrideValueSyntax {
    fn continuing(&self) -> bool {
        self.triple || self.quote.is_some() || self.depth > 0
    }

    fn scan(&mut self, line: &str) {
        if self.triple {
            if line.contains("\"\"\"") {
                self.triple = false;
            }
            return;
        }
        let bytes = line.as_bytes();
        let mut index = 0;
        while let Some(&byte) = bytes.get(index) {
            if let Some(quote) = self.quote {
                if byte == b'\\' {
                    index += 2;
                    continue;
                }
                if byte == quote {
                    self.quote = None;
                }
            } else if bytes[index..].starts_with(b"\"\"\"") {
                let rest = &line[index + 3..];
                if let Some(end) = rest.find("\"\"\"") {
                    index += 3 + end + 3;
                    continue;
                }
                self.triple = true;
                return;
            } else {
                match byte {
                    b'#' => return,
                    b'\'' | b'"' => self.quote = Some(byte),
                    b'[' | b'{' | b'(' => self.depth += 1,
                    b']' | b'}' | b')' => self.depth = self.depth.saturating_sub(1),
                    _ => {}
                }
            }
            index += 1;
        }
    }
}

struct OverrideScope {
    original_indent: usize,
    output_indent: usize,
    path: String,
    line: usize,
    group: bool,
    has_child: bool,
}

fn migrate_override_array_value(path: &str, tail: &str) -> String {
    let numeric = path.starts_with("dataset_formats[")
        && (path.ends_with(".scan_direction.forward_values")
            || path.ends_with(".scan_direction.backward_values"));
    let strings = path.starts_with("dataset_sources[") && path.ends_with(".tags")
        || path.starts_with("dataset_formats[")
            && (path.ends_with(".scan_direction.forward_groups")
                || path.ends_with(".scan_direction.backward_groups"));
    if !numeric && !strings {
        return tail.to_owned();
    }
    let Some((left, right)) = tail.split_once('=') else {
        return tail.to_owned();
    };
    let value = right.trim_start();
    let mut stream = serde_json::Deserializer::from_str(value).into_iter::<String>();
    let Some(Ok(csv)) = stream.next() else {
        return tail.to_owned();
    };
    let items = csv
        .split(',')
        .map(str::trim)
        .filter(|item| !item.is_empty());
    let replacement = if numeric {
        let Ok(items) = items.map(str::parse::<i64>).collect::<Result<Vec<_>, _>>() else {
            return tail.to_owned();
        };
        if items.is_empty() {
            "none".to_owned()
        } else {
            serde_json::to_string(&items).expect("integer arrays serialize")
        }
    } else {
        serde_json::to_string(&items.collect::<Vec<_>>()).expect("string arrays serialize")
    };
    format!(
        "{left}={}{}{}",
        &right[..right.len() - value.len()],
        replacement,
        &value[stream.byte_offset()..]
    )
}

fn close_override_scope(scopes: &mut Vec<OverrideScope>, lines: &mut [Option<String>]) {
    let scope = scopes.pop().expect("an open override scope");
    if scope.group && !scope.has_child {
        // DIPL overrides reject empty path groups. Relocating their last child
        // can empty several ancestors, so prune them from the inside out.
        lines[scope.line] = lines[scope.line].as_ref().and_then(|line| {
            line.split_once('#')
                .map(|(_, comment)| format!("{}#{comment}", " ".repeat(scope.output_indent)))
        });
    } else if let Some(parent) = scopes.last_mut() {
        parent.has_child = true;
    }
}

pub(super) fn migrate_override_source(source: &str) -> String {
    let mut original_scopes: Vec<(usize, String)> = Vec::new();
    let mut emitted_scopes: Vec<OverrideScope> = Vec::new();
    let mut syntax = OverrideValueSyntax::default();
    let mut lines = Vec::new();
    for line in source.lines() {
        let trimmed = line.trim_start();
        let indent = line.len() - trimmed.len();
        let end = trimmed
            .find(|c: char| c.is_whitespace() || matches!(c, '=' | ':' | '#'))
            .unwrap_or(trimmed.len());
        let key = &trimmed[..end];
        let declaration = !syntax.continuing()
            && key.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
            && key
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '[' | ']' | '-'));
        let mut emitted = line.to_owned();
        if declaration {
            while original_scopes
                .last()
                .is_some_and(|(level, _)| *level >= indent)
            {
                original_scopes.pop();
            }
            let step = original_scopes
                .last()
                .map_or(indent, |(level, _)| indent - level);
            let path = original_scopes
                .last()
                .map_or_else(|| key.to_owned(), |(_, parent)| format!("{parent}.{key}"));
            let migrated = migrate_override_path(&path);
            // A spectrum child may move outside its former RGB parent. Close
            // scopes until its new parent is representable, then emit the
            // remaining dotted path at that level. Subsequent siblings use
            // the same rule, so no setting is left under a closed old block.
            while emitted_scopes.last().is_some_and(|scope| {
                scope.original_indent >= indent
                    || !migrated
                        .strip_prefix(&scope.path)
                        .is_some_and(|tail| tail.starts_with('.'))
            }) {
                close_override_scope(&mut emitted_scopes, &mut lines);
            }
            let (output_indent, output_key) =
                emitted_scopes
                    .last()
                    .map_or((0, migrated.as_str()), |scope| {
                        (
                            scope.output_indent + step,
                            &migrated[scope.path.len() + 1..],
                        )
                    });
            let padding = if output_indent == indent {
                line[..indent].to_owned()
            } else {
                " ".repeat(output_indent)
            };
            emitted = format!(
                "{padding}{output_key}{}",
                migrate_override_array_value(&migrated, &trimmed[end..])
            );
            original_scopes.push((indent, path));
            let tail = trimmed[end..].trim_start();
            emitted_scopes.push(OverrideScope {
                original_indent: indent,
                output_indent,
                path: migrated,
                line: lines.len(),
                group: !key.ends_with(']') && (tail.is_empty() || tail.starts_with('#')),
                has_child: false,
            });
        } else if !syntax.continuing() && trimmed.starts_with(['?', '!']) {
            if let (Some((level, _)), Some(scope)) = (original_scopes.last(), emitted_scopes.last())
            {
                if indent > *level && *level != scope.output_indent {
                    emitted = format!(
                        "{}{trimmed}",
                        " ".repeat(scope.output_indent + indent - level)
                    );
                }
            }
        }
        syntax.scan(line);
        lines.push(Some(emitted));
    }
    while !emitted_scopes.is_empty() {
        close_override_scope(&mut emitted_scopes, &mut lines);
    }
    lines.into_iter().flatten().collect::<Vec<_>>().join("\n")
        + if source.ends_with('\n') { "\n" } else { "" }
}

pub(super) fn migrate_legacy_user_state(
    project: &std::path::Path,
    user_directory: &std::path::Path,
) -> std::io::Result<()> {
    let runtime_directory = project.parent().unwrap_or(project);
    let settings_directory = user_directory.parent().unwrap_or(user_directory);
    let project_is_settings_root = runtime_directory == settings_directory;
    let user_override = user_directory.join(USER_OVERRIDE);
    let legacy_overrides = [
        runtime_directory.join(USER_OVERRIDE),
        settings_directory.join(USER_OVERRIDE),
    ];
    if let Some(legacy) = legacy_overrides
        .iter()
        .find(|legacy| **legacy != user_override && legacy.is_file() && !override_is_blank(legacy))
    {
        // Release archives already contain the starter file. It must not block
        // migration of an older installation's actual user choices.
        let pristine = override_is_blank(&user_override)
            || std::fs::read_to_string(&user_override)? == initial_user_overrides(project)?;
        if pristine {
            std::fs::copy(legacy, &user_override)?;
        }
    }
    if !user_override.exists() {
        std::fs::write(&user_override, initial_user_overrides(project)?)?;
    }
    for legacy in legacy_overrides {
        if !project_is_settings_root && legacy != user_override && legacy.is_file() {
            let _ = std::fs::remove_file(legacy);
        }
    }
    let user_cache = user_directory.join(".cache");
    let legacy_caches = [
        runtime_directory.join(".cache"),
        settings_directory.join(".cache"),
    ];
    let mut has_user_cache = std::fs::read_dir(&user_cache)?.next().is_some();
    if !has_user_cache {
        for legacy in &legacy_caches {
            if legacy != &user_cache && legacy.is_dir() {
                copy_directory_contents(legacy, &user_cache)?;
                has_user_cache = std::fs::read_dir(&user_cache)?.next().is_some();
                break;
            }
        }
    }
    if has_user_cache {
        for legacy in legacy_caches {
            if legacy != user_cache && legacy.is_dir() {
                let _ = std::fs::remove_dir_all(legacy);
            }
        }
    }
    Ok(())
}

fn copy_directory_contents(
    source: &std::path::Path,
    destination: &std::path::Path,
) -> std::io::Result<()> {
    std::fs::create_dir_all(destination)?;
    for entry in std::fs::read_dir(source)? {
        let entry = entry?;
        let target = destination.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_directory_contents(&entry.path(), &target)?;
        } else if entry.file_type()?.is_file() {
            std::fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

fn override_is_blank(path: &std::path::Path) -> bool {
    let Ok(contents) = std::fs::read_to_string(path) else {
        return true;
    };
    !contents
        .lines()
        .map(str::trim)
        .any(|line| !line.is_empty() && !line.starts_with('#'))
}

pub(super) fn remove_legacy_runtime_tree(
    project: &std::path::Path,
    user_directory: &std::path::Path,
) -> std::io::Result<()> {
    let runtime_directory = project.parent().unwrap_or(project);
    let settings_directory = user_directory.parent().unwrap_or(user_directory);
    if runtime_directory == settings_directory || !settings_directory.join("DIPfile").is_file() {
        return Ok(());
    }
    for name in [
        "DIPfile",
        "README.md",
        "dataset",
        "overrides.dip",
        "pics",
        "plugins",
        "plugins.dip",
        "schemas",
        "settings-report.pdf",
        "themes",
        "viewer.dip",
        "viewers",
    ] {
        let path = settings_directory.join(name);
        if path.is_dir() {
            std::fs::remove_dir_all(path)?;
        } else if path.is_file() {
            std::fs::remove_file(path)?;
        }
    }
    Ok(())
}
