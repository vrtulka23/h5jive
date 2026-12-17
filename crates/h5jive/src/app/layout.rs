use super::*;

const DUAL_PANE_ICON_WIDTH: f32 = 26.0;
const LOADING_BUBBLE_GRACE: Duration = Duration::from_millis(150);

fn volume_key_cells(key: &VolumeKey) -> usize {
    key.slice
        .axes
        .iter()
        .flatten()
        .fold(1usize, |total, &axis| {
            total.saturating_mul(key.slice.ranges[axis][1] - key.slice.ranges[axis][0] + 1)
        })
}

fn file_menu_label(path: &std::path::Path) -> String {
    path.file_name().map_or_else(
        || display_path(path),
        |name| name.to_string_lossy().into_owned(),
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum LoadingCancel {
    File(usize),
    Map,
    EarthBackground,
    EarthBackgroundDownload,
    HeatmapTile,
    HeatmapOverview,
    HeatmapViewOverview,
    HeatmapRange,
    Volume,
    VolumeRaster,
    Profile,
    Statistics,
    MetadataLoad,
    FindMatches,
    Browser(BrowserLoadingTask),
    Plugin(PluginLoadingTask),
}

struct LoadingBubble {
    id: String,
    label: String,
    cancel: Option<LoadingCancel>,
}

impl App {
    pub(super) fn draw(&mut self, ui: &Ui, plot_ui: &PlotUi<'_>, plot_ctx: &PlotContext) {
        let _tooltip_suppression = suppress_tooltips(self.session.pending_export.is_some());
        self.poll_cell_edit_job();
        self.poll_bulk_replace_job();
        self.poll_metadata_jobs();
        self.poll_file_open_jobs();
        self.poll_plugin_mutation();
        self.workspace
            .dataset_browser
            .poll(&self.settings.dataset_sources, &mut self.session.notices);
        let _gui_style = apply_gui_style(ui, &self.settings);
        let palette = self.settings.palette.clone();
        self.resource_monitor.sample();
        let size = ui.io().display_size();
        let tutorial_tips = self.settings.tutorial_tips;
        let mut navigation_path = None;
        let mut navigation_pair = None;
        let mut navigation_example = None;
        if self.session.pending_export.is_some() {
            ui.close_current_popup();
        }
        let menu_height = ui
            .main_menu_bar(|| {
                if let Some(_menu) = ui.begin_menu("Files") {
                    ui.text("Input file A");
                    if file_path_field(ui,"input_a",&mut self.session.file_path_inputs[0],360.0) {
                        self.open_file_picker(0);
                    }
                    item_tip(ui, tutorial_tips, "Path to file A", "Click the folder icon to browse, or type or paste a path directly.");
                    if ui.button("Load A") {
                        self.load_file_slot(0);
                    }
                    item_tip(ui, tutorial_tips, "", "File A is the primary file for browsing and comparisons.");
                    ui.separator();
                    ui.text("Input file B");
                    if file_path_field(ui,"input_b",&mut self.session.file_path_inputs[1],360.0) {
                        self.open_file_picker(1);
                    }
                    item_tip(ui, tutorial_tips, "Path to file B", "Click the folder icon to browse, or type or paste a path directly.");
                    if ui.button("Load B") {
                        self.load_file_slot(1);
                    }
                    item_tip(ui, tutorial_tips, "", "Load A first, then B for comparisons.");
                    ui.separator();
                    if let Some(_menu) = ui.begin_menu("Recent files") {
                        if self.settings.recent_files.is_empty() {
                            ui.text_disabled("No recent files");
                            item_tip(
                                ui,
                                tutorial_tips,
                                "",
                                "Files open successfully from the viewer and appear here automatically.",
                            );
                        }
                        let mut name_counts = HashMap::new();
                        for path in &self.settings.recent_files {
                            *name_counts.entry(file_menu_label(path)).or_insert(0) += 1;
                        }
                        for (index, path) in self.settings.recent_files.iter().enumerate() {
                            let exists = path.is_file();
                            let name = file_menu_label(path);
                            let label = if name_counts.get(&name).copied().unwrap_or(0) > 1 {
                                path.parent()
                                    .and_then(std::path::Path::file_name)
                                    .map_or_else(
                                        || name.clone(),
                                        |parent| {
                                            format!("{name} ({})", parent.to_string_lossy())
                                        },
                                    )
                            } else {
                                name
                            };
                            let item_label = format!("{label}##recent_file_{index}");
                            if ui.menu_item_enabled_selected_no_shortcut(
                                &item_label,
                                false,
                                exists,
                            ) {
                                navigation_path = Some(path.clone());
                            }
                            let path_text = if exists {
                                display_path(path)
                            } else {
                                format!("Not found: {}", display_path(path))
                            };
                            item_tip(
                                ui,
                                tutorial_tips,
                                &path_text,
                                "Open this file in the active pane; otherwise replace file A.",
                            );
                        }
                    }
                    if let Some(_menu) = ui.begin_menu("File shortcuts") {
                        if self.settings.file_shortcuts.is_empty() {
                            ui.text_disabled("No file shortcuts");
                            item_tip(
                                ui,
                                tutorial_tips,
                                "",
                                "Define shortcuts under viewer.application.file_shortcuts in settings/user/overrides.dip.",
                            );
                        }
                        for (index, shortcut) in self.settings.file_shortcuts.iter().enumerate() {
                            let exists = shortcut.path.is_file();
                            let item_label =
                                format!("{}##file_shortcut_{index}", shortcut.label);
                            if ui.menu_item_enabled_selected_no_shortcut(
                                &item_label,
                                false,
                                exists,
                            ) {
                                navigation_path = Some(shortcut.path.clone());
                            }
                            let path_text = if exists {
                                display_path(&shortcut.path)
                            } else {
                                format!("Not found: {}", display_path(&shortcut.path))
                            };
                            item_tip(
                                ui,
                                tutorial_tips,
                                &path_text,
                                "Open this shortcut in the active pane; otherwise replace file A.",
                            );
                        }
                    }
                    if let Some(_menu) = ui.begin_menu("Example files") {
                        if self.settings.example_files.is_empty() {
                            ui.text_disabled("No bundled examples found");
                            item_tip(
                                ui,
                                tutorial_tips,
                                "",
                                "Reinstall H5Jive to restore its bundled example files.",
                            );
                        }
                        let mut previous_group = None;
                        for (index, example) in self.settings.example_files.iter().enumerate() {
                            if previous_group.is_some_and(|group| group != example.group) {
                                ui.separator();
                            }
                            previous_group = Some(example.group);
                            let exists = example.path.is_file();
                            let item_label = format!("{}##example_file_{index}", example.label);
                            if ui.menu_item_enabled_selected_no_shortcut(
                                &item_label,
                                false,
                                exists,
                            ) {
                                navigation_example = Some(example.path.clone());
                            }
                            let path_text = if exists {
                                display_path(&example.path)
                            } else {
                                format!("Not found: {}", display_path(&example.path))
                            };
                            item_tip(
                                ui,
                                tutorial_tips,
                                &format!("{path_text}\n{}", example.description),
                                "Load this single-file example into file A and clear file B.",
                            );
                        }
                        for (index, pair) in self.settings.example_pairs.iter().enumerate() {
                            if previous_group.is_some_and(|group| group != pair.group) {
                                ui.separator();
                            }
                            previous_group = Some(pair.group);
                            let exists = pair.paths.iter().all(|path| path.is_file());
                            let item_label = format!("{}##example_pair_{index}", pair.label);
                            if ui.menu_item_enabled_selected_no_shortcut(
                                &item_label,
                                false,
                                exists,
                            ) {
                                navigation_pair = Some(pair.paths.clone());
                            }
                            let path_text = if exists {
                                format!(
                                    "A: {}\nB: {}",
                                    display_path(&pair.paths[0]),
                                    display_path(&pair.paths[1])
                                )
                            } else {
                                format!(
                                    "Missing:\nA: {}\nB: {}",
                                    display_path(&pair.paths[0]),
                                    display_path(&pair.paths[1])
                                )
                            };
                            item_tip(
                                ui,
                                tutorial_tips,
                                &format!("{path_text}\n{}", pair.description),
                                "Load both bundled example files into slots A and B.",
                            );
                        }
                    }
                    if self.workspace.workspace_mode == WorkspaceMode::DataInspector {
                        ui.separator();
                    }
                    if self.workspace.workspace_mode == WorkspaceMode::DataInspector
                        && ui.menu_item("Save current view...")
                    {
                        self.open_export_dialog();
                    }
                    if self.workspace.workspace_mode == WorkspaceMode::DataInspector {
                        item_tip(ui, tutorial_tips, "", "Export the active view as an image.");
                    }
                }
                if let Some(_menu) = ui.begin_menu("Appearance") {
                    if let Some(_gui_menu) = ui.begin_menu("GUI colors") {
                        for index in 0..self.settings.profiles.len() {
                            let selected = index == self.settings.active_profile;
                            let name = &self.settings.profiles[index].name;
                            let title = match name.as_str() {
                                "dark" => "Dark",
                                "light" => "Light",
                                "high_contrast" => "High contrast",
                                "soft_slate" => "Soft Slate",
                                _ => name,
                            };
                            let label = format!("{} {title}", if selected { "->" } else { "  " });
                            if ui.menu_item(&label) {
                                match self.settings.set_active_profile(index) {
                                    Ok(()) => self.pane.heatmap.cache = None,
                                    Err(error) => self.show_notice(
                                        NoticeKind::Error,
                                        format!("Could not save appearance: {error}"),
                                    ),
                                }
                            }
                            item_tip(
                                ui,
                                tutorial_tips,
                                "",
                                "Choose a color theme for the interface.",
                            );
                        }
                    }
                    if let Some(_data_menu) = ui.begin_menu("Data colors") {
                        for index in 0..self.settings.data_color_profiles.len() {
                            let selected = index == self.settings.active_data_colors;
                            let label = format!(
                                "{} {}",
                                if selected { "->" } else { "  " },
                                self.settings.data_color_profiles[index].label()
                            );
                            if ui.menu_item(&label) {
                                match self.settings.set_data_color_profile(index) {
                                    Ok(()) => self.pane.heatmap.cache = None,
                                    Err(error) => self.show_notice(
                                        NoticeKind::Error,
                                        format!("Could not save data colors: {error}"),
                                    ),
                                }
                            }
                            item_tip(
                                ui,
                                tutorial_tips,
                                "",
                                "Choose a colormap and contrasting special-value colors for data.",
                            );
                        }
                    }
                    ui.separator();
                    let earth_background_available = self
                        .settings
                        .earth_background_path
                        .as_ref()
                        .is_some_and(|path| path.is_file());
                    if earth_background_available {
                        let enabled = self.settings.earth_background_enabled;
                        if ui.menu_item_enabled_selected_no_shortcut(
                            "High-resolution Earth background",
                            enabled,
                            true,
                        ) {
                            self.set_earth_background_enabled(!enabled);
                        }
                        item_tip(
                            ui,
                            tutorial_tips,
                            "",
                            if enabled {
                                "Uncheck to keep the downloaded image cached but return to the bundled Earth texture."
                            } else {
                                "Check to use the downloaded high-resolution Earth background again."
                            },
                        );
                    } else {
                        if ui.menu_item("Download high-resolution Earth background...") {
                            self.workspace.show_earth_background_download = true;
                        }
                        item_tip(
                            ui,
                            tutorial_tips,
                            "",
                            "Open the optional download for the public-domain Natural Earth II 1:10m texture. No download starts until you confirm.",
                        );
                    }
                }
                if let Some(_menu) = ui.begin_menu("Help") {
                    let (section_title, _) = self.current_help_topic();
                    if ui.menu_item(format!("Help for current section: {section_title}...")) {
                        self.open_section_help();
                    }
                    item_tip(
                        ui,
                        tutorial_tips,
                        "",
                        "Open guidance for the active view or plugin.",
                    );
                    if ui.menu_item("Register datasets in DIPL...") {
                        self.workspace.show_dataset_registration_help = true;
                    }
                    item_tip(ui, tutorial_tips, "", "See how to register a Dataset Browser source and format.");
                    if ui.menu_item("DIPL overrides...") {
                        self.workspace.show_dip_override_help = true;
                    }
                    item_tip(ui, tutorial_tips, "", "See how to point registered datasets at local directories without editing bundled settings.");
                    if ui.menu_item("Appearances...") {
                        self.workspace.show_appearance_help = true;
                    }
                    item_tip(
                        ui,
                        tutorial_tips,
                        "",
                        "See how to create, override, and select GUI colors and data colors.",
                    );
                    let user_directory = self.settings.user_settings_directory();
                    if ui.menu_item("Go to settings directory") {
                        if let Err(error) = open_directory_in_file_browser(&user_directory) {
                            self.show_notice(
                                NoticeKind::Error,
                                format!(
                                    "Could not open {}: {error}",
                                    display_path(&user_directory)
                                ),
                            );
                        }
                    }
                    item_tip(
                        ui,
                        tutorial_tips,
                        &display_path(&user_directory),
                        "Open the local DIPL overrides and resources directory in the system file browser.",
                    );
                    ui.separator();
                    if ui.menu_item_enabled_selected_no_shortcut(
                        "Tutorial tips",
                        self.settings.tutorial_tips,
                        true,
                    ) {
                        if let Err(error) = self
                            .settings
                            .set_tutorial_tips(!self.settings.tutorial_tips)
                        {
                            self.show_notice(
                                NoticeKind::Error,
                                format!("Could not save Tutorial tips: {error}"),
                            );
                        }
                    }
                    item_tip(ui, tutorial_tips, "Extra guidance on hover", "Adds methodology and consequences to the short tooltip. Saved in DIPL overrides; uncheck to keep only normal tooltips.");
                }
                if let Some(_menu) = ui.begin_menu("H5Jive") {
                    let status = self.workspace.updater.status.clone();
                    let checking = self.workspace.updater.check_job.is_busy();
                    let installing = self.workspace.updater.install_job.is_busy();
                    let check_label = if checking {
                        "Checking for updates..."
                    } else {
                        "Check for updates..."
                    };
                    if ui.menu_item_enabled_selected_no_shortcut(
                        check_label,
                        false,
                        !checking && !installing,
                    ) {
                        self.start_manual_update_check();
                    }
                    item_tip(
                        ui,
                        tutorial_tips,
                        &self.settings.update_repository,
                        "Check the configured GitHub repository for a newer release.",
                    );
                    match status {
                        UpdateStatus::Available { tag, version } => {
                            let label = format!("Update to v{version}...");
                            if ui.menu_item(&label) {
                                self.start_update_install(tag, version);
                            }
                            item_tip(
                                ui,
                                tutorial_tips,
                                "",
                                "Install the available release through the same checksum-verifying installer as the command line.",
                            );
                        }
                        UpdateStatus::Installing { version } => {
                            ui.text_disabled(format!("Installing v{version}..."));
                        }
                        UpdateStatus::Installed { version } => {
                            ui.text_disabled(format!("v{version} installed - restart H5Jive"));
                        }
                        UpdateStatus::Deferred { version } => {
                            ui.text_disabled(format!("Close H5Jive to finish v{version}"));
                        }
                        UpdateStatus::UpToDate { .. }
                        | UpdateStatus::Idle
                        | UpdateStatus::Checking => {}
                        UpdateStatus::Failed => {
                            ui.text_disabled("Last update action failed");
                        }
                    }
                    ui.separator();
                    let automatic = self.settings.update_check_on_startup;
                    if ui.menu_item_enabled_selected_no_shortcut(
                        "Check automatically at startup",
                        automatic,
                        !installing,
                    ) {
                        if let Err(error) = self
                            .settings
                            .set_update_check_on_startup(!automatic)
                        {
                            self.show_notice(
                                NoticeKind::Error,
                                format!("Could not save update settings: {error}"),
                            );
                        }
                    }
                    item_tip(
                        ui,
                        tutorial_tips,
                        "Saved in settings/user/overrides.dip.",
                        "Check the configured repository once when H5Jive starts.",
                    );
                    ui.separator();
                    if ui.menu_item("About H5Jive") {
                        self.workspace.show_about = true;
                    }
                    item_tip(ui, tutorial_tips, "", "See the installed version and maintainer.");
                }
                ui.same_line();
                self.resource_monitor.draw(ui, &palette, self.display_backend);
                ui.window_size()[1]
            })
            .unwrap_or(0.0);
        if let Some(pair) = navigation_pair {
            self.load_file_pair(pair[0].clone(), pair[1].clone());
        } else if let Some(path) = navigation_example {
            self.load_example_a_only(path);
        } else if let Some(path) = navigation_path {
            self.open_navigation_file(path);
        }
        let flags = WindowFlags::NO_MOVE
            | WindowFlags::NO_RESIZE
            | WindowFlags::NO_COLLAPSE
            | WindowFlags::NO_SAVED_SETTINGS;
        let mode_bar_height = 44.0;
        {
            let _mode_bar_padding = ui.push_style_var(StyleVar::WindowPadding(FLUSH_PADDING));
            let _mode_bar_spacing = ui.push_style_var(StyleVar::ItemSpacing(FLUSH_ITEM_SPACING));
            ui.window("##workspace_mode_bar")
                .position([0.0, menu_height], Condition::Always)
                .size([size[0], mode_bar_height], Condition::Always)
                .flags(flags | WindowFlags::NO_DECORATION | WindowFlags::NO_SCROLLBAR)
                .build(|| {
                    let total_width = ui.content_region_avail()[0];
                    let tab_width = total_width / WorkspaceMode::ALL.len() as f32;
                    for (index, mode) in WorkspaceMode::ALL.into_iter().enumerate() {
                        if index > 0 {
                            ui.same_line_with_spacing(0.0, 0.0);
                        }
                        let width = if index == WorkspaceMode::ALL.len() - 1 {
                            total_width - tab_width * index as f32
                        } else {
                            tab_width
                        };
                        let clicked = ui.invisible_button(
                            format!("##workspace_mode_{index}"),
                            [width, mode_bar_height],
                        );
                        let hovered = ui.is_item_hovered();
                        let min = ui.item_rect_min();
                        let max = ui.item_rect_max();
                        let selected = self.workspace.workspace_mode == mode;
                        let background = if selected {
                            mix_color(palette.panel, palette.accent, 0.17)
                        } else if hovered {
                            palette.view_hover
                        } else {
                            palette.panel
                        };
                        let draw = ui.get_window_draw_list();
                        draw.add_rect(min, max, background).filled(true).build();
                        if selected {
                            draw.add_rect([min[0], max[1] - 3.0], max, palette.accent)
                                .filled(true)
                                .build();
                        }
                        if index > 0 {
                            draw.add_line(min, [min[0], max[1]], palette.border).build();
                        }
                        let label = mode.title();
                        let text_size = ui.calc_text_size(label);
                        let icon_size = 20.0;
                        let icon_gap = 8.0;
                        let group_width = icon_size + icon_gap + text_size[0];
                        let group_x = min[0] + (width - group_width) * 0.5;
                        let text_y = min[1] + (mode_bar_height - text_size[1]) * 0.5;
                        let foreground = if selected || hovered {
                            palette.text
                        } else {
                            palette.muted
                        };
                        draw_workspace_mode_icon(
                            &draw,
                            mode,
                            [group_x, min[1] + (mode_bar_height - icon_size) * 0.5],
                            if selected { palette.accent } else { foreground },
                        );
                        draw.add_text([group_x + icon_size + icon_gap, text_y], foreground, label);
                        if clicked {
                            self.workspace.workspace_mode = mode;
                        }
                        item_tip(
                            ui,
                            tutorial_tips,
                            "",
                            match mode {
                                WorkspaceMode::DatasetBrowser => {
                                    "Find products in configured dataset sources."
                                }
                                WorkspaceMode::DataInspector => {
                                    "Explore file contents and visualize datasets."
                                }
                                WorkspaceMode::PluginLab => {
                                    "Open optional analysis and comparison tools."
                                }
                            },
                        );
                    }
                });
        }
        let menu_height = menu_height + mode_bar_height;
        let panel_height = (size[1] - menu_height).max(1.0);
        if self.file_mutation_busy() {
            self.draw_earth_background_download_dialog(ui);
            self.draw_global_status_overlays(ui, size);
            return;
        }
        if self.workspace.workspace_mode == WorkspaceMode::DatasetBrowser {
            self.pane.view_rect = [0.0; 4];
            self.draw_dataset_browser(ui, menu_height, panel_height, flags);
            self.draw_help_dialogs(ui);
            self.draw_earth_background_download_dialog(ui);
            self.draw_file_picker(ui);
            self.draw_global_status_overlays(ui, size);
            self.draw_file_drop_overlay(ui, size);
            return;
        }
        if self.workspace.workspace_mode != WorkspaceMode::DataInspector {
            self.pane.view_rect = [0.0; 4];
            self.draw_workspace_placeholder(
                ui,
                plot_ui,
                plot_ctx,
                menu_height,
                panel_height,
                flags,
            );
            self.draw_help_dialogs(ui);
            self.draw_earth_background_download_dialog(ui);
            self.draw_file_picker(ui);
            self.draw_global_status_overlays(ui, size);
            self.draw_file_drop_overlay(ui, size);
            return;
        }
        let side = self.workspace.sidebar_width.clamp(
            self.settings.sidebar_min_width,
            (size[0] - self.settings.viewer_min_width)
                .min(self.settings.sidebar_max_width)
                .max(self.settings.sidebar_min_width),
        );
        // The splitter supplies the shared edge; pane/window borders would
        // draw additional parallel lines on either side of it.
        let inspector_border = ui.push_style_var(StyleVar::WindowBorderSize(0.0));
        // Tiled panes meet flush; rounded backgrounds leave corner notches
        // at the top and bottom of the shared edge.
        let inspector_rounding = ui.push_style_var(StyleVar::WindowRounding(0.0));
        ui.window("Input files and dataset tree")
            .position([0.0, menu_height], Condition::Always)
            .size([side, panel_height], Condition::Always)
            .flags(flags | WindowFlags::NO_TITLE_BAR | WindowFlags::NO_SCROLLBAR)
            .build(|| {
                let selector_reserve = self.workspace.view_selector_height;
                let panel_bottom =
                    ui.cursor_pos_y() + ui.content_region_avail()[1] - selector_reserve;
                let panel_space = (panel_bottom
                    - ui.cursor_pos_y()
                    - self.settings.splitter_width
                    - 2.0 * PANEL_GAP)
                    .max(1.0);
                let minimum = self.settings.panel_min_height.min(panel_space * 0.5);
                let details_height = (panel_space * self.workspace.details_panel_fraction)
                    .clamp(minimum, (panel_space - minimum).max(minimum));
                let tree_height = (panel_space - details_height).max(1.0);
                let prior_selection = self.session.selection.clone();
                let prior_pane_selections = self
                    .workspace
                    .dual_view
                    .as_ref()
                    .map(|dual| dual.selections.clone());
                let dual_mode = self.workspace.dual_view.as_ref().map(|dual| dual.mode);
                let active_dual_pane = self
                    .workspace
                    .dual_view
                    .as_ref()
                    .map_or(0, |dual| dual.active);
                let prior_mirror_selections = self.workspace.mirror_selections.clone();
                let mut mirror_file = self
                    .workspace
                    .dual_view
                    .as_ref()
                    .map_or(self.workspace.mirror_file, |dual| dual.mirror_file);
                let mut pane_selections = prior_pane_selections.clone();
                let requested_tree_pane = self
                    .session
                    .tree_tab_request
                    .filter(|index| *index < 2);
                let mut mirror_changed = false;
                if dual_mode == Some(DualViewMode::Mirror) {
                    if let Some(requested) = requested_tree_pane.filter(|index| *index != mirror_file)
                    {
                        mirror_file = requested;
                        pane_selections = Some(prior_mirror_selections[requested].clone());
                        mirror_changed = true;
                    }
                }
                let mut active_tree_pane = None;
                let mut reload_requested = false;
                let mut picker_slot = None;
                ui.child_window("file_tree")
                    .size([0.0, tree_height])
                    .build(ui, || {
                        if let Some(_tabs) = ui.tab_bar("file_tree_tabs") {
                            for index in 0..2 {
                                let label = if index == 0 { "File A" } else { "File B" };
                                let tab_flags = if self.session.tree_tab_request == Some(index) {
                                    TabItemFlags::SET_SELECTED
                                } else {
                                    TabItemFlags::NONE
                                };
                                if let Some(_tab) = ui.tab_item_with_flags(label, None, tab_flags) {
                                    let clicked = ui.is_item_clicked();
                                    let selection = match dual_mode {
                                        Some(DualViewMode::Mirror) => {
                                            if clicked && index != mirror_file {
                                                mirror_file = index;
                                                if let Some(selections) = pane_selections.as_mut() {
                                                    *selections = prior_mirror_selections[index].clone();
                                                }
                                                mirror_changed = true;
                                            }
                                            match pane_selections.as_mut() {
                                                Some(selections) => {
                                                    &mut selections[active_dual_pane]
                                                }
                                                None => &mut self.session.selection,
                                            }
                                        }
                                        Some(DualViewMode::Split) => {
                                            if pane_selections.is_some() {
                                                active_tree_pane = Some(index);
                                            }
                                            match pane_selections.as_mut() {
                                                Some(selections) => &mut selections[index],
                                                None => &mut self.session.selection,
                                            }
                                        }
                                        None => &mut self.session.selection,
                                    };
                                    item_tip(ui, self.settings.tutorial_tips, "", "Switch between the two loaded file trees.");
                                    ui.child_window(format!("file_tree_slot_{index}"))
                                        .size([0.0, 0.0])
                                        .build(ui, || {
                                            if let Some(file) = self.session.files.get(index) {
                                                if draw_file_root(
                                                    ui,
                                                    file,
                                                    index,
                                                    selection,
                                                    self.settings.tutorial_tips,
                                                    &self.settings.palette,
                                                ) {
                                                    picker_slot = Some(index);
                                                }
                                                ui.separator();
                                                for entry in &file.tree.children {
                                                    reload_requested |= draw_entry(
                                                        ui,
                                                        entry,
                                                        file,
                                                        index,
                                                        false,
                                                        selection,
                                                        &mut self.dataset.tree_geolocation_cache,
                                                        &mut self.dataset.tree_label_cache,
                                                        &mut self.session.notices,
                                                        self.settings.tree_metadata_tooltips,
                                                        &self.settings.dataset_rules,
                                                        self.settings.show_dataset_shape,
                                                        self.settings.tutorial_tips,
                                                        &self.settings.palette,
                                                    );
                                                }
                                            } else {
                                                if ui.selectable_config(format!("Choose a file for {label}...##empty_file_{index}")).build() {
                                                    picker_slot = Some(index);
                                                }
                                                item_tip(ui, self.settings.tutorial_tips,
                                                    "Choose a file for this tab",
                                                    "Loads the chosen file into this tree; the other file tab is unaffected.");
                                            }
                                        });
                                }
                            }
                            self.session.tree_tab_request = None;
                        }
                    });
                if let Some(selections) = pane_selections {
                    match dual_mode {
                        Some(DualViewMode::Mirror) => {
                            self.session.selection = selections[active_dual_pane].clone();
                            self.workspace.mirror_selections[mirror_file] = selections.clone();
                            self.workspace.mirror_file = mirror_file;
                            self.workspace.dual_selections = selections.clone();
                            if let Some(dual) = self.workspace.dual_view.as_mut() {
                                dual.mirror_file = mirror_file;
                                dual.selections = selections;
                            }
                            if mirror_changed {
                                self.session.tree_tab_request = Some(mirror_file);
                            }
                        }
                        Some(DualViewMode::Split) => {
                            let active_tree_pane = requested_tree_pane.or(active_tree_pane);
                            if let Some(index) = active_tree_pane {
                                self.session.selection = selections[index].clone();
                            }
                            if let Some(dual) = self.workspace.dual_view.as_mut() {
                                dual.selections = selections.clone();
                            }
                            self.workspace.dual_selections = selections;
                            if let Some(index) = active_tree_pane {
                                self.set_dual_active(index);
                            }
                        }
                        None => {}
                    }
                }
                let prior_selection = match dual_mode {
                    Some(DualViewMode::Mirror) if mirror_changed => {
                        prior_mirror_selections[mirror_file][active_dual_pane].clone()
                    }
                    Some(DualViewMode::Split) => match (&prior_pane_selections, active_tree_pane) {
                        (Some(selections), Some(index)) => selections[index].clone(),
                        _ => prior_selection,
                    },
                    _ => prior_selection,
                };
                if let Some(slot) = picker_slot {
                    self.open_file_picker(slot);
                }
                if reload_requested && prior_selection == self.session.selection {
                    self.reload_selected_dataset();
                }
                if let (Some(previous), Some(requested)) =
                    (prior_selection, self.session.selection.clone())
                {
                    if (previous.file != requested.file || previous.path != requested.path)
                        && self.dataset.pending_cell_edits.keys().any(|key| {
                            key.file == previous.file && key.path == previous.path
                        })
                    {
                        self.session.selection = Some(previous);
                        self.session.queued_selection = Some(requested);
                    }
                }
                self.sync_dual_active_from_selection();
                self.refresh_selection();
                self.sync_dual_inactive();
                let delta = draw_splitter(
                    ui,
                    "##tree_details_splitter",
                    [ui.content_region_avail()[0], self.settings.splitter_width],
                    false,
                    &self.settings.palette,
                );
                self.workspace.details_panel_fraction =
                    (self.workspace.details_panel_fraction - delta / panel_space).clamp(0.0, 1.0);
                self.draw_details_panel(ui, details_height);
                let gap = (panel_bottom
                    - ui.cursor_pos_y()
                    - ui.clone_style().item_spacing()[1])
                    .max(0.0);
                if gap > 0.0 {
                    ui.dummy([1.0, gap]);
                }
                let selector_start = ui.cursor_pos_y();
                ui.separator();
                self.draw_view_selector(ui);
                self.workspace.view_selector_height = (ui.cursor_pos_y() - selector_start).max(1.0);
            });
        {
            let _padding = ui.push_style_var(StyleVar::WindowPadding(FLUSH_PADDING));
            let _minimum = ui.push_style_var(StyleVar::WindowMinSize([1.0, 1.0]));
            ui.window("##main_splitter_window")
                .position([side, menu_height], Condition::Always)
                .size(
                    [self.settings.splitter_width, panel_height],
                    Condition::Always,
                )
                .flags(flags | WindowFlags::NO_DECORATION | WindowFlags::NO_SCROLLBAR)
                .build(|| {
                    let delta = draw_splitter(
                        ui,
                        "##main_splitter",
                        [self.settings.splitter_width, panel_height],
                        true,
                        &self.settings.palette,
                    );
                    self.workspace.sidebar_width = (side + delta).clamp(
                        self.settings.sidebar_min_width,
                        (size[0] - self.settings.viewer_min_width)
                            .min(self.settings.sidebar_max_width)
                            .max(self.settings.sidebar_min_width),
                    );
                });
        }
        let side = self.workspace.sidebar_width.clamp(
            self.settings.sidebar_min_width,
            (size[0] - self.settings.viewer_min_width)
                .min(self.settings.sidebar_max_width)
                .max(self.settings.sidebar_min_width),
        ) + self.settings.splitter_width;
        self.pane.view_rect = [side, menu_height, (size[0] - side).max(1.0), panel_height];
        ui.window("###viewing_window")
            .position([side, menu_height], Condition::Always)
            .size([(size[0] - side).max(1.0), panel_height], Condition::Always)
            .flags(flags | WindowFlags::NO_TITLE_BAR)
            .build(|| {
                let available = ui.content_region_avail();
                let _wrapper_padding = ui.push_style_var(StyleVar::WindowPadding(FLUSH_PADDING));
                ui.child_window("##active_view_content")
                    .size([0.0, available[1]])
                    .build(ui, || {
                        if self.workspace.dual_view.is_some() {
                            self.draw_dual_view(ui, plot_ui, plot_ctx);
                        } else {
                            self.draw_view_body(ui, plot_ui, plot_ctx);
                        }
                    });
            });
        drop(inspector_rounding);
        drop(inspector_border);
        if self.session.pending_export.is_none() {
            self.draw_help_dialogs(ui);
            self.draw_earth_background_download_dialog(ui);
            self.draw_pending_selection_dialog(ui);
            self.draw_metadata_delete_dialog(ui);
            self.draw_file_picker(ui);
            self.draw_export_dialog(ui);
            self.draw_global_status_overlays(ui, size);
            self.draw_file_drop_overlay(ui, size);
        }
    }

    fn draw_view_body(&mut self, ui: &Ui, plot_ui: &PlotUi<'_>, plot_ctx: &PlotContext) {
        self.pane.figure_rect = [0.0; 4];
        self.pane.figure_legend_rect = None;
        if self.pane.view == ViewMode::Spatial3d {
            self.draw_volume_view(ui, plot_ui);
            return;
        }
        if self.pane.view == ViewMode::Profiles1d {
            self.draw_profile_view(ui);
            return;
        }
        if self.pane.view == ViewMode::WorldMap {
            self.draw_world_map_view(ui);
            return;
        }
        if self.pane.view == ViewMode::Globe {
            self.draw_globe_view(ui);
            return;
        }
        if self.pane.view == ViewMode::Metadata {
            self.draw_metadata_view(ui);
            return;
        }
        if !matches!(self.pane.view, ViewMode::Data | ViewMode::Slice2d) {
            self.draw_view_placeholder(ui);
            return;
        }
        self.draw_data_view(ui, plot_ui, plot_ctx);
    }

    fn draw_dual_view(&mut self, ui: &Ui, plot_ui: &PlotUi<'_>, plot_ctx: &PlotContext) {
        let available = ui.content_region_avail();
        let splitter = self.settings.splitter_width;
        let gap = PANEL_GAP;
        let usable = (available[0] - splitter - 2.0 * gap).max(1.0);
        let min_fraction = self.settings.dual_min_pane_fraction;
        let max_fraction = 1.0 - min_fraction;
        let left = (usable * self.workspace.dual_split_fraction)
            .clamp(usable * min_fraction, usable * max_fraction);
        let (active, selections, file_slots) =
            self.workspace
                .dual_view
                .as_ref()
                .map_or((0, [None, None], [0, 1]), |dual| {
                    (
                        dual.active,
                        dual.selections.clone(),
                        [dual.pane_file(0), dual.pane_file(1)],
                    )
                });
        let focused_selection = self.session.selection.clone();
        let mut clicked_pane = None;

        ui.child_window("##dual_view_a")
            .size([left, available[1]])
            .build(ui, || {
                if ui.is_window_hovered_with_flags(
                    dear_app::imgui::WindowHoveredFlags::CHILD_WINDOWS,
                ) && ui.is_mouse_clicked(dear_app::imgui::MouseButton::Left)
                {
                    clicked_pane = Some(0);
                }
                self.draw_dual_pane(
                    ui,
                    plot_ui,
                    plot_ctx,
                    0,
                    file_slots[0],
                    active,
                    selections[0].clone(),
                );
            });
        ui.same_line_with_spacing(0.0, gap);
        let delta = draw_splitter(
            ui,
            "##dual_view_splitter",
            [splitter, available[1]],
            true,
            &self.settings.palette,
        );
        if delta != 0.0 {
            self.workspace.dual_split_fraction =
                ((left + delta) / usable).clamp(min_fraction, max_fraction);
        }
        ui.same_line_with_spacing(0.0, gap);
        ui.child_window("##dual_view_b")
            .size([(usable - left).max(1.0), available[1]])
            .build(ui, || {
                if ui.is_window_hovered_with_flags(
                    dear_app::imgui::WindowHoveredFlags::CHILD_WINDOWS,
                ) && ui.is_mouse_clicked(dear_app::imgui::MouseButton::Left)
                {
                    clicked_pane = Some(1);
                }
                self.draw_dual_pane(
                    ui,
                    plot_ui,
                    plot_ctx,
                    1,
                    file_slots[1],
                    active,
                    selections[1].clone(),
                );
            });
        self.session.selection = focused_selection;
        if let Some(pane) = clicked_pane {
            self.activate_dual_pane(pane);
        }
    }

    fn activate_dual_pane(&mut self, pane: usize) {
        if self.workspace.dual_view.is_none() {
            return;
        }
        self.set_dual_active(pane);
        self.session.selection = self
            .workspace
            .dual_view
            .as_ref()
            .and_then(|dual| dual.selections[pane].clone());
        self.session.tree_tab_request = self
            .workspace
            .dual_view
            .as_ref()
            .map(|dual| dual.pane_file(pane));
    }

    fn draw_dual_pane(
        &mut self,
        ui: &Ui,
        plot_ui: &PlotUi<'_>,
        plot_ctx: &PlotContext,
        pane: usize,
        file_slot: usize,
        active: usize,
        selection: Option<Selection>,
    ) {
        let _pane_id = ui.push_id(pane as i32);
        let file_label = if file_slot == 0 { "A" } else { "B" };
        let file_name = self
            .session
            .files
            .get(file_slot)
            .map_or_else(|| "not loaded".to_owned(), |file| file.name.clone());
        let header_color = if pane == active {
            self.settings.palette.accent
        } else {
            self.settings.palette.muted
        };
        let dataset_path = dual_pane_dataset_path(selection.as_ref(), file_slot);
        let _header_padding = ui.push_style_var(StyleVar::CellPadding([0.0, 0.0]));
        if let Some(_table) = ui.begin_table("dual_pane_header", 2) {
            ui.table_setup_column_fixed_width(
                "",
                TableColumnFlags::NONE,
                DUAL_PANE_ICON_WIDTH + PANEL_GAP,
            );
            ui.table_setup_column_stretch_weight("", TableColumnFlags::NONE, 1.0);
            ui.table_next_row();
            ui.table_next_column();
            draw_dual_pane_file_icon(
                ui,
                file_label,
                header_color,
                if dataset_path.is_some() { 2 } else { 1 },
            );
            item_plain_tip(ui, &format!("File {file_label}"));
            ui.table_next_column();
            let _header_color = ui.push_style_color(StyleColor::Text, header_color);
            ui.text_wrapped(&file_name);
            if let Some(dataset_path) = dataset_path {
                ui.text_wrapped(dataset_path);
            }
        }
        ui.separator();

        if self.session.files.get(file_slot).is_none() {
            ui.text_wrapped(format!("File {file_label} is not loaded."));
            return;
        }
        let Some(selection) = selection.filter(|selection| selection.file == file_slot) else {
            ui.text(format!("Select a dataset from the File {file_label} tree."));
            return;
        };
        let Some(file) = self.session.files.get(file_slot) else {
            return;
        };
        if find_entry(&file.tree, &selection.path).is_none() {
            ui.text(format!("Dataset not found in File {file_label}."));
            return;
        }

        let saved_selection = self.session.selection.clone();
        self.session.selection = Some(selection);
        if pane == active {
            self.draw_view_body(ui, plot_ui, plot_ctx);
        } else {
            let Some(mut state) = self
                .workspace
                .dual_view
                .as_mut()
                .and_then(|dual| dual.inactive.take())
            else {
                self.session.selection = saved_selection;
                return;
            };
            state.swap_with_app(self);
            self.draw_view_body(ui, plot_ui, plot_ctx);
            state.swap_with_app(self);
            if let Some(dual) = self.workspace.dual_view.as_mut() {
                dual.inactive = Some(state);
            }
        }
        self.session.selection = saved_selection;
    }

    fn draw_file_drop_overlay(&self, ui: &Ui, size: [f32; 2]) {
        if !self.session.file_drop.hovering {
            return;
        }
        let draw = ui.get_foreground_draw_list();
        draw.add_rect([0.0, 0.0], size, [0.0, 0.0, 0.0, 0.68])
            .filled(true)
            .build();
        let margin = 24.0;
        let gap = 16.0;
        let half_width = ((size[0] - margin * 2.0 - gap) * 0.5).max(1.0);
        let selected = drop_slot(self.session.file_drop.pointer_x, size[0]);
        for slot in 0..2 {
            let min = [margin + slot as f32 * (half_width + gap), margin];
            let max = [min[0] + half_width, (size[1] - margin).max(margin + 1.0)];
            let active = selected == Some(slot);
            let fill = if active {
                mix_color(
                    self.settings.palette.panel,
                    self.settings.palette.accent,
                    0.30,
                )
            } else {
                self.settings.palette.panel
            };
            draw.add_rect(min, max, fill)
                .filled(true)
                .rounding(12.0)
                .build();
            draw.add_rect(
                min,
                max,
                if active {
                    self.settings.palette.accent
                } else {
                    self.settings.palette.border
                },
            )
            .rounding(12.0)
            .thickness(if active { 3.0 } else { 1.0 })
            .build();
            let label = if slot == 0 {
                "Drop as File A"
            } else {
                "Drop as File B"
            };
            let text_size = ui.calc_text_size(label);
            draw.add_text(
                [
                    (min[0] + max[0] - text_size[0]) * 0.5,
                    (min[1] + max[1] - text_size[1]) * 0.5,
                ],
                self.settings.palette.text,
                label,
            );
        }
    }

    fn loading_bubbles(&self) -> Vec<LoadingBubble> {
        let mut bubbles = Vec::new();
        for (slot, job) in self.session.file_open_jobs.iter().enumerate() {
            if job.is_busy() {
                bubbles.push(LoadingBubble {
                    id: format!("file-{slot}"),
                    label: format!("Loading file {}", if slot == 0 { "A" } else { "B" }),
                    cancel: Some(LoadingCancel::File(slot)),
                });
            }
        }
        if self.pane.geo.map_job.is_busy() {
            if let Some(label) = self.map_loading_label() {
                bubbles.push(LoadingBubble {
                    id: "map".to_owned(),
                    label: format!("Loading {label}"),
                    cancel: Some(LoadingCancel::Map),
                });
            }
        }
        if self.pane.geo.earth_background_job.is_busy() {
            bubbles.push(LoadingBubble {
                id: "earth-background".to_owned(),
                label: "Loading high-resolution Earth background detail".to_owned(),
                cancel: Some(LoadingCancel::EarthBackground),
            });
        }
        if self.workspace.earth_background_download_job.is_busy() {
            bubbles.push(LoadingBubble {
                id: "earth-background-download".to_owned(),
                label: "Downloading high-resolution Earth background".to_owned(),
                cancel: Some(LoadingCancel::EarthBackgroundDownload),
            });
        }
        if self.pane.heatmap.tile_job.is_busy() {
            if let Some(label) = self.heatmap_tile_loading_label() {
                bubbles.push(LoadingBubble {
                    id: "heatmap-tile".to_owned(),
                    label: format!("Loading {label}"),
                    cancel: Some(LoadingCancel::HeatmapTile),
                });
            }
        }
        if self.pane.heatmap.overview_job.is_busy() {
            bubbles.push(LoadingBubble {
                id: "heatmap-overview".to_owned(),
                label: "Loading 2D image".to_owned(),
                cancel: Some(LoadingCancel::HeatmapOverview),
            });
        }
        if self.pane.heatmap.view_overview_job.is_busy() {
            bubbles.push(LoadingBubble {
                id: "heatmap-view-overview".to_owned(),
                label: "Loading 2D overview".to_owned(),
                cancel: Some(LoadingCancel::HeatmapViewOverview),
            });
        }
        if self.pane.heatmap.range_job.is_busy() {
            bubbles.push(LoadingBubble {
                id: "heatmap-range".to_owned(),
                label: "Loading 2D range".to_owned(),
                cancel: Some(LoadingCancel::HeatmapRange),
            });
        }
        if self.pane.volume.job.is_busy() {
            if let Some(label) = self.volume_loading_label() {
                bubbles.push(LoadingBubble {
                    id: "volume".to_owned(),
                    label: format!("Loading {label}"),
                    cancel: Some(LoadingCancel::Volume),
                });
            }
        }
        if self.pane.volume.raster_job.is_some() {
            if let Some(label) = self.volume_raster_loading_label() {
                bubbles.push(LoadingBubble {
                    id: "volume-raster".to_owned(),
                    label: format!("Loading {label}"),
                    cancel: Some(LoadingCancel::VolumeRaster),
                });
            }
        }
        if self.pane.profile.job.is_busy() {
            let has_overview = self.pane.profile.cache.as_ref().is_some_and(|(_, result)| {
                result
                    .as_ref()
                    .is_ok_and(|data| data.sample_positions.is_some())
            });
            bubbles.push(LoadingBubble {
                id: "profile".to_owned(),
                label: if has_overview {
                    "Loading 1D profile detail"
                } else {
                    "Loading 1D profile"
                }
                .to_owned(),
                cancel: Some(LoadingCancel::Profile),
            });
        }
        if self.dataset.statistics_job.is_busy() {
            bubbles.push(LoadingBubble {
                id: "statistics".to_owned(),
                label: "Loading statistics and distribution".to_owned(),
                cancel: Some(LoadingCancel::Statistics),
            });
        }
        if self.metadata.load_job.is_busy() {
            bubbles.push(LoadingBubble {
                id: "metadata-load".to_owned(),
                label: "Loading metadata".to_owned(),
                cancel: Some(LoadingCancel::MetadataLoad),
            });
        }
        if self
            .pane
            .find_replace_dialog
            .as_ref()
            .is_some_and(|dialog| dialog.search_job.is_busy())
        {
            bubbles.push(LoadingBubble {
                id: "find-matches".to_owned(),
                label: "Loading find matches".to_owned(),
                cancel: Some(LoadingCancel::FindMatches),
            });
        }
        if self.dataset.cell_edit_job.is_some() {
            bubbles.push(LoadingBubble {
                id: "cell-edit".to_owned(),
                label: "Saving cell edit".to_owned(),
                cancel: None,
            });
        }
        if self.metadata.edit_job.is_some() {
            bubbles.push(LoadingBubble {
                id: "metadata-write".to_owned(),
                label: "Saving metadata".to_owned(),
                cancel: None,
            });
        }
        if let Some(job) = &self.dataset.bulk_replace_job {
            let processed = job.progress.load(Ordering::Relaxed);
            bubbles.push(LoadingBubble {
                id: "bulk-replace".to_owned(),
                label: format!("Saving bulk replace ({processed} cells)"),
                cancel: None,
            });
        }
        for task in self.workspace.dataset_browser.active_tasks() {
            bubbles.push(LoadingBubble {
                id: task.id(),
                label: self.workspace.dataset_browser.task_label(task),
                cancel: Some(LoadingCancel::Browser(task)),
            });
        }
        if let Some(label) = self.workspace.dataset_browser.background_task_label() {
            bubbles.push(LoadingBubble {
                id: "browser-background".to_owned(),
                label,
                cancel: None,
            });
        }
        if let Some(task) = self.session.plugin_write_job.key() {
            bubbles.push(LoadingBubble {
                id: format!("plugin-{}", task.id()),
                label: task.label().to_owned(),
                cancel: None,
            });
        }
        for task in self.workspace.plugins.active_tasks() {
            bubbles.push(LoadingBubble {
                id: format!("plugin-{}", task.id()),
                label: task.label().to_owned(),
                cancel: task.cancellable().then_some(LoadingCancel::Plugin(task)),
            });
        }
        bubbles
    }

    fn visible_loading_bubbles(&mut self) -> Vec<LoadingBubble> {
        let bubbles = self.loading_bubbles();
        let now = Instant::now();
        self.workspace
            .loading_seen
            .retain(|id, _| bubbles.iter().any(|bubble| &bubble.id == id));
        for bubble in &bubbles {
            self.workspace
                .loading_seen
                .entry(bubble.id.clone())
                .or_insert(now);
        }
        bubbles
            .into_iter()
            .filter(|bubble| {
                self.workspace
                    .loading_seen
                    .get(&bubble.id)
                    .is_some_and(|seen| now.duration_since(*seen) >= LOADING_BUBBLE_GRACE)
            })
            .collect()
    }

    fn cancel_loading(&mut self, cancel: &LoadingCancel) {
        match cancel {
            LoadingCancel::File(slot) => {
                if !self.session.file_open_jobs[*slot].cancel() {
                    return;
                }
                if let Some(path) = self.session.file_paths.get(*slot) {
                    self.session.file_path_inputs[*slot] = display_path(path);
                } else {
                    self.session.file_path_inputs[*slot].clear();
                }
                if *slot == 0 {
                    self.session.pending_browser_b = None;
                }
            }
            LoadingCancel::Map => {
                self.pane.geo.map_job.cancel();
            }
            LoadingCancel::EarthBackground => {
                self.pane.geo.earth_background_job.cancel();
            }
            LoadingCancel::EarthBackgroundDownload => {
                self.workspace.earth_background_download_job.cancel();
            }
            LoadingCancel::HeatmapTile => {
                self.pane.heatmap.tile_job.cancel();
            }
            LoadingCancel::HeatmapOverview => {
                self.pane.heatmap.overview_job.cancel();
            }
            LoadingCancel::HeatmapViewOverview => {
                self.pane.heatmap.view_overview_job.cancel();
            }
            LoadingCancel::HeatmapRange => {
                self.pane.heatmap.range_job.cancel();
            }
            LoadingCancel::Volume => {
                self.pane.volume.job.cancel();
            }
            LoadingCancel::VolumeRaster => {
                self.cancel_volume_raster();
            }
            LoadingCancel::Profile => {
                self.pane.profile.job.cancel();
            }
            LoadingCancel::Statistics => {
                self.dataset.statistics_job.cancel();
            }
            LoadingCancel::MetadataLoad => {
                self.metadata.load_job.cancel();
            }
            LoadingCancel::FindMatches => {
                if let Some(dialog) = self.pane.find_replace_dialog.as_mut() {
                    dialog.cancel.store(true, Ordering::Relaxed);
                    dialog.search_job.cancel();
                }
            }
            LoadingCancel::Browser(task) => {
                self.workspace.dataset_browser.cancel_task(*task);
            }
            LoadingCancel::Plugin(task) => {
                self.workspace.plugins.cancel_task(*task);
            }
        }
    }

    fn draw_global_status_overlays(&mut self, ui: &Ui, size: [f32; 2]) {
        let mut bubbles: Vec<(
            String,
            Option<u64>,
            NoticeKind,
            String,
            Option<LoadingCancel>,
        )> = Vec::new();
        for bubble in self.visible_loading_bubbles() {
            bubbles.push((
                format!("loading-{}", bubble.id),
                None,
                NoticeKind::Loading,
                bubble.label,
                bubble.cancel,
            ));
        }
        for notice in self.session.notices.iter() {
            bubbles.push((
                format!("notice-{}", notice.id()),
                Some(notice.id()),
                notice.kind,
                notice.message.clone(),
                None,
            ));
        }
        let max_width = (size[0] - 30.0).min(520.0).max(90.0);
        let mut top = 8.0;
        for (id, notice_id, kind, message, cancel) in bubbles {
            let closable = kind == NoticeKind::Error || cancel.is_some();
            let (height, close_clicked) = draw_notice_bubble(
                ui,
                &id,
                size[0] * 0.5,
                top,
                &message,
                kind,
                closable,
                &self.settings.palette,
                max_width,
            );
            if close_clicked {
                if let Some(cancel) = cancel {
                    self.cancel_loading(&cancel);
                } else if let Some(notice_id) = notice_id {
                    self.dismiss_notice(notice_id);
                }
            }
            top += height + PANEL_GAP;
        }
    }

    fn heatmap_tile_loading_label(&self) -> Option<&'static str> {
        let working = self.pane.heatmap.tile_job.key()?;
        let previous = self
            .pane
            .heatmap
            .cache
            .as_ref()
            .filter(|(_, result)| result.is_ok())
            .map(|(key, _)| key)
            .or_else(|| self.pane.heatmap.tiles.last().map(|(key, _)| key));
        let Some(previous) = previous.filter(|previous| {
            previous.file == working.file
                && previous.path == working.path
                && previous.slice == working.slice
        }) else {
            return Some(
                if self
                    .pane
                    .heatmap
                    .overview_cache
                    .as_ref()
                    .is_some_and(|(key, result)| {
                        key.file == working.file
                            && key.path == working.path
                            && key.slice == working.slice
                            && result.is_ok()
                    })
                {
                    "2D tile (refining resolution)"
                } else {
                    "2D tile"
                },
            );
        };
        let area =
            |bounds: [usize; 4]| (bounds[1] - bounds[0]).saturating_mul(bounds[3] - bounds[2]);
        Some(match area(working.bounds).cmp(&area(previous.bounds)) {
            std::cmp::Ordering::Less => "2D tile (refining resolution)",
            std::cmp::Ordering::Greater => "2D tile (reducing detail)",
            std::cmp::Ordering::Equal => "2D region",
        })
    }

    fn volume_loading_label(&self) -> Option<&'static str> {
        let working = self.pane.volume.job.key()?;
        let Some((previous, Ok(_))) = self.pane.volume.cache.as_ref().filter(|(key, _)| {
            key.file == working.file
                && key.path == working.path
                && key.slice.axes == working.slice.axes
        }) else {
            return Some("3D projection");
        };
        Some(
            match volume_key_cells(working).cmp(&volume_key_cells(previous)) {
                std::cmp::Ordering::Less => "3D projection (refining resolution)",
                std::cmp::Ordering::Greater => "3D projection (reducing detail)",
                std::cmp::Ordering::Equal => "3D projection region",
            },
        )
    }

    fn volume_raster_loading_label(&self) -> Option<&'static str> {
        let working = self.pane.volume.raster_job.as_ref()?.job.key()?;
        let Some((previous, _)) = self.pane.volume.raster.as_ref().filter(|(key, _)| {
            key.volume.file == working.volume.file && key.volume.path == working.volume.path
        }) else {
            return Some("3D render");
        };
        let smallest_layer =
            |key: &VolumeRasterKey| key.layer_keys.iter().map(volume_key_cells).min();
        Some(if working.scale[0] > previous.scale[0] * 1.001 {
            "3D render (refining resolution)"
        } else if working.scale[0] < previous.scale[0] * 0.999 {
            "3D render (reducing detail)"
        } else if smallest_layer(working) < smallest_layer(previous) {
            "3D render (refining resolution)"
        } else if smallest_layer(working) > smallest_layer(previous) {
            "3D render (reducing detail)"
        } else {
            "3D render"
        })
    }

    fn map_loading_label(&self) -> Option<&'static str> {
        let working = self.pane.geo.map_job.key()?;
        let Some((previous, Ok(_))) = self.pane.geo.map_cache.as_ref().filter(|(key, _)| {
            key.file == working.file
                && key.path == working.path
                && key.time == working.time
                && key.spectral == working.spectral
        }) else {
            return Some("map");
        };
        Some(match working.max_points.cmp(&previous.max_points) {
            std::cmp::Ordering::Greater => "map (refining resolution)",
            std::cmp::Ordering::Less => "map (reducing detail)",
            std::cmp::Ordering::Equal => "map",
        })
    }
    fn draw_workspace_placeholder(
        &mut self,
        ui: &Ui,
        plot_ui: &PlotUi<'_>,
        plot_ctx: &PlotContext,
        top: f32,
        height: f32,
        flags: WindowFlags,
    ) {
        ui.window(format!(
            "{}###workspace_content",
            self.workspace.workspace_mode.title()
        ))
        .position([0.0, top], Condition::Always)
        .size([ui.io().display_size()[0], height], Condition::Always)
        .flags(flags)
        .build(|| match self.workspace.workspace_mode {
            WorkspaceMode::DatasetBrowser => {
                if ui.button("Open data inspector") {
                    self.workspace.workspace_mode = WorkspaceMode::DataInspector;
                }
            }
            WorkspaceMode::PluginLab => {
                let write_allowed = [
                    self.file_mutation_admission(Some(0), false).is_ok(),
                    self.file_mutation_admission(Some(1), false).is_ok(),
                ];
                let mut picker_request = None;
                if let Some(selection) = self.workspace.plugins.draw(
                    ui,
                    plot_ui,
                    plot_ctx,
                    &self.session.files,
                    &self.session.file_paths,
                    &self.settings,
                    self.session.selection.as_ref(),
                    write_allowed,
                    &self.workspace.dataset_browser,
                    &mut picker_request,
                    &mut self.session.notices,
                ) {
                    if let Some(current) = &self.session.selection {
                        if (current.file != selection.file || current.path != selection.path)
                            && self
                                .dataset
                                .pending_cell_edits
                                .keys()
                                .any(|key| key.file == current.file && key.path == current.path)
                        {
                            self.session.queued_selection = Some(selection);
                        } else {
                            self.session.selection = Some(selection);
                        }
                    } else {
                        self.session.selection = Some(selection);
                    }
                    self.workspace.workspace_mode = WorkspaceMode::DataInspector;
                    self.switch_view(ViewMode::Data);
                }
                if let Some((a, b)) = self.workspace.plugins.take_file_pair() {
                    self.load_file_pair(a, b);
                }
                if let Some((target, path)) = picker_request {
                    self.open_file_picker_for(target, path);
                }
                if let Some(request) = self
                    .workspace
                    .plugins
                    .take_mutation_request(&self.session.file_paths)
                {
                    self.start_plugin_mutation(request);
                }
            }
            WorkspaceMode::DataInspector => {}
        });
    }
    fn current_help_topic(&self) -> (&'static str, &'static str) {
        match self.workspace.workspace_mode {
            WorkspaceMode::DatasetBrowser => (
                "Dataset browser",
                "Browse products indexed from the dataset sources configured in DIPL. Drag the divider to resize both panels and double-click a product to open it in the selected file slot.",
            ),
            WorkspaceMode::PluginLab => self.workspace.plugins.help_topic(&self.settings),
            WorkspaceMode::DataInspector => match self.pane.view {
                ViewMode::Spatial3d => (
                    "3D projection",
                    "Preview a numeric dataset as a 3D volume.",
                ),
                ViewMode::Slice2d => (
                    "2D slice",
                    "Inspect a numeric dataset as a 2D heatmap.",
                ),
                ViewMode::Profiles1d => (
                    "1D profiles",
                    "Plot numeric values along one selected dataset dimension.",
                ),
                ViewMode::WorldMap => (
                    "World map",
                    "Display geolocated observations on a flat world map.",
                ),
                ViewMode::Globe => (
                    "Globe",
                    "Display geolocated observations on a rotatable globe.",
                ),
                ViewMode::Data => (
                    "Data",
                    "Inspect and edit the selected file entry.",
                ),
                ViewMode::Metadata => (
                    "Metadata",
                    "Inspect and edit attributes for the selected file, group, or dataset.",
                ),
            },
        }
    }

    fn open_section_help(&mut self) {
        let topic = self.current_help_topic();
        let details = match self.workspace.workspace_mode {
            WorkspaceMode::DatasetBrowser => Some(SectionHelpDetails::Browser),
            WorkspaceMode::DataInspector => Some(SectionHelpDetails::Inspector(self.pane.view)),
            WorkspaceMode::PluginLab => self
                .workspace
                .plugins
                .help_plugin_key(&self.settings)
                .map(SectionHelpDetails::Plugin),
        };
        self.workspace.section_help_topic = Some(topic);
        self.workspace.section_help_details = details;
        self.workspace.show_section_help = true;
    }

    fn draw_help_popup<F>(
        &mut self,
        ui: &Ui,
        popup: &str,
        content_id: &str,
        show: bool,
        title: &str,
        content: F,
    ) where
        F: FnOnce(&Ui, &Palette),
    {
        if show {
            ui.open_popup(popup);
        }
        let palette = self.settings.palette.clone();
        let mut open = true;
        if let Some(_popup) = ui.begin_modal_popup_config(popup).opened(&mut open).begin() {
            ui.set_window_size_with_cond([720.0, 560.0], Condition::Always);
            help_title(ui, &palette, title);
            ui.separator();
            let _padding = dialog_padding(ui);
            ui.child_window(content_id)
                .size([0.0, 0.0])
                .child_flags(ChildFlags::ALWAYS_USE_WINDOW_PADDING)
                .build(ui, || content(ui, &palette));
        };
    }

    fn draw_help_dialogs(&mut self, ui: &Ui) {
        const SECTION_HELP_POPUP: &str = "Help###section_help";
        let show_section_help = std::mem::take(&mut self.workspace.show_section_help);
        let (title, help) = self
            .workspace
            .section_help_topic
            .unwrap_or_else(|| self.current_help_topic());
        let details = self.workspace.section_help_details;
        self.draw_help_popup(
            ui,
            SECTION_HELP_POPUP,
            "section_help_content",
            show_section_help,
            title,
            |ui, palette| {
                help_heading(ui, palette, "Overview");
                help_paragraph(ui, palette, help);
                match details {
                    Some(SectionHelpDetails::Browser) => {
                        draw_browser_help_details(ui, palette);
                    }
                    Some(SectionHelpDetails::Inspector(view)) => {
                        draw_inspector_help_details(view, ui, palette);
                    }
                    Some(SectionHelpDetails::Plugin(plugin)) => {
                        plugins::draw_help_details(plugin, ui, palette);
                    }
                    None => {}
                }
            },
        );
        self.draw_dataset_registration_help(ui);
        self.draw_dip_override_help(ui);
        self.draw_appearance_help(ui);
        self.draw_about_dialog(ui);
    }

    fn draw_dataset_registration_help(&mut self, ui: &Ui) {
        const POPUP: &str = "Help###dataset_registration_help";
        const SOURCE_EXAMPLE: &str = r#"dataset_sources[my_data] : dataset_source
  name = "My data"
  root = "/data/my_data"
  format link = {?dataset_formats[era5_single_levels]}
  tags = "local, example"
  path_fields = "date,time,index"
  product_regex = (
    "^"
    "(?P<year>[0-9]{4})(?P<month>[0-9]{2})(?P<day>[0-9]{2})"
    "T(?P<hour>[0-9]{2})(?P<minute>[0-9]{2})(?P<second>[0-9]{2})"
    "_(?P<index>[0-9]+)"
    "[.]nc$"
  )"#;
        const DIPFILE_EXAMPLE: &str = "overrides[]\n  file = \"overrides.dip\"\n\ncode[]\n  file = \"dataset/sources/my_data.dip\"";
        let show = std::mem::take(&mut self.workspace.show_dataset_registration_help);
        self.draw_help_popup(
            ui,
            POPUP,
            "dataset_registration_help_content",
            show,
            "Register a Dataset Browser source",
            |ui, palette| {
                help_heading(ui, palette, "Overview");
                help_paragraph(
                    ui,
                    palette,
                    "Registration uses two different files: a source file that describes your data, and DIPfile, which loads that source.",
                );

                help_heading(ui, palette, "1. Create the source file");
                ui.text("settings/user/dataset/sources/my_data.dip");
                help_paragraph(
                    ui,
                    palette,
                    "This file contains only the dataset_sources[...] definition. name sets the Browser label, root is the data directory, format link selects an existing format, and product_regex matches paths below root. Use forward slashes on Windows.",
                );
                help_code_block(
                    ui,
                    palette,
                    "dataset_registration_source_example",
                    SOURCE_EXAMPLE,
                );

                help_heading(ui, palette, "Choose available metadata");
                help_paragraph(
                    ui,
                    palette,
                    "path_fields selects date, time, orbit, and index search fields and columns. Use auto to infer named captures, or list a combination in date,time,orbit,index order. Use index for a sequence-only collection or none for filename/path search alone. Explicit fields need matching captures: year for date, hour for time, orbit, or index. Finer date/time components are optional. The example matches 20261130T083015_0009.nc.",
                );
                help_paragraph(
                    ui,
                    palette,
                    "Parenthesized adjacent quoted strings let you split the regex into logical directory, date, time, identifier, and suffix fragments. DIPL joins them without adding whitespace, so (?x) is unnecessary. Literal spaces and # keep their normal regex meaning. Single-line strings and existing file-format definitions still work.",
                );

                help_heading(ui, palette, "2. Register the source in the DIPfile");
                ui.text("settings/user/DIPfile");
                help_paragraph(
                    ui,
                    palette,
                    "DIPfile contains imports only: overrides[] and code[]. Do not paste dataset_sources[...] here. Keep existing entries and add one code[] block for each file that should be loaded. Paths are relative to DIPfile.",
                );
                help_code_block(
                    ui,
                    palette,
                    "dataset_registration_dipfile_example",
                    DIPFILE_EXAMPLE,
                );

                help_heading(ui, palette, "3. Load the source");
                help_paragraph(
                    ui,
                    palette,
                    "Restart H5Jive, select My data in Dataset Browser, then click Refresh index.",
                );

                help_heading(ui, palette, "Custom format");
                help_paragraph(
                    ui,
                    palette,
                    "If no bundled format fits, create settings/user/dataset/formats/my_format.dip using the dataset_format schema. Register that file with another code[] entry in DIPfile, then use format link = {?dataset_formats[my_format]} in the source.",
                );

                help_heading(ui, palette, "Schema help");
                help_code_block(
                    ui,
                    palette,
                    "dataset_registration_schema_example",
                    "h5jive --settings-help 'dataset_sources[my_data].product_regex'",
                );
            },
        );
    }

    fn draw_dip_override_help(&mut self, ui: &Ui) {
        const POPUP: &str = "Help###dip_override_help";
        let show = std::mem::take(&mut self.workspace.show_dip_override_help);
        self.draw_help_popup(
            ui,
            POPUP,
            "dip_override_help_content",
            show,
            "Override a bundled setting",
            |ui, palette| {
                help_heading(ui, palette, "Overview");
                help_paragraph(
                    ui,
                    palette,
                    "Edit settings/user/overrides.dip. This file changes existing runtime values only; it does not load files or define datasets. Do not edit the release-owned settings/runtime/ files.",
                );

                help_heading(ui, palette, "Point a bundled source at your data");
                help_code_block(
                    ui,
                    palette,
                    "dip_override_source_root_example",
                    "dataset_sources[s5p].root = \"/path/to/products\"",
                );

                help_heading(ui, palette, "Hide a bundled source");
                help_paragraph(ui, palette,
                    "Fresh installs include an enabled = true switch for every bundled source. Change the existing switch to false to hide that source. The starter file also includes a commented root-path example.");
                help_code_block(
                    ui,
                    palette,
                    "dip_override_hide_source_example",
                    "dataset_sources[gridmet].enabled = false",
                );

                help_heading(ui, palette, "Choose source search fields");
                help_code_block(
                    ui, palette, "dip_override_source_fields_example",
                    "dataset_sources[gome].path_fields = \"date,orbit\"",
                );
                help_paragraph(ui, palette,
                    "This shows date and orbit searches and columns. Use auto to infer all available captures, or select any combination in date,time,orbit,index order. The source regex must capture each explicitly requested field.");

                help_heading(ui, palette, "Choose appearances and guidance");
                help_code_block(
                    ui,
                    palette,
                    "dip_override_viewer_example",
                    "viewer.appearance.profile = \"light\"\nviewer.data_colors.profile = \"cividis_accessible\"\nviewer.application.tutorial_tips = false",
                );
                help_paragraph(
                    ui,
                    palette,
                    "GUI colors and data colors are independent. To create new profiles or override individual appearance colors, see Help -> Appearances... .",
                );

                help_heading(ui, palette, "Add file shortcuts");
                help_paragraph(
                    ui,
                    palette,
                    "Files > File shortcuts is filled from map entries under viewer.application.file_shortcuts. Each entry needs a unique DIPL key and a file path. label is the menu text; when omitted or blank, the DIPL key is shown instead.",
                );
                ui.text("settings/user/overrides.dip");
                help_code_block(
                    ui,
                    palette,
                    "dip_override_file_shortcut_example",
                    "viewer.application.file_shortcuts[example_product]\n  label = \"Example product\"\n  path = \"/data/example_product.h5\"",
                );
                help_paragraph(
                    ui,
                    palette,
                    "Shortcut paths may be absolute or relative to settings/runtime/. Save, restart H5Jive, and use Files > File shortcuts. Missing files stay listed but are disabled until they become available again. Recent files is updated automatically and is not configured in overrides.dip.",
                );

                help_paragraph(
                    ui,
                    palette,
                    "Use the source ID shown in Dataset Browser. Source roots in this file resolve from settings/runtime/; an absolute path is usually clearer. Use forward slashes on Windows, such as D:/satellite/S5P. Save, restart H5Jive, then refresh the source index. The installer preserves settings/user/.",
                );
                help_paragraph(
                    ui,
                    palette,
                    "For a new source or format, use Help -> Register datasets in DIPL... instead of overrides.dip.",
                );

                help_heading(ui, palette, "Schema help");
                help_code_block(
                    ui,
                    palette,
                    "dip_override_schema_example",
                    "h5jive --settings-help 'dataset_sources[s5p].root'",
                );
            },
        );
    }

    fn draw_appearance_help(&mut self, ui: &Ui) {
        const POPUP: &str = "Help###appearance_help";
        let show = std::mem::take(&mut self.workspace.show_appearance_help);
        self.draw_help_popup(
            ui,
            POPUP,
            "appearance_help_content",
            show,
            "GUI and data appearances",
            |ui, palette| {
                help_heading(ui, palette, "Overview");
                help_paragraph(
                    ui,
                    palette,
                    "Appearance has two independent categories. GUI colors control backgrounds, panels, text, borders, accents, comparison status, and notices. Data colors control continuous colormaps and the NaN, +Inf, -Inf, and fill colors used by data views. Select either category from Appearance; the choice is saved in settings/user/overrides.dip and restored on the next start.",
                );
                help_paragraph(
                    ui,
                    palette,
                    "Bundled profiles live in settings/runtime/themes/ and settings/runtime/data_colors/. Do not edit settings/runtime/: it is replaced on upgrade. Put overrides and new profiles under settings/user/.",
                );

                help_heading(ui, palette, "Override a bundled appearance");
                ui.text("settings/user/overrides.dip");
                help_code_block(
                    ui,
                    palette,
                    "appearance_help_override_example",
                    "viewer.appearance.profile = \"light\"\nviewer.data_colors.profile = \"cividis_accessible\"\nthemes[light].accent = \"#C45C12\"\ndata_color_profiles[cividis_accessible].nan = \"#FF2AD4\"",
                );
                help_paragraph(
                    ui,
                    palette,
                    "The first two lines choose whole profiles. The last two lines change individual fields in those profiles. Use the schema help commands below to find field names.",
                );
                help_paragraph(
                    ui,
                    palette,
                    "Data special colors are validated at startup against 256 samples of the selected colormap and against each other. min_special_chroma (30 by default) also excludes grey, white, black, and near-neutral colors. Invalid overrides report an error instead of being accepted.",
                );

                help_heading(ui, palette, "Add a GUI appearance profile");
                help_paragraph(
                    ui,
                    palette,
                    "Copy a bundled profile from settings/runtime/themes/, give it a new key, and edit the colors. Use schemas/appearance.dip for fields and defaults. Keep the bundled runtime files unchanged.",
                );
                ui.text("settings/user/themes/my_theme.dip");
                help_code_block(
                    ui,
                    palette,
                    "appearance_help_gui_profile_example",
                    "themes[my_theme] : appearance_profile\n  base = \"dark\"\n  rounding = 3.0\n  background = \"#111512\"\n  panel = \"#171F1B\"\n  text = \"#E6E8DF\"\n  border = \"#435148\"\n  table_row_alt = \"#151A16\"\n  muted = \"#929B91\"\n  accent = \"#B35A12\"\n  notice_info = \"#4E9BFF\"\n  notice_success = \"#5BD67D\"\n  notice_warning = \"#F4B13D\"\n  notice_error = \"#F16060\"\n  heatmap_low = \"#267C9A\"\n  heatmap_mid = \"#24C7D8\"\n  heatmap_high = \"#F3DD62\"\n  nan = \"#FF00D4\"\n  positive_inf = \"#FF9800\"\n  negative_inf = \"#125BFF\"\n  fill = \"#F2B49E\"",
                );
                help_paragraph(
                    ui,
                    palette,
                    "Register the file in settings/user/DIPfile, restart H5Jive, then choose the profile from Appearance > GUI colors.",
                );
                ui.text("settings/user/DIPfile");
                help_code_block(
                    ui,
                    palette,
                    "appearance_help_gui_register_example",
                    "code[]\n  file = \"themes/my_theme.dip\"",
                );
                help_paragraph(
                    ui,
                    palette,
                    "GUI profiles use status_same for matching comparison results (green by default) and status_different for differences (red by default). The active data colormap and special colors come only from the selected data color profile.",
                );

                help_heading(ui, palette, "Add a data color profile");
                ui.text("settings/user/data_colors/my_data_colors.dip");
                help_code_block(
                    ui,
                    palette,
                    "appearance_help_data_profile_example",
                    "data_color_profiles[my_data_colors] : data_color_profile\n  colormap = \"viridis\"\n  nan = \"#FF00D4\"\n  positive_inf = \"#FF9800\"\n  negative_inf = \"#125BFF\"\n  fill = \"#FFB3A1\"",
                );
                help_paragraph(
                    ui,
                    palette,
                    "colormap must be viridis, plasma, cividis, rdbu, spectral, or greys. Register the file in settings/user/DIPfile, restart, then choose it from Appearance > Data colors. Cividis is the colorblind-safe option.",
                );
                ui.text("settings/user/DIPfile");
                help_code_block(
                    ui,
                    palette,
                    "appearance_help_data_register_example",
                    "code[]\n  file = \"data_colors/my_data_colors.dip\"",
                );

                help_heading(ui, palette, "Schema help");
                help_code_block(
                    ui,
                    palette,
                    "appearance_help_schema_example",
                    "h5jive --settings-help 'themes[h5jive].accent'\nh5jive --settings-help 'data_color_profiles[viridis_high_contrast].nan'\nh5jive --settings-help 'viewer.data_colors.profile'",
                );
                help_paragraph(
                    ui,
                    palette,
                    "The Appearance menu saves color profile selections, the downloaded high-resolution Earth background path, and its enabled switch to settings/user/overrides.dip. It does not rewrite profile definitions. Restart H5Jive after editing DIPL files.",
                );
            },
        );
    }

    fn draw_about_dialog(&mut self, ui: &Ui) {
        const POPUP: &str = "H5Jive###about";
        let show = std::mem::take(&mut self.workspace.show_about);
        self.draw_help_popup(
            ui,
            POPUP,
            "about_help_content",
            show,
            "About H5Jive",
            |ui, palette| {
                help_heading(ui, palette, "Overview");
                help_paragraph(
                    ui,
                    palette,
                    &format!(
                        "H5Jive v{} - Dig into your data.",
                        env!("CARGO_PKG_VERSION")
                    ),
                );
                help_paragraph(
                    ui,
                    palette,
                    "Author and maintainer: Ondrej Pêgo Jaura. Licensed under MIT.",
                );

                help_heading(ui, palette, "Project links");
                help_paragraph(
                    ui,
                    palette,
                    "Open the project page, source repository, user guide, or issue tracker:",
                );
                help_link(
                    ui,
                    palette,
                    "Website: https://vrtulka23.github.io/h5jive/",
                    "https://vrtulka23.github.io/h5jive/",
                );
                help_link(
                    ui,
                    palette,
                    "GitHub: https://github.com/vrtulka23/h5jive",
                    "https://github.com/vrtulka23/h5jive",
                );
                help_link(
                    ui,
                    palette,
                    "Documentation: https://vrtulka23.github.io/h5jive/guide/",
                    "https://vrtulka23.github.io/h5jive/guide/",
                );
                help_link(
                    ui,
                    palette,
                    "Issues: https://github.com/vrtulka23/h5jive/issues",
                    "https://github.com/vrtulka23/h5jive/issues",
                );

                help_heading(ui, palette, "Contributing");
                help_paragraph(
                    ui,
                    palette,
                    "Contributions are welcome: bug reports, dataset-format examples, documentation fixes, and focused Plugin Lab tools. If a dataset layout or workflow is missing, please open an issue. Useful reports include the H5Jive version, operating system, steps to reproduce, and a small sample or format reference when available. Code and plugin pull requests are welcome too.",
                );
                help_link(
                    ui,
                    palette,
                    "Open a new issue: https://github.com/vrtulka23/h5jive/issues/new",
                    "https://github.com/vrtulka23/h5jive/issues/new",
                );
                help_link(
                    ui,
                    palette,
                    "Contributor guide: https://vrtulka23.github.io/h5jive/guide/plugin-lab.html",
                    "https://vrtulka23.github.io/h5jive/guide/plugin-lab.html",
                );
            },
        );
    }
    pub(super) fn draw_view_selector(&mut self, ui: &Ui) {
        let available = ui.content_region_avail()[0];
        let count = ViewMode::ALL.len() as f32;
        let max_gap = ((available - count * 20.0) / (count - 1.0)).max(0.0);
        let gap = self.settings.view_button_gap.min(max_gap);
        let _selector_spacing = ui.push_style_var(StyleVar::ItemSpacing([gap, gap]));
        let dataset_kind = self.session.selection.as_ref().and_then(|selection| {
            let file = self.session.files.get(selection.file)?;
            match &find_entry(&file.tree, &selection.path)?.kind {
                Kind::Dataset { shape, numeric } => Some(!shape.is_empty() && *numeric),
                _ => None,
            }
        });
        let dataset_available = dataset_kind.is_some();
        let array_dataset_available = dataset_kind == Some(true);
        let geo_available = self.selected_geo_source().is_some();
        let active_pane_label = self.workspace.dual_view.as_ref().map(|dual| {
            if dual.pane_file(dual.active) == 0 {
                "File A"
            } else {
                "File B"
            }
        });
        let width = ((available - (count - 1.0) * gap) / count).max(1.0);
        for (index, mode) in ViewMode::ALL.into_iter().enumerate() {
            if index > 0 {
                ui.same_line_with_spacing(0.0, gap);
            }
            let clicked = ui.invisible_button(
                format!("##view_{}", mode.key()),
                [width, self.settings.view_button_height],
            );
            let hovered = ui.is_item_hovered();
            let min = ui.item_rect_min();
            let max = ui.item_rect_max();
            let enabled = mode.available_for(
                self.session.selection.is_some(),
                dataset_available,
                array_dataset_available,
                geo_available,
            );
            if clicked && enabled {
                self.switch_view(mode);
            }
            draw_view_icon(
                ui,
                mode,
                min,
                max,
                self.pane.view == mode,
                hovered && enabled,
                &self.settings.palette,
            );
            if !enabled {
                let overlay = self.settings.palette.panel;
                ui.get_window_draw_list()
                    .add_rect(min, max, [overlay[0], overlay[1], overlay[2], 0.70])
                    .filled(true)
                    .build();
                item_tip(
                    ui,
                    self.settings.tutorial_tips,
                    if matches!(mode, ViewMode::WorldMap | ViewMode::Globe) {
                        "Select a geolocated numeric dataset to enable this view"
                    } else if dataset_available && mode.requires_array_dataset() {
                        "This dataset is shown in the Data view"
                    } else {
                        "Select a dataset from the tree to enable this view"
                    },
                    if dataset_available && mode.requires_array_dataset() {
                        "3D, 2D, and 1D views require a numeric array dataset."
                    } else {
                        "Choose a numeric dataset in the tree first."
                    },
                );
            } else {
                let title = match active_pane_label {
                    Some(label) => {
                        format!("{} - {} for {label}", mode.title(), mode.description())
                    }
                    None => format!("{} - {}", mode.title(), mode.description()),
                };
                item_tip(
                    ui,
                    self.settings.tutorial_tips,
                    &title,
                    if active_pane_label.is_some() {
                        "Switch this view for the active pane without changing its selected dataset."
                    } else {
                        "Click to switch views without changing the selected dataset."
                    },
                );
            }
        }
        self.draw_view_layout_control(ui);
    }

    fn draw_view_layout_control(&mut self, ui: &Ui) {
        const LABELS: [&str; 3] = ["Single", "Mirror", "Dual"];
        let current = match self.workspace.dual_view.as_ref().map(|dual| dual.mode) {
            None => 0,
            Some(DualViewMode::Mirror) => 1,
            Some(DualViewMode::Split) => 2,
        };
        let wide_enough = self.view_layout_wide_enough(ui.io().display_size()[0]);
        let width = ui.content_region_avail()[0].max(1.0);
        let height = self.settings.view_button_height;
        let clicked = ui.invisible_button("##view_layout_control", [width, height]);
        let hovered = ui.is_item_hovered();
        let min = ui.item_rect_min();
        let max = ui.item_rect_max();
        let segment_width = width / LABELS.len() as f32;
        let center_y = (min[1] + max[1]) * 0.5;
        let pointer_x = ui.io().mouse_pos()[0];
        let hovered_segment = hovered.then(|| {
            (((pointer_x - min[0]) / segment_width).floor() as usize).min(LABELS.len() - 1)
        });
        let segment_min = |index: usize| [min[0] + segment_width * index as f32, min[1]];
        let segment_max = |index: usize| [min[0] + segment_width * (index + 1) as f32, max[1]];
        let text_height = ui.text_line_height();
        let palette = &self.settings.palette;
        let rounding = ui.clone_style().frame_rounding();
        let inner_rounding = (rounding - 1.0).max(0.0);
        let divider_inset = (height * 0.12).clamp(4.0, 7.0);
        let draw = ui.get_window_draw_list();
        draw.add_rect(min, max, palette.panel)
            .filled(true)
            .rounding(rounding)
            .build();
        draw.add_rect(
            segment_min(current),
            segment_max(current),
            palette.view_selected,
        )
        .filled(true)
        .rounding(inner_rounding)
        .build();
        if let Some(index) =
            hovered_segment.filter(|index| *index != current && (*index == 0 || wide_enough))
        {
            draw.add_rect(segment_min(index), segment_max(index), palette.view_hover)
                .filled(true)
                .rounding(inner_rounding)
                .build();
        }
        draw.add_rect(min, max, palette.border)
            .rounding(rounding)
            .thickness(1.0)
            .build();
        for index in 1..LABELS.len() {
            let x = min[0] + segment_width * index as f32;
            draw.add_line(
                [x, min[1] + divider_inset],
                [x, max[1] - divider_inset],
                palette.border,
            )
            .thickness(1.0)
            .build();
        }

        for (index, label) in LABELS.into_iter().enumerate() {
            let selected = index == current;
            let icon_hovered = hovered_segment == Some(index);
            let icon_enabled = index == 0 || wide_enough;
            let text_size = ui.calc_text_size(label);
            let center_x = min[0] + segment_width * (index as f32 + 0.5);
            let icon_width = 14.0;
            let icon_gap = 3.0;
            let group_width = icon_width + icon_gap + text_size[0];
            let group_left = center_x - group_width * 0.5;
            let icon_left = group_left;
            let icon_top = center_y - 6.0;
            let color = if selected || icon_hovered && icon_enabled {
                palette.text
            } else if icon_enabled {
                palette.muted
            } else {
                mix_color(palette.muted, palette.panel, 0.55)
            };
            if index == 0 {
                draw.add_rect(
                    [icon_left + 2.0, icon_top],
                    [icon_left + 13.0, icon_top + 12.0],
                    color,
                )
                .thickness(1.5)
                .build();
            } else {
                if index == 1 {
                    draw.add_rect(
                        [icon_left, icon_top],
                        [icon_left + 4.0, icon_top + 12.0],
                        color,
                    )
                    .thickness(1.5)
                    .build();
                    draw.add_rect(
                        [icon_left + 10.0, icon_top],
                        [icon_left + 14.0, icon_top + 12.0],
                        color,
                    )
                    .thickness(1.5)
                    .build();
                    draw.add_line(
                        [icon_left + 7.0, icon_top - 1.0],
                        [icon_left + 7.0, icon_top + 13.0],
                        color,
                    )
                    .thickness(1.0)
                    .build();
                } else {
                    draw.add_rect(
                        [icon_left, icon_top],
                        [icon_left + 5.0, icon_top + 12.0],
                        color,
                    )
                    .thickness(1.5)
                    .build();
                    draw.add_rect(
                        [icon_left + 9.0, icon_top],
                        [icon_left + 14.0, icon_top + 12.0],
                        color,
                    )
                    .thickness(1.5)
                    .build();
                }
            }
            draw.add_text(
                [
                    group_left + icon_width + icon_gap,
                    center_y - text_height * 0.5,
                ],
                color,
                label,
            );
        }

        if clicked && hovered_segment.is_some_and(|index| index == 0 || wide_enough) {
            self.set_view_layout(match hovered_segment {
                Some(1) => Some(DualViewMode::Mirror),
                Some(2) => Some(DualViewMode::Split),
                _ => None,
            });
        }
        let over_multi = hovered_segment.is_some_and(|index| index != 0);
        item_tip(
            ui,
            self.settings.tutorial_tips,
            if over_multi && !wide_enough {
                "Widen the window to enable side-by-side view"
            } else {
                match hovered_segment {
                    Some(0) => "Switch to single-pane layout",
                    Some(1) => "Switch to mirrored side-by-side layout",
                    Some(2) => "Switch to independent File A and File B panes",
                    _ => "",
                }
            },
            if over_multi && !wide_enough {
                "A two-pane layout needs enough width for both panes."
            } else if hovered_segment == Some(1) {
                "Both panes show the active File A or File B tree, with independent dataset selections and controls."
            } else if hovered_segment == Some(2) {
                "The left pane shows File A and the right pane shows File B."
            } else {
                "Choose one view pane or two independent view panes."
            },
        );
    }

    fn view_layout_wide_enough(&self, window_width: f32) -> bool {
        let sidebar_width = self.workspace.sidebar_width.clamp(
            self.settings.sidebar_min_width,
            (window_width - self.settings.viewer_min_width)
                .min(self.settings.sidebar_max_width)
                .max(self.settings.sidebar_min_width),
        );
        let viewer_width = (window_width - sidebar_width - self.settings.splitter_width).max(1.0);
        let min_width = 2.0 * self.settings.viewer_min_width + self.settings.splitter_width;
        viewer_width >= min_width
    }

    #[cfg(test)]
    pub(super) fn set_dual_view(&mut self, enabled: bool) {
        self.set_view_layout(enabled.then_some(DualViewMode::Split));
    }

    pub(super) fn set_view_layout(&mut self, layout: Option<DualViewMode>) {
        if self.workspace.dual_view.as_ref().map(|dual| dual.mode) == layout {
            return;
        }
        if self.workspace.dual_view.is_some() {
            self.close_dual_view();
        }
        match layout {
            Some(DualViewMode::Split) => self.open_split_view(),
            Some(DualViewMode::Mirror) => self.open_mirror_view(),
            None => {}
        }
    }

    fn close_dual_view(&mut self) {
        let Some(dual) = self.workspace.dual_view.take() else {
            return;
        };
        let active = dual.active;
        let mode = dual.mode;
        if mode == DualViewMode::Mirror {
            self.workspace.mirror_selections[dual.mirror_file] = dual.selections.clone();
            self.workspace.mirror_file = dual.mirror_file;
        }
        self.workspace.dual_selections = dual.selections;
        self.workspace.dual_views[active] = Some(self.pane.view);
        if let Some(inactive) = dual.inactive {
            self.workspace.dual_views[1 - active] = Some(inactive.view());
        }
        if let Some(selection) = self.session.selection.clone() {
            let pane = if mode == DualViewMode::Mirror {
                active
            } else {
                selection.file.min(1)
            };
            self.workspace.dual_selections[pane] = Some(selection);
        }
    }

    fn open_split_view(&mut self) {
        let mut selections = self.workspace.dual_selections.clone();
        let mut views = [
            self.workspace.dual_views[0].unwrap_or(self.pane.view),
            self.workspace.dual_views[1].unwrap_or(self.pane.view),
        ];
        let active = self.session.selection.as_ref().map_or_else(
            || {
                if let Some(pane) = (0..2).find(|pane| views[*pane] == self.pane.view) {
                    return pane;
                }
                if selections[0].is_some() {
                    0
                } else if selections[1].is_some() {
                    1
                } else {
                    0
                }
            },
            |selection| selection.file.min(1),
        );
        if let Some(selection) = self.session.selection.clone() {
            selections[active] = Some(selection.clone());
        }
        if self.session.selection.is_some() {
            views[active] = self.pane.view;
        }
        self.workspace.dual_views = views.map(Some);
        self.workspace.dual_view = Some(DualViewState {
            active,
            inactive: None,
            selections: selections.clone(),
            mode: DualViewMode::Split,
            mirror_file: 0,
        });
        self.workspace.dual_selections = selections;
        self.session.tree_tab_request = Some(active);
        self.sync_dual_inactive();
    }

    fn open_mirror_view(&mut self) {
        let file_count = self.session.files.len();
        let mirror_file = self
            .session
            .selection
            .as_ref()
            .map(|selection| selection.file)
            .filter(|file| *file < file_count)
            .unwrap_or_else(|| self.workspace.mirror_file.min(file_count.saturating_sub(1)));
        let active = 0;
        let mut views = [
            self.workspace.dual_views[0].unwrap_or(self.pane.view),
            self.workspace.dual_views[1].unwrap_or(self.pane.view),
        ];
        if let Some(selection) = self.session.selection.clone().filter(|selection| {
            selection.file == mirror_file
                && self
                    .session
                    .files
                    .get(selection.file)
                    .is_some_and(|file| find_entry(&file.tree, &selection.path).is_some())
        }) {
            views[active] = self.pane.view;
            if self.workspace.mirror_selections[mirror_file][0].is_none()
                && self.workspace.mirror_selections[mirror_file][1].is_none()
            {
                self.workspace.mirror_selections[mirror_file] =
                    [Some(selection.clone()), Some(selection)];
            } else {
                self.workspace.mirror_selections[mirror_file][active] = Some(selection);
            }
        }
        let selections = self.workspace.mirror_selections[mirror_file].clone();
        let previous_selection = self.session.selection.clone();
        self.session.selection = selections[active].clone();
        self.session.tree_tab_request = Some(mirror_file);
        self.workspace.mirror_file = mirror_file;
        self.workspace.dual_selections = selections.clone();
        self.workspace.dual_views = views.map(Some);
        self.workspace.dual_view = Some(DualViewState {
            active,
            inactive: None,
            selections,
            mode: DualViewMode::Mirror,
            mirror_file,
        });
        if previous_selection != self.session.selection {
            self.refresh_selection();
        }
        self.sync_dual_inactive();
    }

    pub(super) fn draw_view_placeholder(&self, ui: &Ui) {
        ui.text(self.pane.view.description());
        ui.spacing();
        match &self.session.selection {
            Some(selection) => {
                let file = &self.session.files[selection.file];
                ui.text(format!(
                    "File {}: {}",
                    if selection.file == 0 { "A" } else { "B" },
                    file.name
                ));
                ui.text(format!("Path: {}", selection.path));
                if let Some(entry) = find_entry(&file.tree, &selection.path) {
                    if let Kind::Dataset { shape, .. } = &entry.kind {
                        ui.text(format!("Shape: {shape:?}"));
                    }
                }
            }
            None => ui.text_wrapped("Select a dataset from the tree."),
        }
        ui.separator();
        ui.text_wrapped("The visualization renderer for this view is not connected yet.");
    }
}

fn make_file_picker_state(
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

fn file_picker_directory(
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

fn create_file_picker_folder(directory: &std::path::Path, name: &str) -> Result<PathBuf, String> {
    let name = name.trim();
    if name.is_empty() || name == "." || name == ".." || name.contains(['/', '\\']) {
        return Err("Enter a folder name without path separators".into());
    }
    let path = directory.join(name);
    std::fs::create_dir(&path).map_err(|error| format!("Could not create folder: {error}"))?;
    Ok(path)
}

fn dual_pane_dataset_path(selection: Option<&Selection>, file_slot: usize) -> Option<&str> {
    selection
        .filter(|selection| selection.file == file_slot)
        .map(|selection| selection.path.as_str())
}

fn draw_dual_pane_file_icon(ui: &Ui, label: &str, color: [f32; 4], lines: usize) {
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

fn delete_file_picker_selection(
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

pub(super) fn is_supported_input_file(path: &std::path::Path) -> bool {
    matches!(
        path.extension()
            .and_then(|extension| extension.to_str())
            .map(str::to_ascii_lowercase)
            .as_deref(),
        Some("nc" | "nc3" | "nc4" | "cdf" | "netcdf" | "h5" | "hdf5" | "hdf" | "he5" | "diph5")
    )
}

fn draw_browser_help_details(ui: &Ui, palette: &Palette) {
    help_heading(ui, palette, "Date and time searches");
    help_paragraph(
        ui, palette,
        "In the Date field, keep YYYY/MM/DD and replace any unknown or unrestricted digit with *. For example, 2026/**/** selects the whole year; ****/07/** selects July in every year. Each * stands for one digit.",
    );
    help_code_block(
        ui,
        palette,
        "browser_date_search_examples",
        "2026/07/15\n2026/**/**\n2026/07/**\n****/07/**\n****/07/** - ****/08/**",
    );
    help_paragraph(
        ui, palette,
        "In the Time field, use HH:MM:SS with the same wildcard rules. 08:**:** selects the whole 08 hour; **:30:** selects minute 30 in every hour. Times use the clock/time zone recorded in the path, without conversion.",
    );
    help_code_block(
        ui,
        palette,
        "browser_time_search_examples",
        "08:30:15\n08:**:**\n**:30:**\n08:30:** - 10:15:**\n**:30:** - **:40:**",
    );
    help_heading(ui, palette, "Ranges, orbit, and index searches");
    help_paragraph(
        ui, palette,
        "Separate start and stop with - (or ..). Both ends are included. Wildcards in the same positions at both ends stay unrestricted: ****/07/** - ****/08/** selects all of July and August in every year; **:30:** - **:40:** selects minutes 30 through 40 in every hour. Wildcards at only the start or stop expand that boundary to its earliest or latest value. Reversed ranges are invalid; time ranges do not wrap across midnight.",
    );
    help_paragraph(
        ui, palette,
        "Use ..stop or start.. for an open range. Date and time filters combine independently, so a month plus 08:**:** selects that hour on every matching day. Empty fields include everything. A product with partial metadata matches if its known components allow a match; missing components are not treated as zeros. Only the source's enabled fields affect the search.",
    );
    help_paragraph(
        ui, palette,
        "In the Orbit or Index field, a single number is a prefix search. Leading zeros are optional. Use start-stop for an inclusive numeric range, or repeat the same number at both ends for an exact match.",
    );
    help_code_block(
        ui,
        palette,
        "browser_identifier_search_examples",
        "100-200\n100-100\n..200\n100..",
    );
}

fn draw_inspector_help_details(view: ViewMode, ui: &Ui, palette: &Palette) {
    match view {
        ViewMode::Data => {
            help_heading(ui, palette, "Editing");
            help_paragraph(
                ui,
                palette,
                "Select a group or dataset in the file tree. Numeric HDF5 and NetCDF-4 cells can be edited directly: click a cell, type a value, and press Enter to stage it. Type Fill (or fill) to use the dataset's _FillValue, or NaN, +Inf, or -Inf for floating-point datasets. Use Apply or Discard in the bar between the table and slice controls; staged edits stay attached to their dataset coordinates while you change slices.",
            );
            help_heading(ui, palette, "Views and statistics");
            help_paragraph(
                ui,
                palette,
                "The File tab summarizes the opened container, including its name, directory, format, and on-disk size. Numeric datasets can open in the 2D slice, 1D profiles, 3D projection, or geospatial views when the required dimensions or coordinates are available. Statistics exclude fill and nonfinite values; large-dataset quartiles and outlier counts may use a bounded sample and are marked approximate. The Statistics tab also reports HDF5 storage layouts and filter pipelines. The Distribution tab reuses the same one-pass analysis, so its histogram and box plot are ready as soon as statistics finish; large-dataset histograms are estimated from the same sample. HDF5 compression and checksums are configured per dataset, usually per chunk, rather than for the whole file.",
            );
        }
        ViewMode::Slice2d => {
            help_heading(ui, palette, "Dimensions and navigation");
            help_paragraph(
                ui,
                palette,
                "Choose two dimensions for the heatmap and pin an index for each remaining dimension. Pan and zoom to inspect cells; large datasets are loaded in bounded regions. Use the range, colormap, and value-visibility controls to focus the numeric range and special values.",
            );
            help_heading(ui, palette, "Color range");
            help_paragraph(
                ui,
                palette,
                "Drag the upper or lower handle on the colorbar to set a fixed display range. The colormap stretches between the handles so features inside the range gain contrast; values outside clamp to the endpoint colors. Click Auto to restore the automatic range. Switching Linear/Log resets the fixed limits for the new scale. Set viewer.views.slice_2d.colorbar_range_drag to false to disable the handles.",
            );
        }
        ViewMode::Profiles1d => {
            help_heading(ui, palette, "Dimensions and loading");
            help_paragraph(
                ui,
                palette,
                "Choose the profile dimension and pin the remaining dimensions to select one line through the dataset. Profiles show valid finite values independently of other views' value filters; Log uses positive values. Long profiles first show a sampled Overview, followed by an extrema-preserving Envelope or native Settled samples.",
            );
            help_heading(ui, palette, "Navigation");
            help_paragraph(ui, palette, "Scroll over the graph to zoom at the pointer. Drag with the left mouse button to pan; drag with the right button to select a zoom rectangle. Both axes stay inside the full domain. Zoom reset restores the whole graph. After navigation stops, the visible source window reloads with finer detail; zoom does not change statistics or stored data.");
        }
        ViewMode::Spatial3d => {
            help_heading(ui, palette, "Volume and navigation");
            help_paragraph(
                ui,
                palette,
                "Choose the displayed dimensions and pin any remaining dimensions to select a volume. Use the projection, rotation, zoom, and range controls to focus it; large volumes use a bounded preview before higher detail is available.",
            );
            help_heading(ui, palette, "Color range");
            help_paragraph(
                ui,
                palette,
                "Drag the upper or lower handle on the colorbar to set a fixed display range. The colormap stretches between the handles so features inside the range gain contrast; values outside clamp to the endpoint colors. Click Auto to restore the automatic range. Switching Linear/Log resets the fixed limits for the new scale.",
            );
        }
        ViewMode::WorldMap | ViewMode::Globe => {
            help_heading(ui, palette, "Coordinates and navigation");
            help_paragraph(
                ui,
                palette,
                if view == ViewMode::Globe {
                    "Select a dataset with usable latitude and longitude coordinates. Drag to rotate the globe and use the zoom controls to inspect coverage; the center control turns the globe toward the selected dataset."
                } else {
                    "Select a dataset with usable latitude and longitude coordinates. Use the map controls to pan, zoom, choose a time or spectral selection, and adjust value visibility."
                },
            );
            help_heading(ui, palette, "Color range");
            help_paragraph(
                ui,
                palette,
                "Drag the upper or lower handle on the colorbar to set a fixed display range. The colormap stretches between the handles so features inside the range gain contrast; values outside clamp to the endpoint colors. Click Auto to restore the automatic range. Switching Linear/Log resets the fixed limits for the new scale.",
            );
        }
        ViewMode::Metadata => {
            help_heading(ui, palette, "Editing attributes");
            help_paragraph(
                ui,
                palette,
                "A pencil marks an editable attribute and a lock marks a read-only attribute; hover over the icon for the reason. NetCDF internal HDF5 attributes, including DIMENSION_LIST, are visible but read-only. Select or create an attribute, enter its value, and click Apply attribute. Numeric arrays use [value, value, ...] syntax; text arrays use [\"text\", \"text\"] with backslash escapes. Applying _FillValue or missing_value also updates the marker and replaces stored cells equal to the previous marker; missing_value replacements map positionally and need the same number of markers.",
            );
            help_heading(ui, palette, "Validation and deletion");
            help_paragraph(
                ui,
                palette,
                "NetCDF coordinates, bounds, grid_mapping, and axis are validated when applied. scale_factor, add_offset, and calendar remain read-only until dedicated editors exist. Deleting an attribute requires confirmation and removes only that attribute, not dataset values. The file is reopened and dependent views are refreshed.",
            );
        }
    }
}

#[cfg(test)]
mod file_picker_tests {
    use super::{
        create_file_picker_folder, delete_file_picker_selection, file_picker_directory,
        is_supported_input_file, make_file_picker_state, FilePickerTarget,
    };
    use std::path::Path;

    #[test]
    fn picker_accepts_netcdf_hdf5_and_diph5_extensions_case_insensitively() {
        for name in [
            "data.nc",
            "data.NC4",
            "data.cdf",
            "data.h5",
            "data.HDF5",
            "data.he5",
            "data.diph5",
        ] {
            assert!(is_supported_input_file(Path::new(name)), "{name}");
        }
        for name in ["notes.txt", "image.png", "data.hdf4", "no_extension"] {
            assert!(!is_supported_input_file(Path::new(name)), "{name}");
        }
    }

    #[test]
    fn shared_picker_uses_the_destination_file_type() {
        assert!(FilePickerTarget::ViewExport.accepts(Path::new("figure.JPEG")));
        assert!(FilePickerTarget::ViewExport.accepts(Path::new("figure.pdf")));
        assert!(!FilePickerTarget::ViewExport.accepts(Path::new("figure.nc")));
        assert!(FilePickerTarget::ManipulationOutput.accepts(Path::new("derived.hdf5")));
        assert!(!FilePickerTarget::ManipulationOutput.accepts(Path::new("derived.png")));
        assert!(FilePickerTarget::SubsetOutput.accepts(Path::new("subset.nc")));
        assert!(!FilePickerTarget::SubsetOutput.accepts(Path::new("subset.h5")));
        let folder = std::env::temp_dir();
        let picker = make_file_picker_state(
            FilePickerTarget::SubsetOutput,
            folder,
            "new.nc".into(),
            false,
        );
        assert_eq!(picker.filename, "new.nc");
        assert!(picker.target.is_save());
    }

    #[test]
    fn new_folder_is_created_and_visible_to_shared_picker() {
        let root = std::env::temp_dir().join(format!(
            "h5jive-picker-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&root).unwrap();
        assert!(create_file_picker_folder(&root, "../bad").is_err());
        let created = create_file_picker_folder(&root, " New folder ").unwrap();
        assert_eq!(created.file_name().unwrap(), "New folder");
        assert!(created.is_dir());
        assert!(create_file_picker_folder(&root, "New folder").is_err());
        let picker = make_file_picker_state(
            FilePickerTarget::SubsetOutput,
            root.clone(),
            String::new(),
            false,
        );
        assert!(picker
            .entries
            .iter()
            .any(|entry| entry.path == created && entry.is_directory));
        std::fs::remove_dir(created).unwrap();
        std::fs::remove_dir(root).unwrap();
    }

    #[test]
    fn shared_picker_hides_dot_prefixed_entries_by_default() {
        let root = std::env::temp_dir().join(format!(
            "h5jive-picker-hidden-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&root).unwrap();
        let visible_file = root.join("visible.nc");
        let hidden_file = root.join(".hidden.nc");
        let hidden_directory = root.join(".hidden-directory");
        std::fs::write(&visible_file, b"visible").unwrap();
        std::fs::write(&hidden_file, b"hidden").unwrap();
        std::fs::create_dir(&hidden_directory).unwrap();

        let picker = make_file_picker_state(
            FilePickerTarget::SubsetOutput,
            root.clone(),
            String::new(),
            false,
        );

        assert!(picker
            .entries
            .iter()
            .any(|entry| entry.path == visible_file));
        assert!(!picker.entries.iter().any(|entry| entry.path == hidden_file));
        assert!(!picker
            .entries
            .iter()
            .any(|entry| entry.path == hidden_directory));

        let picker = make_file_picker_state(
            FilePickerTarget::SubsetOutput,
            root.clone(),
            String::new(),
            true,
        );
        assert!(picker.entries.iter().any(|entry| entry.path == hidden_file));
        assert!(picker
            .entries
            .iter()
            .any(|entry| entry.path == hidden_directory));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn file_picker_prefers_home_when_current_path_has_no_directory() {
        let root = std::env::temp_dir().join(format!(
            "h5jive-picker-home-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let home = root.join("home");
        let cwd = root.join("cwd");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::create_dir_all(&cwd).unwrap();

        let directory = file_picker_directory(
            &root.join("missing").join("data.nc"),
            Some(home.clone()),
            Some(cwd),
        );

        assert_eq!(directory, home);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn relative_picker_paths_fall_back_to_home_instead_of_the_working_directory() {
        let root = std::env::temp_dir().join(format!(
            "h5jive-picker-relative-home-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let home = root.join("home");
        let cwd = root.join("cwd");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::create_dir_all(cwd.join("relative")).unwrap();

        for current in [Path::new(""), Path::new("."), Path::new("relative/new.nc")] {
            assert_eq!(
                file_picker_directory(current, Some(home.clone()), Some(cwd.clone())),
                home,
                "current picker path: {current:?}"
            );
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn filesystem_root_is_not_used_as_a_picker_default() {
        let home = std::env::temp_dir();
        for current in [Path::new("/"), Path::new("/missing.nc")] {
            assert_eq!(
                file_picker_directory(current, Some(home.clone()), None),
                home,
                "current picker path: {current:?}"
            );
        }
    }

    #[test]
    fn file_picker_keeps_an_existing_parent_directory() {
        let root = std::env::temp_dir().join(format!(
            "h5jive-picker-parent-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let parent = root.join("data");
        let home = root.join("home");
        std::fs::create_dir_all(&parent).unwrap();
        std::fs::create_dir_all(&home).unwrap();

        let directory =
            file_picker_directory(&parent.join("missing.nc"), Some(home), Some(root.clone()));

        assert_eq!(directory, parent);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn selected_file_requires_confirmation_and_cannot_be_open_in_h5jive() {
        let root = std::env::temp_dir().join(format!(
            "h5jive-delete-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&root).unwrap();
        let file = root.join("sample.nc");
        std::fs::write(&file, b"temporary test file").unwrap();
        let mut picker = make_file_picker_state(
            FilePickerTarget::SubsetOutput,
            root.clone(),
            String::new(),
            false,
        );
        picker.selected = Some(file.clone());
        assert!(delete_file_picker_selection(&picker, &file, &[], &[None, None]).is_err());
        assert!(file.exists());
        picker.pending_delete = Some(file.clone());
        assert!(
            delete_file_picker_selection(&picker, &file, &[file.clone()], &[None, None]).is_err()
        );
        assert!(file.exists());
        delete_file_picker_selection(&picker, &file, &[], &[None, None]).unwrap();
        assert!(!file.exists());
        std::fs::remove_dir(root).unwrap();
    }
}

#[cfg(test)]
mod dual_view_tests {
    use super::*;
    use std::path::Path;

    fn test_app(selection: Option<Selection>) -> App {
        test_app_with_file_count(selection, 2)
    }

    fn test_app_with_file_count(selection: Option<Selection>, file_count: usize) -> App {
        let path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/arrays/space_demo.hdf5");
        let files = (0..file_count)
            .map(|_| File::open(&path).unwrap())
            .collect();
        let inputs = vec![(path, None); file_count];
        let settings = Settings::load().unwrap();
        App {
            session: SessionState::new(files, &inputs, selection),
            workspace: WorkspaceState::new(&settings),
            dataset: DatasetState::new(),
            metadata: MetadataState::default(),
            pane: PaneState::new(&settings, settings.default_view),
            resource_monitor: ResourceMonitor::new(),
            gpu_initialized: Arc::new(AtomicBool::new(false)),
            wayland_session: false,
            forwarded_x11: false,
            display_backend: None,
            settings,
        }
    }

    #[test]
    fn profile_navigation_preserves_full_cache_and_ignores_shared_value_filters() {
        let selection = Selection {
            file: 0,
            path: "/observations/time_curve_1d".into(),
        };
        let mut app = test_app(Some(selection.clone()));
        app.refresh_selected_view();
        app.pane.value_visibility.positive = false;
        app.pane.value_visibility.negative = false;
        app.pane.value_visibility.zero = false;
        let slice = app.pane.profile.applied_slice.clone().unwrap();
        let resolution = ProfileResolution::adaptive(app.settings.profile_max_bins);
        let deadline = Instant::now() + Duration::from_secs(10);
        while app.pane.profile.full_cache.is_none() {
            app.poll_profile(&selection, &[8], &slice, resolution);
            assert!(Instant::now() < deadline, "profile worker timed out");
            std::thread::sleep(Duration::from_millis(1));
        }
        let full = Arc::clone(&app.pane.profile.full_cache.as_ref().unwrap().1);
        assert_eq!(
            full.lines[0]
                .bins
                .iter()
                .map(|bin| bin.count)
                .sum::<usize>(),
            8
        );
        app.pane
            .profile
            .navigation
            .viewport
            .select([0.25, 0.25], [0.75, 0.75], [8., 100.]);
        app.poll_profile(&selection, &[8], &slice, resolution);
        assert_eq!(app.pane.profile.job.key().unwrap().source_range, [1, 7]);
        app.pane.profile.job.cancel();
        app.poll_profile(&selection, &[8], &slice, resolution);
        assert!(!app.pane.profile.job.is_busy());
        assert!(Arc::ptr_eq(
            &full,
            &app.pane.profile.full_cache.as_ref().unwrap().1
        ));
        app.pane.value_visibility.positive = true;
        app.poll_profile(&selection, &[8], &slice, resolution);
        assert!(Arc::ptr_eq(
            &full,
            &app.pane.profile.full_cache.as_ref().unwrap().1
        ));
        app.pane.profile.navigation.viewport = ProfileViewport::default();
        app.poll_profile(&selection, &[8], &slice, resolution);
        assert!(Arc::ptr_eq(
            &full,
            app.pane.profile.cache.as_ref().unwrap().1.as_ref().unwrap()
        ));
    }

    #[test]
    fn encoding_changes_discard_running_and_cached_tiles() {
        let selection = Selection {
            file: 0,
            path: "/observations/swath_2d".into(),
        };
        let mut app = test_app(Some(selection.clone()));
        app.pane.value_visibility.encoding = h5jive_data::ValueEncoding::Stored;
        let key = HeatmapKey {
            version: app.dataset_version(0),
            file: 0,
            path: selection.path,
            slice: TableSlice::new(&[2, 2], PinnedDefault::Start),
            bounds: [0, 2, 0, 2],
        };
        app.pane.heatmap.tile_job.start(key.clone(), |cancelled| {
            while !cancelled() {
                std::thread::sleep(Duration::from_millis(1));
            }
            Err("old encoding cancelled".into())
        });
        app.pane.heatmap.cache = Some((key.clone(), Err("old cached result".into())));
        app.pane.value_visibility.encoding = h5jive_data::ValueEncoding::Physical;
        app.invalidate_value_encoding_caches();
        assert!(!app.pane.heatmap.tile_job.is_busy());
        assert!(app.pane.heatmap.cache.is_none());
        assert!(app.pane.heatmap.tiles.is_empty());
        assert!(app.pane.heatmap.tick_view.is_none());
        let next = HeatmapKey {
            version: app.dataset_version(0),
            ..key.clone()
        };
        assert_ne!(key, next);
        app.poll_heatmap_tile(next, &[2, 2], 0.0, false);
        assert!(app.pane.heatmap.cache.is_none());
        assert!(!app
            .session
            .notices
            .iter()
            .any(|notice| notice.kind == NoticeKind::Error));
    }

    fn mutation_fixture() -> (App, PathBuf) {
        let directory = std::env::temp_dir().join(format!(
            "h5jive-mutation-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&directory).unwrap();
        let mut app = test_app_with_file_count(None, 0);
        for slot in 0..2 {
            let path = directory.join(format!("{slot}.h5"));
            let file = hdf5_metno::File::create(&path).unwrap();
            file.new_dataset::<i32>()
                .shape([2, 2])
                .create("values")
                .unwrap()
                .write_raw(&[1 + slot as i32, 2, 3, 4])
                .unwrap();
            drop(file);
            app.finish_file_load(slot, path.clone(), File::open(&path).unwrap(), true);
        }
        app.session.selection = Some(Selection {
            file: 0,
            path: "/values".into(),
        });
        app.refresh_selection();
        (app, directory)
    }

    fn finish_plugin_write(app: &mut App) {
        for _ in 0..2000 {
            app.poll_plugin_mutation();
            if !app.file_mutation_busy() {
                return;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        panic!("file writer did not finish");
    }

    #[test]
    fn plugin_writes_only_reload_the_destination_and_survive_invalidation() {
        let (mut app, directory) = mutation_fixture();
        app.workspace.dual_selections[1] = Some(Selection {
            file: 1,
            path: "/values".into(),
        });
        app.set_dual_view(true);
        let revisions = app.session.file_revisions;
        let b = app.session.file_paths[1].clone();
        app.start_plugin_mutation(PluginMutationRequest {
            target: Some(1),
            task: PluginLoadingTask::DatasetWrite,
            work: Box::new(move || {
                let outcome = File::apply_cell_edits(
                    &b,
                    "/values",
                    &[CellEdit {
                        coordinates: vec![0, 0],
                        original: "2".into(),
                        replacement: "9".into(),
                    }],
                );
                assert_eq!(outcome.applied, 1);
                assert!(outcome.error.is_none());
                Ok("Saved B".into())
            }),
        });
        assert!(app.file_mutation_busy());
        app.workspace.plugins.invalidate();
        app.session.file_path_inputs[0] = display_path(&directory.join("replacement.h5"));
        app.load_file_slot(0);
        assert!(!app.session.file_open_jobs[0].is_busy());
        finish_plugin_write(&mut app);
        assert_eq!(app.session.file_revisions, [revisions[0], revisions[1] + 1]);
        assert_eq!(
            app.session.selection,
            Some(Selection {
                file: 0,
                path: "/values".into()
            })
        );
        assert_eq!(
            app.session.files[1].cell_text("/values", &[0, 0]).unwrap(),
            "9"
        );
        assert_eq!(
            app.workspace
                .dual_view
                .as_ref()
                .unwrap()
                .inactive
                .as_ref()
                .unwrap()
                .selection,
            Some(Selection {
                file: 1,
                path: "/values".into()
            })
        );
        drop(app);
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn removed_objects_do_not_return_from_pane_selection_history() {
        let (mut app, directory) = mutation_fixture();
        let selection = Selection {
            file: 1,
            path: "/values".into(),
        };
        app.workspace.dual_selections[0] = app.session.selection.clone();
        app.session.selection = Some(selection.clone());
        app.set_dual_view(true);
        app.workspace.mirror_selections[1] = [Some(selection.clone()), Some(selection)];
        let b = app.session.file_paths[1].clone();
        app.start_plugin_mutation(PluginMutationRequest {
            target: Some(1),
            task: PluginLoadingTask::PathSynchronization,
            work: Box::new(move || {
                let file = hdf5_metno::File::open_rw(&b).unwrap();
                file.unlink("/values").unwrap();
                Ok("Replaced object tree".into())
            }),
        });
        finish_plugin_write(&mut app);
        assert!(app.session.selection.is_none());
        assert!(app.workspace.dual_view.as_ref().unwrap().selections[1].is_none());
        assert!(app.workspace.dual_selections[1].is_none());
        assert_eq!(app.workspace.mirror_selections[1], [None, None]);
        assert!(app.workspace.dual_view.as_ref().unwrap().selections[0].is_some());
        drop(app);
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn failed_operations_reopen_and_invalidate_partially_modified_files() {
        let (mut app, directory) = mutation_fixture();
        let revision = app.session.file_revisions[0];
        let a = app.session.file_paths[0].clone();
        app.start_plugin_mutation(PluginMutationRequest {
            target: Some(0),
            task: PluginLoadingTask::DatasetWrite,
            work: Box::new(move || {
                let outcome = File::apply_cell_edits(
                    &a,
                    "/values",
                    &[CellEdit {
                        coordinates: vec![0, 0],
                        original: "1".into(),
                        replacement: "7".into(),
                    }],
                );
                assert_eq!(outcome.applied, 1);
                Err("Stopped after a partial write".into())
            }),
        });
        finish_plugin_write(&mut app);
        assert_eq!(app.session.file_revisions[0], revision + 1);
        assert_eq!(
            app.session.files[0].cell_text("/values", &[0, 0]).unwrap(),
            "7"
        );
        assert!(app
            .session
            .notices
            .iter()
            .any(|notice| notice.kind == NoticeKind::Error
                && notice.message.contains("partial write")));
        drop(app);
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn mutation_admission_rejects_duplicate_slots_and_pending_edits() {
        let (mut app, directory) = mutation_fixture();
        app.dataset.pending_cell_edits.insert(
            CellKey {
                file: 0,
                path: "/values".into(),
                coordinates: vec![0, 0],
            },
            PendingCellEdit {
                original: "1".into(),
                replacement: "2".into(),
            },
        );
        assert!(app.file_mutation_admission(Some(0), false).is_err());
        assert!(app.file_mutation_admission(Some(0), true).is_ok());
        app.dataset.pending_cell_edits.clear();
        app.session.file_paths[1] = app.session.file_paths[0].clone();
        app.session.files[1] = File::open(&app.session.file_paths[0]).unwrap();
        assert!(app.prepare_file_mutation(0, false, false).is_err());
        assert_eq!(
            app.session.files[0].cell_text("/values", &[0, 0]).unwrap(),
            "1"
        );
        drop(app);
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn mutation_reopen_failure_is_reported_without_claiming_a_new_revision() {
        let (mut app, directory) = mutation_fixture();
        let revision = app.session.file_revisions[0];
        let mutation = app.prepare_file_mutation(0, false, false).unwrap();
        let (_, completed) =
            mutation.run(|path| std::fs::rename(path, directory.join("moved.h5")).unwrap());
        assert!(!app.finish_file_mutation(completed));
        assert_eq!(app.session.file_revisions[0], revision);
        assert!(app
            .session
            .notices
            .iter()
            .any(|notice| notice.kind == NoticeKind::Error
                && notice.message.contains("Could not reopen")));
        drop(app);
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn loading_an_example_pair_fills_both_file_slots() {
        let mut app = test_app_with_file_count(None, 0);
        let examples =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/plugins/path_comparison");
        let a = examples.join("plugin_demo_a.hdf5");
        let b = examples.join("plugin_demo_b.hdf5");
        app.load_file_pair(a.clone(), b.clone());
        let a_path = canonical_path(&a);
        let b_path = canonical_path(&b);
        assert!(app.session.file_open_jobs[0].is_busy());
        assert_eq!(app.session.file_path_inputs[0], display_path(&a_path));
        assert_eq!(app.session.file_path_inputs[1], display_path(&b_path));
        assert_eq!(
            app.session.pending_browser_b.as_deref(),
            Some(b_path.as_path())
        );

        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            app.poll_file_open_jobs();
            if app.session.files.len() == 2
                && app.session.file_open_jobs.iter().all(|job| !job.is_busy())
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }

        assert_eq!(app.session.files.len(), 2);
        assert_eq!(app.session.file_paths[0], a_path);
        assert_eq!(app.session.file_paths[1], b_path);
    }

    #[test]
    fn loading_a_single_example_clears_file_b() {
        let mut app = test_app(None);
        let path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/arrays/space_demo.hdf5");
        app.load_example_a_only(path.clone());

        assert_eq!(app.session.files.len(), 1);
        assert!(app.session.file_path_inputs[1].is_empty());
        assert!(app.session.pending_browser_b.is_none());
        assert_eq!(app.session.tree_tab_request, Some(0));

        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            app.poll_file_open_jobs();
            if app.session.files.len() == 1 && !app.session.file_open_jobs[0].is_busy() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }

        assert_eq!(app.session.files.len(), 1);
        assert_eq!(app.session.file_paths, vec![canonical_path(&path)]);
    }

    #[test]
    fn dual_pane_dataset_path_only_matches_the_selected_pane() {
        let selection = Selection {
            file: 1,
            path: "/observations/swath_2d".into(),
        };
        assert_eq!(
            dual_pane_dataset_path(Some(&selection), 1),
            Some("/observations/swath_2d")
        );
        assert_eq!(dual_pane_dataset_path(Some(&selection), 0), None);
        assert_eq!(dual_pane_dataset_path(None, 1), None);
    }

    #[test]
    fn cancelling_a_file_load_restores_the_loaded_slot() {
        let mut app = test_app(None);
        let original_input = app.session.file_path_inputs[0].clone();
        let pending = std::env::temp_dir().join("h5jive-cancelled-load.h5");
        app.session.file_open_jobs[0].start(pending, |cancelled| {
            while !cancelled() {
                std::thread::sleep(Duration::from_millis(1));
            }
            Err("file load was cancelled".into())
        });
        let bubbles = app.loading_bubbles();
        assert!(bubbles.iter().any(|bubble| {
            bubble.id == "file-0" && bubble.cancel == Some(LoadingCancel::File(0))
        }));

        app.cancel_loading(&LoadingCancel::File(0));

        assert!(!app.session.file_open_jobs[0].is_busy());
        assert_eq!(app.session.file_path_inputs[0], original_input);
        assert_eq!(app.session.files.len(), 2);
        assert!(!app
            .loading_bubbles()
            .iter()
            .any(|bubble| bubble.id == "file-0"));
    }

    #[test]
    fn new_loading_work_waits_for_the_flash_grace_period() {
        let mut app = test_app(None);
        let pending = std::env::temp_dir().join("h5jive-delayed-load.h5");
        app.session.file_open_jobs[0].start(pending, |cancelled| {
            while !cancelled() {
                std::thread::sleep(Duration::from_millis(1));
            }
            Err("file load was cancelled".into())
        });

        assert!(app.visible_loading_bubbles().is_empty());
        if let Some(seen) = app.workspace.loading_seen.get_mut("file-0") {
            if let Some(aged) = seen.checked_sub(LOADING_BUBBLE_GRACE + Duration::from_millis(1)) {
                *seen = aged;
            }
        }
        assert!(app
            .visible_loading_bubbles()
            .iter()
            .any(|bubble| bubble.id == "file-0"));
        app.cancel_loading(&LoadingCancel::File(0));
    }

    #[test]
    fn cancelling_statistics_suppresses_automatic_restart() {
        let mut app = test_app(None);
        let selection = Selection {
            file: 0,
            path: "/observations/swath_2d".into(),
        };
        app.dataset.statistics_job.start(
            (selection.clone(), app.dataset_version(selection.file)),
            |cancelled| {
                while !cancelled() {
                    std::thread::sleep(Duration::from_millis(1));
                }
                Err("statistics were cancelled".into())
            },
        );
        assert!(app
            .loading_bubbles()
            .iter()
            .any(|bubble| bubble.id == "statistics"));

        app.cancel_loading(&LoadingCancel::Statistics);
        app.poll_statistics(&selection);

        assert!(!app.dataset.statistics_job.is_busy());
        assert!(!app
            .loading_bubbles()
            .iter()
            .any(|bubble| bubble.id == "statistics"));
    }

    #[test]
    fn mirror_layout_starts_both_panes_on_the_selected_file() {
        let file_a = Selection {
            file: 0,
            path: "/observations/swath_2d".into(),
        };
        let mut app = test_app(Some(file_a.clone()));

        app.set_view_layout(Some(DualViewMode::Mirror));

        let dual = app.workspace.dual_view.as_ref().unwrap();
        assert_eq!(dual.mode, DualViewMode::Mirror);
        assert_eq!(dual.mirror_file, 0);
        assert_eq!(
            dual.selections,
            [Some(file_a.clone()), Some(file_a.clone())]
        );
        assert_eq!(dual.pane_file(0), 0);
        assert_eq!(dual.pane_file(1), 0);
        assert_eq!(app.session.selection, Some(file_a));
        assert_eq!(app.session.tree_tab_request, Some(0));
    }

    #[test]
    fn mirror_layout_remembers_independent_selections_for_both_files() {
        let a_left = Selection {
            file: 0,
            path: "/observations/swath_2d".into(),
        };
        let a_right = Selection {
            file: 0,
            path: "/observations/time_curve_1d".into(),
        };
        let b_left = Selection {
            file: 1,
            path: "/observations/time_curve_1d".into(),
        };
        let b_right = Selection {
            file: 1,
            path: "/observations/swath_2d".into(),
        };
        let mut app = test_app(Some(a_left.clone()));
        app.set_view_layout(Some(DualViewMode::Mirror));

        app.activate_dual_pane(1);
        app.session.selection = Some(a_right.clone());
        app.sync_dual_active_from_selection();
        app.session.selection = Some(b_left.clone());
        app.sync_dual_active_from_selection();
        app.activate_dual_pane(0);
        app.session.selection = Some(b_right.clone());
        app.sync_dual_active_from_selection();

        assert_eq!(
            app.workspace.dual_view.as_ref().unwrap().selections,
            [Some(b_right.clone()), Some(b_left.clone())]
        );
        assert_eq!(app.workspace.dual_view.as_ref().unwrap().mirror_file, 1);
        assert_eq!(
            app.workspace.mirror_selections[0],
            [Some(a_left.clone()), Some(a_right.clone())]
        );

        app.activate_dual_pane(1);
        app.session.selection = Some(a_right.clone());
        app.sync_dual_active_from_selection();

        let dual = app.workspace.dual_view.as_ref().unwrap();
        assert_eq!(dual.mirror_file, 0);
        assert_eq!(dual.selections, [Some(a_left), Some(a_right)]);
        assert_eq!(
            app.workspace.mirror_selections[1],
            [Some(b_right), Some(b_left)]
        );
    }

    #[test]
    fn activating_a_mirror_pane_keeps_the_selected_file_tab() {
        let file_a = Selection {
            file: 0,
            path: "/observations/swath_2d".into(),
        };
        let mut app = test_app(Some(file_a.clone()));
        app.set_view_layout(Some(DualViewMode::Mirror));
        app.workspace.dual_view.as_mut().unwrap().selections[1] = Some(Selection {
            file: 0,
            path: "/observations/time_curve_1d".into(),
        });

        app.activate_dual_pane(1);

        let dual = app.workspace.dual_view.as_ref().unwrap();
        assert_eq!(dual.active, 1);
        assert_eq!(dual.mirror_file, 0);
        assert_eq!(app.session.tree_tab_request, Some(0));
        assert_eq!(
            app.session
                .selection
                .as_ref()
                .map(|selection| selection.path.as_str()),
            Some("/observations/time_curve_1d")
        );
        assert_ne!(app.session.selection, Some(file_a));
    }

    #[test]
    fn mirror_panes_keep_independent_views() {
        let file_a = Selection {
            file: 0,
            path: "/observations/swath_2d".into(),
        };
        let mut app = test_app(Some(file_a));
        app.pane.view = ViewMode::Data;
        app.set_view_layout(Some(DualViewMode::Mirror));

        app.switch_view(ViewMode::Profiles1d);
        app.activate_dual_pane(1);
        assert_eq!(app.pane.view, ViewMode::Data);
        app.switch_view(ViewMode::Slice2d);
        app.activate_dual_pane(0);

        assert_eq!(app.pane.view, ViewMode::Profiles1d);
        assert_eq!(
            app.workspace.dual_views,
            [Some(ViewMode::Profiles1d), Some(ViewMode::Slice2d)]
        );
    }

    #[test]
    fn mirror_reloading_the_visible_file_keeps_both_pane_selections() {
        let a_left = Selection {
            file: 0,
            path: "/observations/swath_2d".into(),
        };
        let a_right = Selection {
            file: 0,
            path: "/observations/time_curve_1d".into(),
        };
        let mut app = test_app(Some(a_left.clone()));
        app.set_view_layout(Some(DualViewMode::Mirror));
        app.workspace.dual_view.as_mut().unwrap().selections[1] = Some(a_right.clone());
        app.workspace.mirror_selections[0] = [Some(a_left.clone()), Some(a_right.clone())];
        app.sync_dual_inactive();

        let path = app.session.file_paths[0].clone();
        let file = File::open(&path).unwrap();
        app.finish_file_load(0, path, file, false);

        let dual = app.workspace.dual_view.as_ref().unwrap();
        assert_eq!(
            dual.selections,
            [Some(a_left.clone()), Some(a_right.clone())]
        );
        assert_eq!(
            app.workspace.mirror_selections[0],
            [Some(a_left), Some(a_right)]
        );
    }

    #[test]
    fn mirror_loading_an_unused_file_does_not_disturb_the_visible_pair() {
        let a_left = Selection {
            file: 0,
            path: "/observations/swath_2d".into(),
        };
        let a_right = Selection {
            file: 0,
            path: "/observations/time_curve_1d".into(),
        };
        let mut app = test_app(Some(a_left.clone()));
        app.set_view_layout(Some(DualViewMode::Mirror));
        app.workspace.dual_view.as_mut().unwrap().selections[1] = Some(a_right.clone());
        app.workspace.mirror_selections[0] = [Some(a_left.clone()), Some(a_right.clone())];
        app.sync_dual_inactive();

        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/plugins/value_comparison/value_demo_b.hdf5");
        let file = File::open(&path).unwrap();
        app.finish_file_load(1, path, file, true);

        let dual = app.workspace.dual_view.as_ref().unwrap();
        assert_eq!(dual.mirror_file, 0);
        assert_eq!(dual.selections, [Some(a_left), Some(a_right)]);
        assert_eq!(app.workspace.mirror_selections[1], [None, None]);
    }

    #[test]
    fn switching_between_all_three_layout_modes_keeps_the_active_selection() {
        let file_a = Selection {
            file: 0,
            path: "/observations/swath_2d".into(),
        };
        let mut app = test_app(Some(file_a.clone()));

        app.set_view_layout(Some(DualViewMode::Mirror));
        assert_eq!(
            app.workspace.dual_view.as_ref().unwrap().mode,
            DualViewMode::Mirror
        );
        app.set_view_layout(Some(DualViewMode::Split));
        assert_eq!(
            app.workspace.dual_view.as_ref().unwrap().mode,
            DualViewMode::Split
        );
        app.set_view_layout(None);

        assert!(app.workspace.dual_view.is_none());
        assert_eq!(app.session.selection, Some(file_a));
    }

    #[test]
    fn two_pane_layout_switching_uses_the_viewer_width_not_a_pane_width() {
        let file_a = Selection {
            file: 0,
            path: "/observations/swath_2d".into(),
        };
        let mut app = test_app(Some(file_a));
        let min_two_pane_width = 2.0 * app.settings.viewer_min_width + app.settings.splitter_width;
        let window_width =
            app.workspace.sidebar_width + app.settings.splitter_width + min_two_pane_width + 100.0;
        let viewer_width = window_width - app.workspace.sidebar_width - app.settings.splitter_width;
        let pane_width = (viewer_width - app.settings.splitter_width) * 0.5;
        assert!(pane_width < min_two_pane_width);

        app.set_view_layout(Some(DualViewMode::Mirror));
        app.pane.view_rect = [0.0, 0.0, pane_width, 500.0];
        assert!(app.view_layout_wide_enough(window_width));

        app.set_view_layout(Some(DualViewMode::Split));
        assert_eq!(
            app.workspace.dual_view.as_ref().unwrap().mode,
            DualViewMode::Split
        );

        let narrow_window_width =
            app.workspace.sidebar_width + app.settings.splitter_width + min_two_pane_width - 1.0;
        assert!(!app.view_layout_wide_enough(narrow_window_width));
    }

    fn test_find_dialog(selection: Selection) -> FindReplaceDialog {
        FindReplaceDialog {
            selection,
            open_requested: false,
            needle: String::new(),
            replacement: String::new(),
            match_mode: 0,
            tolerance: String::new(),
            decimals: 2,
            first_result: 0,
            summary: None,
            progress: Arc::new(AtomicU64::new(0)),
            cancel: Arc::new(AtomicBool::new(false)),
            search_job: BackgroundJob::default(),
            message: None,
            preserved: false,
        }
    }

    #[test]
    fn dual_layout_preserves_pane_selections_across_switches() {
        let file_a = Selection {
            file: 0,
            path: "/observations/swath_2d".into(),
        };
        let file_b = Selection {
            file: 1,
            path: "/observations/time_curve_1d".into(),
        };
        let mut app = test_app(Some(file_a.clone()));

        app.set_dual_view(true);
        assert_eq!(app.session.selection, Some(file_a.clone()));
        assert_eq!(
            app.workspace.dual_view.as_ref().unwrap().selections[0],
            Some(file_a.clone())
        );

        app.session.selection = Some(file_b.clone());
        app.sync_dual_active_from_selection();
        app.set_dual_view(false);
        app.set_dual_view(true);

        let selections = &app.workspace.dual_view.as_ref().unwrap().selections;
        assert_eq!(selections[0], Some(file_a));
        assert_eq!(selections[1], Some(file_b));
    }

    #[test]
    fn enabling_dual_layout_leaves_an_unselected_file_unselected() {
        let file_b = Selection {
            file: 1,
            path: "/observations/time_curve_1d".into(),
        };
        let mut app = test_app_with_file_count(None, 1);
        let file_b_path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/plugins/value_comparison/value_demo_b.hdf5");
        let file_b_data = File::open(&file_b_path).unwrap();
        app.finish_file_load(1, file_b_path, file_b_data, true);
        app.session.selection = Some(file_b.clone());
        app.sync_dual_active_from_selection();

        app.set_dual_view(true);

        let dual = app.workspace.dual_view.as_ref().unwrap();
        assert_eq!(dual.active, 1);
        assert_eq!(dual.selections, [None, Some(file_b)]);
    }

    #[test]
    fn activating_an_unselected_dual_pane_clears_the_previous_selection() {
        let file_b = Selection {
            file: 1,
            path: "/observations/time_curve_1d".into(),
        };
        let mut app = test_app(None);
        app.set_dual_view(true);
        app.session.selection = Some(file_b);
        app.sync_dual_active_from_selection();

        app.activate_dual_pane(0);

        assert_eq!(app.workspace.dual_view.as_ref().unwrap().active, 0);
        assert_eq!(app.session.selection, None);
        assert_eq!(app.session.tree_tab_request, Some(0));
    }

    #[test]
    fn missing_selection_does_not_read_attributes_or_show_an_error() {
        let selection = Selection {
            file: 0,
            path: "/missing_object".into(),
        };
        let mut app = test_app(None);

        app.ensure_attributes_loaded(&selection);

        assert!(app.dataset.attributes_cache.is_none());
        assert_eq!(app.session.notices.iter().count(), 0);
    }

    #[test]
    fn dual_layout_keeps_independent_views_for_each_pane() {
        let file_a = Selection {
            file: 0,
            path: "/observations/swath_2d".into(),
        };
        let mut app = test_app(Some(file_a));
        app.pane.view = ViewMode::Data;
        app.set_dual_view(true);

        app.switch_view(ViewMode::Profiles1d);
        app.activate_dual_pane(1);
        assert_eq!(app.pane.view, ViewMode::Data);
        app.switch_view(ViewMode::Slice2d);

        app.activate_dual_pane(0);
        assert_eq!(app.pane.view, ViewMode::Profiles1d);
        app.activate_dual_pane(1);
        assert_eq!(app.pane.view, ViewMode::Slice2d);
        assert_eq!(
            app.workspace.dual_views,
            [Some(ViewMode::Profiles1d), Some(ViewMode::Slice2d)]
        );
    }

    #[test]
    fn dual_layout_preserves_pane_views_across_switches() {
        let file_a = Selection {
            file: 0,
            path: "/observations/swath_2d".into(),
        };
        let mut app = test_app(Some(file_a));
        app.pane.view = ViewMode::Data;
        app.set_dual_view(true);
        app.switch_view(ViewMode::Profiles1d);
        app.activate_dual_pane(1);
        app.switch_view(ViewMode::Slice2d);

        app.set_dual_view(false);
        app.set_dual_view(true);

        app.activate_dual_pane(0);
        assert_eq!(app.pane.view, ViewMode::Profiles1d);
        app.activate_dual_pane(1);
        assert_eq!(app.pane.view, ViewMode::Slice2d);
    }

    #[test]
    fn find_replace_dialog_follows_its_pane() {
        let file_a = Selection {
            file: 0,
            path: "/observations/swath_2d".into(),
        };
        let mut app = test_app(Some(file_a.clone()));
        app.set_dual_view(true);
        app.pane.find_replace_dialog = Some(test_find_dialog(file_a.clone()));

        assert!(app
            .with_inactive_view_state(|app| app.pane.find_replace_dialog.is_none())
            .unwrap());

        app.set_dual_active(1);
        assert!(app.pane.find_replace_dialog.is_none());
        assert_eq!(
            app.workspace
                .dual_view
                .as_ref()
                .unwrap()
                .inactive
                .as_ref()
                .and_then(|pane| pane.state().find_replace_dialog.as_ref())
                .map(|dialog| dialog.selection.clone()),
            Some(file_a.clone())
        );

        app.set_dual_active(0);
        assert_eq!(
            app.pane
                .find_replace_dialog
                .as_ref()
                .map(|dialog| dialog.selection.clone()),
            Some(file_a)
        );
    }

    #[test]
    fn find_replace_opened_from_the_inactive_pane_belongs_to_that_pane() {
        use dear_app::imgui::{Context, MouseButton, PopupQueryFlags};

        let file_a = Selection {
            file: 0,
            path: "/observations/swath_2d".into(),
        };
        let file_b = Selection {
            file: 1,
            path: "/observations/time_curve_1d".into(),
        };
        let mut app = test_app(Some(file_a.clone()));
        app.pane.view = ViewMode::Data;
        app.set_dual_view(true);
        app.workspace.dual_view.as_mut().unwrap().selections[1] = Some(file_b);
        app.workspace.dual_views[1] = Some(ViewMode::Data);
        app.sync_dual_inactive();

        let mut context = Context::create();
        context.set_ini_filename(None::<String>).unwrap();
        context.io_mut().set_display_size([1400.0, 900.0]);
        context.io_mut().set_delta_time(1.0 / 60.0);
        context
            .font_atlas()
            .try_claim_legacy_renderer()
            .unwrap()
            .build();
        let plot_ctx = PlotContext::create(&context);
        let draw = |context: &mut Context, app: &mut App| {
            let ui = context.frame();
            let plot_ui = ui.implot(&plot_ctx);
            app.draw(&ui, &plot_ui, &plot_ctx);
            let popup_open = ui.is_popup_open_with_flags("", PopupQueryFlags::ANY_POPUP);
            context.end_frame();
            popup_open
        };
        draw(&mut context, &mut app);
        context.io_mut().add_mouse_pos_event([1300.0, 875.0]);
        draw(&mut context, &mut app);
        context
            .io_mut()
            .add_mouse_button_event(MouseButton::Left, true);
        draw(&mut context, &mut app);
        context
            .io_mut()
            .add_mouse_button_event(MouseButton::Left, false);
        draw(&mut context, &mut app);
        let dual = app.workspace.dual_view.as_ref().unwrap();
        assert_eq!(dual.active, 1);
        assert_eq!(
            app.pane
                .find_replace_dialog
                .as_ref()
                .map(|dialog| dialog.selection.file),
            Some(1)
        );
        assert!(draw(&mut context, &mut app));
        assert!(app.pane.find_replace_dialog.is_some());
    }

    #[test]
    fn activating_a_dual_pane_restores_its_selection_and_tree_tab() {
        let file_a = Selection {
            file: 0,
            path: "/observations/swath_2d".into(),
        };
        let file_b = Selection {
            file: 1,
            path: "/observations/time_curve_1d".into(),
        };
        let mut app = test_app(Some(file_a.clone()));
        app.set_dual_view(true);

        app.session.selection = Some(file_b.clone());
        app.sync_dual_active_from_selection();
        app.activate_dual_pane(0);

        assert_eq!(app.workspace.dual_view.as_ref().unwrap().active, 0);
        assert_eq!(app.session.selection, Some(file_a.clone()));
        assert_eq!(app.session.tree_tab_request, Some(0));

        app.activate_dual_pane(1);

        assert_eq!(app.workspace.dual_view.as_ref().unwrap().active, 1);
        assert_eq!(app.session.selection, Some(file_b));
        assert_eq!(app.session.tree_tab_request, Some(1));
    }

    #[test]
    fn section_help_keeps_the_plugin_topic_captured_when_opened() {
        let mut app = test_app(None);
        app.workspace.workspace_mode = WorkspaceMode::PluginLab;
        let plugin_topic = app.current_help_topic();
        assert_eq!(plugin_topic.0, "A/B path comparison");

        app.open_section_help();
        assert!(app.workspace.show_section_help);
        assert_eq!(app.workspace.section_help_topic, Some(plugin_topic));
        assert_eq!(
            app.workspace.section_help_details,
            Some(SectionHelpDetails::Plugin("path_comparison"))
        );

        app.workspace.workspace_mode = WorkspaceMode::DataInspector;
        app.pane.view = ViewMode::Data;
        assert_ne!(app.current_help_topic(), plugin_topic);
        assert_eq!(app.workspace.section_help_topic, Some(plugin_topic));
        assert_eq!(
            app.workspace.section_help_details,
            Some(SectionHelpDetails::Plugin("path_comparison"))
        );
    }

    #[test]
    fn pane_hover_includes_nested_view_widgets() {
        let mut context = dear_app::imgui::Context::create();
        context.set_ini_filename(None::<String>).unwrap();
        context.io_mut().set_display_size([400.0, 300.0]);
        context.io_mut().set_delta_time(1.0 / 60.0);
        context
            .font_atlas()
            .try_claim_legacy_renderer()
            .unwrap()
            .build();

        let draw = |context: &mut dear_app::imgui::Context| {
            let ui = context.frame();
            let mut child_hovered = false;
            ui.window("dual pane hover")
                .position([0.0, 0.0], Condition::Always)
                .size([300.0, 220.0], Condition::Always)
                .flags(WindowFlags::NO_TITLE_BAR)
                .build(|| {
                    ui.child_window("pane").size([260.0, 180.0]).build(&ui, || {
                        child_hovered = ui.is_window_hovered_with_flags(
                            dear_app::imgui::WindowHoveredFlags::CHILD_WINDOWS,
                        );
                        ui.child_window("nested view")
                            .size([180.0, 100.0])
                            .build(&ui, || {
                                ui.invisible_button("figure", [120.0, 60.0]);
                            });
                    });
                });
            context.end_frame();
            child_hovered
        };

        draw(&mut context);
        context.io_mut().add_mouse_pos_event([50.0, 50.0]);
        assert!(draw(&mut context));
    }

    #[test]
    fn loading_file_b_keeps_the_file_a_selection_in_dual_layout() {
        let file_a = Selection {
            file: 0,
            path: "/observations/swath_2d".into(),
        };
        let mut app = test_app_with_file_count(Some(file_a.clone()), 1);
        app.set_dual_view(true);
        app.switch_view(ViewMode::Profiles1d);

        let file_b_path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/plugins/value_comparison/value_demo_b.hdf5");
        let file_b = File::open(&file_b_path).unwrap();
        app.finish_file_load(1, file_b_path, file_b, true);

        assert_eq!(app.session.selection, Some(file_a.clone()));
        let dual = app.workspace.dual_view.as_ref().unwrap();
        assert_eq!(dual.selections[0], Some(file_a));
        assert_eq!(dual.selections[1], None);
        assert_eq!(app.pane.view, ViewMode::Profiles1d);
        assert_eq!(
            dual.inactive.as_ref().map(|pane| pane.view()),
            Some(ViewMode::Data)
        );
    }

    #[test]
    fn loading_file_b_in_the_b_pane_preserves_the_a_pane() {
        let file_a = Selection {
            file: 0,
            path: "/observations/swath_2d".into(),
        };
        let mut app = test_app_with_file_count(Some(file_a.clone()), 1);
        app.pane.view = ViewMode::Data;
        app.set_dual_view(true);
        app.switch_view(ViewMode::Profiles1d);
        app.set_dual_active(1);
        app.session.selection = None;

        let file_b_path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/plugins/value_comparison/value_demo_b.hdf5");
        let file_b = File::open(&file_b_path).unwrap();
        app.finish_file_load(1, file_b_path, file_b, true);

        let dual = app.workspace.dual_view.as_ref().unwrap();
        assert_eq!(dual.active, 1);
        assert_eq!(dual.selections[0], Some(file_a.clone()));
        let inactive = dual.inactive.as_ref().unwrap();
        assert_eq!(inactive.selection, Some(file_a.clone()));
        assert_eq!(inactive.view(), ViewMode::Profiles1d);
        assert_eq!(app.pane.view, ViewMode::Data);

        app.activate_dual_pane(0);
        assert_eq!(app.session.selection, Some(file_a));
        assert_eq!(app.pane.view, ViewMode::Profiles1d);
    }

    #[test]
    fn replacing_file_a_preserves_the_inactive_b_globe_camera() {
        let file_a = Selection {
            file: 0,
            path: "/observations/swath_2d".into(),
        };
        let file_b = Selection {
            file: 1,
            path: "/observations/time_curve_1d".into(),
        };
        let mut app = test_app(Some(file_a));
        app.set_dual_view(true);
        let dual = app.workspace.dual_view.as_mut().unwrap();
        dual.selections[1] = Some(file_b.clone());
        app.workspace.dual_views[1] = Some(ViewMode::Globe);
        app.sync_dual_inactive();
        {
            let globe = app
                .workspace
                .dual_view
                .as_mut()
                .unwrap()
                .inactive
                .as_mut()
                .unwrap()
                .geo_mut();
            globe.globe_yaw = 1.25;
            globe.globe_pitch = 0.5;
            globe.globe_zoom = 2.0;
            globe.globe_auto_center_source = Some((1, file_b.path.clone()));
        }

        let file_a_path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/plugins/value_comparison/value_demo_b.hdf5");
        let file_a = File::open(&file_a_path).unwrap();
        app.finish_file_load(0, file_a_path, file_a, true);
        app.sync_dual_inactive();

        let globe = app
            .workspace
            .dual_view
            .as_ref()
            .unwrap()
            .inactive
            .as_ref()
            .unwrap()
            .geo();
        assert_eq!(globe.globe_yaw, 1.25);
        assert_eq!(globe.globe_pitch, 0.5);
        assert_eq!(globe.globe_zoom, 2.0);
        assert_eq!(globe.globe_auto_center_source, Some((1, file_b.path)));
    }

    #[test]
    fn replacing_file_a_preserves_the_active_b_globe_camera() {
        let file_a = Selection {
            file: 0,
            path: "/observations/swath_2d".into(),
        };
        let file_b = Selection {
            file: 1,
            path: "/observations/time_curve_1d".into(),
        };
        let mut app = test_app(Some(file_a));
        app.set_dual_view(true);
        app.set_dual_active(1);
        app.session.selection = Some(file_b.clone());
        app.switch_view(ViewMode::Globe);
        app.pane.geo.globe_yaw = 1.25;
        app.pane.geo.globe_pitch = 0.5;
        app.pane.geo.globe_zoom = 2.0;
        app.pane.geo.globe_auto_center_source = Some((1, file_b.path.clone()));

        let file_a_path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/plugins/value_comparison/value_demo_b.hdf5");
        let file_a = File::open(&file_a_path).unwrap();
        app.finish_file_load(0, file_a_path, file_a, true);
        app.sync_dual_inactive();

        assert_eq!(app.pane.view, ViewMode::Globe);
        assert_eq!(app.pane.geo.globe_yaw, 1.25);
        assert_eq!(app.pane.geo.globe_pitch, 0.5);
        assert_eq!(app.pane.geo.globe_zoom, 2.0);
        assert_eq!(
            app.pane.geo.globe_auto_center_source,
            Some((1, file_b.path))
        );
    }

    #[test]
    fn switching_to_file_a_after_replacing_it_preserves_the_b_globe_camera() {
        let file_a = Selection {
            file: 0,
            path: "/observations/swath_2d".into(),
        };
        let file_b = Selection {
            file: 1,
            path: "/observations/time_curve_1d".into(),
        };
        let mut app = test_app(Some(file_a));
        app.set_dual_view(true);
        app.set_dual_active(1);
        app.session.selection = Some(file_b.clone());
        app.switch_view(ViewMode::Globe);
        app.pane.geo.globe_yaw = 1.25;
        app.pane.geo.globe_pitch = 0.5;
        app.pane.geo.globe_zoom = 2.0;
        app.pane.geo.globe_auto_center_source = Some((1, file_b.path.clone()));

        let file_a_path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/plugins/value_comparison/value_demo_b.hdf5");
        let file_a = File::open(&file_a_path).unwrap();
        app.finish_file_load(0, file_a_path, file_a, true);
        app.set_dual_active(0);
        app.sync_dual_inactive();

        let globe = app
            .workspace
            .dual_view
            .as_ref()
            .unwrap()
            .inactive
            .as_ref()
            .unwrap()
            .geo();
        assert_eq!(globe.globe_yaw, 1.25);
        assert_eq!(globe.globe_pitch, 0.5);
        assert_eq!(globe.globe_zoom, 2.0);
        assert_eq!(globe.globe_auto_center_source, Some((1, file_b.path)));
    }

    #[test]
    fn reloading_the_inactive_file_discards_its_cached_values_and_jobs() {
        let a = Selection {
            file: 0,
            path: "/observations/swath_2d".into(),
        };
        let b = Selection {
            file: 1,
            path: "/observations/time_curve_1d".into(),
        };
        let mut app = test_app(Some(a.clone()));
        app.set_dual_view(true);
        app.workspace.dual_view.as_mut().unwrap().selections[1] = Some(b.clone());
        app.workspace.dual_views[1] = Some(ViewMode::Globe);
        app.sync_dual_inactive();
        let key = RegionKey {
            version: DatasetVersion::default(),
            file: 1,
            path: b.path.clone(),
            start: vec![0],
            count: vec![1],
        };
        app.with_inactive_view_state(|app| {
            app.pane
                .region_cache
                .push((key, Arc::new(Err("stale".into()))));
            app.pane.coordinates_cache = Some(Err("stale".into()));
            app.pane.find_replace_dialog = Some(test_find_dialog(b.clone()));
            app.pane.profile.job.start(
                ProfileKey {
                    source_range: [0, 8],
                    version: DatasetVersion::default(),
                    selection: b.clone(),
                    slice: ProfileSlice::new(&[8], false, PinnedDefault::Start),
                    visibility: ValueVisibility::default(),
                    resolution: ProfileResolution::adaptive(app.settings.profile_max_bins),
                },
                |_, _| Err("stale worker".into()),
            );
            app.pane.geo.globe_yaw = 1.25;
            app.pane.geo.globe_pitch = 0.5;
            app.pane.geo.globe_zoom = 2.0;
        });
        let path = app.session.file_paths[1].clone();
        let file = File::open(&path).unwrap();
        app.finish_file_load(1, path, file, false);
        assert_eq!(app.session.selection, Some(a));
        assert_eq!(app.workspace.dual_view.as_ref().unwrap().active, 0);
        app.with_inactive_view_state(|app| {
            assert!(app.pane.region_cache.is_empty());
            assert!(app
                .pane
                .coordinates_cache
                .as_ref()
                .is_none_or(Result::is_ok));
            assert!(app.pane.find_replace_dialog.is_none());
            assert!(!app.pane.profile.job.is_busy());
            assert_eq!(app.pane.selection_key, Some(b));
            assert_eq!(
                (
                    app.pane.geo.globe_yaw,
                    app.pane.geo.globe_pitch,
                    app.pane.geo.globe_zoom
                ),
                (1.25, 0.5, 2.0)
            );
        });
    }

    #[test]
    fn reloading_file_a_preserves_the_inactive_b_globe_camera() {
        let file_a = Selection {
            file: 0,
            path: "/observations/swath_2d".into(),
        };
        let file_b = Selection {
            file: 1,
            path: "/observations/time_curve_1d".into(),
        };
        let mut app = test_app(Some(file_a));
        app.set_dual_view(true);
        let dual = app.workspace.dual_view.as_mut().unwrap();
        dual.selections[1] = Some(file_b.clone());
        app.workspace.dual_views[1] = Some(ViewMode::Globe);
        app.sync_dual_inactive();
        {
            let globe = app
                .workspace
                .dual_view
                .as_mut()
                .unwrap()
                .inactive
                .as_mut()
                .unwrap()
                .geo_mut();
            globe.globe_yaw = 1.25;
            globe.globe_pitch = 0.5;
            globe.globe_zoom = 2.0;
            globe.globe_auto_center_source = Some((1, file_b.path.clone()));
        }

        app.reload_selected_dataset();

        let globe = app
            .workspace
            .dual_view
            .as_ref()
            .unwrap()
            .inactive
            .as_ref()
            .unwrap()
            .geo();
        assert_eq!(globe.globe_yaw, 1.25);
        assert_eq!(globe.globe_pitch, 0.5);
        assert_eq!(globe.globe_zoom, 2.0);
        assert_eq!(globe.globe_auto_center_source, Some((1, file_b.path)));
    }

    #[test]
    fn changing_dataset_resets_all_colorbar_ranges_to_auto() {
        let first = Selection {
            file: 0,
            path: "/observations/swath_2d".into(),
        };
        let second = Selection {
            file: 0,
            path: "/observations/time_curve_1d".into(),
        };
        let mut app = test_app(Some(first));
        app.refresh_selected_view();
        app.pane.heatmap.colorbar.force_fixed_range(20.0, 80.0);
        app.pane.volume.colorbar.force_fixed_range(20.0, 80.0);
        app.pane.geo.map_colorbar.force_fixed_range(20.0, 80.0);
        app.pane.geo.globe_colorbar.force_fixed_range(20.0, 80.0);
        assert!(!app.pane.heatmap.colorbar.is_auto(&app.settings));
        assert!(!app.pane.volume.colorbar.is_auto(&app.settings));
        assert!(!app.pane.geo.map_colorbar.is_auto(&app.settings));
        assert!(!app.pane.geo.globe_colorbar.is_auto(&app.settings));

        app.session.selection = Some(second);
        app.refresh_selected_view();

        assert!(app.pane.heatmap.colorbar.is_auto(&app.settings));
        assert!(app.pane.volume.colorbar.is_auto(&app.settings));
        assert!(app.pane.geo.map_colorbar.is_auto(&app.settings));
        assert!(app.pane.geo.globe_colorbar.is_auto(&app.settings));
    }

    #[test]
    fn reloading_or_clearing_the_dataset_resets_colorbar_ranges_to_auto() {
        let selection = Selection {
            file: 0,
            path: "/observations/swath_2d".into(),
        };
        let mut app = test_app(Some(selection));
        app.refresh_selected_view();
        app.pane.heatmap.colorbar.force_fixed_range(20.0, 80.0);
        app.pane.volume.colorbar.force_fixed_range(20.0, 80.0);
        app.pane.geo.map_colorbar.force_fixed_range(20.0, 80.0);
        app.pane.geo.globe_colorbar.force_fixed_range(20.0, 80.0);

        app.reload_selected_dataset();

        assert!(app.pane.heatmap.colorbar.is_auto(&app.settings));
        assert!(app.pane.volume.colorbar.is_auto(&app.settings));
        assert!(app.pane.geo.map_colorbar.is_auto(&app.settings));
        assert!(app.pane.geo.globe_colorbar.is_auto(&app.settings));

        app.pane.heatmap.colorbar.force_fixed_range(20.0, 80.0);
        app.pane.volume.colorbar.force_fixed_range(20.0, 80.0);
        app.pane.geo.map_colorbar.force_fixed_range(20.0, 80.0);
        app.pane.geo.globe_colorbar.force_fixed_range(20.0, 80.0);

        app.reset_file_selection();

        assert!(app.pane.heatmap.colorbar.is_auto(&app.settings));
        assert!(app.pane.volume.colorbar.is_auto(&app.settings));
        assert!(app.pane.geo.map_colorbar.is_auto(&app.settings));
        assert!(app.pane.geo.globe_colorbar.is_auto(&app.settings));
    }
}

impl App {
    fn draw_dataset_browser(&mut self, ui: &Ui, top: f32, height: f32, flags: WindowFlags) {
        let mut open = None;
        let _browser_padding = ui.push_style_var(StyleVar::WindowPadding(FLUSH_PADDING));
        let _browser_spacing = ui.push_style_var(StyleVar::ItemSpacing(FLUSH_ITEM_SPACING));
        ui.window("Dataset browser###workspace_content")
            .position([0.0, top], Condition::Always)
            .size([ui.io().display_size()[0], height], Condition::Always)
            .flags(flags | WindowFlags::NO_TITLE_BAR)
            .build(|| {
                let browser_height = ui.content_region_avail()[1].max(120.0);
                let file_paths = [
                    self.session.file_paths.first().map(PathBuf::as_path),
                    self.session.file_paths.get(1).map(PathBuf::as_path),
                ];
                open = self.workspace.dataset_browser.draw(
                    ui,
                    &self.settings.dataset_sources,
                    file_paths,
                    self.session.pending_browser_b.as_deref(),
                    &self.settings,
                    browser_height,
                );
            });
        if let Some((slot, path)) = open {
            let path = canonical_path(&path);
            self.session.file_path_inputs[slot] = display_path(&path);
            if slot == 1 && self.session.files.is_empty() {
                self.session.pending_browser_b = Some(path);
            } else {
                self.load_file_slot(slot);
            }
        }
    }
    fn open_file_picker(&mut self, slot: usize) {
        self.open_file_picker_for(
            FilePickerTarget::Input(slot),
            self.session.file_path_inputs[slot].clone(),
        );
    }

    pub(super) fn open_file_picker_for(&mut self, target: FilePickerTarget, current: String) {
        let current = PathBuf::from(current.trim());
        let directory = file_picker_directory(
            &current,
            user_home_directory(),
            std::env::current_dir().ok(),
        );
        let filename = if current.is_dir() {
            String::new()
        } else {
            current
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default()
        };
        self.session.file_picker = Some(make_file_picker_state(
            target,
            directory,
            filename,
            self.settings.show_hidden_files,
        ));
    }

    fn draw_file_picker(&mut self, ui: &Ui) {
        const POPUP: &str = "File picker###file_picker";
        let Some(picker) = self.session.file_picker.as_mut() else {
            return;
        };
        if picker.needs_open {
            ui.open_popup(POPUP);
            picker.needs_open = false;
        }
        let mut opened = true;
        let mut navigate = None;
        let mut chosen = None;
        if let Some(_popup) = ui
            .begin_modal_popup_config(POPUP)
            .opened(&mut opened)
            .begin()
        {
            ui.set_window_size_with_cond([640.0, 520.0], Condition::FirstUseEver);
            ui.text(picker.target.title());
            ui.separator();
            let icon_button_size = ui.frame_height() + 6.0;
            if draw_dialog_button(ui, "##file_picker_refresh", [icon_button_size; 2]) {
                navigate = Some(picker.directory.clone());
            }
            draw_file_picker_refresh_icon(ui, &self.settings.palette);
            item_tip(
                ui,
                self.settings.tutorial_tips,
                "Refresh current folder",
                "Rescan this folder if a file was added outside H5Jive.",
            );
            ui.same_line_with_spacing(0.0, PANEL_GAP);
            if draw_dialog_button(ui, "##file_picker_new_folder", [icon_button_size; 2]) {
                picker.creating_folder = !picker.creating_folder;
                picker.error = None;
            }
            draw_file_picker_new_folder_icon(ui, &self.settings.palette);
            item_tip(
                ui,
                self.settings.tutorial_tips,
                "Create a folder",
                "Create a new folder here and open it in the picker.",
            );
            let selected_file = picker.selected.as_ref().filter(|path| {
                picker
                    .entries
                    .iter()
                    .any(|entry| &entry.path == *path && !entry.is_directory)
            });
            ui.same_line_with_spacing(0.0, PANEL_GAP);
            let _delete_disabled = ui.begin_disabled_with_cond(selected_file.is_none());
            if draw_dialog_button(ui, "##file_picker_delete", [icon_button_size; 2]) {
                picker.pending_delete = selected_file.cloned();
                picker.error = None;
            }
            draw_file_picker_delete_icon(ui, &self.settings.palette, selected_file.is_some());
            drop(_delete_disabled);
            item_tip(
                ui,
                self.settings.tutorial_tips,
                "Delete the selected file",
                "Select a file in the list, then confirm its deletion. Folders cannot be deleted here.",
            );
            let path_text = display_path(&picker.directory);
            let path_width = ui.calc_text_size(&path_text)[0];
            let delete_right = ui.item_rect_max()[0];
            let content_right = ui.cursor_screen_pos()[0] + ui.content_region_avail()[0];
            if path_width <= content_right - delete_right - PANEL_GAP {
                ui.same_line_with_spacing(0.0, PANEL_GAP);
                ui.align_text_to_frame_padding();
                ui.text_wrapped(&path_text);
            } else {
                ui.text_wrapped(&path_text);
            }
            if picker.creating_folder {
                ui.set_next_item_width((ui.content_region_avail()[0] - 150.0).max(120.0));
                ui.input_text("##file_picker_folder_name", &mut picker.new_folder_name)
                    .build();
                ui.same_line();
                if draw_dialog_button(ui, "Create##file_picker_folder", [0.0, 0.0]) {
                    match create_file_picker_folder(&picker.directory, &picker.new_folder_name) {
                        Ok(path) => navigate = Some(path),
                        Err(error) => picker.error = Some(error),
                    }
                }
                ui.same_line();
                if draw_dialog_button(ui, "Cancel##file_picker_folder", [0.0, 0.0]) {
                    picker.creating_folder = false;
                    picker.new_folder_name.clear();
                    picker.error = None;
                }
            }
            if let Some(path) = picker.pending_delete.clone() {
                ui.separator();
                ui.text_wrapped(format!("Permanently delete {}?", display_path(&path)));
                if draw_dialog_button(ui, "Delete file##file_picker_confirm_delete", [0.0, 0.0]) {
                    match delete_file_picker_selection(
                        picker,
                        &path,
                        &self.session.file_paths,
                        &std::array::from_fn(|slot| {
                            self.session.file_open_jobs[slot].key().cloned()
                        }),
                    ) {
                        Ok(()) => {
                            if path
                                .file_name()
                                .is_some_and(|name| name == picker.filename.as_str())
                            {
                                picker.filename.clear();
                            }
                            navigate = Some(picker.directory.clone());
                        }
                        Err(error) => picker.error = Some(error),
                    }
                    picker.pending_delete = None;
                }
                ui.same_line();
                if draw_dialog_button(ui, "Keep file##file_picker_cancel_delete", [0.0, 0.0]) {
                    picker.pending_delete = None;
                }
            }
            if let Some(error) = &picker.error {
                ui.text_wrapped(error);
            }
            ui.separator();
            ui.child_window("##file_picker_entries")
                .size([
                    0.0,
                    if picker.target.is_save() {
                        -120.0
                    } else {
                        -42.0
                    },
                ])
                .build(ui, || {
                    for entry in &picker.entries {
                        let selected = picker.selected.as_ref() == Some(&entry.path);
                        let icon_position = ui.cursor_screen_pos();
                        ui.dummy([17.0, ui.text_line_height()]);
                        draw_file_picker_icon(
                            ui,
                            icon_position,
                            entry.is_directory,
                            &self.settings.palette,
                        );
                        ui.same_line_with_spacing(0.0, 3.0);
                        let clicked = ui
                            .selectable_config(&entry.label)
                            .selected(selected)
                            .build();
                        let hovered = ui.is_item_hovered();
                        item_tip(
                            ui,
                            self.settings.tutorial_tips,
                            "",
                            if entry.is_directory {
                                "Click to highlight; double-click to open this folder."
                            } else {
                                "Click to highlight; double-click to open this file."
                            },
                        );
                        if clicked {
                            picker.selected = Some(entry.path.clone());
                            picker.pending_delete = None;
                            picker.error = None;
                        }
                        if hovered && ui.is_mouse_double_clicked(dear_app::imgui::MouseButton::Left)
                        {
                            if entry.is_directory {
                                navigate = Some(entry.path.clone());
                            } else {
                                if picker.target.is_save() {
                                    picker.filename = entry.label.clone();
                                } else {
                                    chosen = Some((picker.target, entry.path.clone()));
                                    ui.close_current_popup();
                                }
                            }
                        }
                    }
                });
            if picker.target.is_save() {
                ui.separator();
                ui.text("File name");
                ui.set_next_item_width(ui.content_region_avail()[0].max(120.0));
                ui.input_text("##picker_save_name", &mut picker.filename)
                    .build();
                if draw_dialog_button(ui, "Use path", [0.0, 0.0]) {
                    let name = picker.filename.trim();
                    if name.is_empty()
                        || name == "."
                        || name == ".."
                        || name.contains('/')
                        || name.contains('\\')
                    {
                        picker.error = Some("Enter a filename without folder separators".into());
                    } else {
                        let path = picker.directory.join(name);
                        if picker.target.accepts(&path) {
                            chosen = Some((picker.target, path));
                            ui.close_current_popup();
                        } else {
                            picker.error =
                                Some("Choose a filename with the expected extension".into());
                        }
                    }
                }
            }
        } else if !ui.is_popup_open(POPUP) {
            picker.needs_open = true;
        }
        if let Some(directory) = navigate {
            let mut next = make_file_picker_state(
                picker.target,
                directory,
                picker.filename.clone(),
                self.settings.show_hidden_files,
            );
            next.needs_open = false;
            self.session.file_picker = Some(next);
        } else if let Some((target, path)) = chosen {
            self.session.file_picker = None;
            match target {
                FilePickerTarget::Input(slot) => {
                    self.session.file_path_inputs[slot] = display_path(&path);
                    self.load_file_slot(slot);
                }
                FilePickerTarget::ViewExport => {
                    if let Some(dialog) = self.session.export_dialog.as_mut() {
                        dialog.path = display_path(&path);
                    }
                }
                FilePickerTarget::ManipulationOutput => self
                    .workspace
                    .plugins
                    .set_picker_path(target, display_path(&path)),
                FilePickerTarget::SubsetOutput => self
                    .workspace
                    .plugins
                    .set_picker_path(target, display_path(&path)),
                FilePickerTarget::DataPatternInput | FilePickerTarget::DataPatternOutput => self
                    .workspace
                    .plugins
                    .set_picker_path(target, display_path(&path)),
            }
        } else if !opened {
            self.session.file_picker = None;
        }
    }

    pub(super) fn open_dropped_file(&mut self, slot: usize, path: PathBuf) {
        let path = canonical_path(&path);
        self.session.file_path_inputs[slot] = display_path(&path);
        if slot == 1 && self.session.files.is_empty() {
            self.session.pending_browser_b = Some(path);
            self.show_notice(
                NoticeKind::Warning,
                "File B is queued. Load File A to open it.",
            );
        } else {
            self.load_file_slot(slot);
        }
    }

    pub(super) fn load_file_pair(&mut self, a: PathBuf, b: PathBuf) {
        let a = canonical_path(&a);
        let b = canonical_path(&b);
        self.session.file_path_inputs[0] = display_path(&a);
        self.session.file_path_inputs[1] = display_path(&b);
        self.session.pending_browser_b = Some(b);
        self.load_file_slot(0);
        if !self.session.file_open_jobs[0].is_busy() {
            self.session.pending_browser_b = None;
        }
    }

    pub(super) fn load_example_a_only(&mut self, path: PathBuf) {
        if self.file_mutation_busy() || !self.dataset.pending_cell_edits.is_empty() {
            self.show_notice(
                NoticeKind::Warning,
                "Apply or discard pending edits and wait for synchronization before loading a single-file example.",
            );
            return;
        }
        self.set_view_layout(None);
        self.session.file_open_jobs[1].reset();
        self.session.files.truncate(1);
        self.session.file_paths.truncate(1);
        self.session.file_path_inputs[1].clear();
        self.session.pending_browser_b = None;
        self.dataset.tree_label_cache.clear();
        self.dataset
            .tree_geolocation_cache
            .retain(|(file, _), _| *file != 1);
        self.workspace.plugins.invalidate();
        self.workspace.dual_selections[1] = None;
        self.workspace.mirror_selections[1] = [None, None];
        if self
            .session
            .selection
            .as_ref()
            .is_some_and(|selection| selection.file == 1)
        {
            self.session.selection = None;
            self.reset_file_selection();
        }
        self.session.tree_tab_request = Some(0);
        self.open_dropped_file(0, path);
    }

    fn open_navigation_file(&mut self, path: PathBuf) {
        let slot = self
            .workspace
            .dual_view
            .as_ref()
            .map_or(0, |dual| dual.active);
        self.open_dropped_file(slot, path);
    }

    fn load_file_slot(&mut self, slot: usize) {
        if self.file_mutation_busy()
            || self
                .dataset
                .pending_cell_edits
                .keys()
                .any(|key| key.file == slot)
        {
            self.show_notice(NoticeKind::Warning, "Apply or discard pending edits and wait for file writes before opening another file.");
            return;
        }
        let path = self.session.file_path_inputs[slot].trim();
        if path.is_empty() {
            self.show_notice(
                NoticeKind::Warning,
                format!(
                    "Enter a path for input file {}.",
                    if slot == 0 { "A" } else { "B" }
                ),
            );
            return;
        }
        if slot == 1 && self.session.files.is_empty() {
            self.show_notice(
                NoticeKind::Warning,
                "Load input file A before input file B.",
            );
            return;
        }
        let path = canonical_path(std::path::Path::new(path));
        let worker_path = path.clone();
        let options = OpenOptions {
            max_depth: self.settings.tree_max_depth,
            max_objects: self.settings.tree_max_objects,
        };
        self.session.file_open_jobs[slot].start(path, move |_| {
            File::open_with_options(&worker_path, options).map_err(|error| error.to_string())
        });
    }

    fn poll_file_open_jobs(&mut self) {
        let mut loaded_a = false;
        for slot in 0..2 {
            let result =
                self.session.file_open_jobs[slot].poll("File loading worker stopped unexpectedly.");
            match result {
                Some((path, Ok(file))) => {
                    loaded_a |= slot == 0;
                    let different_file = self.session.file_paths.get(slot) != Some(&path);
                    let recent_path = path.clone();
                    self.finish_file_load(slot, path, file, different_file);
                    if let Err(error) = self.settings.record_recent_file(&recent_path) {
                        self.show_notice(
                            NoticeKind::Warning,
                            format!("Could not update recent files: {error}"),
                        );
                    }
                }
                Some((_, Err(error))) => {
                    self.show_notice(NoticeKind::Error, error);
                }
                None => {}
            }
        }
        if loaded_a {
            if let Some(path) = self.session.pending_browser_b.take() {
                self.session.file_path_inputs[1] = display_path(&path);
                self.load_file_slot(1);
            }
        }
    }

    fn finish_file_load(&mut self, slot: usize, path: PathBuf, file: File, different_file: bool) {
        self.session.file_revisions[slot] = self.session.file_revisions[slot].wrapping_add(1);
        let path = canonical_path(&path);
        if slot < self.session.files.len() {
            self.session.files[slot] = file;
            self.session.file_paths[slot] = path;
        } else {
            self.session.files.push(file);
            self.session.file_paths.push(path);
        }
        self.session.file_path_inputs[slot] = display_path(&self.session.file_paths[slot]);
        self.dataset.tree_label_cache.clear();
        self.dataset
            .tree_geolocation_cache
            .retain(|(file, _), _| *file != slot);
        self.workspace.plugins.invalidate();
        if self
            .workspace
            .dual_view
            .as_ref()
            .is_some_and(|dual| dual.mode == DualViewMode::Mirror)
        {
            self.finish_mirror_file_load(slot, different_file);
            return;
        }
        if different_file {
            if let Some(dual) = self.workspace.dual_view.as_mut() {
                dual.selections[slot] = None;
            }
            self.workspace.dual_selections[slot] = None;
        }
        let dual_active = self.workspace.dual_view.as_ref().map(|dual| dual.active);
        if let Some(active) = dual_active {
            if slot != active {
                if different_file {
                    if let Some(dual) = self.workspace.dual_view.as_mut() {
                        dual.inactive = None;
                    }
                    self.workspace.dual_views[slot] = Some(ViewMode::Data);
                } else {
                    // Reopening the same path can change its contents or schema.
                    // Preserve the pane's camera, but discard derived data.
                    let selection = self
                        .workspace
                        .dual_view
                        .as_ref()
                        .and_then(|dual| dual.selections[slot].clone())
                        .filter(|selection| {
                            find_entry(&self.session.files[slot].tree, &selection.path).is_some()
                        });
                    if let Some(dual) = self.workspace.dual_view.as_mut() {
                        dual.selections[slot] = selection.clone();
                        if let Some(inactive) = dual.inactive.as_mut() {
                            inactive.selection = selection.clone();
                        }
                    }
                    self.workspace.dual_selections[slot] = selection.clone();
                    let active_selection =
                        std::mem::replace(&mut self.session.selection, selection);
                    self.with_inactive_view_state(|app| {
                        app.pane.selection_key = None;
                        app.clear_selection_details();
                        app.clear_selected_dataset_views();
                        if let Some(dialog) = app.pane.find_replace_dialog.take() {
                            dialog.cancel.store(true, Ordering::Relaxed);
                        }
                        app.refresh_selected_view();
                    });
                    self.session.selection = active_selection;
                }
                self.sync_dual_inactive();
                return;
            }
            let keep_selection = self
                .session
                .selection
                .as_ref()
                .is_some_and(|selection| selection.file != slot);
            if different_file || !keep_selection {
                let other = 1 - slot;
                let preserved = self.workspace.dual_view.as_mut().map(|dual| {
                    let selection = dual.selections[other].clone();
                    let inactive = dual.inactive.take();
                    (selection, inactive)
                });
                self.reset_file_selection();
                if let Some((selection, inactive)) = preserved {
                    if let Some(dual) = self.workspace.dual_view.as_mut() {
                        dual.selections[other] = selection;
                        dual.inactive = inactive;
                    }
                }
            }
            if different_file {
                self.switch_view(ViewMode::Data);
                self.workspace.dual_views[active] = Some(ViewMode::Data);
            }
            return;
        }
        let keep_selection = self
            .session
            .selection
            .as_ref()
            .is_some_and(|selection| selection.file != slot);
        if !keep_selection {
            self.reset_file_selection();
        }
        if different_file {
            self.switch_view(ViewMode::Data);
        }
    }

    fn finish_mirror_file_load(&mut self, slot: usize, different_file: bool) {
        let Some((active, mirror_file)) = self
            .workspace
            .dual_view
            .as_ref()
            .map(|dual| (dual.active, dual.mirror_file))
        else {
            return;
        };
        if different_file {
            self.workspace.mirror_selections[slot] = [None, None];
            if slot != mirror_file {
                return;
            }
            self.reset_file_selection();
            self.workspace.mirror_selections[slot] = [None, None];
            self.switch_view(ViewMode::Data);
            self.workspace.dual_views = [Some(ViewMode::Data); 2];
            self.session.tree_tab_request = Some(slot);
            return;
        }

        let mut selections = self.workspace.mirror_selections[slot].clone();
        for selection in &mut selections {
            if selection.as_ref().is_some_and(|selection| {
                find_entry(&self.session.files[slot].tree, &selection.path).is_none()
            }) {
                *selection = None;
            }
        }
        self.workspace.mirror_selections[slot] = selections.clone();
        if slot != mirror_file {
            return;
        }
        self.workspace.dual_selections = selections.clone();
        if let Some(dual) = self.workspace.dual_view.as_mut() {
            dual.selections = selections.clone();
        }
        let previous_selection = self.session.selection.clone();
        self.session.selection = selections[active].clone();
        if previous_selection != self.session.selection {
            self.refresh_selection();
        }
        let inactive_selection = selections[1 - active].clone();
        let mut inactive = self
            .workspace
            .dual_view
            .as_mut()
            .and_then(|dual| dual.inactive.take());
        if let Some(state) = inactive.as_mut() {
            state.selection = inactive_selection;
            state.swap_with_app(self);
            self.pane.selection_key = None;
            self.clear_selection_details();
            self.clear_selected_dataset_views();
            if let Some(dialog) = self.pane.find_replace_dialog.take() {
                dialog.cancel.store(true, Ordering::Relaxed);
            }
            self.refresh_selected_view();
            state.swap_with_app(self);
        }
        if let Some(dual) = self.workspace.dual_view.as_mut() {
            dual.inactive = inactive;
        }
        self.sync_dual_inactive();
    }

    pub(crate) fn reset_file_selection(&mut self) {
        self.metadata.load_job.reset();
        self.metadata.snapshot = None;
        self.metadata.selection = None;
        self.metadata.selected_attribute = None;
        self.metadata.creating_attribute = false;
        self.metadata.editor_height = 0.0;
        self.metadata.pending_delete = None;
        self.session.selection = None;
        self.pane.selection_key = None;
        self.dataset.details_key = None;
        self.clear_selection_details();
        self.dataset.tree_geolocation_cache.clear();
        self.dataset.tree_label_cache.clear();
        self.pane.label_metadata = DatasetLabelMetadata::default();
        self.pane.axis_names.clear();
        self.pane.coordinate_controls.clear();
        self.clear_selected_dataset_views();
        self.reset_colorbar_ranges();
        self.pane.heatmap.overview_cache = None;
        self.pane.heatmap.overview_job.reset();
        self.pane.heatmap.range_cache = None;
        self.pane.heatmap.tick_view = None;
        self.pane.heatmap.range_job.reset();
        self.pane.volume.draft_slice = None;
        self.pane.volume.applied_slice = None;
        self.pane.geo.map_controls = GeoViewControls::new(
            self.settings.map_show_pics,
            self.settings.map_default_opacity,
        );
        self.pane.geo.globe_controls = GeoViewControls::new(
            self.settings.map_show_pics,
            self.settings.globe_default_opacity,
        );
        self.pane.geo.map_viewport = MapViewport::default();
        self.pane.geo.globe_auto_center_source = None;
        self.pane.geo.globe_auto_center_pending = false;
        self.pane.geo.globe_rotation = None;
        self.pane.heatmap.draft_slice = None;
        self.pane.heatmap.applied_slice = None;
        self.pane.draft_table = None;
        self.pane.applied_table = None;
        self.pane.profile.draft_slice = None;
        self.pane.profile.applied_slice = None;
        if let Some(dual) = self.workspace.dual_view.as_mut() {
            if dual.mode == DualViewMode::Mirror {
                self.workspace.mirror_selections[dual.mirror_file] = [None, None];
            }
            dual.inactive = None;
            dual.selections = [None, None];
        }
    }
}

fn draw_file_picker_refresh_icon(ui: &Ui, palette: &Palette) {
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

fn draw_file_picker_new_folder_icon(ui: &Ui, palette: &Palette) {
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

fn draw_file_picker_delete_icon(ui: &Ui, palette: &Palette, enabled: bool) {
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

fn draw_file_picker_icon(ui: &Ui, position: [f32; 2], is_directory: bool, palette: &Palette) {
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
