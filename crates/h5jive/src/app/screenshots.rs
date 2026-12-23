//! DIPL scenes drive the normal GUI into an offscreen texture, without a window.
use super::*;
use crate::platform::directories::user_home_directory;
use crate::rendering::volume::VolumeRotation;
use image::{imageops, RgbaImage};
use std::cell::RefCell;
use std::path::Path;

type AnyError = Box<dyn std::error::Error>;

thread_local! {
    static REGIONS: RefCell<HashMap<String, [f32; 4]>> = RefCell::new(HashMap::new());
}

/// Record a logical-coordinate semantic region for the current screenshot frame.
pub(crate) fn record_region(name: &str, rect: [f32; 4]) {
    if rect.iter().all(|value| value.is_finite()) {
        REGIONS.with(|regions| {
            regions.borrow_mut().insert(name.to_owned(), rect);
        });
    }
}

fn clear_regions() {
    REGIONS.with(|regions| regions.borrow_mut().clear());
}

fn take_regions() -> HashMap<String, [f32; 4]> {
    REGIONS.with(|regions| std::mem::take(&mut *regions.borrow_mut()))
}

pub(super) fn install_neutral_path_replacement() {
    let Some(home) = user_home_directory() else {
        return;
    };
    #[cfg(windows)]
    let neutral = PathBuf::from(r"C:\Users\user");
    #[cfg(not(windows))]
    let neutral = PathBuf::from("/home/user");
    h5jive_data::set_display_path_replacement(&home, &neutral);
}

#[derive(Clone, Debug)]
pub(super) struct ScreenshotPane {
    view: ViewMode,
    row_axis: usize,
    column_axis: usize,
    pinned: Vec<usize>,
    scroll_row: usize,
    scroll_column: usize,
    log_scale: bool,
    show_sites: bool,
    opacity: f32,
    show_fill: bool,
    globe_zoom: f32,
    globe_auto_fit: bool,
    map_zoom: f32,
    map_longitude: f32,
    map_latitude: f32,
    map_auto_fit: bool,
    volume_zoom: f32,
    volume_yaw: f32,
    volume_pitch: f32,
    volume_projection: String,
    metadata_attribute: String,
    metadata_draft: String,
    geo_time: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ScreenshotWorkspace {
    Inspector,
    PluginLab,
    DatasetBrowser,
}

#[derive(Clone, Debug)]
pub(super) struct ScreenshotScene {
    pub(super) name: String,
    pub(super) workspace: ScreenshotWorkspace,
    pub(super) plugin: String,
    pub(super) file: Option<PathBuf>,
    pub(super) file_b: Option<PathBuf>,
    pub(super) dataset: String,
    pub(super) dataset_b: String,
    pub(super) operation: String,
    pub(super) source: String,
    pub(super) from_date: String,
    pub(super) through_date: String,
    pub(super) variables: Vec<String>,
    pub(super) bounds: [f64; 4],
    pub(super) expanded_paths: Vec<String>,
    output: PathBuf,
    settings_files: Vec<PathBuf>,
    pub(super) width: u32,
    pub(super) height: u32,
    pixel_ratio: u32,
    gui_scale: f32,
    mirror: bool,
    region: String,
    sidebar_width: f32,
    details_fraction: f32,
    split_fraction: f32,
    details_tab: String,
    welcome: bool,
    popup: String,
    file_drop: bool,
    pointer_fraction: f32,
    preview: bool,
    update_tag: String,
    update_version: String,
    update_url: String,
    settle: Duration,
    timeout: Duration,
    panes: [ScreenshotPane; 2],
}

fn scene_path(root: &Path, value: &str) -> PathBuf {
    canonical_path(&root.join(value))
}

pub(super) fn load_scenes(path: &Path) -> Result<Vec<ScreenshotScene>, AnyError> {
    let path = canonical_path(path);
    let project_path = if path.is_dir() {
        path.join("DIPfile")
    } else {
        path.clone()
    };
    let root = project_path
        .parent()
        .ok_or("Screenshot project has no directory")?;
    let mut dip = Project::new()?;
    if project_path
        .file_name()
        .is_some_and(|name| name == "DIPfile")
    {
        dip.add_project(&project_path)?;
    } else {
        dip.add_source("$unit px = 1\n")?;
        dip.add_schema(
            "screenshot_pane",
            include_str!("../../../../settings/scenes/schema_pane.dip"),
        )?;
        dip.add_schema(
            "screenshot_scene",
            include_str!("../../../../settings/scenes/schema_scene.dip"),
        )?;
        dip.add_file(&project_path)?;
    }
    dip.parse()?;
    let mut scenes = Vec::new();
    for (name, _) in dip.node("scenes")?.entries()? {
        let prefix = format!("scenes[{name}]");
        let string = |field: &str| -> Result<String, AnyError> {
            Ok(dip.node(&format!("{prefix}.{field}"))?.as_string()?)
        };
        let integer = |field: &str| -> Result<i64, AnyError> {
            Ok(dip.node(&format!("{prefix}.{field}"))?.as_i64()?)
        };
        let decimal = |field: &str| -> Result<f32, AnyError> {
            Ok(dip.node(&format!("{prefix}.{field}"))?.as_f64()? as f32)
        };
        let number = |field: &str| -> Result<f64, AnyError> {
            Ok(dip.node(&format!("{prefix}.{field}"))?.as_f64()?)
        };
        let boolean = |field: &str| -> Result<bool, AnyError> {
            Ok(dip.node(&format!("{prefix}.{field}"))?.as_bool()?)
        };
        let strings = |field: &str| -> Result<Vec<String>, AnyError> {
            Ok(dip.node(&format!("{prefix}.{field}"))?.as_string_array()?)
        };
        let pane = |key: &str| -> Result<ScreenshotPane, AnyError> {
            let pinned = dip
                .node(&format!("{prefix}.{key}.pinned"))?
                .as_i64_array()?
                .into_iter()
                .map(usize::try_from)
                .collect::<Result<Vec<_>, _>>()?;
            let boolean = |field: &str| -> Result<bool, AnyError> {
                Ok(dip.node(&format!("{prefix}.{key}.{field}"))?.as_bool()?)
            };
            Ok(ScreenshotPane {
                view: ViewMode::from_key(&string(&format!("{key}.view"))?)
                    .ok_or("Unknown screenshot view")?,
                row_axis: integer(&format!("{key}.row_axis"))?.try_into()?,
                column_axis: integer(&format!("{key}.column_axis"))?.try_into()?,
                pinned,
                scroll_row: integer(&format!("{key}.scroll_row"))?.try_into()?,
                scroll_column: integer(&format!("{key}.scroll_column"))?.try_into()?,
                log_scale: boolean("log_scale")?,
                show_sites: boolean("show_sites")?,
                opacity: decimal(&format!("{key}.opacity"))?,
                show_fill: boolean("show_fill")?,
                globe_zoom: decimal(&format!("{key}.globe_zoom"))?,
                globe_auto_fit: boolean("globe_auto_fit")?,
                map_zoom: decimal(&format!("{key}.map_zoom"))?,
                map_longitude: decimal(&format!("{key}.map_longitude"))?,
                map_latitude: decimal(&format!("{key}.map_latitude"))?,
                map_auto_fit: boolean("map_auto_fit")?,
                volume_zoom: decimal(&format!("{key}.volume_zoom"))?,
                volume_yaw: decimal(&format!("{key}.volume_yaw"))?,
                volume_pitch: decimal(&format!("{key}.volume_pitch"))?,
                volume_projection: string(&format!("{key}.volume_projection"))?,
                metadata_attribute: string(&format!("{key}.metadata_attribute"))?,
                metadata_draft: string(&format!("{key}.metadata_draft"))?,
                geo_time: usize::try_from(integer(&format!("{key}.geo_time"))?).ok(),
            })
        };
        let workspace = match string("workspace")?.as_str() {
            "inspector" => ScreenshotWorkspace::Inspector,
            "plugin_lab" => ScreenshotWorkspace::PluginLab,
            "dataset_browser" => ScreenshotWorkspace::DatasetBrowser,
            _ => return Err(format!("{prefix} has an unknown screenshot workspace").into()),
        };
        let file = string("file")?;
        let file_b = string("file_b")?;
        let output = string("output")?;
        let dataset = string("dataset")?;
        let dataset_b = string("dataset_b")?;
        let plugin = string("plugin")?;
        let operation = string("operation")?;
        let source = string("source")?;
        let from_date = string("from_date")?;
        let through_date = string("through_date")?;
        let variables = strings("variables")?;
        let expanded_paths = strings("expanded_paths")?;
        let bounds = [
            number("west")?,
            number("south")?,
            number("east")?,
            number("north")?,
        ];
        let settings_files = strings("settings_file")?
            .into_iter()
            .map(|value| scene_path(root, &value))
            .collect();
        let scene = ScreenshotScene {
            name,
            workspace,
            plugin,
            file: (!file.is_empty()).then(|| scene_path(root, &file)),
            file_b: (!file_b.is_empty()).then(|| scene_path(root, &file_b)),
            dataset,
            dataset_b,
            operation,
            source,
            from_date,
            through_date,
            variables,
            bounds,
            expanded_paths,
            output: scene_path(root, &output),
            settings_files,
            width: integer("width")?.try_into()?,
            height: integer("height")?.try_into()?,
            pixel_ratio: integer("pixel_ratio")?.try_into()?,
            gui_scale: decimal("gui_scale")?,
            mirror: string("layout")? == "mirror",
            region: string("region")?,
            sidebar_width: integer("sidebar_width")? as f32,
            details_fraction: decimal("details_fraction")?,
            split_fraction: decimal("split_fraction")?,
            details_tab: string("details_tab")?,
            welcome: boolean("welcome")?,
            popup: string("popup")?,
            file_drop: boolean("file_drop")?,
            pointer_fraction: decimal("pointer_fraction")?,
            preview: boolean("preview")?,
            update_tag: string("update_tag")?,
            update_version: string("update_version")?,
            update_url: string("update_url")?,
            settle: Duration::from_millis(integer("settle")?.try_into()?),
            timeout: Duration::from_secs(integer("timeout")?.try_into()?),
            panes: [pane("pane_a")?, pane("pane_b")?],
        };
        if output.is_empty() {
            return Err(format!("{prefix} requires an output PNG path").into());
        }
        if scene
            .output
            .extension()
            .is_none_or(|ext| !ext.eq_ignore_ascii_case("png"))
        {
            return Err(format!(
                "Screenshot output must be PNG: {}",
                display_path(&scene.output)
            )
            .into());
        }
        if scene.region == "view_b" && !scene.mirror {
            return Err(format!("{prefix}.region view_b requires mirror layout").into());
        }
        if !matches!(
            scene.region.as_str(),
            "gui"
                | "view_a"
                | "view_b"
                | "viewer"
                | "figure"
                | "figure_legend"
                | "details"
                | "distribution"
                | "update_banner"
                | "help_popup"
                | "coverage_popup"
        ) {
            return Err(format!("{prefix} has an unknown screenshot region").into());
        }
        if !matches!(scene.popup.as_str(), "" | "dip_overrides" | "appearances") {
            return Err(format!("{prefix} has an unknown screenshot popup").into());
        }
        if !matches!(
            scene.details_tab.as_str(),
            "" | "file" | "attributes" | "statistics" | "distribution" | "coordinates"
        ) {
            return Err(format!("{prefix} has an unknown details_tab").into());
        }
        for pane in &scene.panes {
            if !matches!(
                pane.volume_projection.as_str(),
                "isometric" | "xy" | "yz" | "zx"
            ) {
                return Err(format!("{prefix} has an unknown volume_projection").into());
            }
        }
        match scene.workspace {
            ScreenshotWorkspace::Inspector => {
                if scene.welcome {
                    if scene.file.is_some()
                        || scene.file_b.is_some()
                        || !scene.dataset.is_empty()
                        || !scene.dataset_b.is_empty()
                    {
                        return Err(format!(
                            "{prefix} welcome scene must not take input files or datasets"
                        )
                        .into());
                    }
                } else if scene.file.is_none() || !scene.dataset.starts_with('/') {
                    return Err(format!(
                        "{prefix} requires an input file and an absolute dataset object path"
                    )
                    .into());
                }
                if scene.file_b.is_some()
                    || !scene.dataset_b.is_empty()
                    || !scene.plugin.is_empty()
                    || !scene.source.is_empty()
                {
                    return Err(format!(
                        "{prefix} sets Plugin Lab or Dataset Browser fields on an inspector scene"
                    )
                    .into());
                }
            }
            ScreenshotWorkspace::PluginLab => {
                if scene.plugin.is_empty() {
                    return Err(format!("{prefix} requires a Plugin Lab plugin key").into());
                }
                if scene.mirror || matches!(scene.region.as_str(), "view_a" | "view_b") {
                    return Err(
                        format!("{prefix} must use single layout and a non-pane region").into(),
                    );
                }
                if scene.welcome {
                    return Err(
                        format!("{prefix} Plugin Lab scene cannot be a welcome scene").into(),
                    );
                }
                match scene.plugin.as_str() {
                    "path_comparison" => {
                        if scene.file.is_none() || scene.file_b.is_none() {
                            return Err(
                                format!("{prefix} path comparison requires files A and B").into()
                            );
                        }
                    }
                    "value_comparison" => {
                        if scene.file.is_none()
                            || scene.file_b.is_none()
                            || !scene.dataset.starts_with('/')
                            || !scene.dataset_b.starts_with('/')
                        {
                            return Err(format!(
                                "{prefix} value comparison requires files A and B with absolute dataset paths"
                            )
                            .into());
                        }
                        if !matches!(scene.operation.as_str(), "default" | "difference" | "ratio") {
                            return Err(format!(
                                "{prefix} value comparison supports difference or ratio"
                            )
                            .into());
                        }
                    }
                    "dataset_manipulation" => {
                        if scene.file.is_none() || !scene.dataset.starts_with('/') {
                            return Err(format!(
                                "{prefix} dataset manipulation requires file A and an absolute source dataset"
                            )
                            .into());
                        }
                        if scene.file_b.is_none() && !scene.dataset_b.is_empty() {
                            return Err(format!("{prefix} sets dataset_b without file_b").into());
                        }
                        if !scene.dataset_b.is_empty() && !scene.dataset_b.starts_with('/') {
                            return Err(format!(
                                "{prefix}.dataset_b must be an absolute dataset object path"
                            )
                            .into());
                        }
                    }
                    "spatiotemporal_subset" => {
                        if scene.source.is_empty() {
                            return Err(format!(
                                "{prefix} spatiotemporal subset requires a registered dataset source"
                            )
                            .into());
                        }
                    }
                    "dipl_data_pattern" => {
                        if scene.file.is_none() {
                            return Err(
                                format!("{prefix} data pattern preview requires file A").into()
                            );
                        }
                    }
                    _ => {
                        return Err(format!("{prefix} has an unknown Plugin Lab plugin").into());
                    }
                }
            }
            ScreenshotWorkspace::DatasetBrowser => {
                if scene.source.is_empty() {
                    return Err(format!(
                        "{prefix} Dataset Browser scene requires a registered dataset source"
                    )
                    .into());
                }
                if scene.mirror || matches!(scene.region.as_str(), "view_a" | "view_b") {
                    return Err(
                        format!("{prefix} must use single layout and a non-pane region").into(),
                    );
                }
                if scene.file.is_some() || scene.file_b.is_some() {
                    return Err(format!(
                        "{prefix} Dataset Browser scene does not take input files"
                    )
                    .into());
                }
            }
        }
        let metadata_requested = scene
            .panes
            .iter()
            .any(|pane| !pane.metadata_attribute.is_empty());
        if metadata_requested {
            if scene.workspace != ScreenshotWorkspace::Inspector
                || scene.mirror
                || scene.panes[0].view != ViewMode::Metadata
            {
                return Err(format!(
                    "{prefix} metadata editing requires a single metadata inspector scene"
                )
                .into());
            }
        }
        if scene
            .panes
            .iter()
            .any(|pane| pane.metadata_attribute.is_empty() && !pane.metadata_draft.is_empty())
        {
            return Err(format!("{prefix}.metadata_draft requires metadata_attribute").into());
        }
        for path in [scene.file.as_ref(), scene.file_b.as_ref()]
            .into_iter()
            .flatten()
        {
            if !path.is_file() {
                return Err(
                    format!("Screenshot input does not exist: {}", display_path(path)).into(),
                );
            }
        }
        if scene.settle >= scene.timeout {
            return Err(format!("{prefix}.settle must be shorter than timeout").into());
        }
        if scene.logical_size()[0] < 800.0 || scene.logical_size()[1] < 600.0 {
            return Err(format!(
                "{prefix}.gui_scale must leave at least an 800 x 600 logical layout"
            )
            .into());
        }
        // A compiled allocation ceiling, independent of user-selected resolution
        // and the adapter's own dimension limit.
        if u64::from(scene.width) * u64::from(scene.height) * u64::from(scene.pixel_ratio).pow(2)
            > 64 * 1024 * 1024
        {
            return Err(
                format!("{prefix} exceeds the 64-megapixel screenshot safety limit").into(),
            );
        }
        if scenes
            .iter()
            .any(|other: &ScreenshotScene| other.output == scene.output)
        {
            return Err(format!(
                "Duplicate screenshot output: {}",
                display_path(&scene.output)
            )
            .into());
        }
        scenes.push(scene);
    }
    if scenes.is_empty() {
        return Err("The screenshot scenes collection is empty".into());
    }
    scenes.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(scenes)
}

pub(super) enum ScreenshotRequest {
    Scene(ScreenshotScene),
    Batch,
}

/// A separate process per scene gives each GUI context and cache a fresh
/// lifetime. The batch parent never creates an ImGui context.
pub(super) fn request(args: &[String]) -> Result<Option<ScreenshotRequest>, AnyError> {
    if args.first().is_none_or(|arg| arg != "--screenshots") {
        return Ok(None);
    }
    if args.len() != 2 && !(args.len() == 4 && args[2] == "--scene") {
        return Err("Usage: h5jive --screenshots SCENES.dip [--scene NAME]".into());
    }
    let project = canonical_path(Path::new(&args[1]));
    let scenes = load_scenes(&project)?;
    if args.len() == 4 {
        return scenes
            .into_iter()
            .find(|scene| scene.name == args[3])
            .map(|scene| Some(ScreenshotRequest::Scene(scene)))
            .ok_or_else(|| format!("Unknown screenshot scene: {}", args[3]).into());
    }
    for scene in scenes {
        println!(
            "Capturing {} -> {}",
            scene.name,
            display_path(&scene.output)
        );
        let status = std::process::Command::new(env::current_exe()?)
            .arg("--screenshots")
            .arg(&project)
            .arg("--scene")
            .arg(&scene.name)
            .status()?;
        if !status.success() {
            return Err(format!("Screenshot scene {} failed ({status})", scene.name).into());
        }
    }
    Ok(Some(ScreenshotRequest::Batch))
}

impl ScreenshotScene {
    fn logical_size(&self) -> [f32; 2] {
        [
            self.width as f32 / self.gui_scale,
            self.height as f32 / self.gui_scale,
        ]
    }

    fn framebuffer_scale(&self) -> f32 {
        self.pixel_ratio as f32 * self.gui_scale
    }

    pub(super) fn settings(&self) -> Result<Settings, AnyError> {
        let mut overrides = String::new();
        for path in &self.settings_files {
            let text = std::fs::read_to_string(path)
                .map_err(|error| format!("Could not read {}: {error}", display_path(path)))?;
            overrides.push_str(&text);
            overrides.push('\n');
        }
        // Automated capture has no network work or persistent preference writes.
        overrides.push_str("\nviewer.application.update_check_on_startup = false\nviewer.application.tutorial_tips = false\n");
        Settings::for_screenshot(&overrides)
    }

    pub(super) fn view(&self) -> ViewMode {
        self.panes[0].view
    }

    pub(super) fn view_override(&self) -> Option<ViewMode> {
        (self.workspace == ScreenshotWorkspace::Inspector).then(|| self.view())
    }

    pub(super) fn inputs(&self) -> Vec<(PathBuf, Option<String>)> {
        let mut inputs = Vec::new();
        match self.workspace {
            ScreenshotWorkspace::DatasetBrowser => {}
            ScreenshotWorkspace::Inspector => {
                if let Some(file) = &self.file {
                    inputs.push((
                        file.clone(),
                        (!self.dataset.is_empty()).then(|| self.dataset.clone()),
                    ));
                }
            }
            ScreenshotWorkspace::PluginLab => {
                if let Some(file) = &self.file {
                    inputs.push((
                        file.clone(),
                        (!self.dataset.is_empty()).then(|| self.dataset.clone()),
                    ));
                }
                if let Some(file) = &self.file_b {
                    inputs.push((
                        file.clone(),
                        (!self.dataset_b.is_empty()).then(|| self.dataset_b.clone()),
                    ));
                }
            }
        }
        inputs
    }
}

pub(super) struct ScreenshotRun {
    scene: ScreenshotScene,
    started: Instant,
    ready_since: Option<Instant>,
    pane_rects: [[f32; 4]; 2],
    regions: HashMap<String, [f32; 4]>,
    source_index: Option<usize>,
    plugin_options: Option<plugins::SnapshotOptions>,
}

impl App {
    pub(super) fn configure_screenshot(&mut self, scene: ScreenshotScene) -> Result<(), AnyError> {
        self.workspace.sidebar_width = scene.sidebar_width;
        self.workspace.dual_split_fraction = scene.split_fraction;
        if scene.details_fraction > 0.0 {
            self.workspace.details_panel_fraction = scene.details_fraction;
        }
        if !scene.update_tag.is_empty() {
            let version = if scene.update_version.is_empty() {
                scene.update_tag.trim_start_matches('v').to_owned()
            } else {
                scene.update_version.clone()
            };
            self.workspace.updater.status = UpdateStatus::Available {
                tag: scene.update_tag.clone(),
                version,
            };
            self.workspace.updater.release_url =
                (!scene.update_url.is_empty()).then(|| scene.update_url.clone());
        }
        let mut source_index = None;
        let mut plugin_options = None;
        match scene.workspace {
            ScreenshotWorkspace::Inspector => {
                self.workspace.workspace_mode = WorkspaceMode::DataInspector;
                if scene.mirror
                    && scene
                        .panes
                        .iter()
                        .any(|pane| !pane.metadata_attribute.is_empty())
                {
                    return Err(
                        "Screenshot metadata editing is not supported in mirrored scenes".into(),
                    );
                }
                if scene.welcome {
                    self.workspace.dual_view = None;
                    self.pane.view = scene.panes[0].view;
                } else {
                    self.refresh_selection();
                    self.apply_screenshot_pane(&scene.panes[0])?;
                    if scene.mirror {
                        self.workspace.dual_views =
                            [Some(scene.panes[0].view), Some(scene.panes[1].view)];
                        self.set_view_layout(Some(DualViewMode::Mirror));
                        self.with_inactive_view_state(|app| {
                            app.apply_screenshot_pane(&scene.panes[1])?;
                            app.restore_screenshot_color_range_preferences();
                            Ok::<(), AnyError>(())
                        })
                        .ok_or("Mirror pane was not initialized")??;
                    }
                }
                self.restore_screenshot_color_range_preferences();
            }
            ScreenshotWorkspace::PluginLab => {
                self.workspace.workspace_mode = WorkspaceMode::PluginLab;
                self.workspace.dataset_browser =
                    DatasetBrowser::transient(&self.settings.dataset_sources);
                if !scene.source.is_empty() {
                    let (index, source) = self.screenshot_source(&scene.source)?;
                    self.workspace.dataset_browser.select_snapshot_source(index);
                    self.workspace.dataset_browser.refresh(index, &source);
                    source_index = Some(index);
                }
                let options = plugins::SnapshotOptions {
                    key: scene.plugin.clone(),
                    dataset_a: scene.dataset.clone(),
                    dataset_b: scene.dataset_b.clone(),
                    operation: scene.operation.clone(),
                    source: source_index.unwrap_or(0),
                    from_date: scene.from_date.clone(),
                    through_date: scene.through_date.clone(),
                    variables: scene.variables.clone(),
                    bounds: scene.bounds,
                    expanded_paths: scene.expanded_paths.clone(),
                    preview: scene.preview,
                };
                self.workspace.plugins.configure_snapshot(
                    &options,
                    &self.session.files,
                    &self.settings,
                )?;
                plugin_options = Some(options);
                self.refresh_selection();
            }
            ScreenshotWorkspace::DatasetBrowser => {
                self.workspace.workspace_mode = WorkspaceMode::DatasetBrowser;
                self.workspace.dataset_browser =
                    DatasetBrowser::transient(&self.settings.dataset_sources);
                let (index, source) = self.screenshot_source(&scene.source)?;
                self.workspace.dataset_browser.select_snapshot_source(index);
                self.workspace.dataset_browser.refresh(index, &source);
                source_index = Some(index);
            }
        }
        if !scene.details_tab.is_empty() {
            self.dataset.details_tab = match scene.details_tab.as_str() {
                "file" => DetailsTab::File,
                "attributes" => DetailsTab::Attributes,
                "statistics" => DetailsTab::Statistics,
                "distribution" => DetailsTab::Distribution,
                "coordinates" => DetailsTab::Coordinates,
                _ => return Err("Unknown screenshot details tab".into()),
            };
            self.dataset.details_default_pending = false;
        }
        self.session.screenshot = Some(ScreenshotRun {
            scene,
            started: Instant::now(),
            ready_since: None,
            pane_rects: [[0.0; 4]; 2],
            regions: HashMap::new(),
            source_index,
            plugin_options,
        });
        Ok(())
    }

    fn screenshot_source(&self, id: &str) -> Result<(usize, DatasetSource), AnyError> {
        let index = self
            .settings
            .dataset_sources
            .iter()
            .position(|source| source.id == id)
            .ok_or_else(|| format!("Screenshot dataset source is not registered: {id}"))?;
        Ok((index, self.settings.dataset_sources[index].clone()))
    }

    fn restore_screenshot_color_range_preferences(&mut self) {
        self.pane.heatmap.colorbar.reset_to_preference();
        self.pane.volume.colorbar.reset_to_preference();
        self.pane.geo.map_colorbar.reset_to_preference();
        self.pane.geo.globe_colorbar.reset_to_preference();
    }

    fn apply_screenshot_pane(&mut self, pane: &ScreenshotPane) -> Result<(), AnyError> {
        let selection = self
            .session
            .selection
            .as_ref()
            .ok_or("No screenshot dataset selected")?;
        let shape = self.session.files[selection.file]
            .dataset_info(&selection.path)?
            .shape;
        if !pane.pinned.is_empty()
            && (pane.pinned.len() != shape.len()
                || pane
                    .pinned
                    .iter()
                    .zip(&shape)
                    .any(|(index, len)| index >= len))
        {
            return Err(format!(
                "Screenshot pinned indices {:?} are outside dataset shape {shape:?}",
                pane.pinned
            )
            .into());
        }
        if matches!(pane.view, ViewMode::Data | ViewMode::Slice2d) {
            if pane.row_axis >= shape.len() || pane.column_axis >= shape.len() {
                return Err("Screenshot table/slice axes are outside the dataset rank".into());
            }
            if pane.scroll_row >= shape[pane.row_axis]
                || pane.scroll_column >= shape[pane.column_axis]
            {
                return Err("Screenshot table scroll position is outside the dataset".into());
            }
            let mut slice = self
                .pane
                .applied_table
                .clone()
                .ok_or("Screenshot needs an array dataset")?;
            slice.row_axis = Some(pane.row_axis);
            slice.column_axis = pane.column_axis;
            if !pane.pinned.is_empty() {
                slice.pinned = pane.pinned.clone();
            }
            self.pane.draft_table = Some(slice.clone());
            self.pane.applied_table = Some(slice.clone());
            self.pane.heatmap.draft_slice = Some(slice.clone());
            self.pane.heatmap.applied_slice = Some(slice);
        }
        if !pane.pinned.is_empty() {
            if let Some(slice) = &mut self.pane.profile.draft_slice {
                slice.pinned = pane.pinned.clone();
            }
            self.pane.profile.applied_slice = self.pane.profile.draft_slice.clone();
            if let Some(slice) = &mut self.pane.volume.draft_slice {
                if let Some(hidden) = slice.hidden {
                    slice.pinned = pane.pinned[hidden];
                }
            }
            self.pane.volume.applied_slice = self.pane.volume.draft_slice.clone();
        }
        self.pane.heatmap.log_scale = pane.log_scale;
        self.pane.profile.log_scale = pane.log_scale;
        self.pane.volume.log_scale = pane.log_scale;
        if pane.volume_zoom > self.settings.volume_max_zoom {
            return Err("Screenshot volume_zoom exceeds the configured viewer maximum".into());
        }
        self.pane.volume.zoom = pane.volume_zoom;
        self.pane.volume.rotation = VolumeRotation::from_angles(pane.volume_yaw, pane.volume_pitch);
        self.pane.volume.projection = Some(match pane.volume_projection.as_str() {
            "isometric" => VolumeProjection::Isometric,
            "xy" => VolumeProjection::Xy,
            "yz" => VolumeProjection::Yz,
            "zx" => VolumeProjection::Zx,
            _ => return Err("Unknown screenshot volume projection".into()),
        });
        self.pane.volume.opacity = pane.opacity;
        self.pane.volume.draft_opacity = pane.opacity;
        if pane.show_fill {
            self.pane.value_visibility.fill = true;
            self.pane.volume.visibility.fill = true;
            self.pane.geo.visibility.fill = true;
        }
        self.pane.geo.map_log_scale = pane.log_scale;
        self.pane.geo.globe_log_scale = pane.log_scale;
        self.pane.geo.globe_auto_fit = pane.globe_auto_fit;
        self.pane.geo.map_auto_fit = pane.map_auto_fit;
        if !pane.globe_auto_fit {
            self.pane.geo.globe_zoom = pane.globe_zoom;
        }
        if !pane.map_auto_fit {
            if !(1.0..=self.settings.map_max_zoom).contains(&pane.map_zoom) {
                return Err("Screenshot map_zoom is outside the configured viewer limits".into());
            }
            let mut viewport = MapViewport {
                center: [pane.map_longitude, pane.map_latitude],
                zoom: pane.map_zoom,
            };
            viewport.clamp();
            self.pane.geo.map_viewport = viewport;
        }
        if matches!(pane.view, ViewMode::WorldMap | ViewMode::Globe) {
            let source = self
                .selected_geo_source()
                .ok_or("Screenshot dataset has no supported geolocation")?;
            if pane
                .geo_time
                .is_some_and(|time| source.shape.len() < 3 || time >= source.shape[0])
            {
                return Err("Screenshot geo_time is outside the dataset".into());
            }
            if !pane.globe_auto_fit
                && !(self.settings.globe_zoom_min..=self.settings.globe_zoom_max)
                    .contains(&pane.globe_zoom)
            {
                return Err("Screenshot globe_zoom is outside the configured viewer limits".into());
            }
            let default = if pane.view == ViewMode::Globe {
                self.settings.globe_pinned_default
            } else {
                self.settings.map_pinned_default
            };
            let scan = source
                .geolocation
                .scan_direction
                .as_ref()
                .map_or(ScanFilter::Both, |scan| scan.default_filter);
            let controls = if pane.view == ViewMode::Globe {
                &mut self.pane.geo.globe_controls
            } else {
                &mut self.pane.geo.map_controls
            };
            controls.sync_source(
                Some((&source.selection, &source.shape)),
                default,
                scan,
                source.geolocation.default_time,
            );
            if source.shape.len() == 4 && !pane.pinned.is_empty() {
                controls.applied.pinned = pane.pinned[3];
            }
            controls.applied.time = pane.geo_time;
            controls.applied.show_pics = pane.show_sites;
            controls.applied.opacity = pane.opacity;
            controls.draft = controls.applied;
        }
        Ok(())
    }

    pub(super) fn prepare_screenshot_frame(&mut self) -> Result<(), String> {
        let Some(run) = &self.session.screenshot else {
            return Ok(());
        };
        let workspace = run.scene.workspace;
        let panes = run.scene.panes.clone();
        let plugin_options = run.plugin_options.clone();
        let source_index = run.source_index;
        let popup = run.scene.popup.clone();
        let file_drop = run.scene.file_drop;
        let pointer_fraction = run.scene.pointer_fraction;
        let logical_width = run.scene.logical_size()[0];
        match popup.as_str() {
            "dip_overrides" => self.workspace.show_dip_override_help = true,
            "appearances" => self.workspace.show_appearance_help = true,
            _ => {}
        }
        if file_drop {
            self.session.file_drop.hovering = true;
            self.session.file_drop.pointer_x = Some(logical_width * pointer_fraction);
        }
        match workspace {
            ScreenshotWorkspace::Inspector => {
                let active = self
                    .workspace
                    .dual_view
                    .as_ref()
                    .map_or(0, |dual| dual.active);
                self.set_screenshot_scroll(&panes[active]);
                self.poll_screenshot_statistics();
                self.with_inactive_view_state(|app| app.set_screenshot_scroll(&panes[1 - active]));
                self.with_inactive_view_state(|app| app.poll_screenshot_statistics());
            }
            ScreenshotWorkspace::PluginLab => {
                let options = plugin_options
                    .as_ref()
                    .ok_or("Screenshot plugin options were not configured")?;
                self.workspace.plugins.advance_snapshot(options)?;
            }
            ScreenshotWorkspace::DatasetBrowser => {
                if let Some(index) = source_index {
                    self.workspace.dataset_browser.select_snapshot_source(index);
                }
            }
        }
        Ok(())
    }

    fn poll_screenshot_statistics(&mut self) {
        let Some(selection) = self.session.selection.clone() else {
            return;
        };
        let wants_quartiles = self.pane.heatmap.colorbar.wants_quartiles(&self.settings)
            || self.pane.volume.colorbar.wants_quartiles(&self.settings)
            || self.pane.geo.map_colorbar.wants_quartiles(&self.settings)
            || self.pane.geo.globe_colorbar.wants_quartiles(&self.settings);
        let details_need_statistics = matches!(
            self.dataset.details_tab,
            DetailsTab::Statistics | DetailsTab::Distribution
        );
        if wants_quartiles || details_need_statistics {
            self.poll_statistics(&selection);
        }
    }

    fn prepare_screenshot_metadata(&mut self) -> Result<(), String> {
        let Some(run) = &self.session.screenshot else {
            return Ok(());
        };
        if run.scene.workspace != ScreenshotWorkspace::Inspector {
            return Ok(());
        }
        let pane = &run.scene.panes[0];
        if pane.view != ViewMode::Metadata
            || pane.metadata_attribute.is_empty()
            || self.metadata.selected_attribute.as_deref() == Some(pane.metadata_attribute.as_str())
        {
            return Ok(());
        }
        let Some(Ok(snapshot)) = &self.metadata.snapshot else {
            return Ok(());
        };
        let attribute = snapshot
            .attributes
            .iter()
            .find(|attr| attr.name == pane.metadata_attribute)
            .ok_or_else(|| {
                format!(
                    "Screenshot metadata attribute does not exist: {}",
                    pane.metadata_attribute
                )
            })?;
        self.metadata.selected_attribute = Some(attribute.name.clone());
        self.metadata.creating_attribute = false;
        self.metadata.new_name = attribute.name.clone();
        self.metadata.new_value = if pane.metadata_draft.is_empty() {
            attribute.value.clone()
        } else {
            pane.metadata_draft.clone()
        };
        self.metadata.new_array = !attribute.shape.is_empty();
        self.metadata.validation = None;
        self.session.screenshot.as_mut().unwrap().ready_since = None;
        Ok(())
    }

    fn metadata_editor_ready(&self, pane: &ScreenshotPane) -> bool {
        if pane.metadata_attribute.is_empty() {
            return true;
        }
        let Some(Ok(snapshot)) = &self.metadata.snapshot else {
            return false;
        };
        let Some(attribute) = snapshot
            .attributes
            .iter()
            .find(|attr| attr.name == pane.metadata_attribute)
        else {
            return false;
        };
        let expected = if pane.metadata_draft.is_empty() {
            attribute.value.as_str()
        } else {
            pane.metadata_draft.as_str()
        };
        self.metadata.selected_attribute.as_deref() == Some(pane.metadata_attribute.as_str())
            && !self.metadata.creating_attribute
            && self.metadata.new_value == expected
    }

    pub(super) fn record_screenshot_pane(&mut self, ui: &Ui, pane: usize) {
        if let Some(run) = &mut self.session.screenshot {
            let origin = ui.cursor_screen_pos();
            let size = ui.content_region_avail();
            run.pane_rects[pane] = [
                origin[0],
                origin[1],
                origin[0] + size[0],
                origin[1] + size[1],
            ];
        }
    }

    pub(super) fn record_screenshot_view(&mut self, pane: usize) {
        if self.session.screenshot.is_none() {
            return;
        }
        let figure = self.pane.figure_rect;
        if figure[2] > 0.0 && figure[3] > 0.0 {
            record_region(&format!("figure_{pane}"), semantic_bounds(figure));
            if let Some(legend) = self
                .pane
                .figure_legend_rect
                .filter(|rect| rect[2] > 0.0 && rect[3] > 0.0)
            {
                record_region(&format!("figure_legend_{pane}"), semantic_bounds(legend));
            }
        }
        let viewer = self.pane.view_rect;
        if viewer[2] > 0.0 && viewer[3] > 0.0 {
            record_region("viewer", semantic_bounds(viewer));
        }
    }

    fn set_screenshot_scroll(&mut self, pane: &ScreenshotPane) {
        if pane.view == ViewMode::Data {
            // Repeat until capture: new ImGui tables learn their scroll extent
            // from the previous frame, so a first-frame request alone is lost.
            self.pane.table_scroll_to_row = Some(pane.scroll_row);
            self.pane.table_scroll_to_column = Some(pane.scroll_column);
        }
    }

    fn screenshot_pane_ready(&self) -> bool {
        let busy = self.dataset.statistics_job.is_busy()
            || self.pane.rgb.job.is_busy()
            || self.metadata.load_job.is_busy()
            || self.pane.table_reads.is_busy()
            || self.pane.heatmap.tile_job.is_busy()
            || self.pane.heatmap.overview_job.is_busy()
            || self.pane.heatmap.view_overview_job.is_busy()
            || self.pane.heatmap.range_job.is_busy()
            || self.pane.profile.job.is_busy()
            || self.pane.volume.job.is_busy()
            || self.pane.volume.raster_job.is_some()
            || self.pane.geo.map_job.is_busy()
            || self.pane.geo.globe_rotation.is_some();
        if busy {
            return false;
        }
        if self.session.selection.is_none() {
            return true;
        }
        let selection = self.session.selection.as_ref().unwrap();
        let statistics_ready = self
            .dataset
            .statistics_cache
            .get(&(selection.clone(), self.dataset_version(selection.file)))
            .is_some_and(Result::is_ok);
        let details_need_statistics = matches!(
            self.dataset.details_tab,
            DetailsTab::Statistics | DetailsTab::Distribution
        );
        if details_need_statistics && !statistics_ready {
            return false;
        }
        let wants_quartiles = self.pane.heatmap.colorbar.wants_quartiles(&self.settings)
            || self.pane.volume.colorbar.wants_quartiles(&self.settings)
            || self.pane.geo.map_colorbar.wants_quartiles(&self.settings)
            || self.pane.geo.globe_colorbar.wants_quartiles(&self.settings);
        if wants_quartiles && !statistics_ready {
            return false;
        }
        let rgb = self.session.files[selection.file].derived_semantics(&selection.path)
            == Some(h5jive_data::DerivedSemantics::Rgb);
        match self.pane.view {
            ViewMode::Data => !self.pane.region_cache.is_empty(),
            ViewMode::Metadata => {
                self.metadata.snapshot.as_ref().is_some_and(Result::is_ok)
                    && self
                        .session
                        .screenshot
                        .as_ref()
                        .is_none_or(|run| self.metadata_editor_ready(&run.scene.panes[0]))
            }
            ViewMode::Profiles1d => self
                .pane
                .profile
                .cache
                .as_ref()
                .is_some_and(|(_, data)| data.is_ok()),
            ViewMode::Slice2d => {
                if rgb {
                    self.pane.rgb.has_ready_image()
                } else {
                    self.pane
                        .heatmap
                        .cache
                        .as_ref()
                        .is_some_and(|(_, data)| data.is_ok())
                        || self
                            .pane
                            .heatmap
                            .overview_cache
                            .as_ref()
                            .is_some_and(|(_, data)| data.is_ok())
                        || self
                            .pane
                            .heatmap
                            .view_overview_cache
                            .as_ref()
                            .is_some_and(|(_, data)| data.is_ok())
                }
            }
            ViewMode::Spatial3d => self.pane.volume.raster.is_some(),
            ViewMode::WorldMap | ViewMode::Globe => {
                (self
                    .pane
                    .geo
                    .map_cache
                    .as_ref()
                    .is_some_and(|(_, data)| data.is_ok())
                    || self
                        .pane
                        .geo
                        .map_preview_cache
                        .as_ref()
                        .is_some_and(|(_, data)| data.is_ok())
                    || self
                        .pane
                        .geo
                        .map_overview_cache
                        .as_ref()
                        .is_some_and(|(_, data)| data.is_ok()))
                    && self.pane.geo.earth_texture.is_some()
                    && (self.pane.view != ViewMode::Globe
                        || !self.pane.geo.globe_auto_center_pending)
            }
        }
    }

    pub(super) fn screenshot_ready(&mut self) -> bool {
        let Some(run) = &self.session.screenshot else {
            return false;
        };
        match run.scene.workspace {
            ScreenshotWorkspace::Inspector => {
                self.screenshot_pane_ready()
                    && self
                        .with_inactive_view_state(|app| app.screenshot_pane_ready())
                        .unwrap_or(true)
            }
            ScreenshotWorkspace::PluginLab => run
                .plugin_options
                .as_ref()
                .is_some_and(|options| self.workspace.plugins.snapshot_ready(options)),
            ScreenshotWorkspace::DatasetBrowser => run
                .source_index
                .is_some_and(|index| self.workspace.dataset_browser.snapshot_ready(index)),
        }
    }
}

/// No Winit event loop, native window, display server, or screen recording API.
/// ImGui and the existing view code render directly into a copyable GPU texture.
pub(super) fn render_scene(mut app: App, scene: ScreenshotScene) -> Result<(), AnyError> {
    use super::view_gpu::OffscreenGpu;
    use dear_app::imgui::{ConfigFlags, Context, ThemePreset};
    use dear_imgui_wgpu::{FramebufferExtent, GammaMode, WgpuInitInfo, WgpuRenderer};

    let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
    descriptor.backends = app
        .settings
        .graphics_backend
        .unwrap_or(wgpu::Backends::PRIMARY)
        .with_env();
    let instance = wgpu::Instance::new(descriptor);
    let adapter =
        pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))?;
    let (device, queue) =
        pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))?;
    let width = scene.width * scene.pixel_ratio;
    let height = scene.height * scene.pixel_ratio;
    if width.max(height) > device.limits().max_texture_dimension_2d {
        return Err("Screenshot dimensions exceed this GPU's texture limit".into());
    }
    app.resource_monitor
        .set_graphics_adapter(device.adapter_info());
    app.display_backend = Some("Offscreen");
    let mut context = Context::create();
    context.set_ini_filename(None::<String>)?;
    let preset = match app.settings.profiles[app.settings.active_profile].base {
        Theme::Dark => ThemePreset::Dark,
        Theme::Light => ThemePreset::Light,
        Theme::Classic => ThemePreset::Classic,
    };
    dear_app::imgui::Theme {
        preset,
        ..Default::default()
    }
    .apply_to_context(&mut context);
    let logical_size = scene.logical_size();
    let framebuffer_scale = scene.framebuffer_scale();
    context
        .font_atlas()
        .add_font(&[FontSource::default_vector_with_size(13.0)
            .with_config(FontConfig::new().rasterizer_density(framebuffer_scale))]);
    context.io_mut().set_display_size(logical_size);
    context
        .io_mut()
        .set_display_framebuffer_scale([framebuffer_scale; 2]);
    context
        .io_mut()
        .set_config_flags(ConfigFlags::NO_MOUSE | ConfigFlags::NO_KEYBOARD);
    let format = wgpu::TextureFormat::Rgba8UnormSrgb;
    let mut renderer = WgpuRenderer::new(
        WgpuInitInfo::new(device.clone(), queue.clone(), format),
        &mut context,
    )?;
    renderer.set_gamma_mode(GammaMode::Auto);
    let plot_context = PlotContext::create(&context);
    let target = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("H5Jive screenshot GUI"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let target_view = target.create_view(&Default::default());
    let result = (|| -> Result<(), AnyError> {
        let mut last_frame = Instant::now();
        loop {
            let now = Instant::now();
            context.io_mut().set_delta_time(
                now.duration_since(last_frame)
                    .as_secs_f32()
                    .max(1.0 / 1000.0),
            );
            last_frame = now;
            app.expire_notices(now);
            app.workspace.plugins.poll(&mut app.session.notices);
            app.prepare_screenshot_frame()?;
            app.prepare_screenshot_metadata()?;
            let mut gpu = OffscreenGpu {
                device: &device,
                queue: &queue,
                renderer: &mut renderer,
            };
            app.ensure_earth_texture(&mut gpu);
            app.poll_volume_raster(&mut gpu);
            app.poll_rgb_raster(&mut gpu);
            app.with_inactive_view_state(|app| {
                app.ensure_earth_texture(&mut gpu);
                app.poll_volume_raster(&mut gpu);
                app.poll_rgb_raster(&mut gpu);
            });
            let token = context.begin_frame();
            let ui = token.ui();
            let plot_ui = ui.implot(&plot_context);
            let frame_start = Instant::now();
            clear_regions();
            app.draw(ui, &plot_ui, &plot_context);
            let regions = take_regions();
            if let Some(run) = app.session.screenshot.as_mut() {
                run.regions = regions;
            }
            app.resource_monitor.record_ui_time(frame_start.elapsed());
            let pending = token.render(renderer.renderer_consumer()?);
            let mut encoder = device.create_command_encoder(&Default::default());
            {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("H5Jive screenshot GUI pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &target_view,
                        resolve_target: None,
                        depth_slice: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    ..Default::default()
                });
                renderer.render(pending, &mut pass, FramebufferExtent::new(width, height))?;
            }
            queue.submit([encoder.finish()]);
            if let Some(error) = app
                .session
                .notices
                .iter()
                .find(|notice| notice.kind == NoticeKind::Error)
            {
                return Err(format!("Screenshot aborted: {}", error.message).into());
            }
            let ready = app.screenshot_ready() && app.session.notices.iter().next().is_none();
            let run = app.session.screenshot.as_mut().unwrap();
            if run.started.elapsed() > scene.timeout {
                return Err(format!(
                    "Screenshot scene {} timed out waiting for loaded views",
                    scene.name
                )
                .into());
            }
            if ready {
                if run.ready_since.get_or_insert(now).elapsed() >= scene.settle {
                    let active = app
                        .workspace
                        .dual_view
                        .as_ref()
                        .map_or(0, |dual| dual.active);
                    let rect = resolve_region(&scene.region, run, logical_size, active)?;
                    let native = readback_gui(&device, &queue, &target)?;
                    let output = crop_client_image(&native, logical_size, rect, framebuffer_scale)?;
                    save_scene_image(&scene.output, &output)?;
                    println!("Saved {}", display_path(&scene.output));
                    return Ok(());
                }
            } else {
                run.ready_since = None;
            }
            std::thread::sleep(Duration::from_millis(40));
        }
    })();
    if let Err(error) = &result {
        app.show_notice(NoticeKind::Error, error.to_string());
    }
    renderer.shutdown(&mut context)?;
    result
}

fn resolve_region(
    name: &str,
    run: &ScreenshotRun,
    logical: [f32; 2],
    active: usize,
) -> Result<[f32; 4], String> {
    let rect = match name {
        "gui" => [0.0, 0.0, logical[0], logical[1]],
        "view_a" => run.pane_rects[0],
        "view_b" => run.pane_rects[1],
        "figure" => {
            let figure = run
                .regions
                .get(&format!("figure_{active}"))
                .copied()
                .filter(valid_rect);
            let legend = run
                .regions
                .get(&format!("figure_legend_{active}"))
                .copied()
                .filter(valid_rect);
            match (figure, legend) {
                (Some(figure), Some(legend)) => [
                    figure[0].min(legend[0]),
                    figure[1].min(legend[1]),
                    figure[2].max(legend[2]),
                    figure[3].max(legend[3]),
                ],
                (Some(figure), None) => figure,
                (None, Some(legend)) => legend,
                (None, None) => {
                    return Err("Screenshot figure region was not recorded".into());
                }
            }
        }
        "figure_legend" => run
            .regions
            .get(&format!("figure_legend_{active}"))
            .copied()
            .filter(valid_rect)
            .ok_or("Screenshot figure legend region was not recorded")?,
        other => run
            .regions
            .get(other)
            .copied()
            .filter(valid_rect)
            .ok_or_else(|| format!("Screenshot region was not recorded: {other}"))?,
    };
    if valid_rect(&rect) {
        Ok(rect)
    } else {
        Err(format!("Screenshot region is empty: {name}"))
    }
}

fn valid_rect(rect: &[f32; 4]) -> bool {
    rect.iter().all(|value| value.is_finite()) && rect[2] > rect[0] && rect[3] > rect[1]
}

fn semantic_bounds(rect: [f32; 4]) -> [f32; 4] {
    [rect[0], rect[1], rect[0] + rect[2], rect[1] + rect[3]]
}

fn readback_gui(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    target: &wgpu::Texture,
) -> Result<RgbaImage, AnyError> {
    let width = target.width();
    let height = target.height();
    let stride = (width * 4).div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT)
        * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("H5Jive screenshot readback"),
        size: stride as u64 * height as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        target.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(stride),
                rows_per_image: Some(height),
            },
        },
        target.size(),
    );
    let submission = queue.submit([encoder.finish()]);
    // A single GPU fence completes this callback; there is no worker channel or
    // application polling loop. Row padding is removed after the fence.
    let mapped = Arc::new(AtomicBool::new(false));
    let callback_status = Arc::clone(&mapped);
    buffer
        .slice(..)
        .map_async(wgpu::MapMode::Read, move |result| {
            callback_status.store(result.is_ok(), Ordering::Release);
        });
    device.poll(wgpu::PollType::Wait {
        submission_index: Some(submission),
        timeout: Some(Duration::from_secs(30)),
    })?;
    if !mapped.load(Ordering::Acquire) {
        return Err("GPU screenshot readback failed".into());
    }
    let bytes = buffer.slice(..).get_mapped_range()?;
    let rgba = bytes
        .chunks_exact(stride as usize)
        .flat_map(|row| row[..width as usize * 4].iter().copied())
        .collect();
    drop(bytes);
    buffer.unmap();
    RgbaImage::from_raw(width, height, rgba)
        .ok_or_else(|| "GPU screenshot byte count is incorrect".into())
}

fn save_scene_image(path: &Path, image: &RgbaImage) -> Result<(), AnyError> {
    let parent = path
        .parent()
        .ok_or("Screenshot output has no parent directory")?;
    std::fs::create_dir_all(parent)
        .map_err(|error| format!("Could not create {}: {error}", display_path(parent)))?;
    let temporary = path.with_extension(format!("{}.tmp", std::process::id()));
    let result = (|| {
        image
            .save_with_format(&temporary, image::ImageFormat::Png)
            .map_err(|error| error.to_string())?;
        std::fs::rename(&temporary, path).map_err(|error| error.to_string())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
    result.map_err(|error| format!("Could not save {}: {error}", display_path(path)).into())
}

fn crop_client_image(
    native: &RgbaImage,
    logical: [f32; 2],
    rect: [f32; 4],
    ratio: f32,
) -> Result<RgbaImage, String> {
    if logical.iter().any(|v| !v.is_finite() || *v <= 0.0)
        || rect.iter().any(|v| !v.is_finite())
        || rect[0] < 0.0
        || rect[1] < 0.0
        || rect[2] <= rect[0]
        || rect[3] <= rect[1]
        || rect[2] > logical[0]
        || rect[3] > logical[1]
    {
        return Err("Screenshot region is outside the GUI client area".into());
    }
    if !ratio.is_finite()
        || ratio <= 0.0
        || native.width() != (logical[0] * ratio).round() as u32
        || native.height() != (logical[1] * ratio).round() as u32
    {
        return Err("Screenshot framebuffer does not match the scene resolution".into());
    }
    let x = (rect[0] * ratio).round() as u32;
    let y = (rect[1] * ratio).round() as u32;
    let w = ((rect[2] * ratio).round() as u32).saturating_sub(x);
    let h = ((rect[3] * ratio).round() as u32).saturating_sub(y);
    Ok(imageops::crop_imm(native, x, y, w, h).to_image())
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    #[test]
    fn semantic_regions_convert_xywh_rectangles_to_bounds() {
        assert_eq!(
            semantic_bounds([10.0, 20.0, 300.0, 280.0]),
            [10.0, 20.0, 310.0, 300.0]
        );
    }

    fn bundled_scenes() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../settings/scenes/scenes.dip")
    }

    fn scene_app(scene: &ScreenshotScene) -> App {
        let settings = scene.settings().unwrap();
        let inputs = scene.inputs();
        let files: Vec<File> = inputs
            .iter()
            .map(|(path, _)| File::open(path).unwrap())
            .collect();
        let selection = resolve_startup_selection(&files, &inputs).unwrap();
        let view = scene.view_override().unwrap_or(settings.default_view);
        App {
            session: SessionState::new(files, &inputs, selection),
            workspace: WorkspaceState::new(&settings),
            dataset: DatasetState::new(),
            metadata: MetadataState::default(),
            pane: PaneState::new(&settings, view),
            settings,
            resource_monitor: ResourceMonitor::new(),
            gpu_initialized: Arc::new(AtomicBool::new(false)),
            wayland_session: false,
            forwarded_x11: false,
            display_backend: None,
        }
    }

    #[test]
    fn screenshot_scene_collection_covers_all_views_and_loads_standalone_or_project() {
        let path = bundled_scenes();
        let standalone = load_scenes(&path).unwrap();
        let project = load_scenes(&path.with_file_name("DIPfile")).unwrap();
        assert_eq!(standalone.len(), 23);
        assert_eq!(
            standalone
                .iter()
                .map(|s| (&s.name, &s.output))
                .collect::<Vec<_>>(),
            project
                .iter()
                .map(|s| (&s.name, &s.output))
                .collect::<Vec<_>>()
        );
        for (name, view) in [
            ("view-data", ViewMode::Data),
            ("view-1d-profile", ViewMode::Profiles1d),
            ("view-2d-slice", ViewMode::Slice2d),
            ("view-3d-volume", ViewMode::Spatial3d),
            ("view-world", ViewMode::WorldMap),
            ("view-globe", ViewMode::Globe),
            ("view-metadata", ViewMode::Metadata),
        ] {
            let scene = standalone.iter().find(|s| s.name == name).unwrap();
            assert!(scene.name.starts_with("view-"));
            assert_eq!(scene.workspace, ScreenshotWorkspace::Inspector);
            assert!(!scene.mirror);
            assert_eq!(scene.view(), view);
            assert_eq!(scene.output.file_stem().unwrap(), scene.name.as_str());
            let mut app = scene_app(scene);
            app.configure_screenshot(scene.clone()).unwrap();
            assert_eq!(app.pane.view, view);
            assert!(!app.settings.update_check_on_startup);
            if view == ViewMode::Metadata {
                assert_eq!(scene.panes[0].metadata_attribute, "array_i32_value");
                assert!(app.pane.label_metadata.units.is_none());
            } else {
                assert_eq!(
                    app.pane.label_metadata.units.as_deref(),
                    Some("photons/s.sr.cm2.nm")
                );
            }
        }
        for (name, workspace) in [
            ("plugin-path-comparison", ScreenshotWorkspace::PluginLab),
            ("plugin-value-comparison", ScreenshotWorkspace::PluginLab),
            (
                "plugin-dataset-manipulation",
                ScreenshotWorkspace::PluginLab,
            ),
            (
                "plugin-spatiotemporal-subset",
                ScreenshotWorkspace::PluginLab,
            ),
            ("plugin-dipl-data-pattern", ScreenshotWorkspace::PluginLab),
            ("dataset-browser", ScreenshotWorkspace::DatasetBrowser),
        ] {
            let scene = standalone.iter().find(|scene| scene.name == name).unwrap();
            assert_eq!(scene.workspace, workspace);
            assert_eq!(scene.output.file_stem().unwrap(), scene.name.as_str());
        }
    }

    #[test]
    fn screenshot_mirror_preserves_dataset_labels_and_independent_pane_controls() {
        let scene = load_scenes(&bundled_scenes())
            .unwrap()
            .into_iter()
            .find(|s| s.mirror)
            .unwrap();
        let mut app = scene_app(&scene);
        app.configure_screenshot(scene.clone()).unwrap();
        assert_eq!(
            app.workspace.dual_view.as_ref().unwrap().mode,
            DualViewMode::Mirror
        );
        assert_eq!(app.pane.view, ViewMode::Data);
        let slice = app.pane.applied_table.as_ref().unwrap();
        assert_eq!((slice.row_axis, slice.column_axis), (Some(1), 2));
        assert_eq!(slice.pinned, [0, 0, 0, 32]);
        let selection = app.session.selection.clone();
        let label = app.pane.label_metadata.clone();
        app.with_inactive_view_state(|app| {
            assert_eq!(app.pane.view, ViewMode::Globe);
            assert_eq!(app.pane.geo.globe_controls.applied.pinned, 32);
            assert_eq!(app.pane.label_metadata.units, label.units);
        })
        .unwrap();
        assert_eq!(app.session.selection, selection);
        app.prepare_screenshot_frame().unwrap();
        assert_eq!(
            app.pane.table_scroll_to_row,
            Some(scene.panes[0].scroll_row)
        );
        assert_eq!(
            app.pane.table_scroll_to_column,
            Some(scene.panes[0].scroll_column)
        );
    }

    #[test]
    fn screenshot_readme_table_window_contains_real_fills_infinities_and_values() {
        let scene = load_scenes(&bundled_scenes())
            .unwrap()
            .into_iter()
            .find(|s| s.mirror)
            .unwrap();
        let pane = &scene.panes[0];
        let file = File::open(scene.file.as_ref().unwrap()).unwrap();
        let region = file
            .region(
                &scene.dataset,
                &[0, pane.scroll_row, pane.scroll_column, pane.pinned[3]],
                &[1, 24, 5, 1],
            )
            .unwrap();
        assert!(region
            .data
            .iter()
            .any(|value| Some(*value) == region.fill_value));
        assert!(region.data.iter().any(|value| value.is_infinite()));
        assert!(region
            .data
            .iter()
            .any(|value| value.is_finite() && Some(*value) != region.fill_value));
    }

    #[test]
    fn screenshot_client_crop_scales_regions_without_chrome_or_coordinate_guessing() {
        let mut native = RgbaImage::from_pixel(800, 600, Rgba([255, 0, 0, 255]));
        for y in 80..280 {
            for x in 40..240 {
                native.put_pixel(x, y, Rgba([0, 255, 0, 255]));
            }
        }
        let cropped =
            crop_client_image(&native, [400.0, 300.0], [20.0, 40.0, 120.0, 140.0], 2.0).unwrap();
        assert_eq!(cropped.dimensions(), (200, 200));
        assert!(cropped
            .pixels()
            .all(|pixel| *pixel == Rgba([0, 255, 0, 255])));
        let full =
            crop_client_image(&native, [400.0, 300.0], [0.0, 0.0, 400.0, 300.0], 2.0).unwrap();
        assert_eq!(full.dimensions(), (800, 600));
        assert!(crop_client_image(&native, [400.0, 300.0], [0.0, 0.0, 400.0, 300.0], 1.0).is_err());
        assert!(crop_client_image(&native, [400.0, 300.0], [0.0, 0.0, 401.0, 300.0], 1.0).is_err());
        assert!(crop_client_image(&native, [400.0, 300.0], [0.0; 4], 1.0).is_err());
        assert!(crop_client_image(&native, [400.0, 280.0], [0.0, 0.0, 400.0, 280.0], 1.0).is_err());
    }

    #[test]
    fn screenshot_gui_scale_enlarges_controls_without_changing_png_dimensions() {
        let mut scene = load_scenes(&bundled_scenes())
            .unwrap()
            .into_iter()
            .find(|scene| scene.name == "readme-dual-view")
            .unwrap();
        for density in [1, 2] {
            scene.pixel_ratio = density;
            for scale in [1.0, 1.25, 1.5, 2.0] {
                scene.gui_scale = scale;
                let logical = scene.logical_size();
                let ratio = scene.framebuffer_scale();
                assert_eq!((logical[0] * ratio).round() as u32, scene.width * density);
                assert_eq!((logical[1] * ratio).round() as u32, scene.height * density);
                assert!((13.0 * ratio - 13.0 * density as f32 * scale).abs() < 0.001);
                let image = RgbaImage::new(scene.width * density, scene.height * density);
                let output =
                    crop_client_image(&image, logical, [0.0, 0.0, logical[0], logical[1]], ratio)
                        .unwrap();
                assert_eq!(output.dimensions(), image.dimensions());
            }
        }
        // A noninteger GUI scale must also crop pane coordinates in the same
        // framebuffer space, without resampling or truncating the image edge.
        let image = RgbaImage::from_pixel(600, 450, Rgba([0, 255, 0, 255]));
        let output =
            crop_client_image(&image, [400.0, 300.0], [20.0, 40.0, 120.0, 140.0], 1.5).unwrap();
        assert_eq!(output.dimensions(), (150, 150));
        assert!(output
            .pixels()
            .all(|pixel| *pixel == Rgba([0, 255, 0, 255])));
    }

    #[test]
    fn screenshot_schemas_reject_unknown_views_and_invalid_resolution_before_launch() {
        for extra in [
            "width int = 0",
            "pixel_ratio int = 5",
            "gui_scale float = 0.0",
            "gui_scale float = 4.0",
            "pane_a.view str = \"typo\"",
            "pane_a.volume_projection str = \"ortho\"",
            "layout str = \"dual\"",
            "region str = \"bogus\"",
            "details_tab str = \"bogus\"",
            "popup str = \"bogus\"",
            "pointer_fraction float = 1.5",
            "details_fraction float = 1.5",
        ] {
            let mut project = Project::new().unwrap();
            project.add_source("$unit px = 1\n").unwrap();
            project
                .add_schema(
                    "screenshot_pane",
                    include_str!("../../../../settings/scenes/schema_pane.dip"),
                )
                .unwrap();
            project
                .add_schema(
                    "screenshot_scene",
                    include_str!("../../../../settings/scenes/schema_scene.dip"),
                )
                .unwrap();
            project
                .add_source(&format!(
                    "scenes map : screenshot_scene\nscenes[test]\n  {extra}\n"
                ))
                .unwrap();
            assert!(project.parse().is_err(), "Accepted {extra}");
        }
    }

    #[test]
    fn screenshot_rejects_out_of_range_indices_instead_of_capturing_wrong_data() {
        let scene = load_scenes(&bundled_scenes())
            .unwrap()
            .into_iter()
            .find(|scene| scene.name == "readme-dual-view")
            .unwrap();
        let mut app = scene_app(&scene);
        app.refresh_selection();
        let mut pane = scene.panes[0].clone();
        pane.pinned[3] = 64;
        assert!(app.apply_screenshot_pane(&pane).is_err());
        pane.pinned[3] = 32;
        pane.view = ViewMode::Data;
        pane.scroll_row = 625;
        assert!(app.apply_screenshot_pane(&pane).is_err());
    }

    #[test]
    fn screenshot_camera_controls_keep_auto_fit_and_validate_explicit_zoom() {
        let scenes = load_scenes(&bundled_scenes()).unwrap();
        let globe = scenes
            .iter()
            .find(|scene| scene.name == "view-globe")
            .unwrap();
        let mut app = scene_app(globe);
        app.refresh_selection();
        let mut pane = globe.panes[0].clone();
        assert!(pane.globe_auto_fit);
        assert!(pane.map_auto_fit);
        pane.globe_auto_fit = false;
        pane.globe_zoom = 400.0;
        app.apply_screenshot_pane(&pane).unwrap();
        assert_eq!(app.pane.geo.globe_zoom, 400.0);
        assert!(!app.pane.geo.globe_auto_fit);
        pane.globe_zoom = app.settings.globe_zoom_max + 1.0;
        assert!(app.apply_screenshot_pane(&pane).is_err());

        let world = scenes
            .iter()
            .find(|scene| scene.name == "view-world")
            .unwrap();
        let mut app = scene_app(world);
        app.refresh_selection();
        let mut pane = world.panes[0].clone();
        pane.map_auto_fit = false;
        pane.map_zoom = 1000.0;
        pane.map_longitude = 10.81;
        pane.map_latitude = 47.1;
        app.apply_screenshot_pane(&pane).unwrap();
        assert_eq!(app.pane.geo.map_viewport.zoom, 1000.0);
        assert_eq!(app.pane.geo.map_viewport.center, [10.81, 47.1]);
        assert!(!app.pane.geo.map_auto_fit);
        pane.map_zoom = app.settings.map_max_zoom + 1.0;
        assert!(app.apply_screenshot_pane(&pane).is_err());
    }

    fn load_scene_text(label: &str, source: &str) -> Result<Vec<ScreenshotScene>, AnyError> {
        let path = std::env::temp_dir().join(format!(
            "h5jive_screenshot_scene_{label}_{}.dip",
            std::process::id()
        ));
        std::fs::write(&path, source).unwrap();
        let result = load_scenes(&path);
        let _ = std::fs::remove_file(&path);
        result
    }

    #[test]
    fn screenshot_array_fields_preserve_commas_order_and_nonnegative_indices() {
        let source = concat!(
            "scenes[arrays] : screenshot_scene\n",
            "  welcome = true\n",
            "  output = \"arrays.png\"\n",
            "  variables = [\"temperature,quality\", \"radiance\"]\n",
            "  expanded_paths = [\"/observations/a,b\"]\n",
            "  settings_file = [\"wide, contrast.dip\", \"second.dip\"]\n",
            "  pane_a\n",
            "    pinned = [0, 3, 5]\n",
        );
        let scenes = load_scene_text("arrays", source).unwrap();
        let scene = &scenes[0];
        assert_eq!(scene.variables, ["temperature,quality", "radiance"]);
        assert_eq!(scene.expanded_paths, ["/observations/a,b"]);
        assert_eq!(scene.panes[0].pinned, [0, 3, 5]);
        assert_eq!(
            scene.settings_files[0].file_name().unwrap(),
            "wide, contrast.dip"
        );
        assert_eq!(scene.settings_files[1].file_name().unwrap(), "second.dip");
        for invalid in ["[-1]", "\"0,3,5\"", "[\"wrong\"]"] {
            assert!(load_scene_text("bad-arrays", &source.replace("[0, 3, 5]", invalid)).is_err());
        }
    }

    #[test]
    fn screenshot_metadata_draft_stays_unsaved_and_preserves_source_metadata() {
        let mut scene = load_scenes(&bundled_scenes())
            .unwrap()
            .into_iter()
            .find(|scene| scene.name == "view-data")
            .unwrap();
        scene.panes[0].view = ViewMode::Metadata;
        scene.panes[0].metadata_attribute = "units".into();
        scene.panes[0].metadata_draft = "photons / (s sr cm2 nm)".into();
        let source = scene.file.clone().unwrap();
        let before = std::fs::read(&source).unwrap();
        let mut app = scene_app(&scene);
        app.configure_screenshot(scene.clone()).unwrap();
        let selection = app.session.selection.clone().unwrap();
        let snapshot = inspect_metadata(&source, &selection.path).unwrap();
        app.metadata.selection = Some(selection.clone());
        app.metadata.snapshot = Some(Ok(snapshot));
        app.prepare_screenshot_metadata().unwrap();
        assert_eq!(app.metadata.selected_attribute.as_deref(), Some("units"));
        assert_eq!(app.metadata.new_value, "photons / (s sr cm2 nm)");
        assert!(!app.metadata.creating_attribute);
        assert!(app.metadata.edit_job.is_none());
        assert!(app.metadata.validation.is_none());
        assert!(app.screenshot_pane_ready());
        let after = inspect_metadata(&source, &selection.path).unwrap();
        let units = after
            .attributes
            .iter()
            .find(|attribute| attribute.name == "units")
            .unwrap();
        assert_eq!(units.value, "photons/s.sr.cm2.nm");
        assert_eq!(std::fs::read(&source).unwrap(), before);
    }

    #[test]
    fn screenshot_volume_zoom_sets_camera_magnification_within_runtime_limits() {
        let scene = load_scenes(&bundled_scenes())
            .unwrap()
            .into_iter()
            .find(|scene| scene.name == "view-3d-volume")
            .unwrap();
        assert!(scene.panes[0].volume_zoom > 1.0);
        let mut app = scene_app(&scene);
        app.configure_screenshot(scene.clone()).unwrap();
        assert_eq!(app.pane.volume.zoom, scene.panes[0].volume_zoom);
        let mut pane = scene.panes[0].clone();
        pane.volume_zoom = app.settings.volume_max_zoom + 1.0;
        assert!(app.apply_screenshot_pane(&pane).is_err());
    }

    #[test]
    fn screenshot_workspace_scenes_configure_plugins_and_browser_without_inputs() {
        let scenes = load_scenes(&bundled_scenes()).unwrap();
        for (name, plugin, inputs) in [
            ("plugin-path-comparison", "path_comparison", 2),
            ("plugin-value-comparison", "value_comparison", 2),
            ("plugin-dataset-manipulation", "dataset_manipulation", 2),
            ("plugin-spatiotemporal-subset", "spatiotemporal_subset", 0),
            ("plugin-dipl-data-pattern", "dipl_data_pattern", 2),
        ] {
            let scene = scenes.iter().find(|scene| scene.name == name).unwrap();
            assert_eq!(scene.plugin, plugin);
            assert_eq!(scene.inputs().len(), inputs);
            let mut app = scene_app(scene);
            app.configure_screenshot(scene.clone()).unwrap();
            assert_eq!(app.workspace.workspace_mode, WorkspaceMode::PluginLab);
            assert_eq!(
                app.workspace.plugins.help_plugin_key(&app.settings),
                Some(plugin)
            );
        }
        let browser_scene = scenes
            .iter()
            .find(|scene| scene.name == "dataset-browser")
            .unwrap();
        assert!(browser_scene.inputs().is_empty());
        let mut app = scene_app(browser_scene);
        assert!(app.session.files.is_empty());
        app.configure_screenshot(browser_scene.clone()).unwrap();
        assert_eq!(app.workspace.workspace_mode, WorkspaceMode::DatasetBrowser);
    }

    #[test]
    fn screenshot_scene_validation_rejects_workspace_specific_mistakes() {
        let cases = [
            (
                "missing_pair",
                "scenes map : screenshot_scene\nscenes[test]\n  workspace str = \"plugin_lab\"\n  plugin str = \"path_comparison\"\n  file str = \"a.hdf5\"\n  output str = \"test.png\"\n",
                "files A and B",
            ),
            (
                "metadata_mirror",
                "scenes map : screenshot_scene\nscenes[test]\n  file str = \"a.hdf5\"\n  dataset str = \"/data\"\n  output str = \"test.png\"\n  layout str = \"mirror\"\n  pane_a.view str = \"metadata\"\n  pane_a.metadata_attribute str = \"units\"\n",
                "metadata editing",
            ),
            (
                "browser_file",
                "scenes map : screenshot_scene\nscenes[test]\n  workspace str = \"dataset_browser\"\n  source str = \"era5_example\"\n  file str = \"a.hdf5\"\n  output str = \"test.png\"\n",
                "does not take input files",
            ),
            (
                "draft_without_attribute",
                "scenes map : screenshot_scene\nscenes[test]\n  file str = \"a.hdf5\"\n  dataset str = \"/data\"\n  output str = \"test.png\"\n  pane_a.view str = \"metadata\"\n  pane_a.metadata_draft str = \"draft\"\n",
                "metadata_attribute",
            ),
        ];
        for (label, source, expected) in cases {
            let error = load_scene_text(label, source).unwrap_err().to_string();
            assert!(
                error.contains(expected),
                "Expected {expected:?} in error for {label}, got {error:?}"
            );
        }
    }

    #[test]
    fn screenshot_transient_browser_indexes_without_persisting_a_cache() {
        let directory =
            std::env::temp_dir().join(format!("h5jive_screenshot_browser_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).unwrap();
        std::fs::write(directory.join("sample_2026_01.nc"), b"").unwrap();
        let regex = "^sample_(?P<year>[0-9]{4})_(?P<month>[0-9]{2})[.]nc$";
        let cache_path = directory.join("cache.json");
        let source = DatasetSource {
            id: "test_source".into(),
            name: "Test source".into(),
            root: canonical_path(&directory),
            format: "test".into(),
            platform: String::new(),
            sensor: String::new(),
            product_type: String::new(),
            version: String::new(),
            tags: vec!["example".into()],
            product_regex: regex.into(),
            path_fields: ProductFields::from_regex(regex, "auto").unwrap(),
            cache_path: cache_path.clone(),
            overpass: OverpassDiscovery::default(),
        };
        let mut browser = DatasetBrowser::transient(std::slice::from_ref(&source));
        browser.select_snapshot_source(0);
        browser.refresh(0, &source);
        let mut notices = NoticeCenter::default();
        let deadline = Instant::now() + Duration::from_secs(10);
        while !browser.snapshot_ready(0) && Instant::now() < deadline {
            browser.poll(std::slice::from_ref(&source), &mut notices);
            browser.select_snapshot_source(0);
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(browser.snapshot_ready(0));
        assert_eq!(browser.products(0).len(), 1);
        assert!(!cache_path.exists());
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    fn screenshot_scenes_cover_focused_features_with_semantic_regions() {
        let scenes = load_scenes(&bundled_scenes()).unwrap();
        let find = |name: &str| scenes.iter().find(|scene| scene.name == name).unwrap();

        let update = find("feature-update-notice");
        assert!(update.welcome);
        assert_eq!(update.region, "update_banner");
        assert_eq!(update.update_tag, "vX.Y.Z");
        assert_eq!(update.update_version, "X.Y.Z");
        assert_eq!(
            update.update_url,
            "https://github.com/vrtulka23/h5jive/releases/tag/vX.Y.Z"
        );
        let mut app = scene_app(update);
        app.configure_screenshot(update.clone()).unwrap();
        assert!(matches!(
            app.workspace.updater.status,
            UpdateStatus::Available { .. }
        ));
        assert_eq!(
            app.workspace.updater.release_url.as_deref(),
            Some(update.update_url.as_str())
        );

        let settings = find("feature-dipl-settings");
        assert!(settings.welcome);
        assert_eq!(settings.popup, "dip_overrides");
        let appearances = find("feature-appearances");
        assert!(appearances.welcome);
        assert_eq!(appearances.popup, "appearances");

        let distribution = find("feature-distribution");
        assert_eq!(distribution.region, "distribution");
        assert_eq!(distribution.details_tab, "distribution");
        assert!(distribution.details_fraction > 0.0);
        let mut app = scene_app(distribution);
        app.configure_screenshot(distribution.clone()).unwrap();
        assert_eq!(app.dataset.details_tab, DetailsTab::Distribution);
        assert_eq!(app.pane.applied_table.as_ref().unwrap().row_axis, Some(0));
        assert_eq!(app.pane.applied_table.as_ref().unwrap().column_axis, 1);

        let statistics = find("feature-statistics");
        assert_eq!(statistics.region, "details");
        assert_eq!(statistics.details_tab, "statistics");
        assert!(statistics.details_fraction > 0.0);
        assert_eq!(statistics.settings_files.len(), 2);
        assert_eq!(statistics.settings().unwrap().details_max_width, 540.0);
        let mut app = scene_app(statistics);
        app.configure_screenshot(statistics.clone()).unwrap();
        assert_eq!(app.dataset.details_tab, DetailsTab::Statistics);

        let color_range = find("feature-color-range");
        assert_eq!(color_range.region, "figure");
        assert_eq!(color_range.settings_files.len(), 2);
        assert_eq!(
            color_range.settings().unwrap().heatmap_range_preference,
            ColorRangePreference::Quartile
        );
        let mut app = scene_app(color_range);
        app.configure_screenshot(color_range.clone()).unwrap();
        assert_eq!(app.pane.view, ViewMode::Slice2d);
        assert!(app.pane.heatmap.colorbar.wants_quartiles(&app.settings));

        let value_filters = find("feature-value-filters");
        assert_eq!(value_filters.region, "figure");
        let mut app = scene_app(value_filters);
        app.configure_screenshot(value_filters.clone()).unwrap();
        assert_eq!(app.pane.view, ViewMode::Slice2d);
        assert_eq!(app.pane.applied_table.as_ref().unwrap().row_axis, Some(0));
        assert_eq!(app.pane.applied_table.as_ref().unwrap().column_axis, 1);
        assert!(app.pane.heatmap.log_scale);
        assert!(app.pane.value_visibility.fill);

        let drag = find("feature-drag-and-drop");
        assert!(drag.file_drop);
        assert_eq!(drag.inputs().len(), 1);

        let coverage = find("feature-coverage-preview");
        assert!(coverage.preview);
        assert_eq!(coverage.region, "coverage_popup");
        let mut app = scene_app(coverage);
        app.configure_screenshot(coverage.clone()).unwrap();
        assert_eq!(app.workspace.workspace_mode, WorkspaceMode::PluginLab);
        assert_eq!(
            app.workspace.plugins.help_plugin_key(&app.settings),
            Some("spatiotemporal_subset")
        );
    }

    #[test]
    fn rgb_slice_screenshot_readiness_uses_the_rgb_cache() {
        let directory = std::env::temp_dir().join(format!(
            "h5jive-rgb-screenshot-ready-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&directory).unwrap();
        let path = directory.join("cube.bsq");
        std::fs::write(
            directory.join("cube.hdr"),
            "ENVI\nsamples = 2\nlines = 2\nbands = 3\ndata type = 4\nwavelength = {490, 560, 665}\nwavelength units = nm\n",
        )
        .unwrap();
        std::fs::write(
            &path,
            (0..12)
                .flat_map(|value| (value as f32).to_le_bytes())
                .collect::<Vec<_>>(),
        )
        .unwrap();

        let settings = Settings::for_screenshot("").unwrap();
        let file = File::open_with_options(
            &path,
            OpenOptions {
                spectral: settings.rgb.options(),
                ..OpenOptions::default()
            },
        )
        .unwrap();
        let rgb = file
            .derived_views()
            .into_iter()
            .find(|recipe| recipe.semantics() == Some(h5jive_data::DerivedSemantics::Rgb))
            .unwrap();
        let selection = Selection {
            file: 0,
            path: rgb.path(),
        };
        let mut app = App {
            session: SessionState::new(vec![file], &[(path.clone(), None)], Some(selection)),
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

        assert!(!app.screenshot_pane_ready());
        app.pane.rgb.set_ready_image_for_test(true);
        assert!(app.screenshot_pane_ready());
        drop(app);
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn large_slice_screenshot_readiness_accepts_the_overview_cache() {
        let directory = std::env::temp_dir().join(format!(
            "h5jive-large-screenshot-ready-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&directory).unwrap();
        let path = directory.join("scene.bsq");
        std::fs::write(
            directory.join("scene.hdr"),
            "ENVI\nsamples = 3\nlines = 2\nbands = 3\ndata type = 4\nwavelength = {450, 550, 850}\nwavelength units = nm\n",
        )
        .unwrap();
        std::fs::write(
            &path,
            (0..18)
                .flat_map(|value| (value as f32).to_le_bytes())
                .collect::<Vec<_>>(),
        )
        .unwrap();

        let settings = Settings::for_screenshot("").unwrap();
        let file = File::open_with_options(
            &path,
            OpenOptions {
                spectral: settings.rgb.options(),
                ..OpenOptions::default()
            },
        )
        .unwrap();
        let selection = Selection {
            file: 0,
            path: "/scene/data".into(),
        };
        let mut app = App {
            session: SessionState::new(vec![file], &[(path.clone(), None)], Some(selection)),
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

        assert!(!app.screenshot_pane_ready());
        let key = HeatmapOverviewKey {
            version: app.dataset_version(0),
            file: 0,
            path: "/scene/data".into(),
            slice: TableSlice {
                row_axis: Some(1),
                column_axis: 2,
                pinned: vec![0; 3],
            },
            bounds: [0, 2, 0, 3],
            grid: [2, 3],
        };
        app.pane.heatmap.overview_cache = Some((
            key,
            Ok(HeatmapImage {
                bounds: [0, 2, 0, 3],
                grid: [2, 3],
                values: vec![0.0; 6],
                plotted: vec![0.0; 6],
                specials: vec![None; 6],
                fill_value: None,
                ranges: ColorRanges::default(),
            }),
        ));
        assert!(app.screenshot_pane_ready());
        drop(app);
        std::fs::remove_dir_all(directory).unwrap();
    }
}
