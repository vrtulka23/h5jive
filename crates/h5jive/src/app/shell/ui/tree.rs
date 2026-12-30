use super::super::*;

pub(crate) fn find_entry<'a>(root: &'a Entry, path: &str) -> Option<&'a Entry> {
    if root.path == path {
        return Some(root);
    }
    root.children
        .iter()
        .find_map(|entry| find_entry(entry, path))
}

pub(crate) fn tree_label_prefix(ui: &Ui, row_x: f32, has_parent: bool) -> String {
    // Reserve the geo icon column for every dataset so neighboring names align.
    let icon_right = tree_icon_x(ui, row_x, false, has_parent) + 29.0;
    let space_width = (ui.calc_text_size(" X")[0] - ui.calc_text_size("X")[0]).max(1.0);
    " ".repeat(((icon_right - row_x + 7.0) / space_width).ceil().max(0.0) as usize)
}

pub(crate) fn draw_file_root(
    ui: &Ui,
    source: &File,
    file: usize,
    selected: &mut Option<Selection>,
    tutorial_tips: bool,
    palette: &Palette,
) -> bool {
    let row_x = ui.cursor_screen_pos()[0];
    let is_selected = selected
        .as_ref()
        .is_some_and(|current| current.file == file && current.path == "/");
    let prefix = tree_label_prefix(ui, row_x, false);
    let label = format!("{prefix}{}##file_root_{file}", source.name);
    let clicked = ui.selectable_config(&label).selected(is_selected).build();
    let name_x = row_x + ui.calc_text_size(format!("{prefix}X"))[0] - ui.calc_text_size("X")[0];
    let name_right = name_x + ui.calc_text_size(&source.name)[0];
    let pointer_x = ui.io().mouse_pos()[0];
    let name_hovered = ui.is_item_hovered() && (name_x..=name_right).contains(&pointer_x);
    if clicked && !name_hovered {
        *selected = Some(Selection {
            file,
            path: "/".into(),
        });
    }
    if is_selected {
        draw_selected_tree_row(ui, palette);
    }
    draw_tree_entry_icons(ui, row_x, TreeEntryIcon::File, false, false, palette);
    if name_hovered {
        ui.set_mouse_cursor(Some(MouseCursor::Hand));
        let y = ui.item_rect_max()[1] - 2.0;
        ui.get_window_draw_list()
            .add_line([name_x, y], [name_right, y], palette.accent)
            .build();
    }
    item_tip(
        ui,
        tutorial_tips,
        if name_hovered { "Choose a file" } else { "" },
        if name_hovered {
            "Click the file name to open the picker for this tab."
        } else {
            "Click the file icon to inspect root attributes."
        },
    );
    clicked && name_hovered
}

pub(crate) fn draw_entry(
    ui: &Ui,
    entry: &Entry,
    source: &File,
    file: usize,
    has_parent: bool,
    selected: &mut Option<Selection>,
    geolocation_cache: &mut HashMap<(usize, String), Option<Geolocation>>,
    label_cache: &mut HashMap<(usize, String), Result<DatasetLabelMetadata, String>>,
    notices: &mut NoticeCenter,
    show_metadata: bool,
    show_long_name: bool,
    dataset_rules: &[GeolocationRule],
    show_shape: bool,
    show_rgb_entries: bool,
    tutorial_tips: bool,
    palette: &Palette,
) -> bool {
    if !tree_entry_visible(entry, source, show_rgb_entries) {
        return false;
    }
    let geolocation = match &entry.kind {
        Kind::Dataset {
            shape,
            numeric: true,
        } if matches!(shape.len(), 2..=4) => geolocation_cache
            .entry((file, entry.path.clone()))
            .or_insert_with(|| {
                source
                    .geolocation_with_rules(&entry.path, dataset_rules)
                    .ok()
                    .flatten()
            })
            .clone(),
        _ => None,
    };
    let row_x = ui.cursor_screen_pos()[0];
    let dataset_prefix = tree_label_prefix(ui, row_x, has_parent);
    let name = tree_dataset_name(entry, source, show_long_name);
    let visible_label = match &entry.kind {
        Kind::Group => format!("      {}", entry.name),
        Kind::Dataset { shape, .. } if show_shape => {
            format!("{dataset_prefix}{name}  {:?}", shape)
        }
        Kind::Dataset { .. } => format!("{dataset_prefix}{name}"),
        Kind::Other => format!("      {}", entry.name),
    };
    let label = if matches!(entry.kind, Kind::Dataset { .. }) {
        format!("{visible_label}###{}", entry.path)
    } else {
        format!("{visible_label}##{}", entry.path)
    };
    if matches!(entry.kind, Kind::Group) {
        let row_x = ui.cursor_screen_pos()[0];
        let is_selected = selected
            .as_ref()
            .is_some_and(|s| s.file == file && s.path == entry.path);
        let node = {
            let mut node = ui
                .tree_node_config(&label)
                .selected(is_selected)
                .open_on_arrow(true)
                .open_on_double_click(true)
                .span_avail_width(true);
            if selected.as_ref().is_some_and(|s| {
                s.file == file
                    && s.path.starts_with(&entry.path)
                    && s.path.as_bytes().get(entry.path.len()) == Some(&b'/')
            }) {
                node = node.opened(true, Condition::Once);
            }
            node.push()
        };
        let clicked = ui.is_item_clicked();
        if is_selected {
            draw_selected_tree_row(ui, palette);
        }
        draw_tree_entry_icons(ui, row_x, TreeEntryIcon::Group, false, has_parent, palette);
        item_tip(
            ui,
            tutorial_tips,
            "",
            "Click to inspect this group; use its arrow to expand children.",
        );
        if clicked {
            *selected = Some(Selection {
                file,
                path: entry.path.clone(),
            });
        }
        let mut reload_requested = false;
        if let Some(_node) = node {
            for child in &entry.children {
                reload_requested |= draw_entry(
                    ui,
                    child,
                    source,
                    file,
                    true,
                    selected,
                    geolocation_cache,
                    label_cache,
                    notices,
                    show_metadata,
                    show_long_name,
                    dataset_rules,
                    show_shape,
                    show_rgb_entries,
                    tutorial_tips,
                    palette,
                );
            }
        }
        reload_requested
    } else {
        let row_x = ui.cursor_screen_pos()[0];
        let is_selected = selected
            .as_ref()
            .is_some_and(|s| s.file == file && s.path == entry.path);
        let clicked = ui.selectable_config(&label).selected(is_selected).build();
        let is_dataset = matches!(entry.kind, Kind::Dataset { .. });
        let is_dimension = is_dataset && entry.is_dimension_scale;
        let reload_requested = is_dataset
            && ui.is_item_hovered()
            && ui.is_mouse_double_clicked(dear_app::imgui::MouseButton::Left);
        let mut normal_tip = if is_dimension {
            "Dimension scale\nDouble-click to reload.".into()
        } else if is_dataset {
            geolocation
                .as_ref()
                .map(|geo| {
                    if let Some(projected) = &geo.projected {
                        let epsg = projected
                            .crs
                            .epsg
                            .map(|code| format!(" (EPSG:{code})"))
                            .unwrap_or_default();
                        format!(
                            "Geolocated dataset (projected CRS)\nCRS: {}{}\nX: {}\nY: {}\nDouble-click to reload.",
                            projected.crs.name, epsg, projected.x, projected.y
                        )
                    } else {
                        format!(
                            "Geolocated dataset\nLatitude: {}\nLongitude: {}\nDouble-click to reload.",
                            geo.latitude, geo.longitude
                        )
                    }
                })
                .unwrap_or_else(|| "Double-click to reload this dataset.".into())
        } else {
            String::new()
        };
        if is_dataset && ui.is_item_hovered() && show_metadata {
            let key = (file, entry.path.clone());
            if reload_requested {
                label_cache.remove(&key);
            }
            let metadata = label_cache.entry(key).or_insert_with(|| {
                let result = DatasetLabelMetadata::read(source, &entry.path);
                if let Err(error) = &result {
                    notices.error(format!("Could not read dataset labels: {error}"));
                }
                result
            });
            if let Ok(metadata) = metadata {
                let text = metadata.tooltip();
                if !text.is_empty() {
                    normal_tip = format!("{text}\n{normal_tip}");
                }
            }
        }
        if clicked || reload_requested {
            *selected = Some(Selection {
                file,
                path: entry.path.clone(),
            });
        }
        if is_selected {
            draw_selected_tree_row(ui, palette);
        }
        draw_tree_entry_icons(
            ui,
            row_x,
            leaf_tree_icon(entry, source.derived_recipe(&entry.path).is_some()),
            geolocation.is_some(),
            has_parent,
            palette,
        );
        item_tip(
            ui,
            tutorial_tips,
            &normal_tip,
            if is_dimension {
                "Select this dimension to inspect its metadata."
            } else if is_dataset {
                "Click to select this dataset; double-click to reload it."
            } else {
                "Select this entry to inspect it."
            },
        );
        reload_requested
    }
}

/// RGB recipes stay registered for rendering and legacy references, but their
/// ordinary UI entry point is the source cube's Color control.
pub(in crate::app) fn tree_entry_visible(entry: &Entry, source: &File, show_rgb: bool) -> bool {
    if show_rgb {
        return true;
    }
    if source.derived_semantics(&entry.path) == Some(h5jive_data::DerivedSemantics::Rgb) {
        return false;
    }
    if matches!(entry.kind, Kind::Group) && entry.path.ends_with("/@h5jive/views") {
        return entry
            .children
            .iter()
            .any(|child| tree_entry_visible(child, source, false));
    }
    true
}

fn tree_dataset_name(entry: &Entry, source: &File, show_long_name: bool) -> String {
    if show_long_name && matches!(entry.kind, Kind::Dataset { .. }) {
        if let Some(name) = source.dataset_display_name(&entry.path) {
            return name;
        }
    }
    entry.name.clone()
}

fn draw_selected_tree_row(ui: &Ui, palette: &Palette) {
    let min = ui.item_rect_min();
    let max = ui.item_rect_max();
    let draw = ui.get_window_draw_list();
    let fill = [
        palette.accent[0],
        palette.accent[1],
        palette.accent[2],
        0.24,
    ];
    draw.add_rect(min, max, fill)
        .rounding(3.0)
        .filled(true)
        .build();
    draw.add_rect(min, max, palette.accent)
        .rounding(3.0)
        .thickness(1.5)
        .build();
    draw.add_rect(min, [min[0] + 3.0, max[1]], palette.accent)
        .filled(true)
        .build();
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TreeEntryIcon {
    File,
    Group,
    Dataset,
    Dimension,
    Eye,
}

pub(crate) fn leaf_tree_icon(entry: &Entry, is_derived: bool) -> TreeEntryIcon {
    match entry.kind {
        Kind::Dataset { .. } if entry.is_dimension_scale => TreeEntryIcon::Dimension,
        Kind::Dataset { .. } if is_derived => TreeEntryIcon::Eye,
        _ => TreeEntryIcon::Dataset,
    }
}

fn draw_tree_entry_icons(
    ui: &Ui,
    row_x: f32,
    icon: TreeEntryIcon,
    geolocated: bool,
    has_parent: bool,
    palette: &Palette,
) {
    let min = ui.item_rect_min();
    let max = ui.item_rect_max();
    let x = tree_icon_x(
        ui,
        row_x,
        matches!(icon, TreeEntryIcon::File | TreeEntryIcon::Group),
        has_parent,
    );
    let y = (min[1] + max[1]) * 0.5;
    let color = match icon {
        TreeEntryIcon::File | TreeEntryIcon::Group => palette.accent,
        TreeEntryIcon::Dataset | TreeEntryIcon::Dimension | TreeEntryIcon::Eye => palette.muted,
    };
    let draw = ui.get_window_draw_list();
    match icon {
        TreeEntryIcon::File => {
            let left_x = x + 0.5;
            let right_x = x + 12.5;
            let center_x = x + 6.5;
            let top_y = y - 6.0;
            let shoulder_y = y - 3.0;
            let front_y = y;
            let lower_shoulder_y = y + 3.0;
            let bottom_y = y + 6.0;
            let top = [center_x, top_y];
            let left_top = [left_x, shoulder_y];
            let right_top = [right_x, shoulder_y];
            let front = [center_x, front_y];
            let left_bottom = [left_x, lower_shoulder_y];
            let right_bottom = [right_x, lower_shoulder_y];
            let bottom = [center_x, bottom_y];
            let left_fill = [color[0], color[1], color[2], color[3] * 0.14];
            let right_fill = [color[0], color[1], color[2], color[3] * 0.09];
            let top_fill = [color[0], color[1], color[2], color[3] * 0.22];
            draw.add_polyline(vec![left_top, front, bottom, left_bottom], left_fill)
                .filled(true)
                .build();
            draw.add_polyline(vec![front, right_top, right_bottom, bottom], right_fill)
                .filled(true)
                .build();
            draw.add_polyline(vec![top, right_top, front, left_top], top_fill)
                .filled(true)
                .build();
            draw.add_polyline(
                vec![top, right_top, right_bottom, bottom, left_bottom, left_top],
                color,
            )
            .closed(true)
            .thickness(1.1)
            .build();
            draw.add_polyline(vec![left_top, front, right_top], color)
                .thickness(1.0)
                .build();
            draw.add_line(front, bottom, color).thickness(1.0).build();
            let tape_start = [(center_x + left_x) * 0.5, (top_y + shoulder_y) * 0.5];
            let tape_end = [(center_x + right_x) * 0.5, (front_y + shoulder_y) * 0.5];
            draw.add_line(tape_start, tape_end, color)
                .thickness(1.0)
                .build();
        }
        TreeEntryIcon::Group => {
            // A tab and body make the folder readable even at small font sizes.
            draw.add_rect([x, y - 6.0], [x + 6.0, y - 3.0], color)
                .filled(true)
                .build();
            draw.add_rect([x, y - 3.0], [x + 13.0, y + 6.0], color)
                .rounding(1.0)
                .filled(true)
                .build();
        }
        TreeEntryIcon::Dataset => {
            draw.add_rect([x, y - 6.0], [x + 12.0, y + 6.0], color)
                .rounding(1.0)
                .build();
            for offset in [-2.0, 2.0] {
                draw.add_line([x + 3.0, y + offset], [x + 9.0, y + offset], color)
                    .build();
            }
        }
        TreeEntryIcon::Eye => {
            draw.add_polyline(
                vec![
                    [x + 0.8, y],
                    [x + 3.2, y - 2.5],
                    [x + 6.0, y - 3.5],
                    [x + 8.8, y - 2.5],
                    [x + 11.2, y],
                    [x + 8.8, y + 2.5],
                    [x + 6.0, y + 3.5],
                    [x + 3.2, y + 2.5],
                ],
                color,
            )
            .closed(true)
            .thickness(1.1)
            .build();
            draw.add_circle([x + 6.0, y], 1.6, color)
                .filled(true)
                .build();
        }
        TreeEntryIcon::Dimension => {
            // Extension lines and arrows read as a measurement/dimension icon.
            draw.add_line([x + 1.0, y - 5.5], [x + 1.0, y + 5.0], color)
                .build();
            draw.add_line([x + 11.0, y - 5.5], [x + 11.0, y + 5.0], color)
                .build();
            draw.add_line([x + 1.0, y], [x + 11.0, y], color).build();
            for (from, to) in [
                ([x + 1.0, y], [x + 4.0, y - 2.0]),
                ([x + 1.0, y], [x + 4.0, y + 2.0]),
                ([x + 11.0, y], [x + 8.0, y - 2.0]),
                ([x + 11.0, y], [x + 8.0, y + 2.0]),
            ] {
                draw.add_line(from, to, color).build();
            }
        }
    }
    if geolocated {
        let center = [x + 24.0, y];
        let color = palette.accent;
        draw.add_circle(center, 5.0, color).thickness(1.2).build();
        draw.add_line(
            [center[0] - 4.5, center[1]],
            [center[0] + 4.5, center[1]],
            color,
        )
        .build();
        draw.add_line(
            [center[0], center[1] - 4.5],
            [center[0], center[1] + 4.5],
            color,
        )
        .build();
        draw.add_circle(center, 2.7, color).thickness(1.0).build();
    }
}

pub(crate) fn tree_icon_x(ui: &Ui, row_x: f32, group: bool, has_parent: bool) -> f32 {
    // Only nested leaves include a tree indent that their parent folder icon
    // does not. Root leaves share the same icon column as root folders.
    row_x + ui.text_line_height() + 4.0
        - if !group && has_parent {
            ui.clone_style().indent_spacing()
        } else {
            0.0
        }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dear_app::imgui::{Condition, Context};

    #[test]
    fn enmap_quantity_labels_reach_tree_figures_and_tooltips_without_renaming_paths() {
        use std::io::Write;
        use zip::write::{FileOptions, ZipWriter};
        let workspace = h5jive_data::TempWorkspace::new("enmap-display-labels").unwrap();
        for (level, quantity, name, units) in [
            (
                "L1C",
                "at-sensor-radiance in W/m^2/sr/nm",
                "Geometrically corrected TOA radiance (L1C)",
                Some("W/m^2/sr/nm"),
            ),
            (
                "L2A",
                "absolute value of surface reflectance",
                "Surface reflectance (L2A)",
                None,
            ),
        ] {
            let path = workspace.path().join(format!("{level}.zip"));
            let mut writer = ZipWriter::new(std::fs::File::create(&path).unwrap());
            writer
                .start_file("scene.hdr", FileOptions::<()>::default())
                .unwrap();
            writer
                .write_all(b"ENVI\nsamples = 2\nlines = 1\nbands = 1\ndata type = 12\n")
                .unwrap();
            writer
                .start_file("metadata.xml", FileOptions::<()>::default())
                .unwrap();
            writer.write_all(format!("<metadata><processingLevel>{level}</processingLevel><product><image><name>scene.bsq</name><format>binary, unit: {quantity}</format></image></product></metadata>").as_bytes()).unwrap();
            writer.finish().unwrap();
            let file = File::open(&path).unwrap();
            let entry = find_entry(&file.tree, "/scene/data").unwrap();
            assert_eq!(tree_dataset_name(entry, &file, true), name);
            assert_eq!(tree_dataset_name(entry, &file, false), "data");
            assert_eq!(entry.name, "data");
            assert_eq!(entry.path, "/scene/data");
            let metadata = DatasetLabelMetadata::read(&file, &entry.path).unwrap();
            let mut settings = Settings::for_screenshot("").unwrap();
            assert_eq!(metadata.value_name(&settings), name);
            assert_eq!(metadata.display_units(&settings), units);
            let tooltip = metadata
                .hover_value("Pixel", "0.25", None, &settings)
                .render();
            assert!(tooltip.starts_with("Pixel\nValue: 0.25"));
            assert_eq!(tooltip.contains("Unit:"), units.is_some());
            settings.show_long_name = false;
            assert_eq!(metadata.value_name(&settings), "Data values");
            assert_eq!(
                crate::core::attributes_declare_reflectance(&file.attributes(&entry.path).unwrap()),
                level == "L2A"
            );
        }
    }

    fn accent_icon_vertices(icon: TreeEntryIcon, palette: &Palette) -> Vec<[f32; 2]> {
        let mut context = Context::create();
        context.set_ini_filename(None::<String>).unwrap();
        context.io_mut().set_display_size([400.0, 200.0]);
        context.io_mut().set_delta_time(1.0 / 60.0);
        context
            .font_atlas()
            .try_claim_legacy_renderer()
            .unwrap()
            .build();
        let frame = context.begin_frame();
        let ui = frame.ui();
        ui.window("Tree icon rendering")
            .position([0.0, 0.0], Condition::Always)
            .size([200.0, 60.0], Condition::Always)
            .build(|| {
                let row_x = ui.cursor_screen_pos()[0];
                ui.selectable_config("entry").build();
                draw_tree_entry_icons(ui, row_x, icon, false, false, palette);
            });
        let accent = dear_app::imgui::Color::from(palette.accent).to_imgui_u32();
        let vertices = frame
            .render_legacy()
            .draw_data()
            .draw_lists()
            .flat_map(|list| list.vtx_buffer())
            .filter(|vertex| vertex.col == accent)
            .map(|vertex| vertex.pos)
            .collect();
        vertices
    }

    fn bounds(vertices: &[[f32; 2]]) -> ([f32; 2], [f32; 2]) {
        let mut min = [f32::INFINITY; 2];
        let mut max = [f32::NEG_INFINITY; 2];
        for point in vertices {
            for axis in 0..2 {
                min[axis] = min[axis].min(point[axis]);
                max[axis] = max[axis].max(point[axis]);
            }
        }
        (min, max)
    }

    #[test]
    fn file_root_icon_is_distinct_from_group_folder_icon() {
        let palette = Settings::load().unwrap().palette;
        let file = accent_icon_vertices(TreeEntryIcon::File, &palette);
        let group = accent_icon_vertices(TreeEntryIcon::Group, &palette);
        assert!(!file.is_empty(), "file icon drew no accent vertices");
        assert!(!group.is_empty(), "group icon drew no accent vertices");
        let (file_min, file_max) = bounds(&file);
        let (group_min, group_max) = bounds(&group);
        let file_width = file_max[0] - file_min[0];
        let file_height = file_max[1] - file_min[1];
        let group_width = group_max[0] - group_min[0];
        let group_height = group_max[1] - group_min[1];
        assert!(
            (file_width - file_height).abs() < 1.0,
            "file icon should be a square package: {file_width} x {file_height}"
        );
        assert!(
            group_width > group_height,
            "group icon should remain a folder: {group_width} x {group_height}"
        );
    }
}
