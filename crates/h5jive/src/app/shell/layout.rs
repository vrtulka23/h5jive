use super::*;

mod file_loading;
mod file_picker;
mod file_picker_ui;
mod help;

use file_loading::FileLoadFlow;
use file_picker::*;

const DUAL_PANE_ICON_WIDTH: f32 = 26.0;
const FILE_TREE_TAB_LABELS: [&str; 2] = ["File A", "File B"];
const FILE_TREE_TAB_TIP: &str = "Switch between the two loaded file trees.";
const LOADING_BUBBLE_GRACE: Duration = Duration::from_millis(150);

fn resolve_tree_tab(
    mode: Option<DualViewMode>,
    stored: usize,
    requested: Option<usize>,
    mirror_file: usize,
    active_pane: usize,
) -> usize {
    match mode {
        Some(DualViewMode::Mirror) => mirror_file,
        Some(DualViewMode::Split) => requested.unwrap_or(active_pane),
        None => requested.unwrap_or(stored),
    }
    .min(FILE_TREE_TAB_LABELS.len() - 1)
}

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
    Spectrum(usize),
    Rgb(usize),
    TableReads(usize),
    File(usize),
    Map,
    Satellite,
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

fn draw_dual_pane_header(
    ui: &Ui,
    file_label: &str,
    file_name: &str,
    dataset_path: Option<&str>,
    header_color: [f32; 4],
) {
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
        ui.text_wrapped(file_name);
        if let Some(dataset_path) = dataset_path {
            ui.text_wrapped(dataset_path);
        }
    }
}

impl App {
    pub(in crate::app) fn draw(&mut self, ui: &Ui, plot_ui: &PlotUi<'_>, plot_ctx: &PlotContext) {
        let _tooltip_suppression = suppress_tooltips(
            self.session.pending_export.is_some() || self.session.screenshot.is_some(),
        );
        self.poll_cell_edit_job();
        self.poll_bulk_replace_job();
        self.poll_metadata_jobs();
        self.poll_file_open_jobs();
        self.poll_plugin_mutation();
        self.poll_table_reads();
        self.with_inactive_view_state(|app| app.poll_table_reads());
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
                    if self.figure_recipe_export_supported() {
                        let recipe_ready = self.figure_recipe_export_available();
                        if ui.menu_item_enabled_selected_no_shortcut(
                            "Export figure recipe...",
                            false,
                            recipe_ready,
                        ) {
                            self.open_export_recipe_dialog();
                        }
                        let tip = if recipe_ready {
                            "Export the active 2D slice, RGB composite, 1D profile, 3D projection, world map, globe, or value comparison as a versioned DIPL recipe for windowless plotting."
                        } else {
                            "The active figure is still preparing. Wait for it to finish before exporting a recipe."
                        };
                        item_tip_allowing_disabled(ui, tutorial_tips, tip, "");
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
                        let selected_tree_tab = resolve_tree_tab(
                            dual_mode,
                            self.session.tree_tab,
                            requested_tree_pane,
                            mirror_file,
                            active_dual_pane,
                        );
                        let clicked_tree_tab = draw_tab_bar_with_tips(
                            ui,
                            "file_tree_tabs",
                            &FILE_TREE_TAB_LABELS,
                            selected_tree_tab,
                            &self.settings.palette,
                            self.settings.tutorial_tips,
                            &[("", FILE_TREE_TAB_TIP), ("", FILE_TREE_TAB_TIP)],
                        );
                        let tree_tab = clicked_tree_tab.unwrap_or(selected_tree_tab);
                        self.session.tree_tab = tree_tab;
                        self.session.tree_tab_request = None;
                        ui.set_cursor_pos([
                            ui.cursor_pos_x(),
                            ui.cursor_pos_y() + TAB_CONTENT_GAP,
                        ]);
                        let selection = match dual_mode {
                            Some(DualViewMode::Mirror) => {
                                if clicked_tree_tab.is_some() && tree_tab != mirror_file {
                                    mirror_file = tree_tab;
                                    if let Some(selections) = pane_selections.as_mut() {
                                        *selections = prior_mirror_selections[tree_tab].clone();
                                    }
                                    mirror_changed = true;
                                }
                                match pane_selections.as_mut() {
                                    Some(selections) => &mut selections[active_dual_pane],
                                    None => &mut self.session.selection,
                                }
                            }
                            Some(DualViewMode::Split) => {
                                if pane_selections.is_some() {
                                    active_tree_pane = Some(tree_tab);
                                }
                                match pane_selections.as_mut() {
                                    Some(selections) => &mut selections[tree_tab],
                                    None => &mut self.session.selection,
                                }
                            }
                            None => &mut self.session.selection,
                        };
                        let label = FILE_TREE_TAB_LABELS[tree_tab];
                        ui.child_window(format!("file_tree_slot_{tree_tab}"))
                            .size([0.0, 0.0])
                            .build(ui, || {
                                if let Some(file) = self.session.files.get(tree_tab) {
                                    if draw_file_root(
                                        ui,
                                        file,
                                        tree_tab,
                                        selection,
                                        self.settings.tutorial_tips,
                                        &self.settings.palette,
                                    ) {
                                        picker_slot = Some(tree_tab);
                                    }
                                    ui.separator();
                                    for entry in &file.tree.children {
                                        reload_requested |= draw_entry(
                                            ui,
                                            entry,
                                            file,
                                            tree_tab,
                                            false,
                                            selection,
                                            &mut self.dataset.tree_geolocation_cache,
                                            &mut self.dataset.tree_label_cache,
                                            &mut self.session.notices,
                                            self.settings.tree_metadata_tooltips,
                                            self.settings.show_long_name,
                                            &self.settings.dataset_rules,
                                            self.settings.show_dataset_shape,
                                            self.settings.rgb.show_derived_entries,
                                            self.settings.tutorial_tips,
                                            &self.settings.palette,
                                        );
                                    }
                                } else {
                                    if ui.selectable_config(format!("Choose a file for {label}...##empty_file_{tree_tab}")).build() {
                                        picker_slot = Some(tree_tab);
                                    }
                                    item_tip(ui, self.settings.tutorial_tips,
                                        "Choose a file for this tab",
                                        "Loads the chosen file into this tree; the other file tab is unaffected.");
                                }
                            });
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
                let details_available = (panel_bottom - ui.cursor_pos_y()
                    - ui.clone_style().item_spacing()[1]).max(1.0);
                self.draw_details_panel(ui, details_height.min(details_available));
                // Anchor the footer independently of child-window content.
                // Reserve all three control rows; a
                // child must never push the inspection controls offscreen.
                ui.set_cursor_pos([ui.cursor_pos()[0], panel_bottom]);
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
            self.draw_export_recipe_dialog(ui);
            self.draw_global_status_overlays(ui, size);
            self.draw_file_drop_overlay(ui, size);
        }
    }

    fn draw_view_body(&mut self, ui: &Ui, plot_ui: &PlotUi<'_>, plot_ctx: &PlotContext) {
        let single = self.workspace.dual_view.is_none();
        if single {
            self.record_screenshot_pane(ui, 0);
        }
        self.pane.figure_rect = [0.0; 4];
        self.pane.figure_legend_rect = None;
        self.pane.spectrum.canvas = None;
        self.draw_active_view_body(ui, plot_ui, plot_ctx);
        self.draw_spectrum_bubble(ui, plot_ui);
        if single {
            self.record_screenshot_view(0);
        }
    }

    fn draw_active_view_body(&mut self, ui: &Ui, plot_ui: &PlotUi<'_>, plot_ctx: &PlotContext) {
        if self.selected_rgb_composite()
            && matches!(self.pane.view, ViewMode::Spatial3d | ViewMode::Profiles1d)
        {
            empty_state(
                ui,
                &self.settings.palette,
                "RGB composites are display-only images; use the 2D slice, World map, or Globe view.",
            );
            return;
        }
        if self.pane.view == ViewMode::Spatial3d {
            self.draw_volume_view(ui, plot_ui);
            return;
        }
        if self.pane.view == ViewMode::Profiles1d {
            if self.pane.plot.active() {
                self.draw_xy_plot_view(ui, plot_ui, plot_ctx);
            } else {
                if ui.button("Data and axes...") {
                    self.pane.plot.xy_lines = true;
                    self.pane.plot.applied = None;
                }
                self.draw_profile_view(ui);
            }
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
        self.record_screenshot_pane(ui, pane);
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
        draw_dual_pane_header(ui, file_label, &file_name, dataset_path, header_color);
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
            self.record_screenshot_view(pane);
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
            self.record_screenshot_view(pane);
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
        let active = self
            .workspace
            .dual_view
            .as_ref()
            .map_or(0, |dual| dual.active);
        if self.pane.spectrum.job.is_busy() {
            bubbles.push(LoadingBubble {
                id: format!("spectrum-{active}"),
                label: "Reading native spectrum".into(),
                cancel: Some(LoadingCancel::Spectrum(active)),
            });
        }
        if self.pane.spectrum.export_job.is_busy() {
            bubbles.push(LoadingBubble {
                id: format!("spectrum-export-{active}"),
                label: "Saving spectrum CSV".into(),
                cancel: None,
            });
        }
        if self
            .workspace
            .dual_view
            .as_ref()
            .and_then(|d| d.inactive.as_ref())
            .is_some_and(PaneViewState::spectrum_busy)
        {
            bubbles.push(LoadingBubble {
                id: format!("spectrum-{}", 1 - active),
                label: "Reading other pane's native spectrum".into(),
                cancel: Some(LoadingCancel::Spectrum(1 - active)),
            });
        }
        if self
            .workspace
            .dual_view
            .as_ref()
            .and_then(|d| d.inactive.as_ref())
            .is_some_and(PaneViewState::spectrum_export_busy)
        {
            bubbles.push(LoadingBubble {
                id: format!("spectrum-export-{}", 1 - active),
                label: "Saving other pane's spectrum CSV".into(),
                cancel: None,
            });
        }
        if self.pane.table_reads.is_busy() {
            bubbles.push(LoadingBubble {
                id: format!("table-reads-{active}"),
                label: "Loading table values and coordinate labels".into(),
                cancel: Some(LoadingCancel::TableReads(active)),
            });
        }
        if self
            .workspace
            .dual_view
            .as_ref()
            .and_then(|dual| dual.inactive.as_ref())
            .is_some_and(PaneViewState::table_reads_busy)
        {
            let other = 1 - active;
            bubbles.push(LoadingBubble {
                id: format!("table-reads-{other}"),
                label: "Loading other pane's table values and coordinate labels".into(),
                cancel: Some(LoadingCancel::TableReads(other)),
            });
        }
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
        if self.pane.geo.satellite_animation.job.is_busy()
            || self.pane.geo.satellite_animation.inspection_job.is_busy()
        {
            bubbles.push(LoadingBubble {
                id: "satellite-animation".to_owned(),
                label: if self.pane.geo.satellite_animation.inspection_job.is_busy() {
                    "Reading exact satellite observation".to_owned()
                } else {
                    "Loading satellite swath animation".to_owned()
                },
                cancel: Some(LoadingCancel::Satellite),
            });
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
        if self.pane.rgb.job.is_busy() {
            bubbles.push(LoadingBubble {
                id: format!("rgb-{active}"),
                label: "Loading virtual RGB view".into(),
                cancel: Some(LoadingCancel::Rgb(active)),
            });
        }
        if self
            .workspace
            .dual_view
            .as_ref()
            .and_then(|dual| dual.inactive.as_ref())
            .is_some_and(PaneViewState::rgb_busy)
        {
            bubbles.push(LoadingBubble {
                id: format!("rgb-{}", 1 - active),
                label: "Loading other pane's virtual RGB view".into(),
                cancel: Some(LoadingCancel::Rgb(1 - active)),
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
        if self.pane.plot.job.is_busy() {
            bubbles.push(LoadingBubble {
                id: "xy-plot".to_owned(),
                label: "Preparing plot observations".to_owned(),
                cancel: Some(LoadingCancel::Profile),
            });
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
            LoadingCancel::Spectrum(pane) => {
                let active = self.workspace.dual_view.as_ref().map_or(0, |d| d.active);
                if *pane == active {
                    self.pane.spectrum.job.cancel();
                } else {
                    self.with_inactive_view_state(|app| {
                        app.pane.spectrum.job.cancel();
                    });
                }
            }
            LoadingCancel::Rgb(pane) => {
                let active = self
                    .workspace
                    .dual_view
                    .as_ref()
                    .map_or(0, |dual| dual.active);
                if *pane == active {
                    self.pane.rgb.job.cancel();
                } else {
                    self.with_inactive_view_state(|app| {
                        app.pane.rgb.job.cancel();
                    });
                }
            }
            LoadingCancel::TableReads(pane) => {
                let active = self
                    .workspace
                    .dual_view
                    .as_ref()
                    .map_or(0, |dual| dual.active);
                if *pane == active {
                    self.pane.table_reads.cancel();
                } else {
                    self.with_inactive_view_state(|app| app.pane.table_reads.cancel());
                }
            }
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
            LoadingCancel::Satellite => {
                self.pane.geo.satellite_animation.job.cancel();
                self.pane.geo.satellite_animation.inspection_job.cancel();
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
                self.pane.plot.job.cancel();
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
        let job = self.pane.geo.map_job.key()?;
        let working = &job.key;
        let cache = if job.overview {
            &self.pane.geo.map_overview_cache
        } else {
            &self.pane.geo.map_cache
        };
        let Some((previous, Ok(_))) = cache.as_ref().filter(|(key, _)| {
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
                if let Some(preference) = self.workspace.plugins.take_color_range_preference() {
                    self.apply_colorbar_preference(preference);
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
    pub(in crate::app) fn draw_view_selector(&mut self, ui: &Ui) {
        self.refresh_color_source();
        let origin = ui.cursor_screen_pos();
        let available = ui.content_region_avail()[0];
        let gap = self.settings.view_button_gap;
        let height = self.settings.view_button_height;
        let _spacing = ui.push_style_var(StyleVar::ItemSpacing([gap, gap]));
        self.draw_view_layout_control(ui);
        let layout_bottom = ui.item_rect_max();
        screenshots::record_region(
            "inspection_layout",
            [origin[0], origin[1], layout_bottom[0], layout_bottom[1]],
        );
        let view_origin = ui.cursor_screen_pos();
        let dataset_kind = self.session.selection.as_ref().and_then(|selection| {
            let file = self.session.files.get(selection.file)?;
            match &find_entry(&file.tree, &selection.path)?.kind {
                Kind::Dataset { shape, numeric } => Some((
                    shape.len(),
                    *numeric && (1..=4).contains(&shape.len()) && !shape.contains(&0),
                )),
                _ => None,
            }
        });
        let geo = self.selected_geo_source().is_some();
        let rgb_only = self.source_is_rgb_only();
        let count = ViewMode::NAVIGATION
            .iter()
            .map(|(_, modes)| modes.len())
            .sum::<usize>();
        let inner_gap = CONTROL_INLINE_GAP;
        let inner_gaps = (count - ViewMode::NAVIGATION.len()) as f32 * inner_gap;
        let group_gap = gap.min(
            ((available - count as f32 * 20.0 - inner_gaps)
                / (ViewMode::NAVIGATION.len() - 1) as f32)
                .max(0.0),
        );
        let width =
            ((available - inner_gaps - group_gap * (ViewMode::NAVIGATION.len() - 1) as f32)
                / count as f32)
                .max(1.0);
        let mut first = true;
        for (group_index, (group, destinations)) in ViewMode::NAVIGATION.into_iter().enumerate() {
            for (index, &(mode, label)) in destinations.iter().enumerate() {
                if !first {
                    ui.same_line_with_spacing(0.0, if index == 0 { group_gap } else { inner_gap });
                }
                first = false;
                if group_index > 0 && index == 0 {
                    let start = ui.cursor_screen_pos();
                    let x = start[0] - group_gap * 0.5;
                    ui.get_window_draw_list()
                        .add_line(
                            [x, start[1] + height * 0.2],
                            [x, start[1] + height * 0.8],
                            self.settings.palette.border,
                        )
                        .build();
                }
                let enabled = mode.available_for(
                    self.session.selection.is_some(),
                    dataset_kind.is_some(),
                    dataset_kind.is_some_and(|(_, array)| array),
                    geo,
                    rgb_only,
                ) && (mode != ViewMode::Slice2d
                    || dataset_kind.is_some_and(|(rank, _)| rank >= 2));
                let disabled = (!enabled).then(|| ui.begin_disabled());
                let clicked =
                    ui.invisible_button(format!("##view_{}", mode.key()), [width, height]);
                draw_view_icon(
                    ui,
                    mode,
                    ui.item_rect_min(),
                    ui.item_rect_max(),
                    self.pane.view == mode && enabled,
                    ui.is_item_hovered() && enabled,
                    &self.settings.palette,
                );
                drop(disabled);
                let min = ui.item_rect_min();
                let max = ui.item_rect_max();
                if !enabled {
                    draw_unavailable_control(ui, min, max, &self.settings);
                }
                screenshots::record_region(
                    &format!("inspection_{}", mode.key()),
                    [min[0], min[1], max[0], max[1]],
                );
                if clicked && enabled {
                    self.switch_view(mode);
                }
                let tip = if enabled {
                    format!("View: {group} {label}: {}", mode.description())
                } else if matches!(mode, ViewMode::WorldMap | ViewMode::Globe) {
                    format!("View: {group} {label}: select a numeric dataset with supported georeferencing (coordinates and CRS where required).")
                } else if rgb_only && matches!(mode, ViewMode::Profiles1d | ViewMode::Spatial3d) {
                    format!("View: {group} {label}: this RGB-only source has no scalar profile or volume. Use Plane, Map, or Globe where available.")
                } else if mode == ViewMode::Slice2d {
                    format!("View: {group} {label}: select a nonempty numeric array with two to four dimensions.")
                } else if dataset_kind.is_some() && mode.requires_array_dataset() {
                    format!("View: {group} {label}: select a nonempty numeric array with one to four dimensions.")
                } else {
                    format!("View: {group} {label}: select a dataset from the tree.")
                };
                item_tip_allowing_disabled(ui, self.settings.tutorial_tips, &tip,
                    "Open this inspection destination. Unavailable destinations remain visible; the tooltip explains what they require.");
            }
        }
        let view_bottom = ui.item_rect_max();
        screenshots::record_region(
            "inspection_views",
            [
                view_origin[0],
                view_origin[1],
                view_bottom[0],
                view_bottom[1],
            ],
        );
        self.draw_mapping_icons(ui, PLOT_BUTTON_HEIGHT, inner_gap);
        let bottom = ui.item_rect_max();
        screenshots::record_region(
            "inspection_controls",
            [origin[0], origin[1], bottom[0], bottom[1]],
        );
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
        let height = PLOT_BUTTON_HEIGHT;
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

        for index in 0..LABELS.len() {
            let selected = index == current;
            let icon_hovered = hovered_segment == Some(index);
            let icon_enabled = index == 0 || wide_enough;
            let center_x = min[0] + segment_width * (index as f32 + 0.5);
            let icon_left = center_x - 7.0;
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
        }

        drop(draw);
        if !wide_enough {
            for index in 1..LABELS.len() {
                draw_unavailable_control(
                    ui,
                    segment_min(index),
                    segment_max(index),
                    &self.settings,
                );
            }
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
                    Some(0) => "Layout: switch to a single pane",
                    Some(1) => "Layout: mirrored side-by-side panes",
                    Some(2) => "Layout: independent File A and File B panes",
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
    pub(in crate::app) fn set_dual_view(&mut self, enabled: bool) {
        self.set_view_layout(enabled.then_some(DualViewMode::Split));
    }

    pub(in crate::app) fn set_view_layout(&mut self, layout: Option<DualViewMode>) {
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

    pub(in crate::app) fn draw_view_placeholder(&self, ui: &Ui) {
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

pub(in crate::app) fn is_supported_input_file(path: &std::path::Path) -> bool {
    matches!(
        path.extension()
            .and_then(|extension| extension.to_str())
            .map(str::to_ascii_lowercase)
            .as_deref(),
        Some(
            "nc" | "nc3"
                | "nc4"
                | "cdf"
                | "netcdf"
                | "h5"
                | "hdf5"
                | "hdf"
                | "he5"
                | "diph5"
                | "zip"
                | "hdr"
                | "bsq"
                | "bil"
                | "bip"
                | "dat"
                | "img"
                | "raw"
                | "bin"
                | "tif"
                | "tiff"
        )
    )
}

#[cfg(test)]
mod file_picker_tests {
    use super::{
        create_file_picker_folder, delete_file_picker_selection, file_picker_directory,
        is_supported_input_file, make_file_picker_state, FilePickerTarget,
    };
    use h5jive_data::TempWorkspace;
    use std::path::Path;

    #[test]
    fn picker_accepts_supported_data_extensions_case_insensitively() {
        for name in [
            "data.nc",
            "data.NC4",
            "data.cdf",
            "data.h5",
            "data.HDF5",
            "data.he5",
            "data.diph5",
            "enmap.zip",
            "scene.hdr",
            "scene.BSQ",
            "scene.bil",
            "scene.bip",
            "scene.dat",
            "scene.img",
            "scene.raw",
            "scene.bin",
            "scene.tif",
            "scene.TIFF",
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
        let workspace = TempWorkspace::new("picker-target-test").unwrap();
        let folder = workspace.path().to_owned();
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
        let workspace = TempWorkspace::new("picker-test").unwrap();
        let root = workspace.path();
        assert!(create_file_picker_folder(root, "../bad").is_err());
        let created = create_file_picker_folder(root, " New folder ").unwrap();
        assert_eq!(created.file_name().unwrap(), "New folder");
        assert!(created.is_dir());
        assert!(create_file_picker_folder(&root, "New folder").is_err());
        let picker = make_file_picker_state(
            FilePickerTarget::SubsetOutput,
            root.to_path_buf(),
            String::new(),
            false,
        );
        assert!(picker
            .entries
            .iter()
            .any(|entry| entry.path == created && entry.is_directory));
    }

    #[test]
    fn shared_picker_hides_dot_prefixed_entries_by_default() {
        let workspace = TempWorkspace::new("picker-hidden-test").unwrap();
        let root = workspace.path();
        let visible_file = root.join("visible.nc");
        let hidden_file = root.join(".hidden.nc");
        let hidden_directory = root.join(".hidden-directory");
        std::fs::write(&visible_file, b"visible").unwrap();
        std::fs::write(&hidden_file, b"hidden").unwrap();
        std::fs::create_dir(&hidden_directory).unwrap();

        let picker = make_file_picker_state(
            FilePickerTarget::SubsetOutput,
            root.to_path_buf(),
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
            root.to_path_buf(),
            String::new(),
            true,
        );
        assert!(picker.entries.iter().any(|entry| entry.path == hidden_file));
        assert!(picker
            .entries
            .iter()
            .any(|entry| entry.path == hidden_directory));
    }

    #[test]
    fn file_picker_prefers_home_when_current_path_has_no_directory() {
        let workspace = TempWorkspace::new("picker-home-test").unwrap();
        let root = workspace.path();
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
    }

    #[test]
    fn relative_picker_paths_fall_back_to_home_instead_of_the_working_directory() {
        let workspace = TempWorkspace::new("picker-relative-home-test").unwrap();
        let root = workspace.path();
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
    }

    #[cfg(unix)]
    #[test]
    fn filesystem_root_is_not_used_as_a_picker_default() {
        let workspace = TempWorkspace::new("picker-root-test").unwrap();
        let home = workspace.path().to_owned();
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
        let workspace = TempWorkspace::new("picker-parent-test").unwrap();
        let root = workspace.path();
        let parent = root.join("data");
        let home = root.join("home");
        std::fs::create_dir_all(&parent).unwrap();
        std::fs::create_dir_all(&home).unwrap();

        let directory = file_picker_directory(
            &parent.join("missing.nc"),
            Some(home),
            Some(root.to_path_buf()),
        );

        assert_eq!(directory, parent);
    }

    #[test]
    fn selected_file_requires_confirmation_and_cannot_be_open_in_h5jive() {
        let workspace = TempWorkspace::new("picker-delete-test").unwrap();
        let root = workspace.path();
        let file = root.join("sample.nc");
        std::fs::write(&file, b"temporary test file").unwrap();
        let mut picker = make_file_picker_state(
            FilePickerTarget::SubsetOutput,
            root.to_path_buf(),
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
    }
}

#[cfg(test)]
mod dual_view_tests {
    use super::*;
    use h5jive_data::TempWorkspace;
    use std::path::Path;

    fn test_app(selection: Option<Selection>) -> App {
        test_app_with_file_count(selection, 2)
    }

    #[test]
    fn table_read_loading_and_cancellation_follow_each_dual_pane() {
        let selection = Selection {
            file: 0,
            path: "/observations/time_curve_1d".into(),
        };
        let mut app = test_app(Some(selection));
        app.set_dual_view(true);
        app.sync_dual_inactive();
        let active = app.workspace.dual_view.as_ref().unwrap().active;
        let gate = Arc::new(std::sync::Barrier::new(3));
        let key = RegionKey {
            version: app.dataset_version(0),
            file: 0,
            path: "/observations/time_curve_1d".into(),
            start: vec![0],
            count: vec![1],
        };
        app.start_blocked_table_read_for_test(key.clone(), Arc::clone(&gate));
        app.with_inactive_view_state(|app| {
            app.start_blocked_table_read_for_test(key, Arc::clone(&gate));
        });
        let bubbles = app.loading_bubbles();
        for pane in 0..2 {
            assert!(bubbles
                .iter()
                .any(|bubble| bubble.cancel == Some(LoadingCancel::TableReads(pane))));
        }
        app.cancel_loading(&LoadingCancel::TableReads(1 - active));
        assert!(app.pane.table_reads.is_busy());
        app.with_inactive_view_state(|app| {
            assert!(!app.pane.table_reads.is_busy());
            assert_eq!(app.pane.region_cache.len(), 1);
        });
        app.cancel_loading(&LoadingCancel::TableReads(active));
        assert!(!app.pane.table_reads.is_busy());
        assert_eq!(app.pane.region_cache.len(), 1);
        gate.wait();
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
    fn dual_pane_header_restores_table_cell_padding_for_the_view_body() {
        use dear_app::imgui::{Condition, Context};

        let settings = Settings::load().unwrap();
        let mut context = Context::create();
        context.set_ini_filename(None::<String>).unwrap();
        context.io_mut().set_display_size([800.0, 500.0]);
        context.io_mut().set_delta_time(1.0 / 60.0);
        context
            .font_atlas()
            .try_claim_legacy_renderer()
            .unwrap()
            .build();
        let frame = context.begin_frame();
        let ui = frame.ui();
        let _style = apply_gui_style(&ui, &settings);
        ui.window("Dual pane header padding")
            .position([0.0, 0.0], Condition::Always)
            .size([600.0, 300.0], Condition::Always)
            .build(|| {
                assert_eq!(ui.clone_style().cell_padding(), TABLE_CELL_PADDING);
                draw_dual_pane_header(
                    &ui,
                    "A",
                    "space_demo.hdf5",
                    Some("/observations/swath_2d"),
                    settings.palette.accent,
                );
                assert_eq!(ui.clone_style().cell_padding(), TABLE_CELL_PADDING);
            });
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

    fn mutation_fixture() -> (App, TempWorkspace) {
        let workspace = TempWorkspace::new("mutation-test").unwrap();
        let directory = workspace.path();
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
        (app, workspace)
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
        let (mut app, workspace) = mutation_fixture();
        let directory = workspace.path();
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
    }

    #[test]
    fn removed_objects_do_not_return_from_pane_selection_history() {
        let (mut app, _workspace) = mutation_fixture();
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
    }

    #[test]
    fn failed_operations_reopen_and_invalidate_partially_modified_files() {
        let (mut app, _workspace) = mutation_fixture();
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
    }

    #[test]
    fn mutation_admission_rejects_duplicate_slots_and_pending_edits() {
        let (mut app, _workspace) = mutation_fixture();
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
    }

    #[test]
    fn mutation_reopen_failure_is_reported_without_claiming_a_new_revision() {
        let (mut app, workspace) = mutation_fixture();
        let directory = workspace.path();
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
        let workspace = TempWorkspace::new("cancelled-load-test").unwrap();
        let pending = workspace.path().join("cancelled-load.h5");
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
        let workspace = TempWorkspace::new("delayed-load-test").unwrap();
        let pending = workspace.path().join("delayed-load.h5");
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

    fn poll_quartiles_until_ready(app: &mut App, selection: &Selection) -> (f64, f64) {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(range) = app.poll_statistics_quartiles(selection) {
                return range;
            }
            assert!(Instant::now() < deadline, "statistics worker timed out");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn quartile_range_reuses_the_shared_statistics_cache() {
        let selection = Selection {
            file: 0,
            path: "/observations/swath_2d".into(),
        };
        let mut app = test_app(Some(selection.clone()));
        app.refresh_selected_view();
        let key = (selection.clone(), app.dataset_version(selection.file));
        let deadline = Instant::now() + Duration::from_secs(10);
        while app.dataset.statistics_cache.get(&key).is_none()
            || app.dataset.statistics_job.is_busy()
        {
            app.poll_statistics(&selection);
            assert!(Instant::now() < deadline, "statistics worker timed out");
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(app.dataset.statistics_cache.get(&key).unwrap().is_ok());
        let cached_before = app.dataset.statistics_cache.len();
        assert!(!app.dataset.statistics_job.is_busy());

        let quartiles = app
            .poll_statistics_quartiles(&selection)
            .expect("statistics tab result should provide quartiles");
        assert!(quartiles.1 > quartiles.0);
        let quantiles = app.poll_statistics_quantile_ranges(&selection);
        assert_eq!(quantiles.quartiles, Some(quartiles));
        let percentiles = quantiles
            .percentiles
            .expect("statistics tab result should provide 2%-98% percentiles");
        assert!(percentiles.1 > percentiles.0);
        assert_eq!(app.dataset.statistics_cache.len(), cached_before);
        assert!(!app.dataset.statistics_job.is_busy());
        assert_eq!(app.poll_statistics_quartiles(&selection), Some(quartiles));
        assert_eq!(app.poll_statistics_quantile_ranges(&selection), quantiles);
        assert_eq!(app.dataset.statistics_cache.len(), cached_before);
    }

    #[test]
    fn quartile_cache_isolates_dual_selections_and_invalidates() {
        let selection_a = Selection {
            file: 0,
            path: "/observations/swath_2d".into(),
        };
        let selection_b = Selection {
            file: 1,
            path: "/observations/time_curve_1d".into(),
        };
        let mut app = test_app(Some(selection_a.clone()));
        app.set_dual_view(true);
        app.sync_dual_inactive();

        let quartiles_a = poll_quartiles_until_ready(&mut app, &selection_a);
        let quartiles_b = poll_quartiles_until_ready(&mut app, &selection_b);
        assert_eq!(app.dataset.statistics_cache.len(), 2);
        let key_a = (selection_a.clone(), app.dataset_version(0));
        let key_b = (selection_b.clone(), app.dataset_version(1));
        let stats_a = app
            .dataset
            .statistics_cache
            .get(&key_a)
            .unwrap()
            .as_ref()
            .unwrap();
        assert_eq!(stats_a.statistics.first_quartile, Some(quartiles_a.0));
        assert_eq!(stats_a.statistics.third_quartile, Some(quartiles_a.1));
        let stats_b = app
            .dataset
            .statistics_cache
            .get(&key_b)
            .unwrap()
            .as_ref()
            .unwrap();
        assert_eq!(stats_b.statistics.first_quartile, Some(quartiles_b.0));
        assert_eq!(stats_b.statistics.third_quartile, Some(quartiles_b.1));
        let percentiles_a = (
            stats_a.statistics.lower_2_percentile.unwrap(),
            stats_a.statistics.upper_98_percentile.unwrap(),
        );
        let percentiles_b = (
            stats_b.statistics.lower_2_percentile.unwrap(),
            stats_b.statistics.upper_98_percentile.unwrap(),
        );
        let quantiles_a = app.poll_statistics_quantile_ranges(&selection_a);
        let quantiles_b = app.poll_statistics_quantile_ranges(&selection_b);
        assert_eq!(quantiles_a.quartiles, Some(quartiles_a));
        assert_eq!(quantiles_b.quartiles, Some(quartiles_b));
        assert_eq!(quantiles_a.percentiles, Some(percentiles_a));
        assert_eq!(quantiles_b.percentiles, Some(percentiles_b));
        assert_eq!(
            app.poll_statistics_quartiles(&selection_a),
            Some(quartiles_a)
        );
        assert_eq!(
            app.poll_statistics_quartiles(&selection_b),
            Some(quartiles_b)
        );
        assert!(!app.dataset.statistics_job.is_busy());

        app.session.selection = Some(selection_b.clone());
        app.refresh_selection();
        assert!(app.dataset.statistics_cache.is_empty());

        let _ = poll_quartiles_until_ready(&mut app, &selection_b);
        assert!(!app.dataset.statistics_cache.is_empty());
        app.pane.value_visibility.encoding = match app.pane.value_visibility.encoding {
            h5jive_data::ValueEncoding::Stored => h5jive_data::ValueEncoding::Physical,
            h5jive_data::ValueEncoding::Physical => h5jive_data::ValueEncoding::Stored,
        };
        app.invalidate_value_encoding_caches();
        assert!(app.dataset.statistics_cache.is_empty());
        assert!(!app.dataset.statistics_job.is_busy());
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
    fn file_tree_tab_starts_on_the_selected_file() {
        let file_b = Selection {
            file: 1,
            path: "/observations/time_curve_1d".into(),
        };
        let app = test_app(Some(file_b));
        assert_eq!(app.session.tree_tab, 1);
        let app = test_app(None);
        assert_eq!(app.session.tree_tab, 0);
    }

    #[test]
    fn file_tree_tab_follows_layout_and_requests() {
        assert_eq!(resolve_tree_tab(None, 0, None, 0, 0), 0);
        assert_eq!(resolve_tree_tab(None, 0, Some(1), 0, 0), 1);
        assert_eq!(resolve_tree_tab(None, 1, None, 0, 0), 1);
        assert_eq!(
            resolve_tree_tab(Some(DualViewMode::Split), 0, None, 0, 1),
            1
        );
        assert_eq!(
            resolve_tree_tab(Some(DualViewMode::Split), 1, Some(0), 0, 1),
            0
        );
        assert_eq!(
            resolve_tree_tab(Some(DualViewMode::Mirror), 0, None, 1, 1),
            1
        );
        assert_eq!(resolve_tree_tab(None, 7, None, 0, 0), 1);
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
    pub(in crate::app) fn open_dropped_file(&mut self, slot: usize, path: PathBuf) {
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

    pub(in crate::app) fn load_file_pair(&mut self, a: PathBuf, b: PathBuf) {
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

    pub(in crate::app) fn load_example_a_only(&mut self, path: PathBuf) {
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
        FileLoadFlow::start_load(self, slot);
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
        FileLoadFlow::finish(self, slot, path, file, different_file);
    }

    pub(crate) fn reset_file_selection(&mut self) {
        FileLoadFlow::reset_selection(self);
    }
}
