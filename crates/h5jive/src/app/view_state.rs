//! State groups owned by the application shell.
use super::update::{InstallOutcome, ReleaseInfo, UpdateCheckRequest, UpdateInstallRequest};
use super::*;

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
    pub(super) pending_export: Option<PendingExport>,
    pub(super) view_rect: [f32; 4],
    pub(super) figure_rect: [f32; 4],
    pub(super) figure_legend_rect: Option<[f32; 4]>,
    pub(super) selection: Option<Selection>,
    pub(super) tree_tab_request: Option<usize>,
    pub(super) queued_selection: Option<Selection>,
}

impl SessionState {
    pub(super) fn new(
        files: Vec<File>,
        inputs: &[(PathBuf, Option<String>)],
        selection: Option<Selection>,
    ) -> Self {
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
            pending_export: None,
            view_rect: [0.0; 4],
            figure_rect: [0.0; 4],
            figure_legend_rect: None,
            selection,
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
    pub(super) view: ViewMode,
    pub(super) dual_view: Option<DualViewState>,
    pub(super) dual_selections: [Option<Selection>; 2],
    pub(super) dual_views: [Option<ViewMode>; 2],
    pub(super) mirror_selections: [[Option<Selection>; 2]; 2],
    pub(super) mirror_file: usize,
    pub(super) dual_split_fraction: f32,
    pub(super) view_load_generation: Arc<AtomicU64>,
    pub(super) value_visibility: ValueVisibility,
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
    pub(super) fn new(settings: &Settings, view_override: Option<ViewMode>) -> Self {
        let view = view_override.unwrap_or(settings.default_view);
        Self {
            view_selector_height: 2.0 * settings.view_button_height
                + PANEL_GAP
                + settings.view_button_gap
                + 9.0,
            workspace_mode: WorkspaceMode::DataInspector,
            plugins: plugins::PluginLab::default(),
            dataset_browser: DatasetBrowser::new(&settings.dataset_sources),
            loading_seen: HashMap::new(),
            view,
            dual_view: None,
            dual_selections: [None, None],
            dual_views: [None, None],
            mirror_selections: [[None, None], [None, None]],
            mirror_file: 0,
            dual_split_fraction: settings.dual_split_fraction,
            view_load_generation: Arc::new(AtomicU64::new(0)),
            value_visibility: ValueVisibility {
                encoding: settings.value_encoding,
                fill: false,
                ..ValueVisibility::default()
            },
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
    pub(super) statistics_cache: Option<Result<DatasetStatistics, String>>,
    pub(super) statistics_job: BackgroundJob<(Selection, DatasetVersion), DatasetAnalysis>,
    pub(super) distribution_cache: Option<Result<DatasetDistribution, String>>,
    pub(super) attributes_cache: Option<Result<Vec<AttributeValue>, String>>,
    pub(super) coordinates_cache: Option<Result<Vec<CoordinateAxis>, String>>,
    pub(super) coordinate_value_cache: HashMap<(usize, usize), Option<String>>,
    pub(super) tree_geolocation_cache: HashMap<(usize, String), Option<Geolocation>>,
    pub(super) selection_key: Option<Selection>,
    pub(super) numeric_packing: Option<h5jive_data::NumericPacking>,
    pub(super) axis_names: Vec<String>,
    pub(super) coordinate_controls: Vec<CoordinateControlLabel>,
    pub(super) label_metadata: DatasetLabelMetadata,
    pub(super) tree_label_cache: HashMap<(usize, String), Result<DatasetLabelMetadata, String>>,
    pub(super) region_cache: Vec<(RegionKey, Arc<Result<Region, String>>)>,
    pub(super) pending_cell_edits: HashMap<CellKey, PendingCellEdit>,
    pub(super) cell_editor: Option<CellEditor>,
    pub(super) cell_edit_job: Option<CellEditJob>,
    pub(super) find_replace_dialog: Option<FindReplaceDialog>,
    pub(super) bulk_replace_job: Option<BulkReplaceJob>,
    pub(super) table_scroll_to_row: Option<usize>,
    pub(super) draft_table: Option<TableSlice>,
    pub(super) applied_table: Option<TableSlice>,
    pub(super) table_column_page: usize,
    pub(super) table_footer_height: f32,
}

impl DatasetState {
    pub(super) fn new() -> Self {
        Self {
            details_default_pending: true,
            table_footer_height: 150.0,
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
            log_scale: settings.heatmap_default_log_scale,
            resolution: ResolutionState::new(
                settings.heatmap_resolution_mode,
                settings.heatmap_fixed_resolution_percent,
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
            log_scale: settings.profile_default_log_scale,
            resolution: ResolutionState::new(
                settings.profile_resolution_mode,
                settings.profile_fixed_resolution_percent,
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
    pub(super) raster: Option<(VolumeRasterKey, RegisteredVolumeRaster)>,
    pub(super) overview_raster: Option<(VolumeRasterKey, RegisteredVolumeRaster)>,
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
            draft_opacity: settings.volume_default_opacity,
            opacity: settings.volume_default_opacity,
            log_scale: settings.volume_default_log_scale,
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
                settings.volume_resolution_mode,
                settings.volume_fixed_resolution_percent,
            ),
            resolution_policy: None,
        }
    }
}

/// Map and globe caches, controls, projection, and globe camera.
pub(super) struct GeoState {
    pub(super) map_cache: Option<(MapKey, Result<MapData, String>)>,
    pub(super) map_job: ProgressJob<MapKey, (MapData, Option<Arc<Region>>), MapData>,
    pub(super) map_plane: Option<(MapPlaneKey, Arc<Region>)>,
    pub(super) map_load_generation: Arc<AtomicU64>,
    pub(super) visibility: ValueVisibility,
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
    pub(super) globe_auto_center_source: Option<(usize, String)>,
    pub(super) globe_auto_center_pending: bool,
    pub(super) globe_rotation: Option<GlobeRotation>,
    pub(super) map_auto_fit_source: Option<(usize, String)>,
    pub(super) map_auto_fit_pending: bool,
    pub(super) map_log_scale: bool,
    pub(super) globe_log_scale: bool,
    pub(super) map_colorbar: ColorbarState,
    pub(super) globe_colorbar: ColorbarState,
    pub(super) resolution: ResolutionState,
    pub(super) resolution_policy: Option<(ResolutionMode, usize)>,
}

impl GeoState {
    pub(super) fn new(settings: &Settings) -> Self {
        Self {
            map_cache: None,
            map_job: ProgressJob::default(),
            map_plane: None,
            map_load_generation: Arc::new(AtomicU64::new(0)),
            visibility: ValueVisibility {
                encoding: settings.value_encoding,
                fill: false,
                ..ValueVisibility::default()
            },
            map_controls: GeoViewControls::new(
                settings.map_show_pics,
                settings.map_default_opacity,
            ),
            globe_controls: GeoViewControls::new(
                settings.map_show_pics,
                settings.globe_default_opacity,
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
            globe_auto_center_source: None,
            globe_auto_center_pending: false,
            globe_rotation: None,
            map_auto_fit_source: None,
            map_auto_fit_pending: false,
            map_log_scale: settings.map_default_log_scale,
            globe_log_scale: settings.globe_default_log_scale,
            map_colorbar: ColorbarState::default(),
            globe_colorbar: ColorbarState::default(),
            resolution: ResolutionState::new(
                settings.map_resolution_mode,
                settings.map_fixed_resolution_percent,
            ),
            resolution_policy: None,
        }
    }
}

/// Controls and caches that belong to one side of a dual view.
///
/// The active pane lives in the regular `App` fields. The other pane is stored
/// here and swapped in for its render pass, which keeps the existing view code
/// working unchanged while giving each pane independent controls and jobs.
pub(super) struct PaneViewState {
    pub(super) selection: Option<Selection>,
    pub(super) view: ViewMode,
    view_rect: [f32; 4],
    figure_rect: [f32; 4],
    figure_legend_rect: Option<[f32; 4]>,
    view_load_generation: Arc<AtomicU64>,
    selection_key: Option<Selection>,
    numeric_packing: Option<h5jive_data::NumericPacking>,
    axis_names: Vec<String>,
    coordinate_controls: Vec<CoordinateControlLabel>,
    label_metadata: DatasetLabelMetadata,
    draft_table: Option<TableSlice>,
    applied_table: Option<TableSlice>,
    table_column_page: usize,
    table_footer_height: f32,
    table_scroll_to_row: Option<usize>,
    pub(super) find_replace_dialog: Option<FindReplaceDialog>,
    region_cache: Vec<(RegionKey, Arc<Result<Region, String>>)>,
    coordinates_cache: Option<Result<Vec<CoordinateAxis>, String>>,
    coordinate_value_cache: HashMap<(usize, usize), Option<String>>,
    value_visibility: ValueVisibility,
    heatmap: HeatmapState,
    profile: ProfileState,
    volume: VolumeState,
    geo: GeoState,
}

impl PaneViewState {
    pub(super) fn new(settings: &Settings, view: ViewMode) -> Self {
        Self {
            selection: None,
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
            draft_table: None,
            applied_table: None,
            table_column_page: 0,
            table_footer_height: 150.0,
            table_scroll_to_row: None,
            find_replace_dialog: None,
            region_cache: Vec::new(),
            coordinates_cache: None,
            coordinate_value_cache: HashMap::new(),
            value_visibility: ValueVisibility {
                encoding: settings.value_encoding,
                fill: false,
                ..ValueVisibility::default()
            },
            heatmap: HeatmapState::new(settings),
            profile: ProfileState::new(settings),
            volume: VolumeState::new(settings),
            geo: GeoState::new(settings),
        }
    }

    pub(super) fn swap_with_app(&mut self, app: &mut App) {
        std::mem::swap(&mut self.view, &mut app.workspace.view);
        std::mem::swap(
            &mut self.view_load_generation,
            &mut app.workspace.view_load_generation,
        );
        std::mem::swap(&mut self.view_rect, &mut app.session.view_rect);
        std::mem::swap(&mut self.figure_rect, &mut app.session.figure_rect);
        std::mem::swap(
            &mut self.figure_legend_rect,
            &mut app.session.figure_legend_rect,
        );
        std::mem::swap(&mut self.selection_key, &mut app.dataset.selection_key);
        std::mem::swap(&mut self.numeric_packing, &mut app.dataset.numeric_packing);
        std::mem::swap(&mut self.axis_names, &mut app.dataset.axis_names);
        std::mem::swap(
            &mut self.coordinate_controls,
            &mut app.dataset.coordinate_controls,
        );
        std::mem::swap(&mut self.label_metadata, &mut app.dataset.label_metadata);
        std::mem::swap(&mut self.draft_table, &mut app.dataset.draft_table);
        std::mem::swap(&mut self.applied_table, &mut app.dataset.applied_table);
        std::mem::swap(
            &mut self.table_column_page,
            &mut app.dataset.table_column_page,
        );
        std::mem::swap(
            &mut self.table_footer_height,
            &mut app.dataset.table_footer_height,
        );
        std::mem::swap(
            &mut self.table_scroll_to_row,
            &mut app.dataset.table_scroll_to_row,
        );
        std::mem::swap(
            &mut self.find_replace_dialog,
            &mut app.dataset.find_replace_dialog,
        );
        std::mem::swap(&mut self.region_cache, &mut app.dataset.region_cache);
        std::mem::swap(
            &mut self.coordinates_cache,
            &mut app.dataset.coordinates_cache,
        );
        std::mem::swap(
            &mut self.coordinate_value_cache,
            &mut app.dataset.coordinate_value_cache,
        );
        std::mem::swap(
            &mut self.value_visibility,
            &mut app.workspace.value_visibility,
        );
        std::mem::swap(&mut self.heatmap, &mut app.heatmap);
        std::mem::swap(&mut self.profile, &mut app.profile);
        std::mem::swap(&mut self.volume, &mut app.volume);
        std::mem::swap(&mut self.geo, &mut app.geo);
    }

    pub(super) fn jobs_busy(&self) -> bool {
        self.heatmap.overview_job.is_busy()
            || self.heatmap.view_overview_job.is_busy()
            || self.profile.job.is_busy()
            || self.volume.raster_job.is_some()
            || self.geo.map_job.is_busy()
            || self.geo.earth_background_job.is_busy()
    }

    pub(super) fn globe_rotating(&self) -> bool {
        self.geo.globe_rotation.is_some()
    }

    #[cfg(test)]
    pub(super) fn geo_mut(&mut self) -> &mut GeoState {
        &mut self.geo
    }

    #[cfg(test)]
    pub(super) fn geo(&self) -> &GeoState {
        &self.geo
    }

    pub(super) fn navigation_deadlines(
        &self,
        profile_delay: Duration,
    ) -> impl Iterator<Item = Instant> {
        [self.heatmap.navigation_at, self.volume.navigation_at]
            .into_iter()
            .flatten()
            .map(|activity| activity + REFINEMENT_IDLE)
            .chain(
                self.profile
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
    fn two_dimensional_visibility_starts_with_fill_disabled() {
        let settings = Settings::load().unwrap();
        let workspace = WorkspaceState::new(&settings, Some(ViewMode::Slice2d));
        let pane = PaneViewState::new(&settings, ViewMode::Slice2d);
        for visibility in [workspace.value_visibility, pane.value_visibility] {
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
}
