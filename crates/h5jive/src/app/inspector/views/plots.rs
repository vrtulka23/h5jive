//! Shared interactive and figure-recipe consumer for explicit XY mappings.
use super::super::*;

pub(in crate::app) type PlotKey = (PlotRequest, Vec<DatasetVersion>);
pub(in crate::app) struct PlotState {
    source: Option<Selection>,
    pub spec: PlotSpec,
    pub xy_lines: bool,
    pub y: Option<DatasetChoice>,
    pub x: Option<DatasetChoice>,
    pub job: BackgroundJob<PlotKey, Arc<PlotData>>,
    pub cache: Option<(PlotKey, Result<Arc<PlotData>, String>)>,
    pub applied: Option<PlotRequest>,
    pub limits: Option<[f64; 4]>,
    pub fit: bool,
    pub navigation: super::profiles::ProfileNavigation,
    axis_controls: Option<((PlotSource, DatasetVersion), Vec<CoordinateControlLabel>)>,
    controls_content_height: Option<f32>,
}
impl PlotState {
    pub fn new(settings: &Settings) -> Self {
        let mut spec = settings.plot_defaults.clone();
        spec.whole_dataset = spec.mapping == PlotMapping::Histogram;
        Self {
            source: None,
            spec,
            xy_lines: settings.plot_defaults.x_mode != PlotXMode::Index,
            y: None,
            x: None,
            job: BackgroundJob::default(),
            cache: None,
            applied: None,
            limits: None,
            fit: true,
            navigation: super::profiles::ProfileNavigation::default(),
            axis_controls: None,
            controls_content_height: None,
        }
    }
    pub fn active(&self) -> bool {
        self.xy_lines || self.spec.mapping != PlotMapping::Line
    }
    pub(in crate::app) fn select_mapping(&mut self, mapping: PlotMapping) {
        self.invalidate();
        self.applied = None;
        self.spec.mapping = mapping;
        self.spec.whole_dataset = mapping == PlotMapping::Histogram;
        if mapping == PlotMapping::Scatter {
            self.spec.x_mode = PlotXMode::Dataset;
        }
    }
    pub fn invalidate(&mut self) {
        self.job.reset();
        self.cache = None;
        self.axis_controls = None;
        self.limits = None;
        self.fit = true;
        self.navigation = super::profiles::ProfileNavigation::default();
    }
}

impl App {
    pub(in crate::app) fn xy_plot_axis_controls(&mut self) -> Vec<CoordinateControlLabel> {
        let Ok(request) = self.plot_request() else {
            return Vec::new();
        };
        let source = request.y;
        if self
            .session
            .selection
            .as_ref()
            .is_some_and(|selection| selection.file == source.file && selection.path == source.path)
            && !self.pane.coordinate_controls.is_empty()
        {
            return self.pane.coordinate_controls.clone();
        }
        let version = self.dataset_version(source.file);
        let key = (source, version);
        if self.pane.plot.axis_controls.as_ref().map(|(key, _)| key) != Some(&key) {
            let file = &self.session.files[key.0.file];
            let names = file.axis_names(&key.0.path).unwrap_or_else(|error| {
                self.session
                    .notices
                    .error(format!("Could not read plot axis metadata: {error}"));
                Vec::new()
            });
            let axes = file.coordinate_axes(&key.0.path).unwrap_or_else(|error| {
                self.session
                    .notices
                    .error(format!("Could not read plot coordinate labels: {error}"));
                Vec::new()
            });
            let controls = coordinate_control_labels(file, &names, &axes, |error| {
                self.session.notices.error(error);
            });
            self.pane.plot.axis_controls = Some((key, controls));
        }
        self.pane.plot.axis_controls.as_ref().unwrap().1.clone()
    }

    pub(in crate::app) fn draw_plot_mapping_icons(&mut self, ui: &Ui, height: f32, gap: f32) {
        let origin = ui.cursor_screen_pos();
        let available = ui.content_region_avail()[0];
        let width = ((available - 2.0 * gap) / 3.0).max(1.0);
        for (i, mapping) in [
            PlotMapping::Line,
            PlotMapping::Histogram,
            PlotMapping::Scatter,
        ]
        .into_iter()
        .enumerate()
        {
            if i > 0 {
                ui.same_line_with_spacing(0.0, gap);
            }
            let label = match mapping {
                PlotMapping::Line => "Line",
                PlotMapping::Histogram => "Histogram",
                PlotMapping::Scatter => "Scatter",
            };
            if draw_choice_button(
                ui,
                &format!("##plot_mapping_{}", mapping.key()),
                [width, height],
                self.pane.plot.spec.mapping == mapping,
            ) {
                if self.pane.plot.spec.mapping != mapping {
                    self.pane.plot.select_mapping(mapping);
                    self.pane.profile.job.reset();
                }
            }
            draw_plot_mapping_icon(
                ui,
                mapping,
                ui.item_rect_min(),
                ui.item_rect_max(),
                &self.settings.palette,
            );
            screenshots::record_region(
                &format!("plot_mapping_{}", mapping.key()),
                [
                    ui.item_rect_min()[0],
                    ui.item_rect_min()[1],
                    ui.item_rect_max()[0],
                    ui.item_rect_max()[1],
                ],
            );
            item_tip(ui,self.settings.tutorial_tips,&format!("Plot mapping: {label}"),"Choose how the selected values are plotted. Data, axes, and mapping controls are available in the plot panel.");
        }
        let bottom = ui.item_rect_max();
        screenshots::record_region(
            "inspection_mapping",
            [origin[0], origin[1], bottom[0], bottom[1]],
        );
    }

    pub(in crate::app) fn plot_request(&self) -> Result<PlotRequest, String> {
        let y = if let Some(choice) = &self.pane.plot.y {
            PlotSource {
                file: choice.file,
                path: choice.path.clone(),
            }
        } else {
            let source = self
                .session
                .selection
                .as_ref()
                .ok_or("Select a Y dataset")?;
            PlotSource {
                file: source.file,
                path: source.path.clone(),
            }
        };
        Ok(PlotRequest {
            y,
            x: self.pane.plot.x.as_ref().map(|x| PlotSource {
                file: x.file,
                path: x.path.clone(),
            }),
            spec: self.pane.plot.spec.clone(),
        })
    }

    pub(in crate::app) fn poll_xy_plot(&mut self) {
        if let Some((key, result)) = self
            .pane
            .plot
            .job
            .poll("Plot preparation worker stopped unexpectedly")
        {
            if let Err(error) = &result {
                self.show_notice(
                    NoticeKind::Error,
                    format!("Could not prepare plot: {error}"),
                );
            }
            self.pane.plot.cache = Some((key, result));
            self.pane.plot.fit = true;
        }
    }

    fn start_xy_plot(&mut self, request: PlotRequest) {
        self.pane.plot.invalidate();
        self.pane.plot.applied = Some(request.clone());
        let key = (
            request.clone(),
            (0..self.session.files.len())
                .map(|slot| self.dataset_version(slot))
                .collect(),
        );
        let paths = self.session.file_paths.clone();
        self.pane.plot.job.start(key, move |cancelled| {
            let mut files = Vec::new();
            for path in paths {
                if cancelled() {
                    return Err("Plot loading cancelled".into());
                }
                files.push(open_dataset_reader(&path)?);
            }
            prepare_plot(&files, &request, cancelled, &mut |_, _| {}).map(Arc::new)
        });
    }

    pub(in crate::app) fn draw_xy_plot_view(
        &mut self,
        ui: &Ui,
        plot_ui: &PlotUi<'_>,
        plot_context: &PlotContext,
    ) {
        self.poll_xy_plot();
        if self.pane.plot.y.is_none() && self.pane.plot.source != self.session.selection {
            self.pane.plot.source = self.session.selection.clone();
            self.pane.plot.invalidate();
            self.pane.plot.applied = None;
            self.pane.plot.spec.pinned.clear();
            self.pane.plot.spec.axis = 0;
        }
        let versions: Vec<_> = (0..self.session.files.len())
            .map(|slot| self.dataset_version(slot))
            .collect();
        if self
            .pane
            .plot
            .cache
            .as_ref()
            .is_some_and(|(key, _)| key.1 != versions)
            || self
                .pane
                .plot
                .job
                .key()
                .is_some_and(|key| key.1 != versions)
        {
            self.pane.plot.invalidate();
        }
        let available = ui.content_region_avail();
        let footer_max = self
            .settings
            .plot_controls_height
            .min(available[1] * 0.5)
            .max(1.0);
        let footer = self
            .pane
            .plot
            .controls_content_height
            .unwrap_or(footer_max)
            .min(footer_max)
            .max(1.0);
        let height = (available[1] - footer - 2.0 * PANEL_GAP).max(1.0);
        let origin = ui.cursor_screen_pos();
        self.pane.view_rect = [origin[0], origin[1], available[0], height];
        ui.child_window("xy_plot_panel")
            .size([0.0, height])
            .flags(WindowFlags::NO_SCROLLBAR)
            .build(ui, || self.draw_xy_plot_figure(ui, plot_ui, plot_context));
        let footer_origin = ui.cursor_screen_pos();
        let action_width = control_action_width(ui, &self.settings).max(1.0);
        let data_width = (available[0] - action_width - PANEL_GAP).max(1.0);
        let mut content_height: f32 = 0.0;
        let mut action_height: f32 = 0.0;
        ui.child_window("plot_data_controls")
            .size([data_width, footer])
            .build(ui, || {
                let top = ui.cursor_pos_y();
                self.draw_xy_plot_controls(ui);
                content_height = ui.cursor_pos_y() - top;
            });
        ui.set_cursor_screen_pos([
            footer_origin[0] + available[0] - action_width,
            footer_origin[1],
        ]);
        ui.child_window("plot_control_actions")
            .size([action_width, footer])
            .build(ui, || {
                let top = ui.cursor_pos_y();
                let wanted = self.plot_request();
                let pending = wanted.as_ref().ok() != self.pane.plot.applied.as_ref();
                if draw_update_button(ui, &self.settings, pending) {
                    match wanted {
                        Ok(request) => self.start_xy_plot(request),
                        Err(error) => self.show_notice(NoticeKind::Error, error),
                    }
                }
                if self.pane.plot.spec.mapping == PlotMapping::Line
                    && ui.button("Dimension profiles")
                {
                    self.pane.plot.xy_lines = false;
                    self.pane.plot.invalidate();
                }
                action_height = ui.cursor_pos_y() - top;
            });
        self.pane.plot.controls_content_height = Some(
            content_height.max(action_height)
                + 2.0 * ui.clone_style().window_padding()[1]
                + PANEL_GAP,
        );
        ui.set_cursor_screen_pos([footer_origin[0], footer_origin[1] + footer]);
        screenshots::record_region(
            "xy_plot_controls",
            [
                footer_origin[0],
                footer_origin[1],
                footer_origin[0] + available[0],
                footer_origin[1] + footer,
            ],
        );
        if self.pane.plot.applied.is_none() {
            if let Ok(request) = self.plot_request() {
                self.start_xy_plot(request);
            }
        }
        if self.pane.plot.cache.is_none() && !self.pane.plot.job.is_busy() {
            if let Some(request) = self.pane.plot.applied.clone() {
                if !self
                    .pane
                    .plot
                    .job
                    .is_cancelled_for(&(request.clone(), versions))
                {
                    self.start_xy_plot(request);
                }
            }
        }
    }

    fn draw_xy_plot_figure(&mut self, ui: &Ui, plot_ui: &PlotUi<'_>, plot_context: &PlotContext) {
        let available = ui.content_region_avail();
        let panel_width = plot_value_panel_width(ui);
        if available[0] < panel_width + PANEL_GAP + 210.0 || available[1] < 160.0 {
            empty_state(
                ui,
                &self.settings.palette,
                "Enlarge this panel to see the plot.",
            );
            return;
        }
        let origin = ui.cursor_screen_pos();
        let width = available[0] - panel_width - PANEL_GAP;
        let data = self
            .pane
            .plot
            .cache
            .as_ref()
            .and_then(|(_, result)| result.as_ref().ok())
            .cloned();
        let spec = self
            .pane
            .plot
            .applied
            .as_ref()
            .map(|r| r.spec.clone())
            .unwrap_or_else(|| self.pane.plot.spec.clone());
        let full = data
            .as_ref()
            .and_then(|data| crate::rendering::plots::plot_full_bounds(data, &spec));
        if let Some(full) = full {
            self.pane.plot.navigation.viewport = crate::rendering::plots::plot_viewport(
                full,
                if self.pane.plot.fit {
                    None
                } else {
                    self.pane.plot.limits
                },
                &spec,
            );
        }
        ui.child_window("xy_plot_canvas")
            .size([width, available[1]])
            .flags(WindowFlags::NO_SCROLLBAR)
            .build(ui, || {
                if let Some(data) = &data {
                    let (frame, hover) = draw_xy_plot_canvas_details(
                        ui,
                        plot_ui,
                        plot_context,
                        &self.settings,
                        data,
                        &spec,
                        self.pane.plot.limits,
                        self.pane.plot.fit,
                    );
                    self.pane.plot.fit = false;
                    if let Some(rect) = frame.canvas {
                        screenshots::record_region("xy_plot_canvas", rect);
                    }
                    if let Some(rect) = frame.rect {
                        self.pane.figure_rect =
                            [rect[0], rect[1], rect[2] - rect[0], rect[3] - rect[1]];
                    }
                    let before = self.pane.plot.navigation.viewport;
                    let hovered = frame.canvas.is_some_and(|rect| {
                        super::profiles::navigate_profile_viewport(
                            ui,
                            "##xy_plot_navigation_canvas",
                            rect,
                            &mut self.pane.plot.navigation,
                            false,
                            false,
                            false,
                            [self.settings.profile_max_zoom; 2],
                            &self.settings,
                        )
                    });
                    if let Some(full) = full {
                        self.pane.plot.limits = Some(crate::rendering::plots::plot_view_limits(
                            full,
                            self.pane.plot.navigation.viewport,
                            &spec,
                        ));
                    }
                    if hovered && self.pane.plot.navigation.viewport == before {
                        if let Some(mut tip) = hover {
                            if let Some(request) = &self.pane.plot.applied {
                                tip = tip.detail("Y dataset", &request.y.path);
                                if let Some(x) = &request.x {
                                    tip = tip.detail("X dataset", &x.path);
                                }
                            }
                            let text = tip.render();
                            show_hover_tip(
                                &mut self.pane.hover_tip,
                                ui,
                                self.settings.profile_hover_tooltip,
                                Some(&text),
                                self.settings.hover_tooltip_delay,
                            );
                        } else {
                            self.pane.hover_tip.reset();
                        }
                    } else {
                        self.pane.hover_tip.reset();
                    }
                } else if let Some((_, Err(error))) = &self.pane.plot.cache {
                    inline_error(ui, &self.settings.palette, error);
                }
            });
        ui.set_cursor_screen_pos([origin[0] + available[0] - panel_width, origin[1]]);
        let mut changed = false;
        ui.child_window("xy_plot_value_panel")
            .size([panel_width, available[1]])
            .build(ui, || {
                let origin = ui.cursor_screen_pos();
                screenshots::record_region(
                    "xy_plot_zoom_reset",
                    [
                        origin[0],
                        origin[1],
                        origin[0] + ui.content_region_avail()[0],
                        origin[1] + PLOT_BUTTON_HEIGHT,
                    ],
                );
                let nav = draw_plot_navigation(
                    ui,
                    "xy_plot",
                    origin,
                    ui.content_region_avail()[0],
                    self.pane.plot.navigation.viewport.magnification(),
                    self.settings.tutorial_tips,
                    None,
                );
                let mut view = self.pane.plot.navigation.viewport;
                match nav {
                    PlotNavAction::Reset => {
                        view = ProfileViewport::default();
                        self.pane.plot.navigation.box_start = None;
                    }
                    PlotNavAction::ZoomIn => view.zoom_at(
                        [0.5; 2],
                        self.settings.profile_zoom_factor,
                        [self.settings.profile_max_zoom; 2],
                    ),
                    PlotNavAction::ZoomOut => view.zoom_at(
                        [0.5; 2],
                        1.0 / self.settings.profile_zoom_factor,
                        [self.settings.profile_max_zoom; 2],
                    ),
                    _ => {}
                }
                self.pane.plot.navigation.viewport = view;
                if nav != PlotNavAction::None {
                    if let Some(full) = full {
                        self.pane.plot.limits =
                            Some(crate::rendering::plots::plot_view_limits(full, view, &spec));
                    }
                    self.pane.hover_tip.reset();
                }
                ui.set_cursor_screen_pos([
                    origin[0],
                    origin[1] + 2.0 * (PLOT_BUTTON_HEIGHT + PLOT_CONTROL_GAP),
                ]);
                changed |= draw_value_encoding_toggle(
                    ui,
                    &mut self.pane.plot.spec.encoding,
                    ui.content_region_avail()[0],
                    self.settings.tutorial_tips,
                    "xy_plot_encoding",
                );
                screenshots::record_region(
                    "xy_plot_encoding_stored",
                    [
                        ui.item_rect_min()[0],
                        ui.item_rect_min()[1],
                        ui.item_rect_max()[0],
                        ui.item_rect_max()[1],
                    ],
                );
                for (id, label, logarithmic) in [
                    (
                        "xy_plot_scale_x",
                        "X",
                        &mut self.pane.plot.spec.logarithmic_x,
                    ),
                    (
                        "xy_plot_scale_y",
                        "Y",
                        &mut self.pane.plot.spec.logarithmic_y,
                    ),
                ] {
                    ui.align_text_to_frame_padding();
                    ui.text(label);
                    ui.same_line_with_spacing(0.0, CONTROL_INLINE_GAP);
                    let current = usize::from(*logarithmic);
                    let clicked = draw_segmented_toggle(
                        ui,
                        id,
                        ui.cursor_screen_pos(),
                        ui.content_region_avail()[0],
                        current,
                        ["Lin", "Log"],
                        [
                            "Use equal value spacing.",
                            "Use logarithmic spacing over positive finite values.",
                        ],
                        self.settings.tutorial_tips,
                    );
                    if let Some(index) = clicked.filter(|&index| index != current) {
                        *logarithmic = index == 1;
                        changed = true;
                    }
                }
                ui.separator();
                if let Some(data) = &data {
                    self.pane.figure_legend_rect =
                        Some(draw_xy_plot_series_key(ui, &self.settings, data, &spec));
                }
                if let Some(data) = &data {
                    ui.separator();
                    ui.text_wrapped(format!(
                        "{} valid / {} observations; {} excluded{}",
                        data.valid,
                        data.total,
                        data.excluded,
                        if data.sampled {
                            "; sampled display"
                        } else {
                            ""
                        }
                    ));
                }
            });
        screenshots::record_region(
            "xy_plot_value_panel",
            [
                origin[0] + available[0] - panel_width,
                origin[1],
                origin[0] + available[0],
                origin[1] + available[1],
            ],
        );
        if changed {
            // Value and scale switches act immediately without applying pending
            // dataset or mapping controls from the footer.
            let mut request = self
                .pane
                .plot
                .applied
                .clone()
                .or_else(|| self.plot_request().ok());
            self.pane.plot.spec.limits = None;
            if let Some(request) = &mut request {
                request.spec.encoding = self.pane.plot.spec.encoding;
                request.spec.logarithmic_x = self.pane.plot.spec.logarithmic_x;
                request.spec.logarithmic_y = self.pane.plot.spec.logarithmic_y;
                request.spec.limits = None;
            }
            if let Some(request) = request {
                self.start_xy_plot(request);
            }
        }
    }

    fn draw_xy_plot_controls(&mut self, ui: &Ui) {
        let choices: Vec<_> = numeric_datasets(&self.session.files, 1)
            .into_iter()
            .filter(|c| {
                c.shape.len() <= 4
                    && self.session.files[c.file].derived_semantics(&c.path)
                        != Some(h5jive_data::DerivedSemantics::Rgb)
            })
            .collect();
        let width = ui.content_region_avail()[0];
        let columns = ((width
            / (self.settings.plot_controls_column_width + 2.0 * CONTROL_TABLE_PADDING[0]))
            .floor() as usize)
            .clamp(1, 3);
        let _compact = compact_controls(ui);
        let _padding = ui.push_style_var(StyleVar::CellPadding(CONTROL_TABLE_PADDING));
        let Some(table) = ui.begin_table("xy_plot_control_groups", columns) else {
            return;
        };
        for name in ["Data", "Mapping", "Appearance"].iter().take(columns) {
            ui.table_setup_column_stretch_weight(name, TableColumnFlags::NONE, 1.0);
        }
        ui.table_next_row();
        ui.table_next_column();
        let start = ui.cursor_screen_pos();
        let group_width = ui.content_region_avail()[0];
        section_title(ui, &self.settings.palette, "Data");
        let shape = self.draw_xy_plot_y_source(ui, &choices);
        if shape.is_empty() || shape.contains(&0) {
            ui.text_wrapped("Choose a nonempty numeric dataset.");
            return;
        }
        if columns == 2 && self.pane.plot.spec.mapping != PlotMapping::Histogram {
            self.draw_xy_plot_x_source(ui, &choices);
        }
        let axis_controls = self.xy_plot_axis_controls();
        draw_plot_scope_controls(
            ui,
            &mut self.pane.plot.spec,
            &shape,
            &axis_controls,
            self.settings.tutorial_tips,
        );
        record_plot_control_group(ui, "xy_plot_group_data", start, group_width);
        if columns == 1 {
            ui.table_next_row();
        }
        ui.table_next_column();
        let start = ui.cursor_screen_pos();
        let group_width = ui.content_region_avail()[0];
        section_title(
            ui,
            &self.settings.palette,
            if self.pane.plot.spec.mapping == PlotMapping::Histogram {
                "Binning"
            } else {
                "Mapping"
            },
        );
        if columns != 2 && self.pane.plot.spec.mapping != PlotMapping::Histogram {
            self.draw_xy_plot_x_source(ui, &choices);
        }
        draw_plot_sampling_controls(ui, &mut self.pane.plot.spec, &self.settings);
        if columns == 3 {
            record_plot_control_group(ui, "xy_plot_group_mapping", start, group_width);
            ui.table_next_column();
            let start = ui.cursor_screen_pos();
            let group_width = ui.content_region_avail()[0];
            section_title(ui, &self.settings.palette, "Appearance");
            draw_plot_appearance_controls(ui, &mut self.pane.plot.spec, &self.settings);
            record_plot_control_group(ui, "xy_plot_group_appearance", start, group_width);
        } else if columns == 2 {
            let appearance_start = ui.cursor_screen_pos();
            draw_plot_appearance_controls(ui, &mut self.pane.plot.spec, &self.settings);
            record_plot_control_group(
                ui,
                "xy_plot_group_appearance",
                appearance_start,
                group_width,
            );
            record_plot_control_group(ui, "xy_plot_group_mapping", start, group_width);
        } else {
            record_plot_control_group(ui, "xy_plot_group_mapping", start, group_width);
            ui.table_next_row();
            ui.table_next_column();
            let start = ui.cursor_screen_pos();
            section_title(ui, &self.settings.palette, "Appearance");
            draw_plot_appearance_controls(ui, &mut self.pane.plot.spec, &self.settings);
            record_plot_control_group(ui, "xy_plot_group_appearance", start, group_width);
        }
        drop(table);
        if let Err(error) = self.pane.plot.spec.validate() {
            inline_error(ui, &self.settings.palette, error);
        }
    }

    fn draw_xy_plot_y_source(&mut self, ui: &Ui, choices: &[DatasetChoice]) -> Vec<usize> {
        let mut labels = vec!["Current selection".to_owned()];
        labels.extend(choices.iter().map(DatasetChoice::label));
        let mut selected = self
            .pane
            .plot
            .y
            .as_ref()
            .and_then(|v| choices.iter().position(|c| c == v))
            .map_or(0, |i| i + 1);
        plot_control_field(ui, "Y");
        if ui.combo_simple_string("##plot_y", &mut selected, &labels) {
            self.pane.plot.y = selected.checked_sub(1).map(|i| choices[i].clone());
            self.pane.plot.spec.pinned.clear();
            self.pane.plot.spec.axis = 0;
        }
        self.pane
            .plot
            .y
            .as_ref()
            .map(|c| c.shape.clone())
            .or_else(|| {
                self.session
                    .selection
                    .as_ref()
                    .and_then(|s| find_entry(&self.session.files[s.file].tree, &s.path))
                    .and_then(|e| {
                        if let Kind::Dataset { shape, .. } = &e.kind {
                            Some(shape.clone())
                        } else {
                            None
                        }
                    })
            })
            .unwrap_or_default()
    }

    fn draw_xy_plot_x_source(&mut self, ui: &Ui, choices: &[DatasetChoice]) {
        let mut mode = match self.pane.plot.spec.x_mode {
            PlotXMode::Index => 0,
            PlotXMode::Coordinate => 1,
            PlotXMode::Dataset => 2,
        };
        plot_control_field(ui, "X values");
        ui.combo_simple_string(
            "##plot_x_mode",
            &mut mode,
            &["Index", "Coordinate", "Dataset"],
        );
        self.pane.plot.spec.x_mode =
            [PlotXMode::Index, PlotXMode::Coordinate, PlotXMode::Dataset][mode];
        if self.pane.plot.spec.x_mode == PlotXMode::Dataset {
            let labels: Vec<_> = choices.iter().map(DatasetChoice::label).collect();
            if !labels.is_empty() {
                let default_x = choices
                    .iter()
                    .position(|c| {
                        self.pane.plot.y.as_ref().map_or_else(
                            || {
                                self.session
                                    .selection
                                    .as_ref()
                                    .is_some_and(|y| c.file == y.file && c.path == y.path)
                            },
                            |y| c == y,
                        )
                    })
                    .unwrap_or(0);
                let mut x = self
                    .pane
                    .plot
                    .x
                    .as_ref()
                    .and_then(|v| choices.iter().position(|c| c == v))
                    .unwrap_or(default_x);
                plot_control_field(ui, "X");
                ui.combo_simple_string("##plot_x", &mut x, &labels);
                self.pane.plot.x = Some(choices[x].clone());
            }
            ui.checkbox(
                "Match coordinates##plot_pairing",
                &mut self.pane.plot.spec.coordinate_pairing,
            );
            item_tip(ui,self.settings.tutorial_tips,
                "Verify shared coordinates; X and Y quantities may differ.",
                "When off, pairs use matching selected indexes without asserting coordinate alignment.");
        }
    }
}

/// GUI and offscreen figures share these axes, primitives, and data colors.
pub(in crate::app) fn draw_xy_plot_canvas(
    ui: &Ui,
    plot_ui: &PlotUi<'_>,
    plot_context: &PlotContext,
    settings: &Settings,
    data: &PlotData,
    spec: &PlotSpec,
    limits: Option<[f64; 4]>,
    fit: bool,
) -> (
    Option<[f32; 4]>,
    Option<[f64; 4]>,
    Option<HoverValueTooltip>,
) {
    let (frame, hover) =
        draw_xy_plot_canvas_details(ui, plot_ui, plot_context, settings, data, spec, limits, fit);
    (frame.rect, frame.limits, hover)
}

fn draw_xy_plot_canvas_details(
    ui: &Ui,
    plot_ui: &PlotUi<'_>,
    plot_context: &PlotContext,
    settings: &Settings,
    data: &PlotData,
    spec: &PlotSpec,
    limits: Option<[f64; 4]>,
    fit: bool,
) -> (
    crate::rendering::plots::PlotFrame,
    Option<HoverValueTooltip>,
) {
    let style = crate::rendering::plots::PlotStyle {
        color: settings.data_colors().series[0],
        hover_radius: settings.profile_hover_radius,
        show_units: settings.show_axis_units,
        show_long_name: settings.show_long_name,
    };
    let frame = with_plot_axis_style(
        plot_ui,
        settings.palette.background,
        settings.palette.background,
        || {
            plot_ui.with_style_color(
                PlotColorElement::PlotBg,
                settings.palette.background,
                || {
                    plot_ui.with_style_color(
                        PlotColorElement::AxisGrid,
                        settings.palette.border,
                        || {
                            plot_ui.with_style_color(
                                PlotColorElement::AxisText,
                                settings.palette.text,
                                || {
                                    crate::rendering::plots::draw_plot(
                                        ui,
                                        plot_ui,
                                        plot_context,
                                        &style,
                                        data,
                                        spec,
                                        limits,
                                        fit,
                                    )
                                },
                            )
                        },
                    )
                },
            )
        },
    );
    let hover = frame.hover.map(|i| {
        let mut tip = HoverValueTooltip::new(
            if spec.mapping == PlotMapping::Histogram {
                "Histogram bin"
            } else {
                "Plot sample"
            },
            &format_value(data.y[i], settings.display_decimals),
            None,
            data.y_unit.as_deref(),
        )
        .position(
            "X",
            &format!(
                "{}{}",
                format_value(data.x[i], settings.display_decimals),
                data.x_unit
                    .as_ref()
                    .map_or_else(String::new, |u| format!(" {u}"))
            ),
        );
        if spec.mapping == PlotMapping::Histogram {
            tip = tip
                .position(
                    "Bin range",
                    &format!(
                        "{} to {}{}",
                        format_value(data.edges[i], settings.display_decimals),
                        format_value(data.edges[i + 1], settings.display_decimals),
                        if i + 1 == data.counts.len() {
                            " (upper inclusive)"
                        } else {
                            " (upper exclusive)"
                        }
                    ),
                )
                .position("Count", &data.counts[i].to_string());
        } else {
            let mut ordinal = data.source_indices[i];
            let mut coordinates = data.selection_start.clone();
            for axis in (0..coordinates.len()).rev() {
                coordinates[axis] += ordinal % data.selection_count[axis];
                ordinal /= data.selection_count[axis];
            }
            tip = tip.position("Source coordinates", &format!("{coordinates:?}"));
        }
        tip
    });
    (frame, hover)
}

/// Shared series key: interactive switches and navigation stay outside exports.
pub(in crate::app) fn draw_xy_plot_series_key(
    ui: &Ui,
    settings: &Settings,
    data: &PlotData,
    spec: &PlotSpec,
) -> [f32; 4] {
    let origin = ui.cursor_screen_pos();
    let width = ui.content_region_avail()[0];
    ui.text("Plot");
    ui.dummy([24.0, ui.text_line_height()]);
    let min = ui.item_rect_min();
    let max = ui.item_rect_max();
    let color = settings.data_colors().series[0];
    let center = [(min[0] + max[0]) * 0.5, (min[1] + max[1]) * 0.5];
    let draw = ui.get_window_draw_list();
    match spec.mapping {
        PlotMapping::Line => {
            draw.add_line([min[0], center[1]], [max[0], center[1]], color)
                .thickness(2.0)
                .build();
        }
        PlotMapping::Scatter => {
            draw.add_circle(
                center,
                spec.marker_radius.min(ui.text_line_height() * 0.4),
                color,
            )
            .filled(true)
            .build();
        }
        _ => {
            draw.add_rect([min[0], center[1] - 3.0], [max[0], center[1] + 3.0], color)
                .filled(true)
                .build();
        }
    }
    drop(draw);
    ui.same_line();
    let label = if settings.show_long_name || data.y_path.is_empty() {
        &data.y_label
    } else {
        &data.y_path
    };
    ui.text_wrapped(label);
    [
        origin[0],
        origin[1],
        width,
        (ui.cursor_screen_pos()[1] - origin[1]).max(1.0),
    ]
}

pub(in crate::app) fn draw_xy_plot_recipe_figure(
    ui: &Ui,
    plot_ui: &PlotUi<'_>,
    plot_context: &PlotContext,
    settings: &Settings,
    data: &PlotData,
    spec: &PlotSpec,
) -> (Option<[f32; 4]>, Option<[f32; 4]>) {
    let layout = super::figure_layout::ImageFigureLayout::for_ui(ui);
    let mut rect = None;
    ui.child_window("xy_recipe_canvas")
        .size([layout.plot_width, layout.available[1]])
        .flags(WindowFlags::NO_SCROLLBAR)
        .build(ui, || {
            let (plot, _, _) = draw_xy_plot_canvas(
                ui,
                plot_ui,
                plot_context,
                settings,
                data,
                spec,
                spec.limits,
                true,
            );
            rect = plot;
        });
    ui.set_cursor_screen_pos([
        layout.panel_origin[0] + layout.available[0] - layout.legend_width,
        layout.panel_origin[1],
    ]);
    let mut legend = None;
    ui.child_window("xy_recipe_series_key")
        .size([layout.legend_width, layout.available[1]])
        .flags(WindowFlags::NO_SCROLLBAR)
        .build(ui, || {
            let key = draw_xy_plot_series_key(ui, settings, data, spec);
            legend = Some([key[0], key[1], key[0] + key[2], key[1] + key[3]]);
        });
    (rect, legend)
}

fn plot_control_field(ui: &Ui, label: &str) {
    ui.align_text_to_frame_padding();
    ui.text(label);
    ui.same_line_with_spacing(0.0, CONTROL_INLINE_GAP);
    ui.set_next_item_width(ui.content_region_avail()[0].max(1.0));
}

fn record_plot_control_group(ui: &Ui, id: &str, start: [f32; 2], width: f32) {
    screenshots::record_region(
        id,
        [
            start[0],
            start[1],
            start[0] + width,
            ui.cursor_screen_pos()[1],
        ],
    );
}

fn draw_plot_scope_controls(
    ui: &Ui,
    spec: &mut PlotSpec,
    shape: &[usize],
    labels: &[CoordinateControlLabel],
    tutorial_tips: bool,
) {
    ui.checkbox("All values##plot_whole", &mut spec.whole_dataset);
    let axes = control_axis_options(labels, shape);
    spec.axis = spec.axis.min(shape.len() - 1);
    plot_control_field(ui, "Axis");
    ui.combo_simple_string("##plot_axis", &mut spec.axis, &axes);
    item_tip(
        ui,
        tutorial_tips,
        control_axis_tip(labels, spec.axis),
        "Choose the dimension to plot; the remaining dimensions use the pinned indexes.",
    );
    if spec.pinned.len() != shape.len() {
        spec.pinned = vec![0; shape.len()];
    }
    if !spec.whole_dataset {
        for (axis, &length) in shape.iter().enumerate() {
            if axis != spec.axis {
                let mut index = spec.pinned[axis].min(length.saturating_sub(1)) as i32;
                plot_control_field(ui, &format!("Pin {}", control_axis_name(labels, axis)));
                ui.input_int(format!("##plot_pin_{axis}"), &mut index);
                item_tip(
                    ui,
                    tutorial_tips,
                    control_axis_tip(labels, axis),
                    "Set the source index for this dimension.",
                );
                spec.pinned[axis] = (index.max(0) as usize).min(length.saturating_sub(1));
            }
        }
    }
}

fn draw_plot_sampling_controls(ui: &Ui, spec: &mut PlotSpec, settings: &Settings) {
    if spec.mapping == PlotMapping::Histogram {
        let mut bins = spec.bins as i32;
        plot_control_field(ui, "Bins");
        ui.input_int("##plot_bins", &mut bins);
        spec.bins = (bins.max(1) as usize).min(PLOT_BIN_CEILING);
        let current = match spec.normalization {
            PlotNormalization::Count => 0,
            PlotNormalization::Probability => 1,
            PlotNormalization::Density => 2,
        };
        let normalizations = [
            PlotNormalization::Count,
            PlotNormalization::Probability,
            PlotNormalization::Density,
        ];
        plot_control_field(ui, "Height");
        if let Some(index) = draw_segmented_icon_toggle(
            ui,
            "plot_normalization",
            ui.cursor_screen_pos(),
            ui.content_region_avail()[0],
            current,
            ["Count", "Probability", "Density"],
            [
                "Count: Number of accepted observations in each bin.",
                "Probability: Fraction of accepted observations; heights sum to one.",
                "Density: Count divided by the accepted total and bin width; total area is one.",
            ],
            settings.tutorial_tips,
            |ui, index, min, max| {
                draw_plot_control_icon(
                    ui,
                    PlotControlIcon::Normalization(normalizations[index]),
                    min,
                    max,
                    &settings.palette,
                );
                screenshots::record_region(
                    &format!("xy_plot_normalization_{index}"),
                    [min[0], min[1], max[0], max[1]],
                );
            },
        ) {
            spec.normalization = normalizations[index];
        }
        let mut fixed = spec.histogram_range.is_some();
        ui.checkbox("Fixed bin range##plot_fixed", &mut fixed);
        if fixed {
            draw_plot_limit_pairs(
                ui,
                "plot_bin_range",
                spec.histogram_range.get_or_insert([0., 1.]),
                &["Min", "Max"],
            );
        } else {
            spec.histogram_range = None;
        }
    } else {
        let mut budget = spec.point_budget as i32;
        plot_control_field(ui, "Point budget");
        ui.input_int("##plot_budget", &mut budget);
        spec.point_budget = (budget.max(1) as usize).min(PLOT_POINT_CEILING);
    }
}

fn draw_plot_appearance_controls(ui: &Ui, spec: &mut PlotSpec, settings: &Settings) {
    if spec.mapping == PlotMapping::Histogram {
        plot_control_field(ui, "Orientation");
        if let Some(index) = draw_segmented_icon_toggle(
            ui,
            "plot_orientation",
            ui.cursor_screen_pos(),
            ui.content_region_avail()[0],
            usize::from(spec.horizontal),
            ["Vertical", "Horizontal"],
            [
                "Vertical: Draw histogram bins with frequency on the vertical axis.",
                "Horizontal: Draw histogram bins with frequency on the horizontal axis.",
            ],
            settings.tutorial_tips,
            |ui, index, min, max| {
                draw_plot_control_icon(
                    ui,
                    PlotControlIcon::Orientation {
                        horizontal: index == 1,
                    },
                    min,
                    max,
                    &settings.palette,
                );
                screenshots::record_region(
                    &format!("xy_plot_orientation_{index}"),
                    [min[0], min[1], max[0], max[1]],
                );
            },
        ) {
            spec.horizontal = index == 1;
        }
        plot_control_field(ui, "Width");
        ui.input_double("##plot_bar_width", &mut spec.bar_width);
        item_tip(ui, false, "Fraction of the histogram bin width.", "");
    }
    if spec.mapping == PlotMapping::Scatter {
        plot_control_field(ui, "Marker (px)");
        ui.input_float("##plot_marker", &mut spec.marker_radius);
    }
    if spec.mapping == PlotMapping::Line {
        plot_control_field(ui, "Line (px)");
        ui.input_float("##plot_line_width", &mut spec.line_width);
    }
    let mut fixed = spec.limits.is_some();
    ui.checkbox("Fixed axis limits##plot_fixed_axes", &mut fixed);
    if fixed {
        draw_plot_limit_pairs(
            ui,
            "plot_axis_limits",
            spec.limits.get_or_insert([0., 1., 0., 1.]),
            &["X min", "X max", "Y min", "Y max"],
        );
    } else {
        spec.limits = None;
    }
}

fn draw_plot_limit_pairs(ui: &Ui, id: &str, values: &mut [f64], labels: &[&str]) {
    if let Some(_table) = ui.begin_table(id, 2) {
        ui.table_setup_column_stretch_weight("Minimum", TableColumnFlags::NONE, 1.0);
        ui.table_setup_column_stretch_weight("Maximum", TableColumnFlags::NONE, 1.0);
        for (i, (value, label)) in values.iter_mut().zip(labels).enumerate() {
            if i % 2 == 0 {
                ui.table_next_row();
            }
            ui.table_next_column();
            plot_control_field(ui, label);
            ui.input_double(format!("##{id}_{i}"), value);
        }
    }
}
