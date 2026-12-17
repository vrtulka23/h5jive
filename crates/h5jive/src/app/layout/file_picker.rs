use super::super::*;
use super::DUAL_PANE_ICON_WIDTH;

pub(super) fn make_file_picker_state(
    target: FilePickerTarget,
    directory: PathBuf,
    filename: String,
    show_hidden_files: bool,
) -> FilePickerState {
    let mut state = FilePickerState {
        target,
        needs_open: true,
        directory: directory.clone(),
        filename,
        entries: Vec::new(),
        selected: None,
        pending_delete: None,
        error: None,
        creating_folder: false,
        new_folder_name: String::new(),
    };
    match std::fs::read_dir(&directory) {
        Ok(entries) => {
            for entry in entries {
                match entry {
                    Ok(entry) => {
                        let name = entry.file_name();
                        if !show_hidden_files && name.to_string_lossy().starts_with('.') {
                            continue;
                        }
                        let path = entry.path();
                        let is_directory = path.is_dir();
                        if !is_directory && (!path.is_file() || !target.accepts(&path)) {
                            continue;
                        }
                        state.entries.push(FilePickerEntry {
                            path,
                            label: name.to_string_lossy().into_owned(),
                            is_directory,
                        });
                    }
                    Err(error) => state.error = Some(error.to_string()),
                }
            }
            state.entries.sort_by(|left, right| {
                right
                    .is_directory
                    .cmp(&left.is_directory)
                    .then_with(|| left.label.to_lowercase().cmp(&right.label.to_lowercase()))
            });
            if let Some(parent) = directory
                .parent()
                .filter(|path| !path.as_os_str().is_empty())
            {
                state.entries.insert(
                    0,
                    FilePickerEntry {
                        path: parent.to_path_buf(),
                        label: "..".to_owned(),
                        is_directory: true,
                    },
                );
            }
        }
        Err(error) => state.error = Some(error.to_string()),
    }
    state
}

pub(super) fn file_picker_directory(
    current: &std::path::Path,
    home: Option<PathBuf>,
    cwd: Option<PathBuf>,
) -> PathBuf {
    let usable_directory =
        |path: &std::path::Path| path.is_absolute() && path.parent().is_some() && path.is_dir();
    if usable_directory(current) {
        return current.to_path_buf();
    }
    if let Some(parent) = current.parent().filter(|parent| usable_directory(parent)) {
        return parent.to_path_buf();
    }
    home.filter(|path| path.is_dir())
        .or_else(|| cwd.filter(|path| path.is_dir()))
        .unwrap_or_else(|| PathBuf::from("."))
}

pub(super) fn create_file_picker_folder(
    directory: &std::path::Path,
    name: &str,
) -> Result<PathBuf, String> {
    let name = name.trim();
    if name.is_empty() || name == "." || name == ".." || name.contains(['/', '\\']) {
        return Err("Enter a folder name without path separators".into());
    }
    let path = directory.join(name);
    std::fs::create_dir(&path).map_err(|error| format!("Could not create folder: {error}"))?;
    Ok(path)
}

pub(super) fn dual_pane_dataset_path(
    selection: Option<&Selection>,
    file_slot: usize,
) -> Option<&str> {
    selection
        .filter(|selection| selection.file == file_slot)
        .map(|selection| selection.path.as_str())
}

pub(super) fn draw_dual_pane_file_icon(ui: &Ui, label: &str, color: [f32; 4], lines: usize) {
    let line_height = ui.text_line_height();
    let line_gap = ui.clone_style().item_spacing()[1];
    let lines = lines.max(1);
    let row_height = line_height * lines as f32 + line_gap * (lines - 1) as f32;
    ui.dummy([DUAL_PANE_ICON_WIDTH, row_height]);
    let min = ui.item_rect_min();
    let max = ui.item_rect_max();
    let icon_height = (row_height - 2.0).max(line_height);
    let icon_width = (icon_height * 0.68).clamp(16.0, DUAL_PANE_ICON_WIDTH - 4.0);
    let center = [(min[0] + max[0]) * 0.5, (min[1] + max[1]) * 0.5];
    let origin = [center[0] - icon_width * 0.5, center[1] - icon_height * 0.5];
    let p = |x: f32, y: f32| [origin[0] + x, origin[1] + y];
    let draw = ui.get_window_draw_list();
    let fold = (icon_width * 0.3).min(6.0);
    let page = vec![
        p(0.0, 0.0),
        p(icon_width - fold, 0.0),
        p(icon_width, fold),
        p(icon_width, icon_height),
        p(0.0, icon_height),
    ];
    draw.add_polyline(
        page.clone(),
        [color[0], color[1], color[2], color[3] * 0.14],
    )
    .filled(true)
    .build();
    draw.add_triangle(
        p(icon_width - fold, 0.0),
        p(icon_width - fold, fold),
        p(icon_width, fold),
        [color[0], color[1], color[2], color[3] * 0.24],
    )
    .filled(true)
    .build();
    draw.add_polyline(page, color)
        .closed(true)
        .thickness(1.5)
        .build();
    draw.add_line(p(icon_width - fold, 0.0), p(icon_width - fold, fold), color)
        .thickness(1.0)
        .build();
    draw.add_line(p(icon_width - fold, fold), p(icon_width, fold), color)
        .thickness(1.0)
        .build();
    let label_size = ui.calc_text_size(label);
    draw.add_text(
        [
            center[0] - label_size[0] * 0.5,
            center[1] - label_size[1] * 0.5,
        ],
        color,
        label,
    );
}

pub(super) fn delete_file_picker_selection(
    picker: &FilePickerState,
    path: &std::path::Path,
    loaded: &[PathBuf],
    loading: &[Option<PathBuf>; 2],
) -> Result<(), String> {
    if picker.pending_delete.as_deref() != Some(path)
        || picker.selected.as_deref() != Some(path)
        || !picker
            .entries
            .iter()
            .any(|entry| entry.path == path && !entry.is_directory)
    {
        return Err("Select a file in the current folder before deleting it".into());
    }
    if loaded.iter().any(|current| same_file(current, path))
        || loading
            .iter()
            .flatten()
            .any(|current| same_file(current, path))
    {
        return Err("Close this file in H5Jive before deleting it".into());
    }
    if !path.is_file() {
        return Err("The selected file is no longer available; refresh the folder".into());
    }
    std::fs::remove_file(path).map_err(|error| format!("Could not delete file: {error}"))
}

pub(super) fn draw_file_picker_refresh_icon(ui: &Ui, palette: &Palette) {
    let min = ui.item_rect_min();
    let max = ui.item_rect_max();
    let center = [(min[0] + max[0]) * 0.5, (min[1] + max[1]) * 0.5];
    let radius = (max[0] - min[0]).min(max[1] - min[1]) * 0.31;
    // A clockwise, nearly complete ring with its arrowhead at the upper right.
    let start = 0.8_f32;
    let end = 5.95_f32;
    let point = |angle: f32| {
        [
            center[0] + radius * angle.cos(),
            center[1] + radius * angle.sin(),
        ]
    };
    let points = (0..=24)
        .map(|index| point(start + (end - start) * index as f32 / 24.0))
        .collect();
    let draw = ui.get_window_draw_list();
    draw.add_polyline(points, palette.text)
        .thickness(1.9)
        .build();
    let tip = point(end);
    let tangent = [-end.sin(), end.cos()];
    let back = [tip[0] - tangent[0] * 5.0, tip[1] - tangent[1] * 5.0];
    let side = [-tangent[1] * 3.2, tangent[0] * 3.2];
    for wing in [
        [back[0] + side[0], back[1] + side[1]],
        [back[0] - side[0], back[1] - side[1]],
    ] {
        draw.add_line(wing, tip, palette.text)
            .thickness(1.9)
            .build();
    }
}

pub(super) fn draw_file_picker_new_folder_icon(ui: &Ui, palette: &Palette) {
    let min = ui.item_rect_min();
    let max = ui.item_rect_max();
    let center = [(min[0] + max[0]) * 0.5, (min[1] + max[1]) * 0.5];
    let draw = ui.get_window_draw_list();
    draw.add_rect(
        [center[0] - 8.0, center[1] - 3.0],
        [center[0] + 8.0, center[1] + 6.0],
        palette.text,
    )
    .rounding(2.0)
    .thickness(1.5)
    .build();
    draw.add_line(
        [center[0] - 7.0, center[1] - 4.0],
        [center[0] - 1.0, center[1] - 4.0],
        palette.text,
    )
    .thickness(1.5)
    .build();
    draw.add_line(
        [center[0] + 4.0, center[1] - 7.0],
        [center[0] + 4.0, center[1] + 1.0],
        palette.text,
    )
    .thickness(1.7)
    .build();
    draw.add_line(
        [center[0], center[1] - 3.0],
        [center[0] + 8.0, center[1] - 3.0],
        palette.text,
    )
    .thickness(1.7)
    .build();
}

pub(super) fn draw_file_picker_delete_icon(ui: &Ui, palette: &Palette, enabled: bool) {
    let min = ui.item_rect_min();
    let max = ui.item_rect_max();
    let center = [(min[0] + max[0]) * 0.5, (min[1] + max[1]) * 0.5];
    let color = if enabled { palette.text } else { palette.muted };
    let draw = ui.get_window_draw_list();
    draw.add_line(
        [center[0] - 7.0, center[1] - 6.0],
        [center[0] + 7.0, center[1] - 6.0],
        color,
    )
    .thickness(1.7)
    .build();
    draw.add_line(
        [center[0] - 2.5, center[1] - 6.0],
        [center[0] - 2.5, center[1] - 8.0],
        color,
    )
    .thickness(1.7)
    .build();
    draw.add_line(
        [center[0] + 2.5, center[1] - 6.0],
        [center[0] + 2.5, center[1] - 8.0],
        color,
    )
    .thickness(1.7)
    .build();
    draw.add_rect(
        [center[0] - 6.0, center[1] - 5.0],
        [center[0] + 6.0, center[1] + 6.0],
        color,
    )
    .rounding(1.5)
    .thickness(1.7)
    .build();
    draw.add_line(
        [center[0] - 3.0, center[1] - 2.0],
        [center[0] - 3.0, center[1] + 3.0],
        color,
    )
    .thickness(1.5)
    .build();
    draw.add_line(
        [center[0], center[1] - 2.0],
        [center[0], center[1] + 3.0],
        color,
    )
    .thickness(1.5)
    .build();
    draw.add_line(
        [center[0] + 3.0, center[1] - 2.0],
        [center[0] + 3.0, center[1] + 3.0],
        color,
    )
    .thickness(1.5)
    .build();
}

pub(super) fn draw_file_picker_icon(
    ui: &Ui,
    position: [f32; 2],
    is_directory: bool,
    palette: &Palette,
) {
    let draw = ui.get_window_draw_list();
    let [x, y] = position;
    if is_directory {
        draw.add_rect([x + 1.0, y + 6.0], [x + 15.0, y + 14.0], palette.accent)
            .filled(true)
            .rounding(2.0)
            .build();
        draw.add_rect([x + 2.0, y + 3.0], [x + 8.0, y + 8.0], palette.accent)
            .filled(true)
            .rounding(1.5)
            .build();
    } else {
        draw.add_rect([x + 4.0, y + 2.0], [x + 13.0, y + 15.0], palette.muted)
            .rounding(1.0)
            .thickness(1.2)
            .build();
        draw.add_line([x + 6.0, y + 7.0], [x + 11.0, y + 7.0], palette.muted)
            .thickness(1.0)
            .build();
        draw.add_line([x + 6.0, y + 10.0], [x + 11.0, y + 10.0], palette.muted)
            .thickness(1.0)
            .build();
    }
}
