use super::super::*;

impl App {
    pub(super) fn current_help_topic(&self) -> (&'static str, &'static str) {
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
                    "Plot",
                    "Plot lines, exact histograms, or X/Y scatter.",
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
                    "Table",
                    "Inspect and edit the selected file entry.",
                ),
                ViewMode::Metadata => (
                    "Metadata",
                    "Inspect and edit attributes for the selected file, group, or dataset.",
                ),
            },
        }
    }

    pub(super) fn open_section_help(&mut self) {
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

    pub(super) fn draw_help_popup<F>(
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
            let origin = ui.window_pos();
            let size = ui.window_size();
            screenshots::record_region(
                "help_popup",
                [
                    origin[0],
                    origin[1],
                    origin[0] + size[0],
                    origin[1] + size[1],
                ],
            );
            help_title(ui, &palette, title);
            ui.separator();
            let _padding = dialog_padding(ui);
            ui.child_window(content_id)
                .size([0.0, 0.0])
                .child_flags(ChildFlags::ALWAYS_USE_WINDOW_PADDING)
                .build(ui, || content(ui, &palette));
        };
    }

    pub(super) fn draw_help_dialogs(&mut self, ui: &Ui) {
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

    pub(super) fn draw_dataset_registration_help(&mut self, ui: &Ui) {
        const POPUP: &str = "Help###dataset_registration_help";
        const SOURCE_EXAMPLE: &str = r#"dataset_sources[my_data] : dataset_source
  name = "My data"
  root = "/data/my_data"
  format link = {?dataset_formats[era5_single_levels]}
  tags = ["local", "example"]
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

    pub(super) fn draw_dip_override_help(&mut self, ui: &Ui) {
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

    pub(super) fn draw_appearance_help(&mut self, ui: &Ui) {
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

    pub(super) fn draw_about_dialog(&mut self, ui: &Ui) {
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
                "Select a group or dataset in the file tree. Numeric HDF5 and NetCDF-4 cells can be edited directly: click a cell, type a value, and press Enter to stage it. Standalone ENVI, GeoTIFF, classic NetCDF, and EnMAP inputs are read-only. Type Fill (or fill) to use the dataset's _FillValue, or NaN, +Inf, or -Inf for floating-point datasets. Use Apply or Discard in the bar between the table and slice controls; staged edits stay attached to their dataset coordinates while you change slices.",
            );
            help_heading(ui, palette, "Views and statistics");
            help_paragraph(
                ui,
                palette,
                "The File tab summarizes the opened container, including its name, directory, format, and on-disk size. Three compact rows organize the controls: Layout (Single/Mirror/Dual), View (Table/Metadata, Plot, Plane/Map, Space/Globe), then Mapping (Line/Histogram/Scatter for Plot; Scalar and applicable RGB presets for image views). Preset buttons show initials; hover for names, source bands and explanations. Click True Color or another preset directly. Unsupported views stay disabled. Mapping choices depend on the dataset and view; viewer.layout.show_unavailable_mappings keeps unavailable mappings visible too. All three rows retain their height when switching panes. Metadata and Table have no local presentation options. Statistics exclude fill and nonfinite values; large-dataset quartiles and outlier counts may use a bounded sample and are marked approximate. The Statistics tab also reports HDF5 storage layouts and filter pipelines. The Distribution tab reuses the same one-pass analysis, so its histogram and box plot are ready as soon as statistics finish; large-dataset histograms are estimated from the same sample. HDF5 compression and checksums are configured per dataset, usually per chunk, rather than for the whole file.",
            );
        }
        ViewMode::Slice2d => {
            help_heading(ui, palette, "Cube color presentations");
            help_paragraph(ui, palette, "For any numeric [band, row, column] cube whose leading coordinate is a wavelength axis, opening a file discovers RGB presets. Keep the cube selected and click Scalar, True Color or another preset in the bottom Mapping row. Named RGB presets are matched against the leading wavelength coordinate independently of product or file format, so EnMAP, AVUELO, and other spectral cubes use the same rules. Cubes with compatible spatial grids are grouped, so channels can come from sibling cubes such as VNIR and SWIR; multi-cube product entries appear in one root Derived group at /@h5jive/views. Each matching preset offers a display-only RGB composite. RGB entries are hidden in the tree by default; viewer.rgb.show_derived_entries restores legacy tree access. Metadata, Table, 1D, and Space inspect the source cube regardless of its RGB display choice. RGB views read bounded physical regions, including ENVI/EnMAP per-band gain and offset calibration. Automatic stretch uses a fixed 0-1 physical range when the source declares surface reflectance and a per-channel 2%-98% percentile range otherwise for an interpretable non-reflectance quicklook; shared percentile uses one range across all channels without independent channel gain changes, per-channel percentile maximizes contrast but can shift calibrated radiance balance, and fixed uses configured bounds. Values are then transferred with exact IEC 61966-2-1 sRGB (default), linear passthrough for display-encoded RGB, or a configurable gamma. EnMAP L1C is at-sensor radiance, so automatic per-channel-percentile plus sRGB is a display transform, not atmospheric correction. Missing or nonfinite channel values mask the whole pixel. In 2D RGB images these pixels are transparent by default; viewer.rgb.show_missing shows them in the data fill color. Source fill remains Fill in derived data; genuine nonfinite channel values retain their own classes. Percentile stretch limits are estimated once from a bounded whole-dataset overview (viewer.rgb.stretch_sample_values, default 65,536 pixels) and reused across zoom levels and 2D, map, globe, and 3D RGB views, so colors stay stable while navigating; the source arrays are unchanged. RGB color is available in 2D Plane/Map and 3D Globe. Explicit RGB-only legacy entries have no scalar profile or Space volume and switch to Plane when selected from those modes. Derived values are read-only, exist only for the session, and are never written to the file; closing the source removes them. An explicit figure export creates an output image. ENVI and GeoTIFF three-band cubes without a matching preset fall back to bands 0, 1, and 2 for generic RGB.");
            help_paragraph(ui, palette, "Defaults are in product-level viewer.rgb: enabled, default_color (scalar), default_preset (True Color), show_derived_entries (false), wavelength_tolerance, stretch (auto), lower_percentile (2%), upper_percentile (98%), stretch_sample_values (65,536), fixed_lower (0.0), fixed_upper (1.0), transfer (srgb), gamma (2.2, used only for transfer = gamma), and show_missing. RGB combinations are configured in the viewer.rgb.presets map with label, enabled, red_wavelength, green_wavelength, and blue_wavelength. The bundled presets are True Color (665/560/490 nm), False Color Vegetation (842/665/560 nm), Agriculture (842/560/490 nm), SWIR Geology (2200/1650/1200 nm), and Moisture False Color (1600/842/665 nm); add more in settings/user/overrides.dip without rebuilding. Wavelengths use nm. 2D RGB uses the same Adaptive/Fixed resolution control and top-right resolution bubble as scalar slices, with the viewer.views.slice_2d preview budget; map and globe RGB use their normal point budgets. Unsupported layouts include band-varying coordinates, mismatched spatial grids between cubes, neighborhood filters, and expression evaluation. See the central methodology reference in the project guide.");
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
                "The first color-range button shows the preferred Full, 2%-98%, or Q1-Q3 range and applies it when clicked. Hover over it to choose another preferred range from a popup; choosing an option applies it immediately and saves the preference. Full uses the data-derived range; 2%-98% and Q1-Q3 reuse the whole-dataset statistics calculation from the Statistics and Distribution tabs; Custom opens the exact Vmin/Vmax editor. Dragging the upper or lower handle also sets a custom range: the colormap stretches between the handles so features inside the range gain contrast, and values outside clamp to the endpoint colors. Switching Linear/Log resets the active range to Full while keeping the saved preference. Set viewer.views.slice_2d.colorbar_range_drag to false to disable dragging.",
            );
        }
        ViewMode::Profiles1d => {
            help_heading(ui, palette, "Mappings, data and axes");
            help_paragraph(ui, palette, "Choose Line, Histogram or Scatter in the Mapping row. Line starts with dimension profiles; Data and axes... opens explicit XY selection, and Dimension profiles returns. Select Y, one dimension with pins or All values, then X as an index, a numeric dimension coordinate, or another dataset. Dataset pairing uses matching selected indexes; Verify shared coordinates requires supported matching coordinate metadata and values. Apply changes with Update; Fit axes restores fitted bounds.");
            help_heading(ui, palette, "Sampling and distributions");
            help_paragraph(ui, palette, "Explicit lines and scatter retain a bounded, deterministic sample of jointly valid X/Y pairs. Missing values break lines; hover reports source coordinates. Histograms scan all selected values and count exact equal-width bins; choose Count, Probability or Density, a fixed range and bin count. Both axes have independent log scales. Histograms can be horizontal; styles and exact limits are editable. Export an image or a plot_1d DIPL recipe for the applied mapping. See the central methodology reference for normalization, sampling and limitations.");
            help_heading(ui, palette, "Dimension profiles: loading");
            help_paragraph(
                ui,
                palette,
                "Choose the profile dimension and pin the remaining dimensions to select one line through the dataset. Profiles show valid finite values independently of other views' value filters; Log uses positive values. Long profiles first show a sampled Overview, followed by an extrema-preserving Envelope or native Settled samples.",
            );
            help_heading(ui, palette, "Dimension profiles: navigation");
            help_paragraph(ui, palette, "Scroll over the graph to zoom at the pointer. Drag with the left mouse button to pan; drag with the right button to select a zoom rectangle. Both axes stay inside the full domain. Zoom reset restores the whole graph. After navigation stops, the visible source window reloads with finer detail; zoom does not change statistics or stored data.");
        }
        ViewMode::Spatial3d => {
            help_heading(ui, palette, "Volume and navigation");
            help_paragraph(
                ui,
                palette,
                "For scalar volumes, choose the displayed dimensions and pin any remaining dimensions to select a volume. Use the projection, rotation, zoom, opacity, and range controls to focus it; large volumes use a bounded preview before higher detail is available. Scalar colors use the active data colormap, visibility filters, and depth dimming.",
            );
            help_heading(ui, palette, "Color range");
            help_paragraph(
                ui,
                palette,
                "The first color-range button shows the preferred Full, 2%-98%, or Q1-Q3 range and applies it when clicked. Hover over it to choose another preferred range from a popup; choosing an option applies it immediately and saves the preference. Full uses the data-derived range; 2%-98% and Q1-Q3 reuse the whole-dataset statistics calculation from the Statistics and Distribution tabs; Custom opens the exact Vmin/Vmax editor. Dragging the upper or lower handle also sets a custom range: the colormap stretches between the handles so features inside the range gain contrast, and values outside clamp to the endpoint colors. Switching Linear/Log resets the active range to Full while keeping the saved preference.",
            );
            help_heading(ui, palette, "RGB composites");
            help_paragraph(
                ui,
                palette,
                "RGB composites are display-only images and are not available in the 3D projection. Selecting an RGB entry while this view is active switches to the 2D slice; use the 2D slice, World map, or Globe view to inspect it. RGB composites do not use the scalar colormap, colorbar, value filters, opacity, or depth shading.",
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
                "The first color-range button shows the preferred Full, 2%-98%, or Q1-Q3 range and applies it when clicked. Hover over it to choose another preferred range from a popup; choosing an option applies it immediately and saves the preference. Full uses the data-derived range; 2%-98% and Q1-Q3 reuse the whole-dataset statistics calculation from the Statistics and Distribution tabs; Custom opens the exact Vmin/Vmax editor. Dragging the upper or lower handle also sets a custom range: the colormap stretches between the handles so features inside the range gain contrast, and values outside clamp to the endpoint colors. Switching Linear/Log resets the active range to Full while keeping the saved preference.",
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
