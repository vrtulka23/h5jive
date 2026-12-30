mod controls;
mod detail;
mod file_browser;
mod help;
mod icons;
mod notice;
mod plot;
mod splitter;
mod surface;
mod tabs;
mod tree;

pub(in crate::app) use controls::*;
pub(in crate::app) use detail::*;
pub(in crate::app) use file_browser::*;
pub(in crate::app) use help::*;
pub(in crate::app) use icons::*;
pub(in crate::app) use notice::*;
pub(in crate::app) use plot::*;
pub(in crate::app) use splitter::*;
pub(in crate::app) use surface::*;
pub(in crate::app) use tabs::*;
pub(in crate::app) use tree::*;

#[cfg(test)]
mod navigation_tests {
    use super::super::*;
    use dear_app::imgui::{Condition, Context, MouseButton};

    fn plot_controls_context() -> Context {
        let mut context = Context::create();
        context.set_ini_filename(None::<String>).unwrap();
        context.io_mut().set_display_size([800.0, 700.0]);
        context.io_mut().set_delta_time(1.0 / 60.0);
        context
            .font_atlas()
            .try_claim_legacy_renderer()
            .unwrap()
            .build();
        context
    }

    #[test]
    fn value_filter_grid_places_all_zero_above_positive_negative() {
        let mut context = plot_controls_context();
        let settings = Settings::load().unwrap();
        let mut visibility = ValueVisibility::default();
        let draw = |context: &mut Context, visibility: &mut ValueVisibility| {
            let ui = context.frame();
            let _style = apply_gui_style(ui, &settings);
            ui.window("Value filter order")
                .position([0.0, 0.0], Condition::Always)
                .size([300.0, 400.0], Condition::Always)
                .build(|| {
                    ui.set_cursor_screen_pos([20.0, 40.0]);
                    visibility.draw_panel(ui, &settings.palette, 126.0, false);
                });
            drop(_style);
            context.end_frame();
        };
        let click = |context: &mut Context, visibility: &mut ValueVisibility, point: [f32; 2]| {
            context.io_mut().add_mouse_pos_event(point);
            draw(context, visibility);
            context
                .io_mut()
                .add_mouse_button_event(MouseButton::Left, true);
            draw(context, visibility);
            context
                .io_mut()
                .add_mouse_button_event(MouseButton::Left, false);
            draw(context, visibility);
        };
        draw(&mut context, &mut visibility);
        let top = 40.0 + PLOT_BUTTON_HEIGHT * 0.5;
        let second = top + PLOT_BUTTON_HEIGHT + PANEL_GAP;
        click(&mut context, &mut visibility, [45.0, top]);
        assert!(!visibility.any_enabled(), "top-left None hides all classes");
        click(&mut context, &mut visibility, [120.0, top]);
        assert!(visibility.zero && !visibility.positive && !visibility.negative);
        click(&mut context, &mut visibility, [45.0, second]);
        assert!(visibility.zero && visibility.positive && !visibility.negative);
        click(&mut context, &mut visibility, [120.0, second]);
        assert!(visibility.zero && visibility.positive && visibility.negative);
        assert!(!visibility.nan && !visibility.fill);
        click(&mut context, &mut visibility, [45.0, top]);
        assert!(
            visibility.all_enabled(),
            "top-left All restores all classes"
        );
    }

    #[test]
    fn encoding_and_scale_choices_are_adjacent_and_keep_independent_state() {
        let settings = Settings::load().unwrap();
        let panel_width = {
            let mut measurement_context = plot_controls_context();
            let ui = measurement_context.frame();
            let width = {
                let _style = apply_gui_style(&ui, &settings);
                plot_value_panel_width(&ui)
            };
            measurement_context.end_frame();
            width
        };
        for width in [panel_width, panel_width + 32.0] {
            let mut context = plot_controls_context();
            let mut visibility = ValueVisibility::default();
            let mut logarithmic = false;
            let draw = |context: &mut Context,
                        visibility: &mut ValueVisibility,
                        logarithmic: &mut bool| {
                let mut result = (ValueVisibilityChange::default(), false, [[0.0; 2]; 4]);
                {
                    let ui = context.frame();
                    let _style = apply_gui_style(ui, &settings);
                    ui.window("Plot modes")
                        .position([0.0, 0.0], Condition::Always)
                        .size([300.0, 600.0], Condition::Always)
                        .build(|| {
                            let normal = ui.style_color(StyleColor::Button);
                            let origin = [20.0, 40.0];
                            let encoding_top = origin[1] + plot_nav_height(false, false);
                            let scale_top = origin[1] + plot_nav_height(true, false);
                            let (_, changed) = draw_visibility_navigation(
                                ui,
                                "modes",
                                origin,
                                width,
                                1.0,
                                visibility,
                                &settings.palette,
                                false,
                                None,
                                true,
                            );
                            let encoding_min = ui.item_rect_min();
                            let encoding_max = ui.item_rect_max();
                            assert!(
                                (encoding_min[1] - encoding_top).abs() < 0.5,
                                "Physical/Stored must stay on one row at the shared figure-panel width"
                            );
                            assert!(
                                (encoding_max[1] - encoding_min[1] - PLOT_BUTTON_HEIGHT).abs()
                                    < 0.5
                            );
                            assert!((scale_top - encoding_max[1] - PLOT_CONTROL_GAP).abs() < 0.5);
                            let scale_changed = draw_color_scale_toggle(
                                ui,
                                "scale",
                                [origin[0], scale_top],
                                width,
                                logarithmic,
                                false,
                            );
                            let scale_min = ui.item_rect_min();
                            let scale_max = ui.item_rect_max();
                            assert!((scale_max[1] - scale_min[1] - PLOT_BUTTON_HEIGHT).abs() < 0.5);
                            assert!(
                                (scale_max[1] - scale_top - COLOR_SCALE_TOGGLE_HEIGHT)
                                    .abs()
                                    < 0.5
                            );
                            assert_eq!(ui.style_color(StyleColor::Button), normal);
                            let encoding_layout =
                                segmented_toggle_segment_widths(ui, width, VALUE_ENCODING_LABELS);
                            let scale_layout =
                                segmented_toggle_segment_widths(ui, width, COLOR_SCALE_LABELS);
                            let center = |left: f32, segment_width: f32, top: f32| {
                                [
                                    origin[0] + left + segment_width * 0.5,
                                    top + PLOT_BUTTON_HEIGHT * 0.5,
                                ]
                            };
                            result = (
                                changed,
                                scale_changed,
                                [
                                    center(0.0, encoding_layout[0], encoding_top),
                                    center(
                                        encoding_layout[0] + SEGMENTED_TOGGLE_GAP,
                                        encoding_layout[1],
                                        encoding_top,
                                    ),
                                    center(0.0, scale_layout[0], scale_top),
                                    center(
                                        scale_layout[0] + SEGMENTED_TOGGLE_GAP,
                                        scale_layout[1],
                                        scale_top,
                                    ),
                                ],
                            );
                        });
                }
                context.end_frame();
                result
            };
            let (_, _, points) = draw(&mut context, &mut visibility, &mut logarithmic);
            let [physical, stored, linear, log] = points;
            let click = |context: &mut Context,
                         visibility: &mut ValueVisibility,
                         logarithmic: &mut bool,
                         point: [f32; 2]| {
                context.io_mut().add_mouse_pos_event(point);
                draw(context, visibility, logarithmic);
                context
                    .io_mut()
                    .add_mouse_button_event(MouseButton::Left, true);
                draw(context, visibility, logarithmic);
                context
                    .io_mut()
                    .add_mouse_button_event(MouseButton::Left, false);
                draw(context, visibility, logarithmic)
            };
            let (changed, scale_changed, _) =
                click(&mut context, &mut visibility, &mut logarithmic, stored);
            assert!(changed.encoding_changed && changed.changed);
            assert!(!scale_changed && !logarithmic);
            assert_eq!(visibility.encoding, h5jive_data::ValueEncoding::Stored);
            let (changed, scale_changed, _) =
                click(&mut context, &mut visibility, &mut logarithmic, stored);
            assert!(!changed.encoding_changed && !changed.changed);
            assert!(!scale_changed && !logarithmic);
            assert_eq!(visibility.encoding, h5jive_data::ValueEncoding::Stored);
            let (changed, scale_changed, _) =
                click(&mut context, &mut visibility, &mut logarithmic, physical);
            assert!(changed.encoding_changed && changed.changed);
            assert!(!scale_changed && !logarithmic);
            assert_eq!(visibility.encoding, h5jive_data::ValueEncoding::Physical);
            let (changed, scale_changed, _) =
                click(&mut context, &mut visibility, &mut logarithmic, physical);
            assert!(!changed.encoding_changed && !changed.changed);
            assert!(!scale_changed && !logarithmic);
            let (changed, scale_changed, _) =
                click(&mut context, &mut visibility, &mut logarithmic, log);
            assert!(scale_changed && logarithmic);
            assert!(!changed.encoding_changed);
            assert_eq!(visibility.encoding, h5jive_data::ValueEncoding::Physical);
            let (changed, scale_changed, _) =
                click(&mut context, &mut visibility, &mut logarithmic, log);
            assert!(!scale_changed && logarithmic);
            assert!(!changed.encoding_changed);
            let (changed, scale_changed, _) =
                click(&mut context, &mut visibility, &mut logarithmic, linear);
            assert!(scale_changed && !logarithmic);
            assert!(!changed.encoding_changed);
        }
    }

    #[test]
    fn file_name_opens_picker_while_file_icon_selects_root() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/arrays/space_demo.hdf5");
        let file = File::open(&path).unwrap();
        let palette = Settings::load().unwrap().palette;
        let mut context = Context::create();
        context.set_ini_filename(None::<String>).unwrap();
        context.io_mut().set_display_size([500.0, 300.0]);
        context.io_mut().set_delta_time(1.0 / 60.0);
        context
            .font_atlas()
            .try_claim_legacy_renderer()
            .unwrap()
            .build();
        let mut selected = None;
        let draw = |context: &mut Context, selected: &mut Option<Selection>| {
            let ui = context.frame();
            let mut clicked_name = false;
            let mut name_x = 0.0;
            let mut icon_x = 0.0;
            let mut row_y = 0.0;
            ui.window("File tree click")
                .position([0.0, 0.0], Condition::Always)
                .size([400.0, 150.0], Condition::Always)
                .build(|| {
                    let row_x = ui.cursor_screen_pos()[0];
                    let prefix = tree_label_prefix(ui, row_x, false);
                    name_x = row_x + ui.calc_text_size(format!("{prefix}X"))[0]
                        - ui.calc_text_size("X")[0];
                    icon_x = tree_icon_x(ui, row_x, false, false);
                    clicked_name = draw_file_root(ui, &file, 0, selected, false, &palette);
                    row_y = (ui.item_rect_min()[1] + ui.item_rect_max()[1]) * 0.5;
                });
            context.end_frame();
            (clicked_name, name_x, icon_x, row_y)
        };
        let (_, name_x, icon_x, row_y) = draw(&mut context, &mut selected);
        context.io_mut().add_mouse_pos_event([name_x + 4.0, row_y]);
        draw(&mut context, &mut selected);
        context
            .io_mut()
            .add_mouse_button_event(MouseButton::Left, true);
        let pressed = draw(&mut context, &mut selected).0;
        context
            .io_mut()
            .add_mouse_button_event(MouseButton::Left, false);
        let released = draw(&mut context, &mut selected).0;
        assert!(pressed || released);
        assert!(selected.is_none());
        context.io_mut().add_mouse_pos_event([icon_x + 5.0, row_y]);
        draw(&mut context, &mut selected);
        context
            .io_mut()
            .add_mouse_button_event(MouseButton::Left, true);
        draw(&mut context, &mut selected);
        context
            .io_mut()
            .add_mouse_button_event(MouseButton::Left, false);
        draw(&mut context, &mut selected);
        assert_eq!(
            selected.as_ref().map(|selection| selection.path.as_str()),
            Some("/")
        );
    }

    #[test]
    fn globe_center_button_reports_center_action() {
        use dear_app::imgui::MouseButton;

        let mut context = Context::create();
        context.set_ini_filename(None::<String>).unwrap();
        context.io_mut().set_display_size([300.0, 200.0]);
        context.io_mut().set_delta_time(1.0 / 60.0);
        context
            .font_atlas()
            .try_claim_legacy_renderer()
            .unwrap()
            .build();
        let draw = |context: &mut Context| {
            let ui = context.frame();
            let mut action = PlotNavAction::None;
            ui.window("Globe navigation")
                .position([0.0, 0.0], Condition::Always)
                .size([200.0, 140.0], Condition::Always)
                .build(|| {
                    action = draw_plot_navigation(
                        ui,
                        "globe",
                        [20.0, 40.0],
                        110.0,
                        1.0,
                        false,
                        Some(true),
                    );
                });
            context.end_frame();
            action
        };
        assert_eq!(draw(&mut context), PlotNavAction::None);
        context.io_mut().add_mouse_pos_event([105.0, 80.0]);
        assert_eq!(draw(&mut context), PlotNavAction::None);
        context
            .io_mut()
            .add_mouse_button_event(MouseButton::Left, true);
        assert_eq!(draw(&mut context), PlotNavAction::None);
        context
            .io_mut()
            .add_mouse_button_event(MouseButton::Left, false);
        assert_eq!(draw(&mut context), PlotNavAction::Center);
        context.io_mut().add_mouse_pos_event([45.0, 50.0]);
        assert_eq!(draw(&mut context), PlotNavAction::None);
        context
            .io_mut()
            .add_mouse_button_event(MouseButton::Left, true);
        assert_eq!(draw(&mut context), PlotNavAction::None);
        context
            .io_mut()
            .add_mouse_button_event(MouseButton::Left, false);
        assert_eq!(draw(&mut context), PlotNavAction::Reset);
    }

    #[test]
    fn value_table_row_height_is_stable_while_editing() {
        let mut context = Context::create();
        context.set_ini_filename(None::<String>).unwrap();
        context.io_mut().set_display_size([500.0, 300.0]);
        context.io_mut().set_delta_time(1.0 / 60.0);
        context
            .font_atlas()
            .try_claim_legacy_renderer()
            .unwrap()
            .build();
        let mut next_row_positions = Vec::new();
        let mut cell_bounds = Vec::new();
        for editing in [false, true] {
            let ui = context.frame();
            ui.window("Stable value rows")
                .size([400.0, 200.0], Condition::Always)
                .build(|| {
                    let _padding = ui.push_style_var(StyleVar::CellPadding(TABLE_CELL_PADDING));
                    if let Some(_table) = ui.begin_table("values", 1) {
                        let row_height = ui.frame_height() + 2.0 * TABLE_CELL_PADDING[1];
                        ui.table_next_row_with_flags(TableRowFlags::NONE, row_height);
                        ui.table_next_column();
                        if editing {
                            let mut value = "42".to_owned();
                            ui.set_next_item_width(120.0);
                            ui.input_text("##cell", &mut value).build();
                        } else {
                            let _align = ui.push_style_var(StyleVar::ButtonTextAlign([0.5, 0.5]));
                            ui.button_with_size("42##cell", [120.0, ui.frame_height()]);
                        }
                        cell_bounds.push((ui.item_rect_min(), ui.item_rect_max()));
                        ui.table_next_row_with_flags(TableRowFlags::NONE, row_height);
                        ui.table_next_column();
                        ui.text("next row");
                        next_row_positions.push(ui.item_rect_min()[1]);
                    }
                });
            context.end_frame();
        }
        assert_eq!(next_row_positions.len(), 2);
        assert!((next_row_positions[0] - next_row_positions[1]).abs() < 0.5);
        for axis in 0..2 {
            assert!((cell_bounds[0].0[axis] - cell_bounds[1].0[axis]).abs() < 0.5);
            assert!((cell_bounds[0].1[axis] - cell_bounds[1].1[axis]).abs() < 0.5);
        }
    }

    #[test]
    fn selected_group_and_dataset_render_without_scope_errors() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/arrays/space_demo.hdf5");
        let file = File::open(&path).unwrap();
        let settings = Settings::load().unwrap();
        let mut context = Context::create();
        context.set_ini_filename(None::<String>).unwrap();
        context.io_mut().set_display_size([500.0, 400.0]);
        context.io_mut().set_delta_time(1.0 / 60.0);
        context
            .font_atlas()
            .try_claim_legacy_renderer()
            .unwrap()
            .build();
        let mut geolocation_cache = HashMap::new();
        for selected_path in ["/observations", "/observations/swath_2d"] {
            let mut selected = Some(Selection {
                file: 0,
                path: selected_path.into(),
            });
            let ui = context.frame();
            ui.window("Selected tree row").build(|| {
                for entry in &file.tree.children {
                    draw_entry(
                        ui,
                        entry,
                        &file,
                        0,
                        false,
                        &mut selected,
                        &mut geolocation_cache,
                        &mut HashMap::new(),
                        &mut NoticeCenter::default(),
                        true,
                        settings.show_long_name,
                        &settings.dataset_rules,
                        true,
                        settings.rgb.show_derived_entries,
                        settings.tutorial_tips,
                        &settings.palette,
                    );
                }
            });
            context.end_frame();
        }
    }

    #[test]
    fn double_click_on_selected_dataset_requests_reload() {
        use dear_app::imgui::MouseButton;

        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/arrays/space_demo.hdf5");
        let file = File::open(&path).unwrap();
        let entry = find_entry(&file.tree, "/observations/swath_2d").unwrap();
        let settings = Settings::load().unwrap();
        let mut context = Context::create();
        context.set_ini_filename(None::<String>).unwrap();
        context.io_mut().set_display_size([500.0, 300.0]);
        context.io_mut().set_delta_time(1.0 / 60.0);
        context
            .font_atlas()
            .try_claim_legacy_renderer()
            .unwrap()
            .build();
        let mut selection = Some(Selection {
            file: 0,
            path: entry.path.clone(),
        });
        let mut geolocation_cache = HashMap::new();
        fn draw(
            context: &mut Context,
            entry: &Entry,
            file: &File,
            selection: &mut Option<Selection>,
            geolocation_cache: &mut HashMap<(usize, String), Option<Geolocation>>,
            settings: &Settings,
        ) -> (bool, ([f32; 2], [f32; 2])) {
            let ui = context.frame();
            let mut reload = false;
            let mut bounds = ([0.0; 2], [0.0; 2]);
            ui.window("Double click dataset")
                .position([0.0, 0.0], Condition::Always)
                .size([400.0, 200.0], Condition::Always)
                .build(|| {
                    reload = draw_entry(
                        ui,
                        entry,
                        &file,
                        0,
                        false,
                        selection,
                        geolocation_cache,
                        &mut HashMap::new(),
                        &mut NoticeCenter::default(),
                        true,
                        settings.show_long_name,
                        &settings.dataset_rules,
                        true,
                        settings.rgb.show_derived_entries,
                        false,
                        &settings.palette,
                    );
                    bounds = (ui.item_rect_min(), ui.item_rect_max());
                });
            context.end_frame();
            (reload, bounds)
        }
        let (_, (min, max)) = draw(
            &mut context,
            entry,
            &file,
            &mut selection,
            &mut geolocation_cache,
            &settings,
        );
        let center = [(min[0] + max[0]) * 0.5, (min[1] + max[1]) * 0.5];
        context.io_mut().add_mouse_pos_event(center);
        context
            .io_mut()
            .add_mouse_button_event(MouseButton::Left, true);
        assert!(
            !draw(
                &mut context,
                entry,
                &file,
                &mut selection,
                &mut geolocation_cache,
                &settings
            )
            .0
        );
        context
            .io_mut()
            .add_mouse_button_event(MouseButton::Left, false);
        assert!(
            !draw(
                &mut context,
                entry,
                &file,
                &mut selection,
                &mut geolocation_cache,
                &settings
            )
            .0
        );
        context
            .io_mut()
            .add_mouse_button_event(MouseButton::Left, true);
        assert!(
            draw(
                &mut context,
                entry,
                &file,
                &mut selection,
                &mut geolocation_cache,
                &settings
            )
            .0
        );
    }

    #[test]
    fn dataset_icon_sits_below_parent_folder_icon() {
        let mut context = Context::create();
        context.set_ini_filename(None::<String>).unwrap();
        context.io_mut().set_display_size([500.0, 300.0]);
        context.io_mut().set_delta_time(1.0 / 60.0);
        context
            .font_atlas()
            .try_claim_legacy_renderer()
            .unwrap()
            .build();
        let ui = context.frame();
        ui.window("Tree alignment").build(|| {
            let folder_row_x = ui.cursor_screen_pos()[0];
            let folder_icon_x = tree_icon_x(ui, folder_row_x, true, false);
            let root_prefix = tree_label_prefix(ui, folder_row_x, false);
            let root_name_x = folder_row_x + ui.calc_text_size(format!("{root_prefix}X"))[0]
                - ui.calc_text_size("X")[0];
            let root_geo_icon_right = tree_icon_x(ui, folder_row_x, false, false) + 29.0;
            assert!(root_name_x >= root_geo_icon_right + 6.0);
            let node = ui
                .tree_node_config("folder")
                .opened(true, Condition::Always)
                .push();
            if let Some(_node) = node {
                let dataset_row_x = ui.cursor_screen_pos()[0];
                let prefix = tree_label_prefix(ui, dataset_row_x, true);
                let name_x = dataset_row_x + ui.calc_text_size(format!("{prefix}X"))[0]
                    - ui.calc_text_size("X")[0];
                let geo_icon_right = tree_icon_x(ui, dataset_row_x, false, true) + 29.0;
                assert!(name_x >= geo_icon_right + 6.0);
                assert!((name_x - root_name_x).abs() <= ui.calc_text_size(" ")[0].max(4.0));
                ui.selectable_config("dataset").build();
                let dataset_icon_x = tree_icon_x(ui, dataset_row_x, false, true);
                assert!((dataset_icon_x - folder_icon_x).abs() < 0.5);
            } else {
                panic!("folder should be open");
            }
        });
    }

    #[test]
    fn root_dataset_icon_aligns_with_root_group_icon() {
        let mut context = Context::create();
        context.set_ini_filename(None::<String>).unwrap();
        context.io_mut().set_display_size([500.0, 300.0]);
        context.io_mut().set_delta_time(1.0 / 60.0);
        context
            .font_atlas()
            .try_claim_legacy_renderer()
            .unwrap()
            .build();
        let ui = context.frame();
        ui.window("Root tree alignment").build(|| {
            let group_row_x = ui.cursor_screen_pos()[0];
            let group_icon_x = tree_icon_x(ui, group_row_x, true, false);
            ui.tree_node_config("group")
                .opened(false, Condition::Always)
                .push();
            let dataset_row_x = ui.cursor_screen_pos()[0];
            let dataset_icon_x = tree_icon_x(ui, dataset_row_x, false, false);
            assert!((dataset_icon_x - group_icon_x).abs() < 0.5);
        });
    }

    #[test]
    fn dimension_scale_entries_use_the_dimension_icon() {
        let mut entry = Entry {
            name: "ground_pixel".into(),
            path: "/ground_pixel".into(),
            kind: Kind::Dataset {
                shape: vec![32],
                numeric: true,
            },
            is_dimension_scale: false,
            children: Vec::new(),
        };
        assert_eq!(leaf_tree_icon(&entry, false), TreeEntryIcon::Dataset);
        entry.is_dimension_scale = true;
        assert_eq!(leaf_tree_icon(&entry, false), TreeEntryIcon::Dimension);
    }

    #[test]
    fn virtual_derived_dataset_entries_use_the_eye_icon() {
        let mut entry = Entry {
            name: "RGB (2, 1, 0)".into(),
            path: "/cube/@h5jive/rgb/2/1/0".into(),
            kind: Kind::Dataset {
                shape: vec![3, 32, 48],
                numeric: true,
            },
            is_dimension_scale: false,
            children: Vec::new(),
        };
        assert_eq!(leaf_tree_icon(&entry, true), TreeEntryIcon::Eye);
        assert_eq!(leaf_tree_icon(&entry, false), TreeEntryIcon::Dataset);
        entry.kind = Kind::Dataset {
            shape: vec![33],
            numeric: true,
        };
        entry.is_dimension_scale = true;
        assert_eq!(leaf_tree_icon(&entry, true), TreeEntryIcon::Dimension);
    }

    #[test]
    fn bundled_envi_derived_entries_use_the_eye_icon() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/rasters/envi_geographic.bsq");
        let mut file = File::open(&path).unwrap();
        let rgb = file
            .add_derived_view(h5jive_data::DerivedRecipe::rgb(
                "/envi_geographic/data",
                [0, 1, 2],
            ))
            .unwrap();
        let rgb_entry = find_entry(&file.tree, &rgb).unwrap();
        let source_entry = find_entry(&file.tree, "/envi_geographic/data").unwrap();
        assert_eq!(
            leaf_tree_icon(rgb_entry, file.derived_recipe(&rgb_entry.path).is_some()),
            TreeEntryIcon::Eye
        );
        assert_eq!(
            leaf_tree_icon(
                source_entry,
                file.derived_recipe(&source_entry.path).is_some()
            ),
            TreeEntryIcon::Dataset
        );
    }

    #[test]
    fn overlay_navigation_does_not_scroll_a_child_panel() {
        let mut context = Context::create();
        let settings = Settings::load().unwrap();
        let mut visibility = ValueVisibility::default();
        context.set_ini_filename(None::<String>).unwrap();
        context.io_mut().set_display_size([700.0, 500.0]);
        context.io_mut().set_delta_time(1.0 / 60.0);
        context
            .font_atlas()
            .try_claim_legacy_renderer()
            .unwrap()
            .build();
        for frame in 0..2 {
            let ui = context.frame();
            ui.window("Volume layout smoke")
                .size([600.0, 400.0], Condition::Always)
                .build(|| {
                    ui.child_window("volume_panel")
                        .size([0.0, 280.0])
                        .build(ui, || {
                            let available = ui.content_region_avail();
                            let origin = ui.cursor_screen_pos();
                            ui.invisible_button(
                                "##volume_orbit",
                                [available[0] - 130.0, available[1] - 2.0],
                            );
                            draw_visibility_navigation(
                                ui,
                                "volume",
                                [origin[0] + available[0] - 126.0, origin[1]],
                                126.0,
                                1.0,
                                &mut visibility,
                                &settings.palette,
                                settings.tutorial_tips,
                                None,
                                false,
                            );
                            if frame == 1 {
                                assert_eq!(ui.scroll_max_y(), 0.0);
                            }
                        });
                });
            context.end_frame();
        }
    }
}

#[cfg(test)]
mod notice_tests {
    use super::super::*;
    use dear_app::imgui::{Condition, Context, MouseButton};

    #[test]
    fn error_notice_dismisses_over_modal_popup() {
        let palette = Settings::load().unwrap().palette;
        let mut context = Context::create();
        context.set_ini_filename(None::<String>).unwrap();
        context.io_mut().set_display_size([800.0, 600.0]);
        context.io_mut().set_delta_time(1.0 / 60.0);
        context
            .font_atlas()
            .try_claim_legacy_renderer()
            .unwrap()
            .build();
        let message =
            "A long error message that forces the notice to use its maximum width. ".repeat(8);
        let draw = |context: &mut Context, open_dialog: bool| {
            let ui = context.frame();
            let mut result = (0.0, false);
            ui.window("Notice host")
                .position([0.0, 0.0], Condition::Always)
                .size([800.0, 600.0], Condition::Always)
                .build(|| {
                    if open_dialog {
                        ui.open_popup("Modal dialog");
                    }
                    if let Some(_popup) = ui.begin_modal_popup_config("Modal dialog").begin() {
                        ui.text("Dialog content");
                    }
                    result = draw_notice_bubble(
                        &ui,
                        "error",
                        400.0,
                        40.0,
                        &message,
                        NoticeKind::Error,
                        true,
                        &palette,
                        520.0,
                    );
                });
            context.end_frame();
            result
        };

        let (height, _) = draw(&mut context, true);
        assert!(height > 0.0);
        let close = [400.0 + 260.0 - 21.0, 40.0 + height * 0.5];
        context.io_mut().add_mouse_pos_event(close);
        draw(&mut context, false);
        context
            .io_mut()
            .add_mouse_button_event(MouseButton::Left, true);
        draw(&mut context, false);
        context
            .io_mut()
            .add_mouse_button_event(MouseButton::Left, false);
        let (_, dismissed) = draw(&mut context, false);
        assert!(dismissed, "error notice should dismiss over a modal popup");
    }

    #[test]
    fn error_notice_dismisses_without_a_popup() {
        let palette = Settings::load().unwrap().palette;
        let mut context = Context::create();
        context.set_ini_filename(None::<String>).unwrap();
        context.io_mut().set_display_size([800.0, 600.0]);
        context.io_mut().set_delta_time(1.0 / 60.0);
        context
            .font_atlas()
            .try_claim_legacy_renderer()
            .unwrap()
            .build();
        let message = "Could not read coordinate metadata: not a dataset. ".repeat(8);
        let draw = |context: &mut Context| {
            let ui = context.frame();
            ui.window("Notice host")
                .position([0.0, 0.0], Condition::Always)
                .size([800.0, 600.0], Condition::Always)
                .build(|| {});
            let result = draw_notice_bubble(
                &ui,
                "error",
                400.0,
                40.0,
                &message,
                NoticeKind::Error,
                true,
                &palette,
                520.0,
            );
            context.end_frame();
            result
        };

        let (height, _) = draw(&mut context);
        assert!(height > 0.0);
        context
            .io_mut()
            .add_mouse_pos_event([400.0 + 260.0 - 21.0, 40.0 + height * 0.5]);
        draw(&mut context);
        context
            .io_mut()
            .add_mouse_button_event(MouseButton::Left, true);
        draw(&mut context);
        context
            .io_mut()
            .add_mouse_button_event(MouseButton::Left, false);
        let (_, dismissed) = draw(&mut context);
        assert!(dismissed, "error notice should dismiss without a popup");
    }

    #[test]
    fn loading_notice_cancels_over_a_modal_popup() {
        let palette = Settings::load().unwrap().palette;
        let mut context = Context::create();
        context.set_ini_filename(None::<String>).unwrap();
        context.io_mut().set_display_size([800.0, 600.0]);
        context.io_mut().set_delta_time(1.0 / 60.0);
        context
            .font_atlas()
            .try_claim_legacy_renderer()
            .unwrap()
            .build();
        let message = "Loading a large dataset from a remote HDF5 file. ".repeat(8);
        let draw = |context: &mut Context| {
            let ui = context.frame();
            let mut result = (0.0, false);
            ui.window("Notice host")
                .position([0.0, 0.0], Condition::Always)
                .size([800.0, 600.0], Condition::Always)
                .build(|| {
                    ui.open_popup("Loading modal dialog");
                    if let Some(_popup) =
                        ui.begin_modal_popup_config("Loading modal dialog").begin()
                    {
                        ui.text("Dialog content");
                    }
                    result = draw_notice_bubble(
                        &ui,
                        "loading",
                        400.0,
                        40.0,
                        &message,
                        NoticeKind::Loading,
                        true,
                        &palette,
                        520.0,
                    );
                });
            context.end_frame();
            result
        };

        let (height, _) = draw(&mut context);
        assert!(height > 0.0);
        let close = [400.0 + 260.0 - 21.0, 40.0 + height * 0.5];
        context.io_mut().add_mouse_pos_event(close);
        draw(&mut context);
        context
            .io_mut()
            .add_mouse_button_event(MouseButton::Left, true);
        draw(&mut context);
        context
            .io_mut()
            .add_mouse_button_event(MouseButton::Left, false);
        let (_, cancelled) = draw(&mut context);
        assert!(cancelled, "loading notice should cancel over a modal popup");
    }

    #[test]
    fn notice_close_blocks_control_beneath_after_focus_change() {
        let palette = Settings::load().unwrap().palette;
        let mut context = Context::create();
        context.set_ini_filename(None::<String>).unwrap();
        context.io_mut().set_display_size([800.0, 600.0]);
        context.io_mut().set_delta_time(1.0 / 60.0);
        context
            .font_atlas()
            .try_claim_legacy_renderer()
            .unwrap()
            .build();
        let message =
            "A long error message that forces the notice to use its maximum width. ".repeat(8);
        let mut underlying_clicks = 0;
        let mut draw = |context: &mut Context, notice_height: f32| {
            let ui = context.frame();
            ui.window("Underlying controls")
                .position([0.0, 0.0], Condition::Always)
                .size([800.0, 600.0], Condition::Always)
                .build(|| {
                    let close_center = [400.0 + 260.0 - 21.0, 40.0 + notice_height * 0.5];
                    ui.set_cursor_screen_pos([close_center[0] - 10.0, close_center[1] - 10.0]);
                    if ui.button_with_size("##under_notice", [20.0, 20.0]) {
                        underlying_clicks += 1;
                    }
                    ui.set_cursor_screen_pos([20.0, 300.0]);
                    ui.button_with_size("##focus_target", [80.0, 24.0]);
                });
            let (height, close_clicked) = draw_notice_bubble(
                &ui,
                "error",
                400.0,
                40.0,
                &message,
                NoticeKind::Error,
                true,
                &palette,
                520.0,
            );
            context.end_frame();
            (height, close_clicked)
        };

        let (notice_height, _) = draw(&mut context, 0.0);
        context.io_mut().add_mouse_pos_event([60.0, 312.0]);
        context
            .io_mut()
            .add_mouse_button_event(MouseButton::Left, true);
        draw(&mut context, notice_height);
        context
            .io_mut()
            .add_mouse_button_event(MouseButton::Left, false);
        draw(&mut context, notice_height);

        let close = [400.0 + 260.0 - 21.0, 40.0 + notice_height * 0.5];
        context.io_mut().add_mouse_pos_event(close);
        context
            .io_mut()
            .add_mouse_button_event(MouseButton::Left, true);
        draw(&mut context, notice_height);
        context
            .io_mut()
            .add_mouse_button_event(MouseButton::Left, false);
        let (_, dismissed) = draw(&mut context, notice_height);
        assert!(dismissed, "error notice should dismiss when clicking close");
        assert_eq!(
            underlying_clicks, 0,
            "clicking the notice close must not activate the control beneath it"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::super::PANEL_GAP;
    use super::{
        begin_control_columns, begin_control_columns_with_special, file_browser_command,
        heatmap_cell_rect,
    };
    use dear_app::imgui::{Condition, Context, Ui};
    use std::ffi::OsStr;
    use std::path::Path;

    fn footer_control_rects(
        ui: &Ui,
        name: &str,
        window_width: f32,
        special: bool,
    ) -> (bool, Vec<([f32; 2], [f32; 2])>) {
        let mut stacked = false;
        let mut rects = Vec::new();
        let table_id = format!("{name}_footer");
        ui.window(name)
            .size([window_width, 200.0], Condition::Always)
            .build(|| {
                let columns = if special {
                    begin_control_columns_with_special(ui, &table_id, 80.0, 80.0, 230.0)
                } else {
                    begin_control_columns(ui, &table_id, 80.0, 230.0)
                };
                if let Some(columns) = columns {
                    stacked = columns.stacked;
                    let groups = if special { 3 } else { 2 };
                    for group in 0..groups {
                        let width = ui.content_region_avail()[0].max(1.0);
                        ui.button_with_size(format!("group {group}"), [width, 24.0]);
                        rects.push((ui.item_rect_min(), ui.item_rect_max()));
                        if group + 1 < groups {
                            if columns.stacked {
                                ui.table_next_row();
                            }
                            ui.table_next_column();
                        }
                    }
                }
            });
        (stacked, rects)
    }

    #[test]
    fn footer_controls_stack_with_fixed_gaps() {
        let mut context = Context::create();
        context.set_ini_filename(None::<String>).unwrap();
        context.io_mut().set_display_size([900.0, 600.0]);
        context.io_mut().set_delta_time(1.0 / 60.0);
        context
            .font_atlas()
            .try_claim_legacy_renderer()
            .unwrap()
            .build();
        let ui = context.frame();

        let (stacked, rects) = footer_control_rects(&ui, "Narrow", 260.0, false);
        assert!(stacked);
        assert_eq!(rects.len(), 2);
        let gap = rects[1].0[1] - rects[0].1[1];
        assert!(
            (gap - PANEL_GAP).abs() < 0.5,
            "expected {PANEL_GAP}px vertical gap, got {gap}px: {rects:?}"
        );

        let (stacked, rects) = footer_control_rects(&ui, "Wide", 600.0, false);
        assert!(!stacked);
        assert_eq!(rects.len(), 2);
        assert!((rects[0].0[1] - rects[1].0[1]).abs() < 0.5);
        let gap = rects[1].0[0] - rects[0].1[0];
        assert!(
            (gap - PANEL_GAP).abs() < 0.5,
            "expected {PANEL_GAP}px horizontal gap, got {gap}px: {rects:?}"
        );

        let (stacked, rects) = footer_control_rects(&ui, "Narrow special", 300.0, true);
        assert!(stacked);
        assert_eq!(rects.len(), 3);
        for pair in rects.windows(2) {
            let gap = pair[1].0[1] - pair[0].1[1];
            assert!(
                (gap - PANEL_GAP).abs() < 0.5,
                "expected {PANEL_GAP}px vertical gap, got {gap}px: {rects:?}"
            );
        }

        let (stacked, rects) = footer_control_rects(&ui, "Wide special", 700.0, true);
        assert!(!stacked);
        assert_eq!(rects.len(), 3);
        for pair in rects.windows(2) {
            assert!((pair[0].0[1] - pair[1].0[1]).abs() < 0.5);
            let gap = pair[1].0[0] - pair[0].1[0];
            assert!(
                (gap - PANEL_GAP).abs() < 0.5,
                "expected {PANEL_GAP}px horizontal gap, got {gap}px: {rects:?}"
            );
        }
    }

    #[test]
    fn file_browser_command_uses_the_platform_launcher_and_directory() {
        let directory = Path::new("/tmp/settings/user");
        let command = file_browser_command(directory).unwrap();
        let expected = if cfg!(target_os = "macos") {
            "open"
        } else if cfg!(target_os = "windows") {
            "explorer"
        } else {
            "xdg-open"
        };
        assert_eq!(command.get_program(), OsStr::new(expected));
        assert_eq!(
            command.get_args().collect::<Vec<_>>(),
            [OsStr::new("/tmp/settings/user")]
        );
    }

    #[test]
    fn heatmap_cell_rect_normalizes_inverted_corners() {
        assert_eq!(
            heatmap_cell_rect([2.4, 5.2], [1.1, 3.6]),
            ([1.0, 3.0], [3.0, 6.0])
        );
    }
}
