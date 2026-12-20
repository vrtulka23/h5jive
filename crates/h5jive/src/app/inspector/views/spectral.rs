use super::super::*;
use crate::app::view_gpu::{ViewGpu, ViewTexture};
use crate::rendering::{
    rgb::render_rgb,
    textures::{upload_rgba_texture, RegisteredTexture, RgbaTextureUpload},
};
use dear_app::imgui::MouseButton;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::app) struct RgbKey {
    selection: Selection,
    version: DatasetVersion,
    bounds: [usize; 4],
    grid: [usize; 2],
    lower: u64,
    upper: u64,
    gamma: u64,
    fill: [u32; 4],
}
pub(in crate::app) struct RgbImage {
    samples: RgbSamples,
    rgba: Vec<u8>,
}
pub(in crate::app) struct SpectralState {
    pub(in crate::app) job: BackgroundJob<RgbKey, RgbImage>,
    cache: Option<(RgbKey, Result<RgbImage, String>)>,
    texture: Option<(RgbKey, RegisteredTexture<ViewTexture>)>,
    bounds: Option<[usize; 4]>,
    dimension_limit: usize,
}
impl SpectralState {
    pub(in crate::app) fn new(_settings: &Settings) -> Self {
        Self {
            job: BackgroundJob::default(),
            cache: None,
            texture: None,
            bounds: None,
            dimension_limit: 8192,
        }
    }
    pub(in crate::app) fn invalidate(&mut self) {
        self.job.reset();
        self.cache = None;
        self.texture = None;
        self.bounds = None;
    }
}
impl App {
    pub(in crate::app) fn poll_rgb_raster(&mut self, gpu: &mut impl ViewGpu) {
        self.pane.spectral.dimension_limit =
            gpu.device().limits().max_texture_dimension_2d as usize;
        if let Some((key, result)) = self
            .pane
            .spectral
            .job
            .poll("RGB worker stopped unexpectedly")
        {
            if let Err(error) = &result {
                self.show_notice(NoticeKind::Error, format!("Could not render RGB: {error}"));
            }
            self.pane.spectral.cache = Some((key, result));
        }
        let needs_upload = self
            .pane
            .spectral
            .cache
            .as_ref()
            .is_some_and(|(key, value)| {
                value.is_ok()
                    && self
                        .pane
                        .spectral
                        .texture
                        .as_ref()
                        .is_none_or(|(cached, t)| {
                            cached != key || t.generation() != gpu.generation()
                        })
            });
        if needs_upload {
            let (key, result) = self.pane.spectral.cache.as_ref().unwrap();
            let image = result.as_ref().unwrap();
            let uploaded = upload_rgba_texture(
                gpu,
                RgbaTextureUpload {
                    label: "Virtual RGB",
                    width: image.samples.grid[1] as u32,
                    height: image.samples.grid[0] as u32,
                    rgba: &image.rgba,
                    format: wgpu::TextureFormat::Rgba8Unorm,
                },
            );
            match uploaded {
                Ok(texture) => self.pane.spectral.texture = Some((key.clone(), texture)),
                Err(error) => {
                    let key = key.clone();
                    let message = format!("Could not upload RGB texture: {error:?}");
                    self.pane.spectral.cache = Some((key, Err(message.clone())));
                    self.show_notice(NoticeKind::Error, message);
                }
            }
        }
    }

    pub(in crate::app) fn draw_rgb_view(
        &mut self,
        ui: &Ui,
        plot_ui: &PlotUi<'_>,
        selection: &Selection,
        shape: &[usize],
    ) {
        let (rows, columns) = (shape[1], shape[2]);
        let size = ui.content_region_avail();
        let reset = self.pane.spectral.bounds.is_none();
        let mut visible = self.pane.spectral.bounds.unwrap_or([0, rows, 0, columns]);
        let requested_bounds = visible;
        let origin = ui.cursor_screen_pos();
        self.pane.figure_rect = [origin[0], origin[1], size[0], size[1]];
        let mut hover = None;
        let mut hovered = false;
        let mut reset_requested = false;
        let y_flags = if self.settings.heatmap_invert_row_axis {
            AxisFlags::INVERT
        } else {
            AxisFlags::NONE
        };
        plot_ui.with_plot_setup(
            "RGB composite##virtual_rgb",
            size,
            |setup| {
                setup.setup_axes(Some("Sample"), Some("Line"), AxisFlags::NONE, y_flags);
                setup.setup_axis_limits_constraints(Axis::X1, 0.0, columns as f64);
                setup.setup_axis_limits_constraints(Axis::Y1, 0.0, rows as f64);
                setup.setup_axis_zoom_constraints(Axis::X1, 1.0, columns as f64);
                setup.setup_axis_zoom_constraints(Axis::Y1, 1.0, rows as f64);
                if reset {
                    setup.setup_axes_limits(
                        requested_bounds[2] as f64,
                        requested_bounds[3] as f64,
                        requested_bounds[0] as f64,
                        requested_bounds[1] as f64,
                        PlotCond::Always,
                    );
                }
            },
            |plot| {
                hovered = plot.is_plot_hovered();
                reset_requested = hovered && ui.is_mouse_double_clicked(MouseButton::Left);
                let limits = plot.plot_limits_axes(XAxis::X1, YAxis::Y1);
                visible = heatmap_visible_bounds(
                    rows,
                    columns,
                    [limits.X.Min, limits.X.Max, limits.Y.Min, limits.Y.Max],
                );
                let project =
                    |x, y| plot.plot_to_pixels_axes(ImPlotPoint { x, y }, XAxis::X1, YAxis::Y1);
                let a = project(limits.X.Min, limits.Y.Min);
                let b = project(limits.X.Max, limits.Y.Max);
                let draw = ui.get_window_draw_list();
                let _clip = draw.push_clip_rect(
                    [a[0].min(b[0]), a[1].min(b[1])],
                    [a[0].max(b[0]), a[1].max(b[1])],
                    true,
                );
                if let Some((key, texture)) = &self.pane.spectral.texture {
                    if key.selection == *selection
                        && key.version == self.dataset_version(selection.file)
                    {
                        let [r0, r1, c0, c1] = key.bounds;
                        let (first, last, uv0, uv1) = if self.settings.heatmap_invert_row_axis {
                            (
                                project(c0 as f64, r0 as f64),
                                project(c1 as f64, r1 as f64),
                                [0.0, 0.0],
                                [1.0, 1.0],
                            )
                        } else {
                            (
                                project(c0 as f64, r1 as f64),
                                project(c1 as f64, r0 as f64),
                                [0.0, 1.0],
                                [1.0, 0.0],
                            )
                        };
                        draw.add_image(texture.id(), first, last, uv0, uv1, [1.0; 4]);
                    }
                }
                if hovered {
                    if let Some((key, Ok(image))) = &self.pane.spectral.cache {
                        if key.selection == *selection
                            && key.version == self.dataset_version(selection.file)
                        {
                            let mouse = plot.plot_mouse_position_axes(XAxis::X1, YAxis::Y1);
                            let samples = &image.samples;
                            let [r0, r1, c0, c1] = samples.bounds;
                            if mouse.x >= c0 as f64
                                && mouse.x < c1 as f64
                                && mouse.y >= r0 as f64
                                && mouse.y < r1 as f64
                            {
                                let row = (((mouse.y - r0 as f64) / (r1 - r0) as f64)
                                    * samples.grid[0] as f64)
                                    as usize;
                                let col = (((mouse.x - c0 as f64) / (c1 - c0) as f64)
                                    * samples.grid[1] as f64)
                                    as usize;
                                let i = row.min(samples.grid[0] - 1) * samples.grid[1]
                                    + col.min(samples.grid[1] - 1);
                                let values = samples.values[i];
                                let text = if samples.missing[i] {
                                    "Fill".into()
                                } else {
                                    format!(
                                        "R {}, G {}, B {}",
                                        format_value(values[0], self.settings.display_decimals),
                                        format_value(values[1], self.settings.display_decimals),
                                        format_value(values[2], self.settings.display_decimals)
                                    )
                                };
                                hover = Some(
                                    HoverValueTooltip::new(
                                        "Sampled RGB pixel",
                                        &text,
                                        samples.missing[i].then_some(SpecialValue::Fill),
                                        self.value_units().as_deref(),
                                    )
                                    .position(
                                        "Line",
                                        &(r0 + overview_sample_index(
                                            row,
                                            r1 - r0,
                                            samples.grid[0],
                                        ))
                                        .to_string(),
                                    )
                                    .position(
                                        "Sample",
                                        &(c0 + overview_sample_index(
                                            col,
                                            c1 - c0,
                                            samples.grid[1],
                                        ))
                                        .to_string(),
                                    )
                                    .render(),
                                );
                            }
                        }
                    }
                }
            },
        );
        show_hover_tip(
            &mut self.pane.hover_tip,
            ui,
            hovered,
            hover.as_deref(),
            self.settings.hover_tooltip_delay,
        );
        self.pane.spectral.bounds = if reset_requested { None } else { Some(visible) };
        if visible[0] >= visible[1] || visible[2] >= visible[3] {
            return;
        }
        let grid = fixed_sample_grid(
            visible[1] - visible[0],
            visible[3] - visible[2],
            self.settings.heatmap_max_cells,
        )
        .map(|d| d.min(self.pane.spectral.dimension_limit));
        let fill = self.settings.data_colors().fill;
        let key = RgbKey {
            selection: selection.clone(),
            version: self.dataset_version(selection.file),
            bounds: visible,
            grid,
            lower: self.settings.spectral.lower.to_bits(),
            upper: self.settings.spectral.upper.to_bits(),
            gamma: self.settings.spectral.gamma.to_bits(),
            fill: fill.map(f32::to_bits),
        };
        if self
            .pane
            .spectral
            .cache
            .as_ref()
            .is_some_and(|(cached, _)| cached == &key)
            || self.pane.spectral.job.key() == Some(&key)
            || self.pane.spectral.job.is_cancelled_for(&key)
        {
            return;
        }
        let file_path = self.session.file_paths[selection.file].clone();
        let path = selection.path.clone();
        let (lower, upper, gamma) = (
            self.settings.spectral.lower,
            self.settings.spectral.upper,
            self.settings.spectral.gamma,
        );
        let max_cells = self.settings.heatmap_max_cells;
        self.pane.spectral.job.start(key, move |cancelled| {
            if cancelled() {
                return Err("RGB loading cancelled".into());
            }
            let file = open_dataset_reader(&file_path)?;
            let samples = load_rgb_samples(&file, &path, visible, grid, max_cells, cancelled)?;
            let rgba = render_rgb(&samples, lower, upper, gamma, fill, cancelled)?;
            Ok(RgbImage { samples, rgba })
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use h5jive_data::DerivedSemantics;

    #[test]
    fn virtual_rgb_tree_selection_loads_bounded_pixels_without_extra_controls() {
        let dir = std::env::temp_dir().join(format!("h5jive-rgb-ui-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("scene.bsq");
        std::fs::write(dir.join("scene.hdr"),"ENVI\nsamples = 2\nlines = 2\nbands = 5\ndata type = 1\nwavelength = {479, 569, 658, 700, 847}\nwavelength units = nm\n").unwrap();
        std::fs::write(&path, (0_u8..20).collect::<Vec<_>>()).unwrap();
        let mut settings = Settings::for_screenshot("").unwrap();
        assert_eq!(settings.spectral.red_wavelength, 658.0);
        assert_eq!(settings.spectral.nir_wavelength, 847.0);
        assert_eq!(
            settings
                .spectral
                .rgb_presets
                .iter()
                .map(h5jive_data::RgbPreset::label)
                .collect::<Vec<_>>(),
            [
                "True Color",
                "False Color Vegetation",
                "Agriculture",
                "SWIR Geology",
                "Moisture False Color"
            ]
        );
        assert_eq!(
            (settings.spectral.lower, settings.spectral.upper),
            (2.0, 98.0)
        );
        settings.heatmap_max_cells = 2;
        let file = File::open_with_options(
            &path,
            OpenOptions {
                spectral: settings.spectral.options(),
                ..OpenOptions::default()
            },
        )
        .unwrap();
        let rgb = file
            .derived_views()
            .into_iter()
            .find(|recipe| recipe.label() == "True Color [2, 1, 0]")
            .unwrap();
        assert_eq!(rgb.operation_id(), "rgb_named");
        assert_eq!(
            rgb.arguments()
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>(),
            ["True Color", "2", "1", "0"]
        );
        assert_eq!(rgb.semantics(), Some(DerivedSemantics::Rgb));
        let selection = Selection {
            file: 0,
            path: rgb.path(),
        };
        let mut app = App {
            session: SessionState::new(
                vec![file],
                &[(path.clone(), None)],
                Some(selection.clone()),
            ),
            workspace: WorkspaceState::new(&settings),
            dataset: DatasetState::new(),
            metadata: MetadataState::default(),
            pane: PaneState::new(&settings, ViewMode::Slice2d),
            resource_monitor: ResourceMonitor::new(),
            gpu_initialized: Arc::new(AtomicBool::new(false)),
            wayland_session: false,
            forwarded_x11: false,
            display_backend: None,
            settings,
        };
        let mut context = dear_app::imgui::Context::create();
        context.set_ini_filename(None::<String>).unwrap();
        context.io_mut().set_display_size([1200.0, 900.0]);
        context.io_mut().set_delta_time(1.0 / 60.0);
        context
            .font_atlas()
            .try_claim_legacy_renderer()
            .unwrap()
            .build();
        let plot_context = PlotContext::create(&context);
        for _ in 0..200 {
            let ui = context.frame();
            let plot = plot_context.get_plot_ui(ui);
            ui.window("Virtual RGB test")
                .size([1100.0, 800.0], Condition::Always)
                .build(|| app.draw_data_view(ui, &plot, &plot_context));
            context.end_frame();
            if let Some((key, result)) = app.pane.spectral.job.poll("RGB test worker stopped") {
                app.pane.spectral.cache = Some((key, result));
            }
            if app.pane.spectral.cache.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        let (_, result) = app
            .pane
            .spectral
            .cache
            .as_ref()
            .expect("RGB worker completed");
        let image = result.as_ref().unwrap();
        assert!(image.samples.values.len() <= 2);
        assert_eq!(image.rgba.len(), image.samples.values.len() * 4);
        let key = app.pane.spectral.cache.as_ref().unwrap().0.clone();
        app.pane
            .spectral
            .job
            .start(key, |_| Err("cancelled test job".into()));
        app.switch_view(ViewMode::Data);
        assert!(!app.pane.spectral.job.is_busy());
        app.clear_selected_dataset_views();
        assert!(app.pane.spectral.cache.is_none());
        drop(app);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
