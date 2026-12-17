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
    draw_tree_entry_icons(ui, row_x, TreeEntryIcon::Group, false, false, palette);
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
    dataset_rules: &[GeolocationRule],
    show_shape: bool,
    tutorial_tips: bool,
    palette: &Palette,
) -> bool {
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
    let visible_label = match &entry.kind {
        Kind::Group => format!("      {}", entry.name),
        Kind::Dataset { shape, .. } if show_shape => {
            format!("{dataset_prefix}{}  {:?}", entry.name, shape)
        }
        Kind::Dataset { .. } => format!("{dataset_prefix}{}", entry.name),
        Kind::Other => format!("      {}", entry.name),
    };
    let label = format!("{visible_label}##{}", entry.path);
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
                    dataset_rules,
                    show_shape,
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
            leaf_tree_icon(entry),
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
    Group,
    Dataset,
    Dimension,
}

pub(crate) fn leaf_tree_icon(entry: &Entry) -> TreeEntryIcon {
    match entry.kind {
        Kind::Dataset { .. } if entry.is_dimension_scale => TreeEntryIcon::Dimension,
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
    let x = tree_icon_x(ui, row_x, icon == TreeEntryIcon::Group, has_parent);
    let y = (min[1] + max[1]) * 0.5;
    let color = if icon == TreeEntryIcon::Group {
        palette.accent
    } else {
        palette.muted
    };
    let draw = ui.get_window_draw_list();
    match icon {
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
