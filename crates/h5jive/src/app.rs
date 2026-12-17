mod background_job;
mod data_toolkit;
mod dataset_browser;
mod dataset_picker;
mod details;
mod export;
mod file_drop;
mod file_path_field;
mod geo_texture;
mod jobs;
mod labels;
mod layout;
mod lifecycle;
mod model;
mod monitor;
mod mutations;
#[path = "plugins/mod.rs"]
mod plugins;
mod resolution;
mod settings;
mod startup_error;
mod state;
mod tutorial_tips;
mod ui;
mod ui_style;
mod update;
mod value_visibility;
mod view_state;
mod views;
pub(crate) use views::coastlines;
mod volume_raycast;

use crate::core::*;
use background_job::*;
use dataset_browser::*;
use dataset_picker::*;
use export::*;
use file_drop::*;
use file_path_field::*;
use geo_texture::*;
use labels::*;
use model::*;
use monitor::*;
use mutations::*;
use plugins::PluginLoadingTask;
use resolution::*;
use settings::*;
pub(crate) use startup_error::report_startup_error;
use state::*;
use tutorial_tips::*;
use ui::*;
use ui_style::*;
use value_visibility::*;
use view_state::*;
use views::*;
use volume_raycast::*;

use dear_app::{
    imgui::{
        ChildFlags, ColorStackToken, Condition, DrawListMut, FontConfig, FontSource, ListClipper,
        MouseCursor, StyleColor, StyleVar, TabItemFlags, TableColumnFlags, TableColumnStateFlags,
        TableFlags, TableOptions, TableRowFlags, TableSizingPolicy, Ui, WindowFlags,
    },
    run as run_app, wgpu, AppConfig, Application, EventContext, FrameContext, InitContext,
    PrepareFrameContext, RedrawMode, RunError, Theme,
};
use dear_implot::{
    Axis, AxisFlags, HeatmapPlot, ImPlotExt, ImPlotPoint, ItemFlags, Plot, PlotColorElement,
    PlotCond, PlotContext, PlotScope, PlotUi, XAxis, YAxis,
};
use h5jive_data::{
    apply_metadata_delete, apply_metadata_edit, canonical_path, display_path, inspect_metadata,
    same_file, validate_metadata_delete, validate_metadata_edit, AttributeValue, CellEdit,
    CoordinateAxis, DatasetAnalysis, DatasetDistribution, DatasetStatistics, Entry, File,
    Geolocation, GeolocationRule, Kind, MetadataDelete, MetadataEdit, MetadataFormat, MetadataKind,
    MetadataSnapshot, OpenOptions, Region, ScanFilter,
};
use scinumtools3::Project;
use std::{
    collections::HashMap,
    env,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc,
    },
    thread,
    time::{Duration, Instant},
};

const REFINEMENT_IDLE: Duration = Duration::from_millis(150);

fn value_grid_height() -> f32 {
    4.0 * PLOT_BUTTON_HEIGHT + 3.0 * PLOT_CONTROL_GAP
}

/// Height before Linear/Log, including optional center and encoding rows.
fn plot_nav_height(encoding_supported: bool, center_available: bool) -> f32 {
    let rows = 2 + usize::from(center_available) + usize::from(encoding_supported);
    value_grid_height() + rows as f32 * (PLOT_BUTTON_HEIGHT + PLOT_CONTROL_GAP) + PLOT_CONTROL_GAP
}

fn redraw_mode_for_display(forwarded_x11: bool) -> RedrawMode {
    if forwarded_x11 {
        RedrawMode::Wait
    } else {
        RedrawMode::Poll
    }
}

fn redraw_interval_for_display(
    forwarded_x11: bool,
    interval: Duration,
    forwarded_interval: Duration,
) -> Duration {
    if forwarded_x11 {
        interval.max(forwarded_interval)
    } else {
        interval
    }
}

fn present_mode_for_display(forwarded_x11: bool) -> wgpu::PresentMode {
    if forwarded_x11 {
        wgpu::PresentMode::AutoNoVsync
    } else {
        wgpu::PresentMode::Fifo
    }
}

fn volume_camera_distance(scale: [f32; 3]) -> f32 {
    (scale.iter().sum::<f32>() * 2.0).max(1.0)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PlotNavAction {
    None,
    Reset,
    Center,
    ZoomOut,
    ZoomIn,
}

#[derive(Clone, Copy)]
struct VolumeRotation([f32; 4]);

#[derive(Clone, Copy)]
struct GlobeRotation {
    start_yaw: f32,
    yaw_delta: f32,
    start_pitch: f32,
    target_pitch: f32,
    started_at: Instant,
}

#[derive(Clone, PartialEq, Eq)]
struct ProfileKey {
    source_range: [usize; 2],
    version: DatasetVersion,
    selection: Selection,
    slice: ProfileSlice,
    visibility: ValueVisibility,
    resolution: ProfileResolution,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ProfileResolution {
    mode: ResolutionMode,
    budget: usize,
}

impl ProfileResolution {
    fn adaptive(max_bins: usize) -> Self {
        Self {
            mode: ResolutionMode::Adaptive,
            budget: max_bins.max(1),
        }
    }

    fn fixed(budget: usize) -> Self {
        Self {
            mode: ResolutionMode::Fixed,
            budget: budget.max(1),
        }
    }

    fn budget(self) -> usize {
        self.budget
    }

    fn preview_total(self) -> usize {
        match self.mode {
            ResolutionMode::Adaptive => PROFILE_OVERVIEW_SAMPLE_BUDGET,
            ResolutionMode::Fixed => self.budget.min(PROFILE_OVERVIEW_SAMPLE_BUDGET),
        }
    }
}

struct App {
    session: SessionState,
    workspace: WorkspaceState,
    dataset: DatasetState,
    metadata: MetadataState,
    heatmap: HeatmapState,
    profile: ProfileState,
    volume: VolumeState,
    geo: GeoState,
    settings: Settings,
    resource_monitor: ResourceMonitor,
    gpu_initialized: Arc<AtomicBool>,
    wayland_session: bool,
    forwarded_x11: bool,
    display_backend: Option<&'static str>,
}

impl App {
    fn request_periodic_redraw(&self, frame: &mut FrameContext<'_>, interval: Duration) {
        let interval = redraw_interval_for_display(
            self.forwarded_x11,
            interval,
            self.settings.forwarded_x11_redraw_interval,
        );
        let _ = frame
            .wake_handle()
            .request_redraw_at(Instant::now() + interval);
    }
}

impl Application for App {
    fn initialized(
        &mut self,
        _context: &mut dear_app::InitializedContext<'_>,
        gpu: &mut dear_app::GpuContext<'_>,
    ) -> Result<(), RunError> {
        #[cfg(any(target_os = "linux", target_os = "windows"))]
        _context.window().set_window_icon(runtime_window_icon());
        self.gpu_initialized.store(true, Ordering::Relaxed);
        self.resource_monitor
            .set_graphics_adapter(gpu.gpu().device().adapter_info());
        self.start_automatic_update_check();
        Ok(())
    }

    fn gpu_recreated(&mut self, context: &mut dear_app::GpuContext<'_>) -> Result<(), RunError> {
        self.resource_monitor
            .set_graphics_adapter(context.gpu().device().adapter_info());
        Ok(())
    }

    fn configure_imgui(&mut self, context: &mut InitContext<'_>) -> Result<(), RunError> {
        self.display_backend = display_backend_name(context.window(), self.wayland_session);
        context
            .imgui()
            .font_atlas()
            .add_font(&[FontSource::default_vector_with_size(13.0)
                .with_config(FontConfig::new().rasterizer_density(2.0))]);
        Ok(())
    }

    fn event(&mut self, context: &mut EventContext<'_>) -> Result<(), RunError> {
        if context.window_id() != context.main_window().id() {
            return Ok(());
        }
        match self
            .session
            .file_drop
            .handle_event(context.event(), context.window())
        {
            DropAction::Open(slot, path) => self.open_dropped_file(slot, path),
            DropAction::UnknownPosition => {
                self.show_notice(
                    NoticeKind::Error,
                    "Could not determine the drop target. Use Browse A or Browse B to open the file.",
                );
            }
            DropAction::None => {}
        }
        Ok(())
    }

    fn prepare_frame(&mut self, context: &mut PrepareFrameContext<'_>) -> Result<(), RunError> {
        if self.session.file_drop.hovering {
            self.session.file_drop.refresh_pointer(context.window());
        }
        Ok(())
    }

    fn frame(&mut self, frame: &mut FrameContext<'_>) -> Result<(), RunError> {
        if self.session.file_drop.hovering {
            self.request_periodic_redraw(frame, Duration::from_millis(33));
        }
        self.advance_export();
        self.expire_notices(Instant::now());
        self.poll_update_jobs();
        self.ensure_earth_texture(frame.gpu());
        if self.workspace.dual_view.is_some() {
            let _ = self.with_inactive_view_state(|app| app.ensure_earth_texture(frame.gpu()));
        }
        if self.workspace.view == ViewMode::Spatial3d {
            self.poll_volume_raster(frame.gpu());
        }
        let inactive_spatial = self
            .workspace
            .dual_view
            .as_ref()
            .and_then(|dual| dual.inactive.as_ref())
            .is_some_and(|pane| pane.view == ViewMode::Spatial3d);
        if inactive_spatial {
            let _ = self.with_inactive_view_state(|app| app.poll_volume_raster(frame.gpu()));
        }
        let ui = frame.ui();
        let plot_ctx = frame.addons().implot().expect("ImPlot add-on enabled");
        let plot_ui = ui.implot(plot_ctx);
        let frame_start = Instant::now();
        self.draw(ui, &plot_ui, plot_ctx);
        self.resource_monitor.record_ui_time(frame_start.elapsed());
        let inactive_globe_rotating = self
            .workspace
            .dual_view
            .as_ref()
            .and_then(|dual| dual.inactive.as_ref())
            .is_some_and(|pane| pane.view == ViewMode::Globe && pane.globe_rotating());
        if (self.workspace.view == ViewMode::Globe && self.geo.globe_rotation.is_some())
            || inactive_globe_rotating
        {
            self.request_periodic_redraw(frame, Duration::from_millis(16));
        }
        let _ = frame
            .wake_handle()
            .request_redraw_at(self.resource_monitor.next_sample_at());
        if self.session.pending_export.is_some() {
            self.request_periodic_redraw(frame, Duration::from_millis(80));
        }
        if let Some(deadline) = self.next_notice_deadline() {
            let _ = frame.wake_handle().request_redraw_at(deadline);
        }
        let inactive_busy = self
            .workspace
            .dual_view
            .as_ref()
            .and_then(|dual| dual.inactive.as_ref())
            .is_some_and(PaneViewState::jobs_busy);
        if self.workspace.plugins.poll(&mut self.session.notices)
            || self.file_mutation_busy()
            || self
                .session
                .file_open_jobs
                .iter()
                .any(BackgroundJob::is_busy)
            || self
                .dataset
                .find_replace_dialog
                .as_ref()
                .is_some_and(|dialog| dialog.search_job.is_busy())
            || self.heatmap.overview_job.is_busy()
            || self.heatmap.view_overview_job.is_busy()
            || self.profile.job.is_busy()
            || self.volume.raster_job.is_some()
            || self.geo.map_job.is_busy()
            || self.geo.earth_background_job.is_busy()
            || self.workspace.earth_background_download_job.is_busy()
            || self.workspace.updater.check_job.is_busy()
            || self.workspace.updater.install_job.is_busy()
            || inactive_busy
        {
            self.request_periodic_redraw(frame, Duration::from_millis(80));
        }
        let inactive_navigation = self
            .workspace
            .dual_view
            .as_ref()
            .and_then(|dual| dual.inactive.as_ref())
            .map(|state| state.navigation_deadlines(self.settings.profile_refinement_delay))
            .into_iter()
            .flatten();
        for deadline in [self.heatmap.navigation_at, self.volume.navigation_at]
            .into_iter()
            .flatten()
            .map(|activity| activity + REFINEMENT_IDLE)
            .chain(
                self.profile
                    .navigation
                    .changed_at
                    .map(|activity| activity + self.settings.profile_refinement_delay),
            )
            .chain(inactive_navigation)
        {
            if deadline > Instant::now() {
                let _ = frame.wake_handle().request_redraw_at(deadline);
            }
        }
        Ok(())
    }
}

#[cfg(any(target_os = "linux", target_os = "windows"))]
fn runtime_window_icon() -> Option<winit::window::Icon> {
    let image = image::load_from_memory(include_bytes!(concat!(env!("OUT_DIR"), "/h5jive.png")))
        .ok()?
        .into_rgba8();
    let (width, height) = image.dimensions();
    winit::window::Icon::from_rgba(image.into_raw(), width, height).ok()
}

struct FilePickerEntry {
    path: PathBuf,
    label: String,
    is_directory: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FilePickerTarget {
    Input(usize),
    ViewExport,
    ManipulationOutput,
    SubsetOutput,
    DataPatternInput,
    DataPatternOutput,
}

impl FilePickerTarget {
    fn is_save(self) -> bool {
        !matches!(self, Self::Input(_) | Self::DataPatternInput)
    }
    fn title(self) -> &'static str {
        match self {
            Self::Input(0) => "Open File A",
            Self::Input(_) => "Open File B",
            Self::ViewExport => "Choose figure path",
            Self::ManipulationOutput => "Choose HDF5 path",
            Self::SubsetOutput => "Choose NetCDF path",
            Self::DataPatternInput => "Open DIPL data pattern",
            Self::DataPatternOutput => "Choose DIPL data pattern path",
        }
    }
    fn accepts(self, path: &std::path::Path) -> bool {
        if let Self::Input(_) = self {
            return layout::is_supported_input_file(path);
        }
        match path
            .extension()
            .and_then(|s| s.to_str())
            .map(str::to_ascii_lowercase)
            .as_deref()
        {
            Some("png" | "jpg" | "jpeg" | "pdf") if self == Self::ViewExport => true,
            Some("h5" | "hdf5") if self == Self::ManipulationOutput => true,
            Some("nc") if self == Self::SubsetOutput => true,
            Some("dip") if matches!(self, Self::DataPatternInput | Self::DataPatternOutput) => true,
            _ => false,
        }
    }
}

struct FilePickerState {
    target: FilePickerTarget,
    needs_open: bool,
    directory: PathBuf,
    filename: String,
    entries: Vec<FilePickerEntry>,
    selected: Option<PathBuf>,
    pending_delete: Option<PathBuf>,
    error: Option<String>,
    creating_folder: bool,
    new_folder_name: String,
}

pub(crate) fn run() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.iter().any(|arg| arg == "--version" || arg == "-v") {
        println!("H5Jive v{}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if args.iter().any(|arg| arg == "--help" || arg == "-h") {
        println!("H5Jive [--inspect] [--view-VIEW] [FILE_A[:/DATASET]] [FILE_B[:/DATASET]]\nH5Jive update [--version TAG]\nH5Jive --settings-help DIPL_PATH\nH5Jive -v|--version\nVIEW: data, 1d-profiles, 2d-slice, 3d, world-map, globe (requires :/DATASET)\nReads HDF5 and NetCDF files. DIPL: settings/runtime/DIPfile; local overrides and resources are registered in settings/user/");
        return Ok(());
    }
    if args.first().is_some_and(|arg| arg == "--settings-help") {
        if args.len() != 2 {
            return Err("--settings-help requires one DIPL path".into());
        }
        println!("{}", settings_help(&args[1])?);
        return Ok(());
    }
    let (inspect, view_override, inputs) = parse_startup_args(&args)?;
    let wayland_session = was_wayland_session();
    if !inspect {
        prefer_xwayland_for_file_drops();
    }
    let forwarded_x11 = is_forwarded_x11();
    let mut settings = Settings::load()?;
    let files: Vec<File> = inputs
        .iter()
        .map(|(path, _)| {
            File::open_with_options(
                path,
                OpenOptions {
                    max_depth: settings.tree_max_depth,
                    max_objects: settings.tree_max_objects,
                },
            )
        })
        .collect::<Result<_, _>>()?;
    let selection = resolve_startup_selection(&files, &inputs)?;
    if inspect {
        for (i, file) in files.iter().enumerate() {
            println!("File {}: {}", i + 1, file.name);
            print_tree(&file.tree, 0);
            if let Some(path) = &inputs[i].1 {
                println!("Selected dataset: {path}");
            }
        }
        return Ok(());
    }
    if let Err(error) = settings.record_recent_files(inputs.iter().map(|(path, _)| path.clone())) {
        eprintln!("Could not update recent files: {error}");
    }
    let mut config = AppConfig {
        window_title: format!("{} v{}", settings.title, env!("CARGO_PKG_VERSION")),
        theme: Some(settings.profiles[settings.active_profile].base),
        clear_color: settings.palette.background,
        present_mode: present_mode_for_display(forwarded_x11),
        redraw: redraw_mode_for_display(forwarded_x11),
        ..Default::default()
    };
    config.addons.with_implot = true;
    config.wgpu.backends = settings
        .graphics_backend
        .unwrap_or_else(|| default_wgpu_backends(forwarded_x11, settings.forwarded_x11_backend))
        .with_env();
    let retry_with_gl = cfg!(target_os = "linux")
        && settings.graphics_backend.is_none()
        && env::var_os("WGPU_BACKEND").is_none()
        && env::var_os("H5JIVE_GL_RETRY").is_none()
        && config
            .wgpu
            .backends
            .contains(wgpu::Backends::VULKAN | wgpu::Backends::GL);
    let gpu_initialized = Arc::new(AtomicBool::new(false));
    let mut resource_monitor = ResourceMonitor::new();
    resource_monitor.configure_graphics(
        config.wgpu.backends,
        graphics_settings_status(
            settings.graphics_backend,
            settings.forwarded_x11_backend,
            forwarded_x11,
            wgpu::Backends::from_env().is_some(),
            env::var_os("H5JIVE_GL_RETRY").is_some(),
        ),
    );
    let app = App {
        session: SessionState::new(files, &inputs, selection),
        workspace: WorkspaceState::new(&settings, view_override),
        dataset: DatasetState::new(),
        metadata: MetadataState::default(),
        heatmap: HeatmapState::new(&settings),
        profile: ProfileState::new(&settings),
        volume: VolumeState::new(&settings),
        geo: GeoState::new(&settings),
        resource_monitor,
        gpu_initialized: Arc::clone(&gpu_initialized),
        wayland_session,
        forwarded_x11,
        display_backend: None,
        settings,
    };
    match run_app(config, app) {
        Ok(()) => Ok(()),
        Err(error) => {
            if retry_with_gl
                && !gpu_initialized.load(Ordering::Relaxed)
                && matches!(
                    error,
                    RunError::SurfaceCreation(_)
                        | RunError::AdapterUnavailable(_)
                        | RunError::SurfaceFormatUnavailable
                        | RunError::DeviceRequest(_)
                        | RunError::RendererInit(_)
                )
            {
                #[cfg(unix)]
                {
                    use std::os::unix::process::CommandExt;

                    eprintln!("Graphics startup failed ({error}); retrying with OpenGL.");
                    let exec_error = std::process::Command::new(env::current_exe()?)
                        .args(env::args_os().skip(1))
                        .env("WGPU_BACKEND", "gl")
                        .env("H5JIVE_GL_RETRY", "1")
                        .exec();
                    return Err(format!("OpenGL retry could not start: {exec_error}").into());
                }
            }
            Err(error.into())
        }
    }
}

/// Returns true for command-line invocations that write to stdout or stderr.
///
/// On Windows this decides whether to attach to the parent console. GUI
/// launches stay detached so closing the launching terminal does not terminate
/// the application.
#[cfg(any(target_os = "windows", test))]
pub(crate) fn uses_parent_console(args: &[String]) -> bool {
    if args.first().is_some_and(|argument| argument == "update") {
        return true;
    }
    if args
        .iter()
        .any(|argument| matches!(argument.as_str(), "--version" | "-v" | "--help" | "-h"))
    {
        return true;
    }
    if args
        .first()
        .is_some_and(|argument| argument == "--settings-help")
    {
        return true;
    }
    let mut literal_paths = false;
    for argument in args {
        if !literal_paths && argument == "--" {
            literal_paths = true;
        } else if !literal_paths && argument == "--inspect" {
            return true;
        }
    }
    false
}

pub(crate) fn run_update_if_requested(args: &[String]) -> Option<Result<(), String>> {
    args.first()
        .is_some_and(|argument| argument == "update")
        .then(|| update::run(&args[1..]))
}

#[cfg(target_os = "linux")]
fn prefer_xwayland_for_file_drops() {
    // dear-app constructs winit's event loop internally. Winit 0.30 chooses
    // Wayland before X11 when both displays are advertised, but its Wayland
    // backend does not deliver file-drop events.
    if env::var("DISPLAY").is_ok_and(|display| !display.is_empty())
        && env::var("H5JIVE_WINDOW_BACKEND").as_deref() != Ok("wayland")
    {
        env::remove_var("WAYLAND_DISPLAY");
        env::remove_var("WAYLAND_SOCKET");
    }
}

#[cfg(not(target_os = "linux"))]
fn prefer_xwayland_for_file_drops() {}

#[cfg(target_os = "linux")]
fn was_wayland_session() -> bool {
    ["WAYLAND_DISPLAY", "WAYLAND_SOCKET"]
        .iter()
        .any(|name| env::var(name).is_ok_and(|value| !value.is_empty()))
        || env::var("XDG_SESSION_TYPE").as_deref() == Ok("wayland")
}

#[cfg(not(target_os = "linux"))]
fn was_wayland_session() -> bool {
    false
}

fn display_backend_name(
    window: &winit::window::Window,
    wayland_session: bool,
) -> Option<&'static str> {
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

    match window.window_handle().ok()?.as_raw() {
        RawWindowHandle::AppKit(_) => Some("WindowServer"),
        RawWindowHandle::Win32(_) => Some("Windows"),
        RawWindowHandle::Wayland(_) => Some("Wayland"),
        RawWindowHandle::Xlib(_) | RawWindowHandle::Xcb(_) if wayland_session => Some("XWayland"),
        RawWindowHandle::Xlib(_) | RawWindowHandle::Xcb(_) => Some("X11"),
        _ => None,
    }
}

fn parse_startup_args(
    args: &[String],
) -> Result<(bool, Option<ViewMode>, Vec<(PathBuf, Option<String>)>), String> {
    let mut inspect = false;
    let mut view = None;
    let mut inputs = Vec::new();
    let mut literal_paths = false;
    for arg in args {
        if !literal_paths && arg == "--" {
            literal_paths = true;
            continue;
        }
        if !literal_paths && arg == "--inspect" {
            inspect = true;
            continue;
        }
        if !literal_paths && arg.starts_with("--view-") {
            let requested = match arg.as_str() {
                "--view-data" => ViewMode::Data,
                "--view-metadata" => ViewMode::Metadata,
                "--view-1d-profiles" => ViewMode::Profiles1d,
                "--view-2d-slice" => ViewMode::Slice2d,
                "--view-3d" => ViewMode::Spatial3d,
                "--view-world-map" => ViewMode::WorldMap,
                "--view-globe" => ViewMode::Globe,
                _ => return Err(format!("unknown view option: {arg}")),
            };
            if view.replace(requested).is_some() {
                return Err("specify only one --view-* option".into());
            }
            continue;
        }
        if !literal_paths && arg.starts_with('-') {
            return Err(format!("unknown option: {arg}"));
        }
        inputs.push(parse_input_spec(arg)?);
    }
    if inputs.len() > 2 {
        return Err("expected at most two file paths".into());
    }
    if view.is_some() && !inputs.iter().any(|(_, dataset)| dataset.is_some()) {
        return Err("a --view-* option requires FILE:/DATASET".into());
    }
    if inspect && view.is_some() {
        return Err("--inspect cannot be combined with --view-*".into());
    }
    Ok((inspect, view, inputs))
}
fn parse_input_spec(arg: &str) -> Result<(PathBuf, Option<String>), String> {
    if let Some((file, dataset)) = arg.rsplit_once(":/") {
        // A bare C:/path is a Windows file path, not a dataset suffix.
        if file.len() == 1 && file.as_bytes()[0].is_ascii_alphabetic() {
            return Ok((PathBuf::from(arg), None));
        }
        if file.is_empty() || dataset.is_empty() {
            return Err(format!("expected FILE:/DATASET, got {arg:?}"));
        }
        Ok((PathBuf::from(file), Some(format!("/{dataset}"))))
    } else {
        Ok((PathBuf::from(arg), None))
    }
}

fn user_home_directory() -> Option<PathBuf> {
    let home = if cfg!(windows) {
        env::var_os("USERPROFILE")
            .or_else(|| env::var_os("HOME"))
            .or_else(|| {
                let drive = env::var_os("HOMEDRIVE")?;
                let path = env::var_os("HOMEPATH")?;
                let mut home = PathBuf::from(drive);
                home.push(path);
                Some(home.into_os_string())
            })
    } else {
        env::var_os("HOME")
    };
    home.map(PathBuf::from).filter(|path| path.is_dir())
}

fn resolve_startup_selection(
    files: &[File],
    inputs: &[(PathBuf, Option<String>)],
) -> Result<Option<Selection>, String> {
    let mut selected = None;
    for (index, (_, dataset)) in inputs.iter().enumerate() {
        let Some(path) = dataset else { continue };
        let entry = find_entry(&files[index].tree, path).ok_or_else(|| {
            format!(
                "dataset {path:?} was not found in {} (check the path and tree limits)",
                files[index].name
            )
        })?;
        if !matches!(entry.kind, Kind::Dataset { .. }) {
            return Err(format!(
                "{path:?} in {} is not a dataset",
                files[index].name
            ));
        }
        if selected.is_none() {
            selected = Some(Selection {
                file: index,
                path: path.clone(),
            });
        }
    }
    Ok(selected)
}
fn print_tree(entry: &Entry, depth: usize) {
    if depth > 0 {
        println!("{}{}", "  ".repeat(depth), entry.name);
    }
    for child in &entry.children {
        print_tree(child, depth + 1);
    }
}

#[cfg(test)]
mod tests;
