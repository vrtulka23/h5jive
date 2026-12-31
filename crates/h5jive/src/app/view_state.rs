//! State groups owned by the application shell.
use super::update::{ReleaseInfo, UpdateCheckRequest, UpdateInstallRequest};
use super::view_gpu::ViewTexture;
use super::*;
use crate::platform::update::InstallOutcome;
use crate::rendering::{
    earth::{EarthBackgroundImage, EarthDetailRequest},
    textures::RegisteredTexture,
    volume::VolumeRotation,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SectionHelpDetails {
    Browser,
    Inspector(ViewMode),
    Plugin(&'static str),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum DualViewMode {
    Split,
    Mirror,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum DetailsTab {
    #[default]
    File,
    Attributes,
    Statistics,
    Distribution,
    Coordinates,
}

impl DetailsTab {
    pub(super) const ALL: [Self; 5] = [
        Self::File,
        Self::Attributes,
        Self::Statistics,
        Self::Distribution,
        Self::Coordinates,
    ];

    pub(super) fn title(self) -> &'static str {
        match self {
            Self::File => "File",
            Self::Attributes => "Attributes",
            Self::Statistics => "Statistics",
            Self::Distribution => "Distribution",
            Self::Coordinates => "Coordinates",
        }
    }
}

/// Loaded files, selection, file dialogs, and session-scoped notices.
pub(super) struct SessionState {
    pub(super) files: Vec<File>,
    pub(super) file_paths: Vec<PathBuf>,
    pub(super) file_revisions: [u64; 2],
    pub(super) file_path_inputs: [String; 2],
    pub(super) notices: NoticeCenter,
    pub(super) plugin_write_job:
        BackgroundJob<PluginLoadingTask, (Result<String, String>, Option<CompletedFileMutation>)>,
    pub(super) file_open_jobs: [BackgroundJob<PathBuf, File>; 2],
    pub(super) pending_browser_b: Option<PathBuf>,
    pub(super) file_picker: Option<FilePickerState>,
    pub(super) file_drop: FileDropState,
    pub(super) export_dialog: Option<ExportDialog>,
    pub(super) export_recipe_dialog: Option<crate::app::recipe::ExportRecipeDialog>,
    pub(super) pending_export: Option<PendingExport>,
    pub(super) screenshot: Option<screenshots::ScreenshotRun>,
    pub(super) selection: Option<Selection>,
    pub(super) tree_tab: usize,
    pub(super) tree_tab_request: Option<usize>,
    pub(super) queued_selection: Option<Selection>,
}

impl SessionState {
    pub(super) fn new(
        files: Vec<File>,
        inputs: &[(PathBuf, Option<String>)],
        selection: Option<Selection>,
    ) -> Self {
        let tree_tab = selection
            .as_ref()
            .map_or(0, |selected| selected.file.min(1));
        let tree_tab_request = selection.as_ref().map(|selected| selected.file);
        let file_paths = inputs
            .iter()
            .map(|(path, _)| canonical_path(path))
            .collect::<Vec<_>>();
        let file_path_inputs = [
            file_paths
                .first()
                .map_or_else(String::new, |path| display_path(path)),
            file_paths
                .get(1)
                .map_or_else(String::new, |path| display_path(path)),
        ];
        Self {
            files,
            file_paths,
            file_revisions: [0; 2],
            file_path_inputs,
            notices: NoticeCenter::default(),
            plugin_write_job: BackgroundJob::default(),
            file_open_jobs: std::array::from_fn(|_| BackgroundJob::default()),
            pending_browser_b: None,
            file_picker: None,
            file_drop: FileDropState::default(),
            export_dialog: None,
            export_recipe_dialog: None,
            pending_export: None,
            screenshot: None,
            selection,
            tree_tab,
            tree_tab_request,
            queued_selection: None,
        }
    }
}

/// Active workspace, view selection, navigation, and help flags.
pub(super) struct WorkspaceState {
    pub(super) view_selector_height: f32,
    pub(super) workspace_mode: WorkspaceMode,
    pub(super) plugins: plugins::PluginLab,
    pub(super) dataset_browser: DatasetBrowser,
    pub(super) loading_seen: HashMap<String, Instant>,
    pub(super) dual_view: Option<DualViewState>,
    pub(super) dual_selections: [Option<Selection>; 2],
    pub(super) dual_views: [Option<ViewMode>; 2],
    pub(super) mirror_selections: [[Option<Selection>; 2]; 2],
    pub(super) mirror_file: usize,
    pub(super) dual_split_fraction: f32,
    pub(super) sidebar_width: f32,
    pub(super) details_panel_fraction: f32,
    pub(super) show_about: bool,
    pub(super) show_section_help: bool,
    pub(super) section_help_topic: Option<(&'static str, &'static str)>,
    pub(super) section_help_details: Option<SectionHelpDetails>,
    pub(super) show_dataset_registration_help: bool,
    pub(super) show_dip_override_help: bool,
    pub(super) show_appearance_help: bool,
    pub(super) show_earth_background_download: bool,
    pub(super) earth_background_download_job:
        BackgroundJob<EarthBackgroundDownloadRequest, EarthBackgroundDownload>,
    pub(super) updater: UpdaterState,
}

impl WorkspaceState {
    pub(super) fn new(settings: &Settings) -> Self {
        Self {
            view_selector_height: settings.view_button_height
                + 2.0 * PLOT_BUTTON_HEIGHT
                + PANEL_GAP
                + 2.0 * settings.view_button_gap
                + 9.0,
            workspace_mode: WorkspaceMode::DataInspector,
            plugins: plugins::PluginLab::default(),
            dataset_browser: DatasetBrowser::new(&settings.dataset_sources),
            loading_seen: HashMap::new(),
            dual_view: None,
            dual_selections: [None, None],
            dual_views: [None, None],
            mirror_selections: [[None, None], [None, None]],
            mirror_file: 0,
            dual_split_fraction: settings.dual_split_fraction,
            sidebar_width: settings.sidebar_width,
            details_panel_fraction: settings.details_panel_fraction,
            show_about: false,
            show_section_help: false,
            section_help_topic: None,
            section_help_details: None,
            show_dataset_registration_help: false,
            show_dip_override_help: false,
            show_appearance_help: false,
            show_earth_background_download: false,
            earth_background_download_job: BackgroundJob::default(),
            updater: UpdaterState::default(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) enum UpdateStatus {
    #[default]
    Idle,
    Checking,
    UpToDate {
        version: String,
    },
    Available {
        tag: String,
        version: String,
    },
    Installing {
        version: String,
    },
    Installed {
        version: String,
    },
    Deferred {
        version: String,
    },
    Failed,
}

#[derive(Default)]
pub(super) struct UpdaterState {
    pub(super) status: UpdateStatus,
    pub(super) release_url: Option<String>,
    pub(super) check_job: BackgroundJob<UpdateCheckRequest, ReleaseInfo>,
    pub(super) install_job: BackgroundJob<UpdateInstallRequest, InstallOutcome>,
    pub(super) startup_check_started: bool,
}

/// Selected dataset metadata, inspector caches, edits, and search state.
#[derive(Default)]
pub(super) struct DatasetState {
    pub(super) details_key: Option<Selection>,
    pub(super) details_default_pending: bool,
    pub(super) details_tab: DetailsTab,
    pub(super) statistics_cache:
        HashMap<(Selection, DatasetVersion), Result<DatasetAnalysis, String>>,
    pub(super) statistics_job: BackgroundJob<(Selection, DatasetVersion), DatasetAnalysis>,
    pub(super) attributes_cache: Option<Result<Vec<AttributeValue>, String>>,
    pub(super) tree_geolocation_cache: HashMap<(usize, String), Option<Geolocation>>,
    pub(super) tree_label_cache: HashMap<(usize, String), Result<DatasetLabelMetadata, String>>,
    pub(super) pending_cell_edits: HashMap<CellKey, PendingCellEdit>,
    pub(super) cell_editor: Option<CellEditor>,
    pub(super) cell_edit_job: Option<CellEditJob>,
    pub(super) bulk_replace_job: Option<BulkReplaceJob>,
}

impl DatasetState {
    pub(super) fn new() -> Self {
        Self {
            details_default_pending: true,
            ..Self::default()
        }
    }
}

#[derive(Default)]
pub(super) struct MetadataState {
    pub(super) selection: Option<Selection>,
    pub(super) snapshot: Option<Result<MetadataSnapshot, String>>,
    pub(super) load_job: BackgroundJob<Selection, MetadataSnapshot>,
    pub(super) edit_job:
        Option<BackgroundJob<Selection, (Result<(), String>, CompletedFileMutation)>>,
    pub(super) selected_attribute: Option<String>,
    pub(super) creating_attribute: bool,
    pub(super) new_name: String,
    pub(super) new_value: String,
    pub(super) new_kind: usize,
    pub(super) new_array: bool,
    pub(super) editor_height: f32,
    pub(super) validation: Option<String>,
    pub(super) pending_delete: Option<PendingMetadataDelete>,
}

#[derive(Clone)]
pub(super) struct PendingMetadataDelete {
    pub(super) selection: Selection,
    pub(super) deletion: MetadataDelete,
}

/// 2D heatmap and slice state.
#[derive(Default)]
pub(super) struct HeatmapState {
    pub(super) cache: Option<(HeatmapKey, Result<Arc<HeatmapImage>, String>)>,
    pub(super) tiles: Vec<(HeatmapKey, Arc<HeatmapImage>)>,
    pub(super) tile_job: BackgroundJob<HeatmapKey, HeatmapImage>,
    pub(super) refine_generation: Arc<AtomicU64>,
    pub(super) navigation_at: Option<Instant>,
    pub(super) overview_cache: Option<(HeatmapOverviewKey, Result<HeatmapImage, String>)>,
    pub(super) overview_job: BackgroundJob<HeatmapOverviewKey, HeatmapImage>,
    pub(super) view_overview_cache: Option<(HeatmapOverviewKey, Result<HeatmapImage, String>)>,
    pub(super) view_overview_job: BackgroundJob<HeatmapOverviewKey, HeatmapImage>,
    pub(super) range_cache: Option<(HeatmapRangeKey, Result<ColorRanges, String>)>,
    pub(super) tick_view: Option<(HeatmapRangeKey, [f64; 4])>,
    pub(super) range_job: BackgroundJob<HeatmapRangeKey, ColorRanges>,
    pub(super) nav_override: Option<(HeatmapRangeKey, [f64; 4])>,
    pub(super) draft_slice: Option<TableSlice>,
    pub(super) applied_slice: Option<TableSlice>,
    pub(super) slice_footer_height: f32,
    pub(super) log_scale: bool,
    pub(super) colorbar: ColorbarState,
    pub(super) resolution: ResolutionState,
    pub(super) resolution_applied: Option<(ResolutionMode, usize)>,
}

impl HeatmapState {
    pub(super) fn new(settings: &Settings) -> Self {
        Self {
            slice_footer_height: 150.0,
            log_scale: settings.view_defaults.heatmap_log_scale,
            resolution: ResolutionState::new(
                settings.view_defaults.heatmap_resolution.mode,
                settings.view_defaults.heatmap_resolution.fixed_percent,
            ),
            ..Self::default()
        }
    }
}

/// 1D profile state.
#[derive(Default)]
pub(super) struct ProfileState {
    pub(super) cache: Option<(ProfileKey, Result<Arc<ProfileData>, String>)>,
    pub(super) full_cache: Option<(ProfileKey, Arc<ProfileData>)>,
    pub(super) job: ProgressJob<ProfileKey, Arc<ProfileData>, Arc<ProfileData>>,
    pub(super) draft_slice: Option<ProfileSlice>,
    pub(super) applied_slice: Option<ProfileSlice>,
    pub(super) footer_height: f32,
    pub(super) navigation: ProfileNavigation,
    pub(super) log_scale: bool,
    pub(super) resolution: ResolutionState,
}

impl ProfileState {
    pub(super) fn new(settings: &Settings) -> Self {
        Self {
            footer_height: 170.0,
            log_scale: settings.view_defaults.profile_log_scale,
            resolution: ResolutionState::new(
                settings.view_defaults.profile_resolution.mode,
                settings.view_defaults.profile_resolution.fixed_percent,
            ),
            ..Self::default()
        }
    }
}

/// 3D volume data, raster jobs, and camera controls.
pub(super) struct VolumeState {
    pub(super) cache: Option<(VolumeKey, Result<Arc<ExactVolumeData>, String>)>,
    pub(super) overview_cache: Option<(VolumeKey, Result<Arc<ExactVolumeData>, String>)>,
    pub(super) refined_cache: Vec<(VolumeKey, Arc<ExactVolumeData>)>,
    pub(super) job: BackgroundJob<VolumeKey, Arc<ExactVolumeData>>,
    pub(super) refine_generation: Arc<AtomicU64>,
    pub(super) raster_generation: Arc<AtomicU64>,
    pub(super) navigation_at: Option<Instant>,
    pub(super) raster: Option<(VolumeRasterKey, RegisteredTexture<ViewTexture>)>,
    pub(super) overview_raster: Option<(VolumeRasterKey, RegisteredTexture<ViewTexture>)>,
    pub(super) raster_job: Option<VolumeRasterJob>,
    pub(super) raster_cancelled: Option<VolumeRasterKey>,
    pub(super) draft_slice: Option<VolumeSlice>,
    pub(super) applied_slice: Option<VolumeSlice>,
    pub(super) draft_opacity: f32,
    pub(super) opacity: f32,
    pub(super) log_scale: bool,
    pub(super) projection: Option<VolumeProjection>,
    pub(super) axis_corner: [f32; 3],
    pub(super) rotation: VolumeRotation,
    pub(super) zoom: f32,
    pub(super) pan: [f32; 2],
    pub(super) range_drag: Option<(usize, bool)>,
    pub(super) footer_height: f32,
    pub(super) visibility: ValueVisibility,
    pub(super) colorbar: ColorbarState,
    pub(super) resolution: ResolutionState,
    pub(super) resolution_policy: Option<(ResolutionMode, usize)>,
}

impl VolumeState {
    pub(super) fn new(settings: &Settings) -> Self {
        Self {
            cache: None,
            overview_cache: None,
            refined_cache: Vec::new(),
            job: BackgroundJob::default(),
            refine_generation: Arc::new(AtomicU64::new(0)),
            raster_generation: Arc::new(AtomicU64::new(0)),
            navigation_at: None,
            raster: None,
            overview_raster: None,
            raster_job: None,
            raster_cancelled: None,
            draft_slice: None,
            applied_slice: None,
            draft_opacity: settings.view_defaults.volume_opacity,
            opacity: settings.view_defaults.volume_opacity,
            log_scale: settings.view_defaults.volume_log_scale,
            projection: Some(VolumeProjection::Isometric),
            axis_corner: [0.5; 3],
            rotation: VolumeRotation::from_angles(0.65, 0.45),
            zoom: 1.0,
            pan: [0.0, 0.0],
            range_drag: None,
            footer_height: 260.0,
            visibility: ValueVisibility {
                encoding: settings.value_encoding,
                fill: false,
                ..ValueVisibility::default()
            },
            colorbar: ColorbarState::default(),
            resolution: ResolutionState::new(
                settings.view_defaults.volume_resolution.mode,
                settings.view_defaults.volume_resolution.fixed_percent,
            ),
            resolution_policy: None,
        }
    }
}

/// Map and globe caches, controls, projection, and globe camera.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct GeoMapJobKey {
    pub(super) key: MapKey,
    pub(super) overview: bool,
}

pub(super) struct GeoState {
    pub(super) map_cache: Option<(MapKey, Result<MapData, String>)>,
    pub(super) map_preview_cache: Option<(MapKey, Result<MapData, String>)>,
    pub(super) map_job: ProgressJob<GeoMapJobKey, (MapData, Option<Arc<Region>>), MapData>,
    pub(super) map_overview_cache: Option<(MapKey, Result<MapData, String>)>,
    pub(super) map_plane: Option<(MapPlaneKey, Arc<Region>)>,
    pub(super) map_load_generation: Arc<AtomicU64>,
    pub(super) visibility: ValueVisibility,
    // Keep scalar and RGB filter choices independent while visibility holds the active set.
    other_visibility: ValueVisibility,
    visibility_is_rgb: bool,
    pub(super) map_controls: GeoViewControls,
    pub(super) globe_controls: GeoViewControls,
    pub(super) selected_pics: usize,
    pub(super) selected_site_group: Option<String>,
    pub(super) map_viewport: MapViewport,
    pub(super) map_footer_height: f32,
    pub(super) globe_footer_height: f32,
    pub(super) earth_texture: Option<EarthTexture>,
    pub(super) earth_texture_limit: u32,
    pub(super) earth_background_job: BackgroundJob<EarthDetailRequest, EarthBackgroundImage>,
    pub(super) earth_detail_failed_path: Option<PathBuf>,
    pub(super) earth_detail_loaded_request: Option<EarthDetailRequest>,
    pub(super) earth_source_size: Option<(PathBuf, u32, u32)>,
    pub(super) earth_background_warned: bool,
    pub(super) globe_yaw: f32,
    pub(super) globe_pitch: f32,
    pub(super) globe_zoom: f32,
    pub(super) globe_auto_fit: bool,
    pub(super) globe_auto_center_source: Option<(usize, String)>,
    pub(super) globe_auto_center_pending: bool,
    pub(super) globe_rotation: Option<GlobeRotation>,
    pub(super) map_auto_fit_source: Option<(usize, String)>,
    pub(super) map_auto_fit_pending: bool,
    pub(super) map_auto_fit: bool,
    pub(super) map_log_scale: bool,
    pub(super) globe_log_scale: bool,
    pub(super) map_colorbar: ColorbarState,
    pub(super) globe_colorbar: ColorbarState,
    pub(super) satellite_animation: SatelliteAnimationState,
    pub(super) resolution: ResolutionState,
    pub(super) resolution_policy: Option<(ResolutionMode, usize)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct SatelliteAnimationKey {
    pub(super) file: usize,
    pub(super) revision: u64,
    pub(super) path: String,
    pub(super) geometry: SatelliteGeometry,
    pub(super) max_samples: usize,
    pub(super) sampling: h5jive_data::SatelliteSampling,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct SatelliteInspectionKey {
    pub(super) source: SatelliteAnimationKey,
    pub(super) scanline: usize,
    pub(super) pixel: usize,
}

pub(super) struct SatelliteAnimationState {
    pub(super) inspection_job: BackgroundJob<SatelliteInspectionKey, SatelliteTrack>,
    pub(super) inspection_cache: Option<(SatelliteInspectionKey, Result<SatelliteTrack, String>)>,
    pub(super) inspection_key: Option<SatelliteInspectionKey>,
    pub(super) inspection_active: bool,
    pub(super) details_expanded: bool,
    pub(super) scanline_input: String,
    pub(super) pixel_input: String,
    pub(super) inspection_inputs_dirty: bool,
    pub(super) cache: Option<(SatelliteAnimationKey, Result<SatelliteTrack, String>)>,
    pub(super) job: BackgroundJob<SatelliteAnimationKey, SatelliteTrack>,
    pub(super) generation: Arc<AtomicU64>,
    pub(super) key: Option<SatelliteAnimationKey>,
    pub(super) activated: bool,
    pub(super) panel_open: bool,
    pub(super) badge_rect: Option<[f32; 4]>,
    pub(super) panel_rect: Option<[f32; 4]>,
    pub(super) playing: bool,
    pub(super) progress: f32,
    pub(super) last_tick: Option<Instant>,
}

impl Default for SatelliteAnimationState {
    fn default() -> Self {
        Self {
            inspection_job: BackgroundJob::default(),
            inspection_cache: None,
            inspection_key: None,
            inspection_active: false,
            details_expanded: false,
            scanline_input: "0".into(),
            pixel_input: "0".into(),
            inspection_inputs_dirty: false,
            cache: None,
            job: BackgroundJob::default(),
            generation: Arc::new(AtomicU64::new(0)),
            key: None,
            activated: false,
            panel_open: false,
            badge_rect: None,
            panel_rect: None,
            playing: false,
            progress: 0.0,
            last_tick: None,
        }
    }
}

impl SatelliteAnimationState {
    pub(super) fn sync_inspection_inputs(&mut self, scanline: usize, pixel: usize) {
        if !self.inspection_inputs_dirty {
            self.scanline_input = scanline.to_string();
            self.pixel_input = pixel.to_string();
        }
    }

    pub(super) fn select_preview(&mut self) {
        self.inspection_job.reset();
        self.inspection_key = None;
        self.inspection_active = false;
        self.inspection_inputs_dirty = false;
    }

    pub(super) fn reset_inspection(&mut self) {
        self.select_preview();
        self.inspection_cache = None;
        self.scanline_input = "0".into();
        self.pixel_input = "0".into();
    }

    pub(super) fn display_track(&self) -> Option<&SatelliteTrack> {
        if self.inspection_active {
            self.inspection_cache
                .as_ref()
                .filter(|(key, _)| self.key.as_ref() == Some(&key.source))
                .and_then(|(_, result)| result.as_ref().ok())
        } else {
            self.track()
        }
    }

    pub(super) fn display_progress(&self) -> f32 {
        if self.inspection_active {
            0.0
        } else {
            self.progress
        }
    }

    pub(super) fn reset_track(&mut self) {
        self.reset_inspection();
        self.job.reset();
        self.cache = None;
        self.key = None;
        self.progress = 0.0;
        self.playing = false;
        self.last_tick = None;
        self.generation.fetch_add(1, Ordering::Relaxed);
    }

    pub(super) fn reset_all(&mut self) {
        self.reset_track();
        self.activated = false;
        self.panel_open = false;
        self.clear_rects();
    }

    pub(super) fn close_panel(&mut self) {
        self.activated = false;
        self.panel_open = false;
        self.clear_rects();
        self.playing = false;
        self.last_tick = None;
        if self.job.is_busy() {
            self.job.reset();
        }
        if self.inspection_job.is_busy() {
            self.inspection_job.reset();
        }
    }

    pub(super) fn clear_rects(&mut self) {
        self.badge_rect = None;
        self.panel_rect = None;
    }

    pub(super) fn has_state(&self) -> bool {
        self.activated
            || self.panel_open
            || self.key.is_some()
            || self.cache.is_some()
            || self.job.is_busy()
    }

    pub(super) fn is_running(&self) -> bool {
        self.playing && self.panel_open && self.track().is_some()
    }

    pub(super) fn track(&self) -> Option<&SatelliteTrack> {
        self.cache
            .as_ref()
            .filter(|(cached, _)| self.key.as_ref() == Some(cached))
            .and_then(|(_, result)| result.as_ref().ok())
    }
}

impl GeoState {
    pub(super) fn select_rgb_visibility(&mut self, rgb: bool) {
        if self.visibility_is_rgb != rgb {
            std::mem::swap(&mut self.visibility, &mut self.other_visibility);
            self.visibility_is_rgb = rgb;
        }
    }

    pub(super) fn new(settings: &Settings) -> Self {
        Self {
            map_cache: None,
            map_preview_cache: None,
            map_job: ProgressJob::default(),
            map_overview_cache: None,
            map_plane: None,
            map_load_generation: Arc::new(AtomicU64::new(0)),
            visibility: ValueVisibility {
                encoding: settings.value_encoding,
                fill: false,
                ..ValueVisibility::default()
            },
            other_visibility: ValueVisibility {
                encoding: settings.value_encoding,
                nan: settings.rgb.show_missing,
                positive_inf: settings.rgb.show_missing,
                negative_inf: settings.rgb.show_missing,
                fill: settings.rgb.show_missing,
                ..ValueVisibility::default()
            },
            visibility_is_rgb: false,
            map_controls: GeoViewControls::new(
                settings.map_show_pics,
                settings.view_defaults.map_opacity,
            ),
            globe_controls: GeoViewControls::new(
                settings.map_show_pics,
                settings.view_defaults.globe_opacity,
            ),
            selected_pics: 0,
            selected_site_group: None,
            map_viewport: MapViewport::default(),
            map_footer_height: 0.0,
            globe_footer_height: 0.0,
            earth_texture: None,
            earth_texture_limit: wgpu::Limits::default().max_texture_dimension_2d,
            earth_background_job: BackgroundJob::default(),
            earth_detail_failed_path: None,
            earth_detail_loaded_request: None,
            earth_source_size: None,
            earth_background_warned: false,
            globe_yaw: 0.0,
            globe_pitch: 0.0,
            globe_zoom: 1.0,
            globe_auto_fit: true,
            globe_auto_center_source: None,
            globe_auto_center_pending: false,
            globe_rotation: None,
            map_auto_fit_source: None,
            map_auto_fit_pending: false,
            map_auto_fit: true,
            map_log_scale: settings.view_defaults.map_log_scale,
            globe_log_scale: settings.view_defaults.globe_log_scale,
            map_colorbar: ColorbarState::default(),
            globe_colorbar: ColorbarState::default(),
            satellite_animation: SatelliteAnimationState::default(),
            resolution: ResolutionState::new(
                settings.view_defaults.map_resolution.mode,
                settings.view_defaults.map_resolution.fixed_percent,
            ),
            resolution_policy: None,
        }
    }
}

/// Controls, caches, and jobs that belong to one side of a dual view.
///
/// The active pane lives in `App::pane`. The other pane stores the same type
/// and swaps it in for its render pass, keeping the two panes independent.
pub(super) struct PaneState {
    pub(super) plot: PlotState,
    pub(super) presentation: super::inspector::presentation::PresentationState,
    pub(super) spectrum: super::inspector::views::spectrum::SpectrumState,
    pub(super) rgb: super::inspector::views::rgb::RgbState,
    pub(super) view: ViewMode,
    pub(super) view_rect: [f32; 4],
    pub(super) figure_rect: [f32; 4],
    pub(super) figure_legend_rect: Option<[f32; 4]>,
    pub(super) view_load_generation: Arc<AtomicU64>,
    pub(super) selection_key: Option<Selection>,
    pub(super) numeric_packing: Option<h5jive_data::NumericPacking>,
    pub(super) axis_names: Vec<String>,
    pub(super) coordinate_controls: Vec<CoordinateControlLabel>,
    pub(super) label_metadata: DatasetLabelMetadata,
    pub(super) readonly_metadata: Option<(
        Selection,
        DatasetVersion,
        Result<Vec<h5jive_data::AttributeValue>, String>,
    )>,
    pub(super) draft_table: Option<TableSlice>,
    pub(super) applied_table: Option<TableSlice>,
    pub(super) table_column_page: usize,
    pub(super) table_footer_height: f32,
    pub(super) table_scroll_to_row: Option<usize>,
    pub(super) table_scroll_to_column: Option<usize>,
    pub(super) find_replace_dialog: Option<FindReplaceDialog>,
    pub(super) region_cache: Vec<(RegionKey, Arc<Result<Region, String>>)>,
    pub(super) table_reads: super::inspector::table_reads::TableReads,
    pub(super) coordinates_cache: Option<Result<Vec<CoordinateAxis>, String>>,
    pub(super) auxiliary_coordinates_cache: Option<Result<Vec<AuxiliaryCoordinate>, String>>,
    pub(super) coordinate_value_cache: HashMap<(usize, usize), Option<String>>,
    pub(super) value_visibility: ValueVisibility,
    pub(super) hover_tip: HoverTooltipState,
    pub(super) heatmap: HeatmapState,
    pub(super) profile: ProfileState,
    pub(super) volume: VolumeState,
    pub(super) geo: GeoState,
}

impl PaneState {
    pub(super) fn new(settings: &Settings, view: ViewMode) -> Self {
        Self {
            presentation: super::inspector::presentation::PresentationState::new(settings),
            plot: PlotState::new(settings),
            rgb: super::inspector::views::rgb::RgbState::new(settings),
            spectrum: super::inspector::views::spectrum::SpectrumState::default(),
            view,
            view_rect: [0.0; 4],
            figure_rect: [0.0; 4],
            figure_legend_rect: None,
            view_load_generation: Arc::new(AtomicU64::new(0)),
            selection_key: None,
            numeric_packing: None,
            axis_names: Vec::new(),
            coordinate_controls: Vec::new(),
            label_metadata: DatasetLabelMetadata::default(),
            readonly_metadata: None,
            draft_table: None,
            applied_table: None,
            table_column_page: 0,
            table_footer_height: 150.0,
            table_scroll_to_row: None,
            table_scroll_to_column: None,
            find_replace_dialog: None,
            region_cache: Vec::new(),
            table_reads: super::inspector::table_reads::TableReads::default(),
            coordinates_cache: None,
            auxiliary_coordinates_cache: None,
            coordinate_value_cache: HashMap::new(),
            value_visibility: ValueVisibility {
                encoding: settings.value_encoding,
                fill: false,
                ..ValueVisibility::default()
            },
            hover_tip: HoverTooltipState::default(),
            heatmap: HeatmapState::new(settings),
            profile: ProfileState::new(settings),
            volume: VolumeState::new(settings),
            geo: GeoState::new(settings),
        }
    }
}

/// Inactive dual-view pane state, paired with `App::pane`.
pub(super) struct PaneViewState {
    pub(super) selection: Option<Selection>,
    pane: PaneState,
}

impl PaneViewState {
    pub(super) fn new(settings: &Settings, view: ViewMode) -> Self {
        Self {
            selection: None,
            pane: PaneState::new(settings, view),
        }
    }

    pub(super) fn view(&self) -> ViewMode {
        self.pane.view
    }

    #[cfg(test)]
    pub(super) fn state(&self) -> &PaneState {
        &self.pane
    }

    pub(super) fn swap_with_app(&mut self, app: &mut App) {
        std::mem::swap(&mut self.pane, &mut app.pane);
    }

    pub(super) fn jobs_busy(&self) -> bool {
        self.rgb_busy()
            || self.pane.spectrum.job.is_busy()
            || self.pane.spectrum.export_job.is_busy()
            || self.pane.spectrum.availability_busy()
            || self.pane.table_reads.is_busy()
            || self.pane.heatmap.overview_job.is_busy()
            || self.pane.heatmap.view_overview_job.is_busy()
            || self.pane.profile.job.is_busy()
            || self.pane.plot.job.is_busy()
            || self.pane.volume.raster_job.is_some()
            || self.pane.geo.map_job.is_busy()
            || self.pane.geo.satellite_animation.job.is_busy()
            || self.pane.geo.satellite_animation.inspection_job.is_busy()
            || self.pane.geo.earth_background_job.is_busy()
    }

    pub(super) fn table_reads_busy(&self) -> bool {
        self.pane.table_reads.is_busy()
    }

    pub(super) fn rgb_busy(&self) -> bool {
        self.pane.rgb.job.is_busy()
    }

    pub(super) fn spectrum_export_busy(&self) -> bool {
        self.pane.spectrum.export_job.is_busy()
    }

    pub(super) fn spectrum_busy(&self) -> bool {
        self.pane.spectrum.job.is_busy()
    }

    pub(super) fn globe_rotating(&self) -> bool {
        self.pane.geo.globe_rotation.is_some()
    }

    pub(super) fn satellite_playing(&self) -> bool {
        self.pane.geo.satellite_animation.is_running()
    }

    pub(super) fn hover_tip_deadline(&self, delay: Duration) -> Option<Instant> {
        self.pane
            .hover_tip
            .deadline(delay)
            .into_iter()
            .chain(self.pane.spectrum.hover_deadline(delay))
            .min()
    }

    #[cfg(test)]
    pub(super) fn geo_mut(&mut self) -> &mut GeoState {
        &mut self.pane.geo
    }

    #[cfg(test)]
    pub(super) fn geo(&self) -> &GeoState {
        &self.pane.geo
    }

    pub(super) fn navigation_deadlines(
        &self,
        profile_delay: Duration,
    ) -> impl Iterator<Item = Instant> {
        [
            self.pane.rgb.navigation_at(),
            self.pane.heatmap.navigation_at,
            self.pane.volume.navigation_at,
        ]
        .into_iter()
        .flatten()
        .map(|activity| activity + REFINEMENT_IDLE)
        .chain(
            self.pane
                .profile
                .navigation
                .changed_at
                .map(|activity| activity + profile_delay),
        )
    }
}

pub(super) struct DualViewState {
    pub(super) active: usize,
    pub(super) inactive: Option<PaneViewState>,
    pub(super) selections: [Option<Selection>; 2],
    pub(super) mode: DualViewMode,
    pub(super) mirror_file: usize,
}

impl DualViewState {
    pub(super) fn pane_file(&self, pane: usize) -> usize {
        match self.mode {
            DualViewMode::Split => pane,
            DualViewMode::Mirror => self.mirror_file,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn geospatial_visibility_starts_with_fill_disabled() {
        let settings = Settings::load().unwrap();
        let geo = GeoState::new(&settings);
        assert!(!geo.visibility.fill);
        assert!(geo.visibility.positive);
        assert!(geo.visibility.zero);
        assert!(geo.visibility.negative);
        assert!(geo.visibility.nan);
        assert!(geo.visibility.positive_inf);
        assert!(geo.visibility.negative_inf);
        assert_eq!(geo.visibility.encoding, settings.value_encoding);
    }

    #[test]
    fn rgb_geospatial_visibility_hides_missing_and_preserves_independent_filter_choices() {
        let settings = Settings::for_screenshot("").unwrap();
        let mut geo = GeoState::new(&settings);
        let scalar_visibility = geo.visibility;
        geo.select_rgb_visibility(true);
        assert!(!geo.visibility.nan);
        assert!(!geo.visibility.fill);
        assert!(!geo.visibility.positive_inf);
        assert!(!geo.visibility.negative_inf);
        assert!(geo.visibility.positive && geo.visibility.zero && geo.visibility.negative);
        assert!(!geo
            .visibility
            .allows_class(f64::NAN, Some(SpecialValue::Nan)));
        assert!(!geo.visibility.allows_class(0.0, Some(SpecialValue::Fill)));
        geo.visibility.nan = true;
        geo.select_rgb_visibility(true);
        assert!(
            geo.visibility.nan,
            "Repeated frames must retain the user's NaN switch"
        );
        geo.select_rgb_visibility(false);
        assert_eq!(geo.visibility, scalar_visibility);
        geo.visibility.positive = false;
        geo.select_rgb_visibility(true);
        assert!(geo.visibility.nan && geo.visibility.positive);
        assert!(!geo.visibility.fill);
        geo.select_rgb_visibility(false);
        assert!(!geo.visibility.positive);

        let settings = Settings::for_screenshot("viewer.rgb.show_missing = true\n").unwrap();
        let mut geo = GeoState::new(&settings);
        geo.select_rgb_visibility(true);
        assert!(geo.visibility.all_enabled());
    }

    #[test]
    fn two_dimensional_visibility_starts_with_fill_disabled() {
        let settings = Settings::load().unwrap();
        let active = PaneState::new(&settings, ViewMode::Slice2d);
        let inactive = PaneViewState::new(&settings, ViewMode::Slice2d);
        for visibility in [active.value_visibility, inactive.pane.value_visibility] {
            assert!(!visibility.fill);
            assert!(visibility.positive);
            assert!(visibility.zero);
            assert!(visibility.negative);
            assert!(visibility.nan);
            assert!(visibility.positive_inf);
            assert!(visibility.negative_inf);
            assert_eq!(visibility.encoding, settings.value_encoding);
        }
    }

    #[test]
    fn satellite_animation_reset_invalidates_track_and_playback() {
        let mut state = SatelliteAnimationState::default();
        state.activated = true;
        state.panel_open = true;
        state.playing = true;
        state.progress = 0.5;
        state.inspection_active = true;
        state.inspection_inputs_dirty = true;
        state.scanline_input = "123".into();
        state.pixel_input = "42".into();
        state.last_tick = Some(Instant::now());
        let generation = state.generation.load(Ordering::Relaxed);
        state.reset_track();
        assert!(state.cache.is_none());
        assert!(state.key.is_none());
        assert!(state.inspection_cache.is_none());
        assert!(state.inspection_key.is_none());
        assert!(!state.inspection_active);
        assert!(!state.inspection_inputs_dirty);
        assert_eq!(state.scanline_input, "0");
        assert_eq!(state.pixel_input, "0");
        assert!(!state.playing);
        assert_eq!(state.progress, 0.0);
        assert!(state.last_tick.is_none());
        assert_eq!(state.generation.load(Ordering::Relaxed), generation + 1);
        assert!(state.activated);
        assert!(state.panel_open);
        state.reset_all();
        assert!(!state.activated);
        assert!(!state.panel_open);
    }
}
