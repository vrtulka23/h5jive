//! Versioned DIPL figure recipes, GUI recipe snapshots, and request planning.
use super::*;
use crate::app::figure_consumer::{
    FigureCanvas, FigureConsumerRequest, FigureViewport, GeoFigureRequest, GeoFigureView,
    HeatmapFigurePresentation, Profile1dFigureRequest, RenderedFigure, RgbFigureRequest,
    Scalar2dFigureRequest, ScalarRangeSource, Spatial3dFigureRequest, ValueComparisonFigureRequest,
};
use crate::rendering::figure::{compose_image, ExportFormat, FigureCompositionRequest};
use crate::rendering::layout::heatmap_sample_grid;
use crate::rendering::volume::VolumeRotation;
use h5jive_data::{StagedOutput, ValueEncoding};
use scinumtools3::Project;
use std::collections::BTreeMap;
use std::fs::OpenOptions as FileOptions;
use std::io::Write as IoWrite;
use std::path::{Component, Path, PathBuf};

pub(crate) const RECIPE_FORMAT: &str = "h5jive.figure";
pub(crate) const RECIPE_VERSION: i64 = 1;
const MAX_RECIPE_FRAMEBUFFER_PIXELS: u64 = 64 * 1024 * 1024;
const MAX_RGB_TEXTURE_DIMENSION: usize = 8192;

const RECIPE_SCHEMAS: [(&str, &str); 19] = [
    (
        "figure_input",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../settings/recipes/schemas/figure_input.dip"
        )),
    ),
    (
        "figure_canvas",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../settings/recipes/schemas/figure_canvas.dip"
        )),
    ),
    (
        "figure_composition",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../settings/recipes/schemas/figure_composition.dip"
        )),
    ),
    (
        "figure_gui_colors",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../settings/recipes/schemas/figure_gui_colors.dip"
        )),
    ),
    (
        "figure_data_colors",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../settings/recipes/schemas/figure_data_colors.dip"
        )),
    ),
    (
        "figure_labels",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../settings/recipes/schemas/figure_labels.dip"
        )),
    ),
    (
        "figure_appearance",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../settings/recipes/schemas/figure_appearance.dip"
        )),
    ),
    (
        "figure_visibility",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../settings/recipes/schemas/figure_visibility.dip"
        )),
    ),
    (
        "figure_range",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../settings/recipes/schemas/figure_range.dip"
        )),
    ),
    (
        "figure_viewport",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../settings/recipes/schemas/figure_viewport.dip"
        )),
    ),
    (
        "scalar_2d_recipe",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../settings/recipes/schemas/scalar_2d_recipe.dip"
        )),
    ),
    (
        "rgb_recipe",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../settings/recipes/schemas/rgb_recipe.dip"
        )),
    ),
    (
        "value_comparison_recipe",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../settings/recipes/schemas/value_comparison_recipe.dip"
        )),
    ),
    (
        "profile_viewport",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../settings/recipes/schemas/profile_viewport.dip"
        )),
    ),
    (
        "profile_1d_recipe",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../settings/recipes/schemas/profile_1d_recipe.dip"
        )),
    ),
    (
        "spatial_3d_recipe",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../settings/recipes/schemas/spatial_3d_recipe.dip"
        )),
    ),
    (
        "world_map_recipe",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../settings/recipes/schemas/world_map_recipe.dip"
        )),
    ),
    (
        "globe_recipe",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../settings/recipes/schemas/globe_recipe.dip"
        )),
    ),
    (
        "figure_recipe",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../settings/recipes/schemas/figure_recipe.dip"
        )),
    ),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FigureRecipeKind {
    Scalar2d,
    Rgb,
    ValueComparison,
    Profile1d,
    Spatial3d,
    WorldMap,
    Globe,
}

impl FigureRecipeKind {
    pub(crate) fn key(self) -> &'static str {
        match self {
            Self::Scalar2d => "scalar_2d",
            Self::Rgb => "rgb",
            Self::ValueComparison => "value_comparison",
            Self::Profile1d => "profile_1d",
            Self::Spatial3d => "spatial_3d",
            Self::WorldMap => "world_map",
            Self::Globe => "globe",
        }
    }

    fn from_key(value: &str) -> Result<Self, String> {
        match value {
            "scalar_2d" => Ok(Self::Scalar2d),
            "rgb" => Ok(Self::Rgb),
            "value_comparison" => Ok(Self::ValueComparison),
            "profile_1d" => Ok(Self::Profile1d),
            "spatial_3d" => Ok(Self::Spatial3d),
            "world_map" => Ok(Self::WorldMap),
            "globe" => Ok(Self::Globe),
            _ => Err(format!("Unsupported figure recipe kind: {value}")),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct FigureInput {
    pub(crate) path: String,
    pub(crate) dataset: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct FigureCanvasSpec {
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) pixel_ratio: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct FigureGuiColorsSpec {
    pub(crate) base: String,
    pub(crate) rounding: f32,
    pub(crate) background: String,
    pub(crate) panel: String,
    pub(crate) border: String,
    pub(crate) table_row_alt: String,
    pub(crate) muted: String,
    pub(crate) text: String,
    pub(crate) accent: String,
    pub(crate) view_hover: String,
    pub(crate) view_selected: String,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct FigureDataColorsSpec {
    pub(crate) colormap: String,
    pub(crate) min_special_chroma: f32,
    pub(crate) nan: String,
    pub(crate) positive_inf: String,
    pub(crate) negative_inf: String,
    pub(crate) fill: String,
    pub(crate) series: [String; 6],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct FigureLabelsSpec {
    pub(crate) show_value_units: bool,
    pub(crate) show_axis_units: bool,
    pub(crate) show_long_name: bool,
    pub(crate) display_decimals: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct FigureAppearanceSpec {
    pub(crate) gui: FigureGuiColorsSpec,
    pub(crate) data: FigureDataColorsSpec,
    pub(crate) labels: FigureLabelsSpec,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct FigureCompositionSpec {
    pub(crate) title: String,
    pub(crate) caption: Vec<String>,
    pub(crate) include_title: bool,
    pub(crate) white_background: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FigureEncoding {
    Stored,
    Physical,
}

impl FigureEncoding {
    pub(crate) fn key(self) -> &'static str {
        match self {
            Self::Stored => "stored",
            Self::Physical => "physical",
        }
    }

    fn value_encoding(self) -> ValueEncoding {
        match self {
            Self::Stored => ValueEncoding::Stored,
            Self::Physical => ValueEncoding::Physical,
        }
    }
}

pub(crate) fn resolution_mode_key(mode: ResolutionMode) -> &'static str {
    match mode {
        ResolutionMode::Adaptive => "adaptive",
        ResolutionMode::Fixed => "fixed",
    }
}

pub(crate) fn projection_key(projection: Option<VolumeProjection>) -> &'static str {
    match projection {
        Some(VolumeProjection::Isometric) => "isometric",
        Some(VolumeProjection::Xy) => "xy",
        Some(VolumeProjection::Yz) => "yz",
        Some(VolumeProjection::Zx) => "zx",
        None => "custom",
    }
}

fn parse_projection(value: &str) -> Option<Option<VolumeProjection>> {
    match value {
        "isometric" => Some(Some(VolumeProjection::Isometric)),
        "xy" => Some(Some(VolumeProjection::Xy)),
        "yz" => Some(Some(VolumeProjection::Yz)),
        "zx" => Some(Some(VolumeProjection::Zx)),
        "custom" => Some(None),
        _ => None,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FigurePixelStyle {
    Points,
    Outline,
    Filled,
}

impl FigurePixelStyle {
    pub(crate) fn key(self) -> &'static str {
        match self {
            Self::Points => "points",
            Self::Outline => "outline",
            Self::Filled => "filled",
        }
    }

    fn from_key(value: &str) -> Option<Self> {
        match value {
            "points" => Some(Self::Points),
            "outline" => Some(Self::Outline),
            "filled" => Some(Self::Filled),
            _ => None,
        }
    }

    fn from_live_index(index: usize) -> Option<Self> {
        match index {
            0 => Some(Self::Points),
            1 => Some(Self::Outline),
            2 => Some(Self::Filled),
            _ => None,
        }
    }

    fn live_index(self) -> usize {
        match self {
            Self::Points => 0,
            Self::Outline => 1,
            Self::Filled => 2,
        }
    }
}

pub(crate) fn scan_filter_key(filter: ScanFilter) -> &'static str {
    match filter {
        ScanFilter::Both => "both",
        ScanFilter::Forward => "forward",
        ScanFilter::Backward => "backward",
    }
}

fn parse_scan_filter(value: &str) -> Option<ScanFilter> {
    match value {
        "both" => Some(ScanFilter::Both),
        "forward" => Some(ScanFilter::Forward),
        "backward" => Some(ScanFilter::Backward),
        _ => None,
    }
}

fn volume_projection_axis_corner(projection: Option<VolumeProjection>) -> [f32; 3] {
    projection.map_or([0.5; 3], VolumeProjection::axis_corner)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FigureRangeMode {
    Auto,
    Quartile,
    Custom,
}

impl FigureRangeMode {
    pub(crate) fn key(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Quartile => "quartile",
            Self::Custom => "custom",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FigureRangeSource {
    Recomputed,
    Frozen,
}

impl FigureRangeSource {
    pub(crate) fn key(self) -> &'static str {
        match self {
            Self::Recomputed => "recomputed",
            Self::Frozen => "frozen",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FigureQuartileRange {
    Q1Q3,
    P2P98,
}

impl FigureQuartileRange {
    pub(crate) fn key(self) -> &'static str {
        match self {
            Self::Q1Q3 => "q1_q3",
            Self::P2P98 => "p2_p98",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct FigureRangeSpec {
    pub(crate) range_mode: FigureRangeMode,
    pub(crate) range_source: FigureRangeSource,
    pub(crate) range_min: f64,
    pub(crate) range_max: f64,
    pub(crate) quartile_range: FigureQuartileRange,
    pub(crate) logarithmic: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct FigureViewportSpec {
    pub(crate) limits: Vec<f64>,
    pub(crate) x_inverted: bool,
    pub(crate) y_inverted: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct FigureVisibilitySpec {
    pub(crate) positive: bool,
    pub(crate) zero: bool,
    pub(crate) negative: bool,
    pub(crate) nan: bool,
    pub(crate) positive_inf: bool,
    pub(crate) negative_inf: bool,
    pub(crate) fill: bool,
}

impl Default for FigureVisibilitySpec {
    fn default() -> Self {
        Self {
            positive: true,
            zero: true,
            negative: true,
            nan: true,
            positive_inf: true,
            negative_inf: true,
            fill: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FigureRangeScan {
    Auto,
    FullPlane,
    Overview,
}

impl FigureRangeScan {
    pub(crate) fn key(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::FullPlane => "full_plane",
            Self::Overview => "overview",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Scalar2dRecipeSpec {
    pub(crate) row_axis: usize,
    pub(crate) column_axis: usize,
    pub(crate) pinned: Vec<usize>,
    pub(crate) encoding: FigureEncoding,
    pub(crate) grid: Vec<usize>,
    pub(crate) range_scan: FigureRangeScan,
    pub(crate) viewport: FigureViewportSpec,
    pub(crate) range: FigureRangeSpec,
    pub(crate) visibility: FigureVisibilitySpec,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct RgbRecipeSpec {
    pub(crate) bounds: Vec<usize>,
    pub(crate) grid: Vec<usize>,
    pub(crate) stretch: RgbStretchPreference,
    pub(crate) lower_percentile: f64,
    pub(crate) upper_percentile: f64,
    pub(crate) fixed_lower: f64,
    pub(crate) fixed_upper: f64,
    pub(crate) transfer: RgbTransfer,
    pub(crate) gamma: f64,
    pub(crate) stretch_sample_budget: usize,
    pub(crate) show_missing: bool,
    pub(crate) viewport: FigureViewportSpec,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ValueComparisonRecipeSpec {
    pub(crate) operation: ValueComparisonOperation,
    pub(crate) row_axis: usize,
    pub(crate) column_axis: usize,
    pub(crate) pinned: Vec<usize>,
    pub(crate) encoding: FigureEncoding,
    pub(crate) grid: Vec<usize>,
    pub(crate) viewport: FigureViewportSpec,
    pub(crate) range: FigureRangeSpec,
    pub(crate) visibility: FigureVisibilitySpec,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ProfileViewportSpec {
    pub(crate) x: [f64; 2],
    pub(crate) y: [f64; 2],
    pub(crate) x_inverted: bool,
    pub(crate) invert_value_axis: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Profile1dRecipeSpec {
    pub(crate) x_axis: usize,
    pub(crate) y_axis: Option<usize>,
    pub(crate) pinned: Vec<usize>,
    pub(crate) y_indexes: String,
    pub(crate) encoding: FigureEncoding,
    pub(crate) resolution_mode: ResolutionMode,
    pub(crate) fixed_resolution: usize,
    pub(crate) logarithmic: bool,
    pub(crate) viewport: ProfileViewportSpec,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Spatial3dRecipeSpec {
    pub(crate) x_axis: usize,
    pub(crate) y_axis: Option<usize>,
    pub(crate) z_axis: Option<usize>,
    pub(crate) hidden_axis: Option<usize>,
    pub(crate) pinned: i64,
    pub(crate) crop_start: Vec<usize>,
    pub(crate) crop_end: Vec<usize>,
    pub(crate) encoding: FigureEncoding,
    pub(crate) resolution_mode: ResolutionMode,
    pub(crate) fixed_resolution: usize,
    pub(crate) opacity: f64,
    pub(crate) projection: Option<VolumeProjection>,
    pub(crate) yaw: f64,
    pub(crate) pitch: f64,
    pub(crate) roll: f64,
    pub(crate) zoom: f64,
    pub(crate) pan: [f64; 2],
    pub(crate) range: FigureRangeSpec,
    pub(crate) visibility: FigureVisibilitySpec,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct WorldMapRecipeSpec {
    pub(crate) time: i64,
    pub(crate) pinned: i64,
    pub(crate) encoding: FigureEncoding,
    pub(crate) resolution_mode: ResolutionMode,
    pub(crate) fixed_resolution: usize,
    pub(crate) pixel_style: FigurePixelStyle,
    pub(crate) scan_filter: ScanFilter,
    pub(crate) opacity: f64,
    pub(crate) show_pics: bool,
    pub(crate) grid_labels: bool,
    pub(crate) auto_fit: bool,
    pub(crate) center_longitude: f64,
    pub(crate) center_latitude: f64,
    pub(crate) zoom: f64,
    pub(crate) range: FigureRangeSpec,
    pub(crate) visibility: FigureVisibilitySpec,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct GlobeRecipeSpec {
    pub(crate) time: i64,
    pub(crate) pinned: i64,
    pub(crate) encoding: FigureEncoding,
    pub(crate) resolution_mode: ResolutionMode,
    pub(crate) fixed_resolution: usize,
    pub(crate) pixel_style: FigurePixelStyle,
    pub(crate) scan_filter: ScanFilter,
    pub(crate) opacity: f64,
    pub(crate) show_pics: bool,
    pub(crate) grid_labels: bool,
    pub(crate) auto_fit: bool,
    pub(crate) yaw: f64,
    pub(crate) pitch: f64,
    pub(crate) zoom: f64,
    pub(crate) range: FigureRangeSpec,
    pub(crate) visibility: FigureVisibilitySpec,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct FigureRecipe {
    pub(crate) format: String,
    pub(crate) version: i64,
    pub(crate) kind: FigureRecipeKind,
    pub(crate) application_version: String,
    pub(crate) output: String,
    pub(crate) inputs: BTreeMap<String, FigureInput>,
    pub(crate) canvas: FigureCanvasSpec,
    pub(crate) appearance: FigureAppearanceSpec,
    pub(crate) composition: FigureCompositionSpec,
    pub(crate) scalar_2d: Scalar2dRecipeSpec,
    pub(crate) rgb: RgbRecipeSpec,
    pub(crate) value_comparison: ValueComparisonRecipeSpec,
    pub(crate) profile_1d: Profile1dRecipeSpec,
    pub(crate) spatial_3d: Spatial3dRecipeSpec,
    pub(crate) world_map: WorldMapRecipeSpec,
    pub(crate) globe: GlobeRecipeSpec,
}

pub(crate) struct FigureRecipePlan {
    pub(crate) files: Vec<File>,
    pub(crate) request: FigureConsumerRequest,
    pub(crate) settings: Settings,
    pub(crate) canvas: FigureCanvas,
    pub(crate) composition: FigureCompositionSpec,
}

pub(crate) struct ExportRecipeDialog {
    pub(crate) path: String,
    pub(crate) message: Option<String>,
}

fn register_recipe_schemas(project: &mut Project) -> Result<(), String> {
    project
        .add_source("$unit px = 1\n")
        .map_err(|error| format!("Could not register the recipe px unit: {error}"))?;
    for (name, body) in RECIPE_SCHEMAS {
        project
            .add_schema(name, body)
            .map_err(|error| format!("Could not register recipe schema {name}: {error}"))?;
    }
    Ok(())
}

fn node_string(project: &Project, path: &str) -> Result<String, String> {
    project
        .node(path)
        .and_then(|node| node.as_string())
        .map_err(|error| format!("{path}: {error}"))
}

fn node_bool(project: &Project, path: &str) -> Result<bool, String> {
    project
        .node(path)
        .and_then(|node| node.as_bool())
        .map_err(|error| format!("{path}: {error}"))
}

fn node_i64(project: &Project, path: &str) -> Result<i64, String> {
    project
        .node(path)
        .and_then(|node| node.as_i64())
        .map_err(|error| format!("{path}: {error}"))
}

fn node_f64(project: &Project, path: &str) -> Result<f64, String> {
    project
        .node(path)
        .and_then(|node| node.as_f64())
        .map_err(|error| format!("{path}: {error}"))
}

fn node_usize(project: &Project, path: &str) -> Result<usize, String> {
    node_i64(project, path)?
        .try_into()
        .map_err(|_| format!("{path} must be a nonnegative integer"))
}

fn node_usize_array(project: &Project, path: &str) -> Result<Vec<usize>, String> {
    let values = project
        .node(path)
        .and_then(|node| node.as_i64_array())
        .map_err(|error| format!("{path}: {error}"))?;
    values
        .into_iter()
        .map(|value| {
            value
                .try_into()
                .map_err(|_| format!("{path} must contain nonnegative integers"))
        })
        .collect()
}

fn node_f64_array(project: &Project, path: &str) -> Result<Vec<f64>, String> {
    project
        .node(path)
        .and_then(|node| node.as_f64_array())
        .map_err(|error| format!("{path}: {error}"))
}

fn node_string_array(project: &Project, path: &str) -> Result<Vec<String>, String> {
    project
        .node(path)
        .and_then(|node| node.as_string_array())
        .map_err(|error| format!("{path}: {error}"))
}

fn parse_enum<T>(
    value: &str,
    path: &str,
    parse: impl FnOnce(&str) -> Option<T>,
) -> Result<T, String> {
    parse(value).ok_or_else(|| format!("{path} has unsupported value {value:?}"))
}

fn read_viewport(project: &Project, prefix: &str) -> Result<FigureViewportSpec, String> {
    Ok(FigureViewportSpec {
        limits: node_f64_array(project, &format!("{prefix}.limits"))?,
        x_inverted: node_bool(project, &format!("{prefix}.x_inverted"))?,
        y_inverted: node_bool(project, &format!("{prefix}.y_inverted"))?,
    })
}

fn read_visibility(project: &Project, prefix: &str) -> Result<FigureVisibilitySpec, String> {
    Ok(FigureVisibilitySpec {
        positive: node_bool(project, &format!("{prefix}.positive"))?,
        zero: node_bool(project, &format!("{prefix}.zero"))?,
        negative: node_bool(project, &format!("{prefix}.negative"))?,
        nan: node_bool(project, &format!("{prefix}.nan"))?,
        positive_inf: node_bool(project, &format!("{prefix}.positive_inf"))?,
        negative_inf: node_bool(project, &format!("{prefix}.negative_inf"))?,
        fill: node_bool(project, &format!("{prefix}.fill"))?,
    })
}

fn read_range(project: &Project, prefix: &str) -> Result<FigureRangeSpec, String> {
    let range_mode = node_string(project, &format!("{prefix}.range_mode"))?;
    let range_source = node_string(project, &format!("{prefix}.range_source"))?;
    let quartile_range = node_string(project, &format!("{prefix}.quartile_range"))?;
    Ok(FigureRangeSpec {
        range_mode: parse_enum(
            &range_mode,
            &format!("{prefix}.range_mode"),
            |value| match value {
                "auto" => Some(FigureRangeMode::Auto),
                "quartile" => Some(FigureRangeMode::Quartile),
                "custom" => Some(FigureRangeMode::Custom),
                _ => None,
            },
        )?,
        range_source: parse_enum(&range_source, &format!("{prefix}.range_source"), |value| {
            match value {
                "recomputed" => Some(FigureRangeSource::Recomputed),
                "frozen" => Some(FigureRangeSource::Frozen),
                _ => None,
            }
        })?,
        range_min: node_f64(project, &format!("{prefix}.range_min"))?,
        range_max: node_f64(project, &format!("{prefix}.range_max"))?,
        quartile_range: parse_enum(
            &quartile_range,
            &format!("{prefix}.quartile_range"),
            |value| match value {
                "q1_q3" => Some(FigureQuartileRange::Q1Q3),
                "p2_p98" => Some(FigureQuartileRange::P2P98),
                _ => None,
            },
        )?,
        logarithmic: node_bool(project, &format!("{prefix}.logarithmic"))?,
    })
}

fn read_encoding(project: &Project, path: &str) -> Result<FigureEncoding, String> {
    let value = node_string(project, path)?;
    parse_enum(&value, path, |value| match value {
        "stored" => Some(FigureEncoding::Stored),
        "physical" => Some(FigureEncoding::Physical),
        _ => None,
    })
}

impl FigureRecipe {
    pub(crate) fn parse_file(path: &Path) -> Result<Self, String> {
        let path = canonical_path(path);
        let source = std::fs::read_to_string(&path)
            .map_err(|error| format!("Could not read recipe {}: {error}", display_path(&path)))?;
        Self::parse_str(&source)
            .map_err(|error| format!("Invalid figure recipe {}: {error}", display_path(&path)))
    }

    pub(crate) fn parse_str(source: &str) -> Result<Self, String> {
        let mut wrapped = String::from("figure : figure_recipe\n");
        for line in source.lines() {
            if line.trim().is_empty() {
                wrapped.push('\n');
            } else {
                wrapped.push_str("  ");
                wrapped.push_str(line);
                wrapped.push('\n');
            }
        }
        let mut project = Project::new().map_err(|error| format!("DIPL init failed: {error}"))?;
        register_recipe_schemas(&mut project)?;
        project
            .add_source(&wrapped)
            .map_err(|error| format!("DIPL parse failed: {error}"))?;
        project
            .parse()
            .map_err(|error| format!("DIPL validation failed: {error}"))?;
        Self::from_project(&project)
    }

    fn from_project(project: &Project) -> Result<Self, String> {
        let prefix = "figure";
        let format = node_string(project, &format!("{prefix}.format"))?;
        let version = node_i64(project, &format!("{prefix}.version"))?;
        let kind = FigureRecipeKind::from_key(&node_string(project, &format!("{prefix}.kind"))?)?;
        let application_version = node_string(project, &format!("{prefix}.application_version"))?;
        let output = node_string(project, &format!("{prefix}.output"))?;

        let mut inputs = BTreeMap::new();
        let inputs_node = project
            .node(&format!("{prefix}.inputs"))
            .map_err(|error| format!("figure.inputs: {error}"))?;
        for (name, _) in inputs_node
            .entries()
            .map_err(|error| format!("figure.inputs: {error}"))?
        {
            let item = format!("{prefix}.inputs[{name}]");
            inputs.insert(
                name,
                FigureInput {
                    path: node_string(project, &format!("{item}.path"))?,
                    dataset: node_string(project, &format!("{item}.dataset"))?,
                },
            );
        }

        let canvas = FigureCanvasSpec {
            width: node_i64(project, &format!("{prefix}.canvas.width"))?
                .try_into()
                .map_err(|_| "figure.canvas.width must be a positive integer".to_owned())?,
            height: node_i64(project, &format!("{prefix}.canvas.height"))?
                .try_into()
                .map_err(|_| "figure.canvas.height must be a positive integer".to_owned())?,
            pixel_ratio: node_i64(project, &format!("{prefix}.canvas.pixel_ratio"))?
                .try_into()
                .map_err(|_| "figure.canvas.pixel_ratio must be a positive integer".to_owned())?,
        };

        let gui_prefix = format!("{prefix}.appearance.gui");
        let gui = FigureGuiColorsSpec {
            base: node_string(project, &format!("{gui_prefix}.base"))?,
            rounding: node_f64(project, &format!("{gui_prefix}.rounding"))? as f32,
            background: node_string(project, &format!("{gui_prefix}.background"))?,
            panel: node_string(project, &format!("{gui_prefix}.panel"))?,
            border: node_string(project, &format!("{gui_prefix}.border"))?,
            table_row_alt: node_string(project, &format!("{gui_prefix}.table_row_alt"))?,
            muted: node_string(project, &format!("{gui_prefix}.muted"))?,
            text: node_string(project, &format!("{gui_prefix}.text"))?,
            accent: node_string(project, &format!("{gui_prefix}.accent"))?,
            view_hover: node_string(project, &format!("{gui_prefix}.view_hover"))?,
            view_selected: node_string(project, &format!("{gui_prefix}.view_selected"))?,
        };
        let data_prefix = format!("{prefix}.appearance.data");
        let data = FigureDataColorsSpec {
            colormap: node_string(project, &format!("{data_prefix}.colormap"))?,
            min_special_chroma: node_f64(project, &format!("{data_prefix}.min_special_chroma"))?
                as f32,
            nan: node_string(project, &format!("{data_prefix}.nan"))?,
            positive_inf: node_string(project, &format!("{data_prefix}.positive_inf"))?,
            negative_inf: node_string(project, &format!("{data_prefix}.negative_inf"))?,
            fill: node_string(project, &format!("{data_prefix}.fill"))?,
            series: [
                node_string(project, &format!("{data_prefix}.series_1"))?,
                node_string(project, &format!("{data_prefix}.series_2"))?,
                node_string(project, &format!("{data_prefix}.series_3"))?,
                node_string(project, &format!("{data_prefix}.series_4"))?,
                node_string(project, &format!("{data_prefix}.series_5"))?,
                node_string(project, &format!("{data_prefix}.series_6"))?,
            ],
        };
        let labels_prefix = format!("{prefix}.appearance.labels");
        let labels = FigureLabelsSpec {
            show_value_units: node_bool(project, &format!("{labels_prefix}.show_value_units"))?,
            show_axis_units: node_bool(project, &format!("{labels_prefix}.show_axis_units"))?,
            show_long_name: node_bool(project, &format!("{labels_prefix}.show_long_name"))?,
            display_decimals: node_usize(project, &format!("{labels_prefix}.display_decimals"))?,
        };
        let appearance = FigureAppearanceSpec { gui, data, labels };

        let composition_prefix = format!("{prefix}.composition");
        let composition = FigureCompositionSpec {
            title: node_string(project, &format!("{composition_prefix}.title"))?,
            caption: node_string_array(project, &format!("{composition_prefix}.caption"))?,
            include_title: node_bool(project, &format!("{composition_prefix}.include_title"))?,
            white_background: node_bool(
                project,
                &format!("{composition_prefix}.white_background"),
            )?,
        };

        let scalar_prefix = format!("{prefix}.scalar_2d");
        let range_scan = node_string(project, &format!("{scalar_prefix}.range_scan"))?;
        let scalar_2d = Scalar2dRecipeSpec {
            row_axis: node_usize(project, &format!("{scalar_prefix}.row_axis"))?,
            column_axis: node_usize(project, &format!("{scalar_prefix}.column_axis"))?,
            pinned: node_usize_array(project, &format!("{scalar_prefix}.pinned"))?,
            encoding: read_encoding(project, &format!("{scalar_prefix}.encoding"))?,
            grid: node_usize_array(project, &format!("{scalar_prefix}.grid"))?,
            range_scan: parse_enum(
                &range_scan,
                &format!("{scalar_prefix}.range_scan"),
                |value| match value {
                    "auto" => Some(FigureRangeScan::Auto),
                    "full_plane" => Some(FigureRangeScan::FullPlane),
                    "overview" => Some(FigureRangeScan::Overview),
                    _ => None,
                },
            )?,
            viewport: read_viewport(project, &format!("{scalar_prefix}.viewport"))?,
            range: read_range(project, &format!("{scalar_prefix}.range"))?,
            visibility: read_visibility(project, &format!("{scalar_prefix}.visibility"))?,
        };

        let rgb_prefix = format!("{prefix}.rgb");
        let stretch = node_string(project, &format!("{rgb_prefix}.stretch"))?;
        let transfer = node_string(project, &format!("{rgb_prefix}.transfer"))?;
        let rgb = RgbRecipeSpec {
            bounds: node_usize_array(project, &format!("{rgb_prefix}.bounds"))?,
            grid: node_usize_array(project, &format!("{rgb_prefix}.grid"))?,
            stretch: parse_enum(
                &stretch,
                &format!("{rgb_prefix}.stretch"),
                RgbStretchPreference::from_key,
            )?,
            lower_percentile: node_f64(project, &format!("{rgb_prefix}.lower_percentile"))?,
            upper_percentile: node_f64(project, &format!("{rgb_prefix}.upper_percentile"))?,
            fixed_lower: node_f64(project, &format!("{rgb_prefix}.fixed_lower"))?,
            fixed_upper: node_f64(project, &format!("{rgb_prefix}.fixed_upper"))?,
            transfer: parse_enum(
                &transfer,
                &format!("{rgb_prefix}.transfer"),
                RgbTransfer::from_key,
            )?,
            gamma: node_f64(project, &format!("{rgb_prefix}.gamma"))?,
            stretch_sample_budget: node_usize(
                project,
                &format!("{rgb_prefix}.stretch_sample_budget"),
            )?,
            show_missing: node_bool(project, &format!("{rgb_prefix}.show_missing"))?,
            viewport: read_viewport(project, &format!("{rgb_prefix}.viewport"))?,
        };

        let comparison_prefix = format!("{prefix}.value_comparison");
        let operation = node_string(project, &format!("{comparison_prefix}.operation"))?;
        let value_comparison = ValueComparisonRecipeSpec {
            operation: parse_enum(
                &operation,
                &format!("{comparison_prefix}.operation"),
                |value| match value {
                    "difference" => Some(ValueComparisonOperation::Difference),
                    "ratio" => Some(ValueComparisonOperation::Ratio),
                    _ => None,
                },
            )?,
            row_axis: node_usize(project, &format!("{comparison_prefix}.row_axis"))?,
            column_axis: node_usize(project, &format!("{comparison_prefix}.column_axis"))?,
            pinned: node_usize_array(project, &format!("{comparison_prefix}.pinned"))?,
            encoding: read_encoding(project, &format!("{comparison_prefix}.encoding"))?,
            grid: node_usize_array(project, &format!("{comparison_prefix}.grid"))?,
            viewport: read_viewport(project, &format!("{comparison_prefix}.viewport"))?,
            range: read_range(project, &format!("{comparison_prefix}.range"))?,
            visibility: read_visibility(project, &format!("{comparison_prefix}.visibility"))?,
        };

        let profile_prefix = format!("{prefix}.profile_1d");
        let profile_y_axis = node_i64(project, &format!("{profile_prefix}.y_axis"))?;
        let profile_y_axis = match profile_y_axis {
            -1 => None,
            value if value >= 0 => Some(value as usize),
            _ => return Err(format!("{profile_prefix}.y_axis must be -1 or nonnegative")),
        };
        let profile_resolution =
            node_string(project, &format!("{profile_prefix}.resolution_mode"))?;
        let profile_viewport_prefix = format!("{profile_prefix}.viewport");
        let profile_1d = Profile1dRecipeSpec {
            x_axis: node_usize(project, &format!("{profile_prefix}.x_axis"))?,
            y_axis: profile_y_axis,
            pinned: node_usize_array(project, &format!("{profile_prefix}.pinned"))?,
            y_indexes: node_string(project, &format!("{profile_prefix}.y_indexes"))?,
            encoding: read_encoding(project, &format!("{profile_prefix}.encoding"))?,
            resolution_mode: parse_enum(
                &profile_resolution,
                &format!("{profile_prefix}.resolution_mode"),
                ResolutionMode::from_key,
            )?,
            fixed_resolution: node_usize(project, &format!("{profile_prefix}.fixed_resolution"))?,
            logarithmic: node_bool(project, &format!("{profile_prefix}.logarithmic"))?,
            viewport: ProfileViewportSpec {
                x: [
                    node_f64(project, &format!("{profile_viewport_prefix}.x_min"))?,
                    node_f64(project, &format!("{profile_viewport_prefix}.x_max"))?,
                ],
                y: [
                    node_f64(project, &format!("{profile_viewport_prefix}.y_min"))?,
                    node_f64(project, &format!("{profile_viewport_prefix}.y_max"))?,
                ],
                x_inverted: node_bool(project, &format!("{profile_viewport_prefix}.x_inverted"))?,
                invert_value_axis: node_bool(
                    project,
                    &format!("{profile_viewport_prefix}.invert_value_axis"),
                )?,
            },
        };

        let spatial_prefix = format!("{prefix}.spatial_3d");
        let optional_axis = |name: &str| -> Result<Option<usize>, String> {
            let value = node_i64(project, &format!("{spatial_prefix}.{name}"))?;
            match value {
                -1 => Ok(None),
                value if value >= 0 => Ok(Some(value as usize)),
                _ => Err(format!("{spatial_prefix}.{name} must be -1 or nonnegative")),
            }
        };
        let spatial_resolution =
            node_string(project, &format!("{spatial_prefix}.resolution_mode"))?;
        let spatial_projection = node_string(project, &format!("{spatial_prefix}.projection"))?;
        let spatial_3d = Spatial3dRecipeSpec {
            x_axis: node_usize(project, &format!("{spatial_prefix}.x_axis"))?,
            y_axis: optional_axis("y_axis")?,
            z_axis: optional_axis("z_axis")?,
            hidden_axis: optional_axis("hidden_axis")?,
            pinned: node_i64(project, &format!("{spatial_prefix}.pinned"))?,
            crop_start: node_usize_array(project, &format!("{spatial_prefix}.crop_start"))?,
            crop_end: node_usize_array(project, &format!("{spatial_prefix}.crop_end"))?,
            encoding: read_encoding(project, &format!("{spatial_prefix}.encoding"))?,
            resolution_mode: parse_enum(
                &spatial_resolution,
                &format!("{spatial_prefix}.resolution_mode"),
                ResolutionMode::from_key,
            )?,
            fixed_resolution: node_usize(project, &format!("{spatial_prefix}.fixed_resolution"))?,
            opacity: node_f64(project, &format!("{spatial_prefix}.opacity"))?,
            projection: parse_enum(
                &spatial_projection,
                &format!("{spatial_prefix}.projection"),
                parse_projection,
            )?,
            yaw: node_f64(project, &format!("{spatial_prefix}.yaw"))?,
            pitch: node_f64(project, &format!("{spatial_prefix}.pitch"))?,
            roll: node_f64(project, &format!("{spatial_prefix}.roll"))?,
            zoom: node_f64(project, &format!("{spatial_prefix}.zoom"))?,
            pan: [
                node_f64(project, &format!("{spatial_prefix}.pan_x"))?,
                node_f64(project, &format!("{spatial_prefix}.pan_y"))?,
            ],
            range: read_range(project, &format!("{spatial_prefix}.range"))?,
            visibility: read_visibility(project, &format!("{spatial_prefix}.visibility"))?,
        };

        let map_prefix = format!("{prefix}.world_map");
        let map_resolution = node_string(project, &format!("{map_prefix}.resolution_mode"))?;
        let map_pixel_style = node_string(project, &format!("{map_prefix}.pixel_style"))?;
        let map_scan_filter = node_string(project, &format!("{map_prefix}.scan_filter"))?;
        let world_map = WorldMapRecipeSpec {
            time: node_i64(project, &format!("{map_prefix}.time"))?,
            pinned: node_i64(project, &format!("{map_prefix}.pinned"))?,
            encoding: read_encoding(project, &format!("{map_prefix}.encoding"))?,
            resolution_mode: parse_enum(
                &map_resolution,
                &format!("{map_prefix}.resolution_mode"),
                ResolutionMode::from_key,
            )?,
            fixed_resolution: node_usize(project, &format!("{map_prefix}.fixed_resolution"))?,
            pixel_style: parse_enum(
                &map_pixel_style,
                &format!("{map_prefix}.pixel_style"),
                FigurePixelStyle::from_key,
            )?,
            scan_filter: parse_enum(
                &map_scan_filter,
                &format!("{map_prefix}.scan_filter"),
                parse_scan_filter,
            )?,
            opacity: node_f64(project, &format!("{map_prefix}.opacity"))?,
            show_pics: node_bool(project, &format!("{map_prefix}.show_pics"))?,
            grid_labels: node_bool(project, &format!("{map_prefix}.grid_labels"))?,
            auto_fit: node_bool(project, &format!("{map_prefix}.auto_fit"))?,
            center_longitude: node_f64(project, &format!("{map_prefix}.center_longitude"))?,
            center_latitude: node_f64(project, &format!("{map_prefix}.center_latitude"))?,
            zoom: node_f64(project, &format!("{map_prefix}.zoom"))?,
            range: read_range(project, &format!("{map_prefix}.range"))?,
            visibility: read_visibility(project, &format!("{map_prefix}.visibility"))?,
        };

        let globe_prefix = format!("{prefix}.globe");
        let globe_resolution = node_string(project, &format!("{globe_prefix}.resolution_mode"))?;
        let globe_pixel_style = node_string(project, &format!("{globe_prefix}.pixel_style"))?;
        let globe_scan_filter = node_string(project, &format!("{globe_prefix}.scan_filter"))?;
        let globe = GlobeRecipeSpec {
            time: node_i64(project, &format!("{globe_prefix}.time"))?,
            pinned: node_i64(project, &format!("{globe_prefix}.pinned"))?,
            encoding: read_encoding(project, &format!("{globe_prefix}.encoding"))?,
            resolution_mode: parse_enum(
                &globe_resolution,
                &format!("{globe_prefix}.resolution_mode"),
                ResolutionMode::from_key,
            )?,
            fixed_resolution: node_usize(project, &format!("{globe_prefix}.fixed_resolution"))?,
            pixel_style: parse_enum(
                &globe_pixel_style,
                &format!("{globe_prefix}.pixel_style"),
                FigurePixelStyle::from_key,
            )?,
            scan_filter: parse_enum(
                &globe_scan_filter,
                &format!("{globe_prefix}.scan_filter"),
                parse_scan_filter,
            )?,
            opacity: node_f64(project, &format!("{globe_prefix}.opacity"))?,
            show_pics: node_bool(project, &format!("{globe_prefix}.show_pics"))?,
            grid_labels: node_bool(project, &format!("{globe_prefix}.grid_labels"))?,
            auto_fit: node_bool(project, &format!("{globe_prefix}.auto_fit"))?,
            yaw: node_f64(project, &format!("{globe_prefix}.yaw"))?,
            pitch: node_f64(project, &format!("{globe_prefix}.pitch"))?,
            zoom: node_f64(project, &format!("{globe_prefix}.zoom"))?,
            range: read_range(project, &format!("{globe_prefix}.range"))?,
            visibility: read_visibility(project, &format!("{globe_prefix}.visibility"))?,
        };

        let recipe = Self {
            format,
            version,
            kind,
            application_version,
            output,
            inputs,
            canvas,
            appearance,
            composition,
            scalar_2d,
            rgb,
            value_comparison,
            profile_1d,
            spatial_3d,
            world_map,
            globe,
        };
        recipe.validate()?;
        Ok(recipe)
    }

    pub(crate) fn validate(&self) -> Result<(), String> {
        if self.format != RECIPE_FORMAT {
            return Err(format!(
                "Unsupported figure recipe format {:?}; expected {RECIPE_FORMAT:?}",
                self.format
            ));
        }
        if self.version != RECIPE_VERSION {
            return Err(format!(
                "Unsupported figure recipe version {}; this H5Jive build supports version {RECIPE_VERSION}",
                self.version
            ));
        }
        validate_output(&self.output)?;
        validate_canvas(&self.canvas)?;
        validate_appearance(&self.appearance)?;
        validate_inputs(self.kind, &self.inputs)?;
        match self.kind {
            FigureRecipeKind::Scalar2d => validate_scalar_spec(&self.scalar_2d),
            FigureRecipeKind::Rgb => validate_rgb_spec(&self.rgb),
            FigureRecipeKind::ValueComparison => validate_comparison_spec(&self.value_comparison),
            FigureRecipeKind::Profile1d => validate_profile_spec(&self.profile_1d),
            FigureRecipeKind::Spatial3d => validate_spatial_spec(&self.spatial_3d),
            FigureRecipeKind::WorldMap => validate_world_map_spec(&self.world_map),
            FigureRecipeKind::Globe => validate_globe_spec(&self.globe),
        }
    }

    pub(crate) fn from_app(app: &App, recipe_dir: &Path, stem: &str) -> Result<Self, String> {
        Self::export_readiness(app)?;
        let recipe_settings = Settings::for_recipe()
            .map_err(|error| format!("Could not load runtime recipe settings: {error}"))?;
        let canvas = FigureCanvasSpec {
            width: app.settings.recipe_canvas_width,
            height: app.settings.recipe_canvas_height,
            pixel_ratio: app.settings.recipe_pixel_ratio,
        };
        validate_canvas(&canvas)?;
        let figure_canvas =
            FigureCanvas::from_logical(canvas.width, canvas.height, canvas.pixel_ratio)?;
        let output = format!(
            "{stem}.{}",
            ExportFormat::from_key(&app.settings.figure_export_format)
                .unwrap_or(ExportFormat::Png)
                .extension()
        );
        let appearance = figure_appearance_from_settings(&app.settings)?;
        let composition = FigureCompositionSpec {
            title: String::new(),
            caption: Vec::new(),
            include_title: app.settings.figure_export_include_title,
            white_background: app.settings.figure_export_white_background,
        };
        let recipe = Self {
            format: RECIPE_FORMAT.to_owned(),
            version: RECIPE_VERSION,
            kind: FigureRecipeKind::Scalar2d,
            application_version: env!("CARGO_PKG_VERSION").to_owned(),
            output,
            inputs: BTreeMap::new(),
            canvas,
            appearance,
            composition,
            scalar_2d: default_scalar_2d_spec(),
            rgb: default_rgb_spec(),
            value_comparison: default_value_comparison_spec(),
            profile_1d: default_profile_1d_spec(),
            spatial_3d: default_spatial_3d_spec(),
            world_map: default_world_map_spec(),
            globe: default_globe_spec(),
        };

        if app.workspace.workspace_mode == WorkspaceMode::PluginLab
            && app.workspace.plugins.help_plugin_key(&app.settings) == Some("value_comparison")
        {
            return value_comparison_recipe_from_app(app, recipe_dir, recipe, &recipe_settings);
        }
        if app.workspace.workspace_mode != WorkspaceMode::DataInspector {
            return Err(
                "Figure recipes can be exported from Data Inspector views or the Value Comparison plugin."
                    .into(),
            );
        }
        if app.workspace.dual_view.is_some() {
            return Err("Exit dual view before exporting a figure recipe.".into());
        }
        if app.pane.view == ViewMode::Profiles1d {
            return profile_recipe_from_app(app, recipe_dir, recipe);
        }
        if app.pane.view == ViewMode::Spatial3d {
            return spatial3d_recipe_from_app(app, recipe_dir, recipe);
        }
        if app.pane.view == ViewMode::WorldMap {
            return world_map_recipe_from_app(app, recipe_dir, recipe);
        }
        if app.pane.view == ViewMode::Globe {
            return globe_recipe_from_app(app, recipe_dir, recipe);
        }
        if app.pane.view != ViewMode::Slice2d {
            return Err(
                "Switch to the 2D slice, 1D profile, 3D projection, world map, or globe view before exporting a figure recipe."
                    .into(),
            );
        }
        if app.selected_rgb_composite() {
            return rgb_recipe_from_app(app, recipe_dir, recipe, figure_canvas, &recipe_settings);
        }
        scalar_recipe_from_app(app, recipe_dir, recipe, figure_canvas, &recipe_settings)
    }

    pub(crate) fn export_readiness(app: &App) -> Result<(), String> {
        if app.session.pending_export.is_some() || app.session.screenshot.is_some() {
            return Err(
                "Wait for the current export to finish before exporting a figure recipe.".into(),
            );
        }
        if app.workspace.workspace_mode == WorkspaceMode::PluginLab
            && app.workspace.plugins.help_plugin_key(&app.settings) == Some("value_comparison")
        {
            app.workspace
                .plugins
                .value_comparison_export_snapshot(&app.settings)?;
            return Ok(());
        }
        if app.workspace.workspace_mode != WorkspaceMode::DataInspector {
            return Err(
                "Figure recipes can be exported from Data Inspector views or the Value Comparison plugin."
                    .into(),
            );
        }
        if app.workspace.dual_view.is_some() {
            return Err("Exit dual view before exporting a figure recipe.".into());
        }
        if app.pane.view == ViewMode::Profiles1d {
            return profile_export_readiness(app);
        }
        if app.pane.view == ViewMode::Spatial3d {
            return spatial3d_export_readiness(app);
        }
        if app.pane.view == ViewMode::WorldMap {
            return geo_export_readiness(app, ViewMode::WorldMap);
        }
        if app.pane.view == ViewMode::Globe {
            return geo_export_readiness(app, ViewMode::Globe);
        }
        if app.pane.view != ViewMode::Slice2d {
            return Err(
                "Switch to the 2D slice, 1D profile, 3D projection, world map, or globe view before exporting a figure recipe."
                    .into(),
            );
        }
        let Some(selection) = app.session.selection.as_ref() else {
            return Err(
                "Select a numeric dataset in the 2D slice view before exporting a recipe.".into(),
            );
        };
        if app.pane.selection_key.as_ref() != Some(selection) {
            return Err(
                "The selected dataset is not ready yet. Wait for loading to finish, then export the recipe again."
                    .into(),
            );
        }
        if app.selected_rgb_composite() {
            app.pane.rgb.export_snapshot()?;
        } else if app.pane.heatmap.applied_slice.is_none() {
            return Err(
                "Choose the two displayed axes in the 2D slice view before exporting a recipe."
                    .into(),
            );
        }
        Ok(())
    }
}

fn profile_export_readiness(app: &App) -> Result<(), String> {
    let Some(selection) = app.session.selection.as_ref() else {
        return Err(
            "Select a numeric dataset in the 1D profile view before exporting a recipe.".into(),
        );
    };
    if app.pane.selection_key.as_ref() != Some(selection) {
        return Err(
            "The selected dataset is not ready yet. Wait for loading to finish, then export the recipe again."
                .into(),
        );
    }
    if app.selected_rgb_composite() {
        return Err(
            "RGB composites do not have a 1D profile view. Switch to the 2D slice view before exporting a recipe."
                .into(),
        );
    }
    if app.pane.profile.applied_slice.is_none() {
        return Err("Choose the profile dimensions and indexes before exporting a recipe.".into());
    }
    if app.pane.profile.job.is_busy() || app.pane.profile.full_cache.is_none() {
        return Err(
            "The profile is still loading. Wait for loading to finish, then export the recipe again."
                .into(),
        );
    }
    match &app.pane.profile.cache {
        Some((_, Ok(_))) => Ok(()),
        Some((_, Err(error))) => Err(format!("The profile could not be loaded: {error}")),
        None => Err(
            "The profile is still loading. Wait for loading to finish, then export the recipe again."
                .into(),
        ),
    }
}

fn spatial3d_export_readiness(app: &App) -> Result<(), String> {
    let Some(selection) = app.session.selection.as_ref() else {
        return Err(
            "Select a numeric dataset in the 3D projection view before exporting a recipe.".into(),
        );
    };
    if app.pane.selection_key.as_ref() != Some(selection) {
        return Err(
            "The selected dataset is not ready yet. Wait for loading to finish, then export the recipe again."
                .into(),
        );
    }
    if app.selected_rgb_composite() {
        return Err(
            "RGB composites do not have a 3D projection view. Switch to the 2D slice view before exporting a recipe."
                .into(),
        );
    }
    if app.pane.volume.applied_slice.is_none() {
        return Err("Choose the volume axes, pin, and crop before exporting a recipe.".into());
    }
    if app.pane.volume.job.is_busy() || app.pane.volume.cache.is_none() {
        return Err(
            "The 3D volume is still loading. Wait for loading to finish, then export the recipe again."
                .into(),
        );
    }
    match &app.pane.volume.cache {
        Some((_, Ok(_))) => Ok(()),
        Some((_, Err(error))) => Err(format!("The 3D volume could not be loaded: {error}")),
        None => Err(
            "The 3D volume is still loading. Wait for loading to finish, then export the recipe again."
                .into(),
        ),
    }
}

fn geo_export_readiness(app: &App, view: ViewMode) -> Result<(), String> {
    let label = match view {
        ViewMode::WorldMap => "world map",
        ViewMode::Globe => "globe",
        _ => "geographic",
    };
    let Some(selection) = app.session.selection.as_ref() else {
        return Err(format!(
            "Select a numeric geolocated dataset in the {label} view before exporting a recipe."
        ));
    };
    if app.pane.selection_key.as_ref() != Some(selection) {
        return Err(
            "The selected dataset is not ready yet. Wait for loading to finish, then export the recipe again."
                .into(),
        );
    }
    let file = &app.session.files[selection.file];
    let info = file
        .dataset_info(&selection.path)
        .map_err(|error| format!("The selected dataset is unavailable: {error}"))?;
    if !info.numeric || !(2..=4).contains(&info.shape.len()) {
        return Err(format!(
            "The {label} view requires a numeric dataset with two to four dimensions."
        ));
    }
    let geolocation = file
        .geolocation_with_rules(&selection.path, &app.settings.dataset_rules)
        .map_err(|error| format!("Could not read dataset geolocation: {error}"))?;
    if geolocation.is_none() {
        return Err(format!(
            "The selected dataset does not declare geographic coordinates. Open a geolocated dataset in the {label} view before exporting a recipe."
        ));
    }
    match view {
        ViewMode::WorldMap => {
            if app.pane.geo.map_job.is_busy() || app.pane.geo.map_auto_fit_pending {
                return Err(
                    "The map is still loading or fitting. Wait for loading to finish, then export the recipe again."
                        .into(),
                );
            }
        }
        ViewMode::Globe => {
            if app.pane.geo.map_job.is_busy()
                || app.pane.geo.globe_auto_center_pending
                || app.pane.geo.globe_rotation.is_some()
            {
                return Err(
                    "The globe is still loading or centering. Wait for loading to finish, then export the recipe again."
                        .into(),
                );
            }
        }
        _ => {}
    }
    Ok(())
}

fn default_scalar_2d_spec() -> Scalar2dRecipeSpec {
    Scalar2dRecipeSpec {
        row_axis: 0,
        column_axis: 1,
        pinned: Vec::new(),
        encoding: FigureEncoding::Physical,
        grid: Vec::new(),
        range_scan: FigureRangeScan::Auto,
        viewport: FigureViewportSpec {
            limits: Vec::new(),
            x_inverted: false,
            y_inverted: true,
        },
        range: FigureRangeSpec {
            range_mode: FigureRangeMode::Auto,
            range_source: FigureRangeSource::Recomputed,
            range_min: 0.0,
            range_max: 1.0,
            quartile_range: FigureQuartileRange::Q1Q3,
            logarithmic: false,
        },
        visibility: FigureVisibilitySpec::default(),
    }
}

fn default_rgb_spec() -> RgbRecipeSpec {
    RgbRecipeSpec {
        bounds: Vec::new(),
        grid: Vec::new(),
        stretch: RgbStretchPreference::Auto,
        lower_percentile: 2.0,
        upper_percentile: 98.0,
        fixed_lower: 0.0,
        fixed_upper: 1.0,
        transfer: RgbTransfer::Srgb,
        gamma: 2.2,
        stretch_sample_budget: 65_536,
        show_missing: false,
        viewport: FigureViewportSpec {
            limits: Vec::new(),
            x_inverted: false,
            y_inverted: true,
        },
    }
}

fn default_value_comparison_spec() -> ValueComparisonRecipeSpec {
    ValueComparisonRecipeSpec {
        operation: ValueComparisonOperation::Difference,
        row_axis: 0,
        column_axis: 1,
        pinned: Vec::new(),
        encoding: FigureEncoding::Physical,
        grid: Vec::new(),
        viewport: FigureViewportSpec {
            limits: Vec::new(),
            x_inverted: false,
            y_inverted: true,
        },
        range: FigureRangeSpec {
            range_mode: FigureRangeMode::Auto,
            range_source: FigureRangeSource::Recomputed,
            range_min: 0.0,
            range_max: 1.0,
            quartile_range: FigureQuartileRange::Q1Q3,
            logarithmic: false,
        },
        visibility: FigureVisibilitySpec::default(),
    }
}

fn default_profile_1d_spec() -> Profile1dRecipeSpec {
    Profile1dRecipeSpec {
        x_axis: 0,
        y_axis: None,
        pinned: Vec::new(),
        y_indexes: String::new(),
        encoding: FigureEncoding::Physical,
        resolution_mode: ResolutionMode::Adaptive,
        fixed_resolution: 100,
        logarithmic: false,
        viewport: ProfileViewportSpec {
            x: [0.0, 1.0],
            y: [0.0, 1.0],
            x_inverted: false,
            invert_value_axis: false,
        },
    }
}

fn default_spatial_3d_spec() -> Spatial3dRecipeSpec {
    Spatial3dRecipeSpec {
        x_axis: 0,
        y_axis: None,
        z_axis: None,
        hidden_axis: None,
        pinned: -1,
        crop_start: Vec::new(),
        crop_end: Vec::new(),
        encoding: FigureEncoding::Physical,
        resolution_mode: ResolutionMode::Adaptive,
        fixed_resolution: 100,
        opacity: 1.0,
        projection: Some(VolumeProjection::Isometric),
        yaw: 37.242_366,
        pitch: 25.783_101,
        roll: 0.0,
        zoom: 1.0,
        pan: [0.0, 0.0],
        range: FigureRangeSpec {
            range_mode: FigureRangeMode::Auto,
            range_source: FigureRangeSource::Recomputed,
            range_min: 0.0,
            range_max: 1.0,
            quartile_range: FigureQuartileRange::Q1Q3,
            logarithmic: false,
        },
        visibility: FigureVisibilitySpec::default(),
    }
}

fn default_geo_range() -> FigureRangeSpec {
    FigureRangeSpec {
        range_mode: FigureRangeMode::Auto,
        range_source: FigureRangeSource::Recomputed,
        range_min: 0.0,
        range_max: 1.0,
        quartile_range: FigureQuartileRange::Q1Q3,
        logarithmic: false,
    }
}

fn default_world_map_spec() -> WorldMapRecipeSpec {
    WorldMapRecipeSpec {
        time: -1,
        pinned: -1,
        encoding: FigureEncoding::Physical,
        resolution_mode: ResolutionMode::Adaptive,
        fixed_resolution: 100,
        pixel_style: FigurePixelStyle::Filled,
        scan_filter: ScanFilter::Both,
        opacity: 0.8,
        show_pics: true,
        grid_labels: true,
        auto_fit: true,
        center_longitude: 0.0,
        center_latitude: 0.0,
        zoom: 1.0,
        range: default_geo_range(),
        visibility: FigureVisibilitySpec::default(),
    }
}

fn default_globe_spec() -> GlobeRecipeSpec {
    GlobeRecipeSpec {
        time: -1,
        pinned: -1,
        encoding: FigureEncoding::Physical,
        resolution_mode: ResolutionMode::Adaptive,
        fixed_resolution: 100,
        pixel_style: FigurePixelStyle::Filled,
        scan_filter: ScanFilter::Both,
        opacity: 0.8,
        show_pics: true,
        grid_labels: true,
        auto_fit: true,
        yaw: 0.0,
        pitch: 0.0,
        zoom: 1.0,
        range: default_geo_range(),
        visibility: FigureVisibilitySpec::default(),
    }
}

fn figure_appearance_from_settings(settings: &Settings) -> Result<FigureAppearanceSpec, String> {
    let profile = settings
        .profiles
        .get(settings.active_profile)
        .ok_or("The active GUI appearance profile is unavailable.")?;
    let base = match profile.base {
        Theme::Dark => "dark",
        Theme::Light => "light",
        Theme::Classic => "classic",
    };
    let palette = &profile.palette;
    let gui = FigureGuiColorsSpec {
        base: base.to_owned(),
        rounding: profile.rounding,
        background: color_to_hex(palette.background),
        panel: color_to_hex(palette.panel),
        border: color_to_hex(palette.border),
        table_row_alt: color_to_hex(palette.table_row_alt),
        muted: color_to_hex(palette.muted),
        text: color_to_hex(palette.text),
        accent: color_to_hex(palette.accent),
        view_hover: color_to_hex(palette.view_hover),
        view_selected: color_to_hex(palette.view_selected),
    };
    let colors = settings.data_colors();
    if colors.colormap == ColormapPreset::Theme {
        return Err("Select a concrete data colormap before exporting a figure recipe.".into());
    }
    let data = FigureDataColorsSpec {
        colormap: colors.colormap.key().to_owned(),
        min_special_chroma: colors.min_special_chroma,
        nan: color_to_hex(colors.nan),
        positive_inf: color_to_hex(colors.positive_inf),
        negative_inf: color_to_hex(colors.negative_inf),
        fill: color_to_hex(colors.fill),
        series: colors.series.map(color_to_hex),
    };
    let labels = FigureLabelsSpec {
        show_value_units: settings.show_value_units,
        show_axis_units: settings.show_axis_units,
        show_long_name: settings.show_long_name,
        display_decimals: settings.display_decimals,
    };
    Ok(FigureAppearanceSpec { gui, data, labels })
}

fn figure_encoding(encoding: ValueEncoding) -> FigureEncoding {
    match encoding {
        ValueEncoding::Stored => FigureEncoding::Stored,
        ValueEncoding::Physical => FigureEncoding::Physical,
    }
}

fn figure_visibility_spec(visibility: ValueVisibility) -> FigureVisibilitySpec {
    FigureVisibilitySpec {
        positive: visibility.positive,
        zero: visibility.zero,
        negative: visibility.negative,
        nan: visibility.nan,
        positive_inf: visibility.positive_inf,
        negative_inf: visibility.negative_inf,
        fill: visibility.fill,
    }
}

fn figure_viewport_spec(
    limits: [f64; 4],
    full: [f64; 4],
    x_inverted: bool,
    y_inverted: bool,
) -> FigureViewportSpec {
    let at_full = limits
        .iter()
        .zip(full)
        .all(|(limit, full)| (limit - full).abs() <= 1e-6);
    FigureViewportSpec {
        limits: if at_full { Vec::new() } else { limits.to_vec() },
        x_inverted,
        y_inverted,
    }
}

fn figure_range_from_color_mode(
    mode: ColorRangeMode,
    logarithmic: bool,
    preference: QuartileRangePreference,
) -> Result<FigureRangeSpec, String> {
    let quartile_range = match preference {
        QuartileRangePreference::Quartiles => FigureQuartileRange::Q1Q3,
        QuartileRangePreference::Percentiles2To98 => FigureQuartileRange::P2P98,
    };
    match mode {
        ColorRangeMode::Auto => Ok(FigureRangeSpec {
            range_mode: FigureRangeMode::Auto,
            range_source: FigureRangeSource::Recomputed,
            range_min: 0.0,
            range_max: 1.0,
            quartile_range,
            logarithmic,
        }),
        ColorRangeMode::Quartile => Ok(FigureRangeSpec {
            range_mode: FigureRangeMode::Quartile,
            range_source: FigureRangeSource::Recomputed,
            range_min: 0.0,
            range_max: 1.0,
            quartile_range,
            logarithmic,
        }),
        ColorRangeMode::Custom { min, max } => {
            let (min, max) = sanitize_color_range(Some((min, max)), logarithmic)
                .ok_or("Fixed color limits are not valid for a logarithmic scale.".to_owned())?;
            if min >= max {
                return Err(
                    "Fixed color limits need distinct lower and upper values before exporting a recipe."
                        .into(),
                );
            }
            Ok(FigureRangeSpec {
                range_mode: FigureRangeMode::Custom,
                range_source: FigureRangeSource::Frozen,
                range_min: min,
                range_max: max,
                quartile_range,
                logarithmic,
            })
        }
    }
}

fn app_recipe_input(
    app: &App,
    recipe_dir: &Path,
    file: usize,
    dataset: &str,
) -> Result<FigureInput, String> {
    let path = app
        .session
        .file_paths
        .get(file)
        .ok_or_else(|| format!("Input file slot {} is not loaded.", file + 1))?;
    Ok(FigureInput {
        path: portable_recipe_path(path, recipe_dir)?,
        dataset: dataset.to_owned(),
    })
}

fn scalar_recipe_from_app(
    app: &App,
    recipe_dir: &Path,
    mut recipe: FigureRecipe,
    _figure_canvas: FigureCanvas,
    recipe_settings: &Settings,
) -> Result<FigureRecipe, String> {
    let selection = app
        .session
        .selection
        .as_ref()
        .ok_or("Select a numeric dataset in the 2D slice view before exporting a recipe.")?;
    if app.pane.selection_key.as_ref() != Some(selection) {
        return Err(
            "The selected dataset is still loading. Try exporting again when it is ready.".into(),
        );
    }
    let slice =
        app.pane.heatmap.applied_slice.as_ref().ok_or(
            "Choose the two displayed axes in the 2D slice view before exporting a recipe.",
        )?;
    let row_axis = slice
        .row_axis
        .ok_or("Select a row axis for the 2D slice before exporting a recipe.")?;
    let column_axis = slice.column_axis;
    let shape = dataset_shape(&app.session.files[selection.file], &selection.path)?;
    if row_axis == column_axis || row_axis >= shape.len() || column_axis >= shape.len() {
        return Err("The current 2D slice axes are not valid for this dataset.".into());
    }
    if slice.pinned.len() != shape.len() {
        return Err("The current 2D slice pins do not match the dataset dimensions.".into());
    }
    let rows = slice.rows(&shape);
    let columns = slice.columns(&shape);
    let native_cells = rows.saturating_mul(columns);
    let slice_ceiling = app.settings.slice_max_cells_limit;
    let adaptive_budget = app.settings.heatmap_max_cells.min(slice_ceiling);
    let resolution_mode = app.pane.heatmap.resolution.mode;
    let preferred_percent = app.pane.heatmap.resolution.percent;
    let (_, full_budget) = heatmap_view_resolution(
        resolution_mode,
        native_cells,
        adaptive_budget,
        preferred_percent,
        slice_ceiling,
    );
    let large_plane = native_cells > full_budget;
    let range_scan = if large_plane {
        FigureRangeScan::Overview
    } else {
        FigureRangeScan::FullPlane
    };
    let version = app.dataset_version(selection.file);
    let full_bounds =
        Slice2dRequest::new(selection.clone(), &shape, slice, version.encoding).full_bounds();
    let matching_overview_grid =
        app.pane
            .heatmap
            .overview_cache
            .as_ref()
            .and_then(|(key, result)| {
                (result.is_ok()
                    && key.version == version
                    && key.file == selection.file
                    && key.path == selection.path
                    && key.slice == *slice
                    && key.bounds == full_bounds)
                    .then_some(key.grid)
            });
    if large_plane && matching_overview_grid.is_none() {
        return Err(
            "The 2D overview is still preparing. Try exporting the recipe again when it is ready."
                .into(),
        );
    }
    let grid = if let Some(grid) = matching_overview_grid {
        if grid[0] > 0
            && grid[1] > 0
            && grid[0] <= rows
            && grid[1] <= columns
            && grid[0].saturating_mul(grid[1]) <= recipe_settings.slice_max_cells_limit
        {
            vec![grid[0], grid[1]]
        } else {
            Vec::new()
        }
    } else if resolution_mode == ResolutionMode::Fixed {
        let grid = heatmap_sample_grid(
            ResolutionMode::Fixed,
            rows,
            columns,
            [1.0, 1.0],
            recipe_settings.heatmap_cell_size,
            full_budget,
        );
        if grid[0] > 0
            && grid[1] > 0
            && grid[0] <= rows
            && grid[1] <= columns
            && grid[0].saturating_mul(grid[1]) <= recipe_settings.slice_max_cells_limit
        {
            vec![grid[0], grid[1]]
        } else {
            Vec::new()
        }
    } else {
        Vec::new()
    };

    let range_key = HeatmapRangeKey {
        version,
        file: selection.file,
        path: selection.path.clone(),
        slice: slice.clone(),
    };
    let full_limits = [0.0, columns as f64, 0.0, rows as f64];
    let limits = app
        .pane
        .heatmap
        .tick_view
        .as_ref()
        .filter(|(key, _)| key == &range_key)
        .map(|(_, limits)| *limits)
        .or_else(|| {
            app.pane
                .heatmap
                .nav_override
                .as_ref()
                .filter(|(key, _)| key == &range_key)
                .map(|(_, limits)| *limits)
        })
        .unwrap_or(full_limits);
    let x_inverted = app.session.files[selection.file]
        .coordinate_axes(&selection.path)
        .ok()
        .is_some_and(|axes| coordinate_is_descending(axes.get(column_axis)));
    let y_inverted = app.settings.heatmap_invert_row_axis;
    let range = figure_range_from_color_mode(
        app.pane.heatmap.colorbar.selected_mode(&app.settings),
        app.pane.heatmap.log_scale,
        app.settings.heatmap_quartile_preference,
    )?;

    recipe.kind = FigureRecipeKind::Scalar2d;
    recipe.composition.title = format!("{} | H5Jive", app.pane.view.title());
    let mut inputs = BTreeMap::new();
    inputs.insert(
        "main".to_owned(),
        app_recipe_input(app, recipe_dir, selection.file, &selection.path)?,
    );
    recipe.inputs = inputs;
    recipe.scalar_2d = Scalar2dRecipeSpec {
        row_axis,
        column_axis,
        pinned: slice.pinned.clone(),
        encoding: figure_encoding(app.pane.value_visibility.encoding),
        grid,
        range_scan,
        viewport: figure_viewport_spec(limits, full_limits, x_inverted, y_inverted),
        range,
        visibility: figure_visibility_spec(app.pane.value_visibility),
    };
    recipe.validate()?;
    Ok(recipe)
}

fn rgb_recipe_from_app(
    app: &App,
    recipe_dir: &Path,
    mut recipe: FigureRecipe,
    _figure_canvas: FigureCanvas,
    recipe_settings: &Settings,
) -> Result<FigureRecipe, String> {
    let selection = app
        .session
        .selection
        .as_ref()
        .ok_or("Select an RGB composite before exporting a recipe.")?;
    if app.pane.selection_key.as_ref() != Some(selection) {
        return Err(
            "The selected RGB composite is still loading. Try exporting again when it is ready."
                .into(),
        );
    }
    let snapshot = app.pane.rgb.export_snapshot()?;
    let shape = dataset_shape(&app.session.files[selection.file], &selection.path)?;
    if shape.len() != 3 || shape[0] != 3 {
        return Err("RGB recipes require a [3, rows, columns] dataset.".into());
    }
    let rows = shape[1];
    let columns = shape[2];
    let full_bounds = [0, rows, 0, columns];
    let bounds = if snapshot.bounds == full_bounds {
        Vec::new()
    } else {
        snapshot.bounds.to_vec()
    };
    let grid = if snapshot.grid[0] > 0
        && snapshot.grid[1] > 0
        && snapshot.grid[0] <= rows
        && snapshot.grid[1] <= columns
        && snapshot.grid[0] <= MAX_RGB_TEXTURE_DIMENSION
        && snapshot.grid[1] <= MAX_RGB_TEXTURE_DIMENSION
        && snapshot.grid[0].saturating_mul(snapshot.grid[1])
            <= recipe_settings.slice_max_cells_limit
    {
        vec![snapshot.grid[0], snapshot.grid[1]]
    } else {
        Vec::new()
    };
    let display = snapshot.display;
    let full_limits = [0.0, columns as f64, 0.0, rows as f64];
    let limits = snapshot.view_limits.unwrap_or(full_limits);
    let x_inverted = app.session.files[selection.file]
        .coordinate_axes(&selection.path)
        .ok()
        .is_some_and(|axes| coordinate_is_descending(axes.get(2)));
    let y_inverted = app.settings.heatmap_invert_row_axis;

    recipe.kind = FigureRecipeKind::Rgb;
    recipe.composition.title = "RGB composite | H5Jive".into();
    let mut inputs = BTreeMap::new();
    inputs.insert(
        "main".to_owned(),
        app_recipe_input(app, recipe_dir, selection.file, &selection.path)?,
    );
    recipe.inputs = inputs;
    recipe.rgb = RgbRecipeSpec {
        bounds,
        grid,
        stretch: display.stretch,
        lower_percentile: display.lower_percentile,
        upper_percentile: display.upper_percentile,
        fixed_lower: display.fixed_lower,
        fixed_upper: display.fixed_upper,
        transfer: display.transfer,
        gamma: display.gamma,
        stretch_sample_budget: app.settings.rgb.stretch_sample_values,
        show_missing: app.settings.rgb.show_missing,
        viewport: figure_viewport_spec(limits, full_limits, x_inverted, y_inverted),
    };
    recipe.validate()?;
    Ok(recipe)
}

fn value_comparison_recipe_from_app(
    app: &App,
    recipe_dir: &Path,
    mut recipe: FigureRecipe,
    recipe_settings: &Settings,
) -> Result<FigureRecipe, String> {
    let snapshot = app
        .workspace
        .plugins
        .value_comparison_export_snapshot(&app.settings)?;
    if snapshot.left.shape != snapshot.right.shape {
        return Err("Value comparison inputs must have matching shapes.".into());
    }
    let shape = &snapshot.left.shape;
    let row_axis = snapshot
        .slice
        .row_axis
        .ok_or("Select a row axis for the value comparison before exporting a recipe.")?;
    let column_axis = snapshot.slice.column_axis;
    if row_axis == column_axis || row_axis >= shape.len() || column_axis >= shape.len() {
        return Err("The current value comparison axes are not valid for these datasets.".into());
    }
    let rows = snapshot.slice.rows(shape);
    let columns = snapshot.slice.columns(shape);
    let grid = if snapshot.grid[0] > 0
        && snapshot.grid[1] > 0
        && snapshot.grid[0] <= rows
        && snapshot.grid[1] <= columns
        && snapshot.grid[0].saturating_mul(snapshot.grid[1])
            <= recipe_settings.value_comparison_max_cells
    {
        vec![snapshot.grid[0], snapshot.grid[1]]
    } else {
        Vec::new()
    };
    let full_limits = [0.0, columns as f64, 0.0, rows as f64];
    let range = figure_range_from_color_mode(
        snapshot.color_mode,
        snapshot.logarithmic,
        app.settings.heatmap_quartile_preference,
    )?;

    recipe.kind = FigureRecipeKind::ValueComparison;
    recipe.composition.title = "Dataset value comparison | H5Jive".into();
    let mut inputs = BTreeMap::new();
    inputs.insert(
        "left".to_owned(),
        app_recipe_input(app, recipe_dir, snapshot.left.file, &snapshot.left.path)?,
    );
    inputs.insert(
        "right".to_owned(),
        app_recipe_input(app, recipe_dir, snapshot.right.file, &snapshot.right.path)?,
    );
    recipe.inputs = inputs;
    recipe.value_comparison = ValueComparisonRecipeSpec {
        operation: snapshot.operation,
        row_axis,
        column_axis,
        pinned: snapshot.slice.pinned.clone(),
        encoding: figure_encoding(snapshot.encoding),
        grid,
        viewport: figure_viewport_spec(
            snapshot.viewport.limits,
            full_limits,
            snapshot.viewport.x_inverted,
            snapshot.viewport.y_inverted,
        ),
        range,
        visibility: figure_visibility_spec(snapshot.visibility),
    };
    recipe.validate()?;
    Ok(recipe)
}

fn profile_recipe_from_app(
    app: &App,
    recipe_dir: &Path,
    mut recipe: FigureRecipe,
) -> Result<FigureRecipe, String> {
    let selection = app
        .session
        .selection
        .as_ref()
        .ok_or("Select a numeric dataset in the 1D profile view before exporting a recipe.")?;
    if app.pane.selection_key.as_ref() != Some(selection) {
        return Err(
            "The selected dataset is not ready yet. Wait for loading to finish, then export the recipe again."
                .into(),
        );
    }
    if app.selected_rgb_composite() {
        return Err(
            "RGB composites do not have a 1D profile view. Switch to the 2D slice view before exporting a recipe."
                .into(),
        );
    }
    let slice = app
        .pane
        .profile
        .applied_slice
        .as_ref()
        .ok_or("Choose the profile dimensions and indexes before exporting a recipe.")?;
    let shape = dataset_shape(&app.session.files[selection.file], &selection.path)?;
    if shape.len() > 4 {
        return Err("The 1D profile view supports datasets with at most four dimensions.".into());
    }
    if slice.x_axis >= shape.len() {
        return Err("The current profile X axis is not valid for this dataset.".into());
    }
    if let Some(axis) = slice.y_axis {
        if axis >= shape.len() || axis == slice.x_axis {
            return Err(
                "The current profile comparison axis is not valid for this dataset.".into(),
            );
        }
        parse_profile_indexes(&slice.y_indexes, shape[axis])?;
    }
    if slice.pinned.len() != shape.len() {
        return Err("The current profile pins do not match the dataset dimensions.".into());
    }
    let x_inverted = app.session.files[selection.file]
        .coordinate_axes(&selection.path)
        .ok()
        .is_some_and(|axes| coordinate_is_descending(axes.get(slice.x_axis)));
    let viewport = app.pane.profile.navigation.viewport;

    recipe.kind = FigureRecipeKind::Profile1d;
    recipe.composition.title = format!("{} | H5Jive", app.pane.view.title());
    let mut inputs = BTreeMap::new();
    inputs.insert(
        "main".to_owned(),
        app_recipe_input(app, recipe_dir, selection.file, &selection.path)?,
    );
    recipe.inputs = inputs;
    recipe.profile_1d = Profile1dRecipeSpec {
        x_axis: slice.x_axis,
        y_axis: slice.y_axis,
        pinned: slice.pinned.clone(),
        y_indexes: slice.y_indexes.clone(),
        encoding: figure_encoding(app.pane.value_visibility.encoding),
        resolution_mode: app.pane.profile.resolution.mode,
        fixed_resolution: app.pane.profile.resolution.percent.clamp(1, 100),
        logarithmic: app.pane.profile.log_scale,
        viewport: ProfileViewportSpec {
            x: viewport.x,
            y: viewport.y,
            x_inverted,
            invert_value_axis: app.settings.profile_invert_value_axis,
        },
    };
    recipe.validate()?;
    Ok(recipe)
}

fn spatial3d_recipe_from_app(
    app: &App,
    recipe_dir: &Path,
    mut recipe: FigureRecipe,
) -> Result<FigureRecipe, String> {
    let selection =
        app.session.selection.as_ref().ok_or(
            "Select a numeric dataset in the 3D projection view before exporting a recipe.",
        )?;
    if app.pane.selection_key.as_ref() != Some(selection) {
        return Err(
            "The selected dataset is not ready yet. Wait for loading to finish, then export the recipe again."
                .into(),
        );
    }
    if app.selected_rgb_composite() {
        return Err(
            "RGB composites do not have a 3D projection view. Switch to the 2D slice view before exporting a recipe."
                .into(),
        );
    }
    let slice = app
        .pane
        .volume
        .applied_slice
        .as_ref()
        .ok_or("Choose the volume axes, pin, and crop before exporting a recipe.")?;
    let shape = dataset_shape(&app.session.files[selection.file], &selection.path)?;
    if shape.is_empty() || shape.len() > 4 {
        return Err("The 3D projection view supports datasets with one to four dimensions.".into());
    }
    if slice.ranges.len() != shape.len() {
        return Err("The current volume crop does not match the dataset dimensions.".into());
    }
    let x_axis = slice
        .axes
        .first()
        .copied()
        .flatten()
        .ok_or("Choose a visible X axis for the 3D projection before exporting a recipe.")?;
    if let Some(hidden) = slice.hidden {
        if hidden >= shape.len() || slice.pinned >= shape[hidden] {
            return Err("The current volume pin is not valid for this dataset.".into());
        }
    }
    let (yaw, pitch, roll) = app.pane.volume.rotation.euler_angles();
    let canvas_side = {
        let width = app.pane.figure_rect[2];
        let height = app.pane.figure_rect[3];
        if width.is_finite() && height.is_finite() && width > 0.0 && height > 0.0 {
            width.min(height)
        } else {
            1.0
        }
    };
    let pan = [
        f64::from(app.pane.volume.pan[0]) / f64::from(canvas_side),
        f64::from(app.pane.volume.pan[1]) / f64::from(canvas_side),
    ];

    recipe.kind = FigureRecipeKind::Spatial3d;
    recipe.composition.title = format!("{} | H5Jive", app.pane.view.title());
    let mut inputs = BTreeMap::new();
    inputs.insert(
        "main".to_owned(),
        app_recipe_input(app, recipe_dir, selection.file, &selection.path)?,
    );
    recipe.inputs = inputs;
    recipe.spatial_3d = Spatial3dRecipeSpec {
        x_axis,
        y_axis: slice.axes[1],
        z_axis: slice.axes[2],
        hidden_axis: slice.hidden,
        pinned: if slice.hidden.is_some() {
            slice.pinned as i64
        } else {
            -1
        },
        crop_start: slice.ranges.iter().map(|range| range[0]).collect(),
        crop_end: slice.ranges.iter().map(|range| range[1]).collect(),
        encoding: figure_encoding(app.pane.value_visibility.encoding),
        resolution_mode: app.pane.volume.resolution.mode,
        fixed_resolution: app.pane.volume.resolution.percent.clamp(1, 100),
        opacity: f64::from(app.pane.volume.opacity),
        projection: app.pane.volume.projection,
        yaw: f64::from(yaw).to_degrees(),
        pitch: f64::from(pitch).to_degrees(),
        roll: f64::from(roll).to_degrees(),
        zoom: f64::from(app.pane.volume.zoom),
        pan,
        range: figure_range_from_color_mode(
            app.pane.volume.colorbar.selected_mode(&app.settings),
            app.pane.volume.log_scale,
            app.settings.heatmap_quartile_preference,
        )?,
        visibility: figure_visibility_spec(app.pane.volume.visibility),
    };
    recipe.validate()?;
    Ok(recipe)
}

struct GeoSnapshotCommon {
    time: i64,
    pinned: i64,
    encoding: FigureEncoding,
    resolution_mode: ResolutionMode,
    fixed_resolution: usize,
    pixel_style: FigurePixelStyle,
    scan_filter: ScanFilter,
    opacity: f64,
    show_pics: bool,
    grid_labels: bool,
    range: FigureRangeSpec,
    visibility: FigureVisibilitySpec,
}

fn geo_snapshot_common(
    app: &App,
    recipe_dir: &Path,
    recipe: &mut FigureRecipe,
    kind: FigureRecipeKind,
    options: GeoViewOptions,
    color_mode: ColorRangeMode,
    logarithmic: bool,
) -> Result<GeoSnapshotCommon, String> {
    let selection = app
        .session
        .selection
        .as_ref()
        .ok_or("Select a numeric geolocated dataset before exporting a recipe.")?;
    let shape = dataset_shape(&app.session.files[selection.file], &selection.path)?;
    if !(2..=4).contains(&shape.len()) {
        return Err(format!(
            "{} recipes require a dataset with two to four dimensions.",
            kind.key()
        ));
    }
    let rgb = app.selected_rgb_composite();
    if rgb && (shape.len() != 3 || shape[0] != 3) {
        return Err("RGB composites require a [3, rows, columns] dataset.".into());
    }
    if rgb && options.time.is_some() {
        return Err("RGB composites do not have a leading time slice.".into());
    }
    let pixel_style = FigurePixelStyle::from_live_index(options.pixel_style)
        .ok_or("The current pixel style is not supported by figure recipes.")?;
    let time = if rgb {
        -1
    } else {
        options.time.map_or(-1, |index| index as i64)
    };
    let pinned = if !rgb && shape.len() == 4 {
        options.pinned as i64
    } else {
        -1
    };
    let range = figure_range_from_color_mode(
        color_mode,
        logarithmic,
        app.settings.heatmap_quartile_preference,
    )?;
    recipe.kind = kind;
    recipe.composition.title = format!("{} | H5Jive", app.pane.view.title());
    let mut inputs = BTreeMap::new();
    inputs.insert(
        "main".to_owned(),
        app_recipe_input(app, recipe_dir, selection.file, &selection.path)?,
    );
    recipe.inputs = inputs;
    Ok(GeoSnapshotCommon {
        time,
        pinned,
        encoding: figure_encoding(app.pane.value_visibility.encoding),
        resolution_mode: app.pane.geo.resolution.mode,
        fixed_resolution: app.pane.geo.resolution.percent.clamp(1, 100),
        pixel_style,
        scan_filter: options.scan_filter,
        opacity: f64::from(options.opacity),
        show_pics: options.show_pics,
        grid_labels: app.settings.map_grid_labels,
        range,
        visibility: figure_visibility_spec(app.pane.geo.visibility),
    })
}

fn world_map_recipe_from_app(
    app: &App,
    recipe_dir: &Path,
    mut recipe: FigureRecipe,
) -> Result<FigureRecipe, String> {
    let options = app.pane.geo.map_controls.applied;
    let common = geo_snapshot_common(
        app,
        recipe_dir,
        &mut recipe,
        FigureRecipeKind::WorldMap,
        options,
        app.pane.geo.map_colorbar.selected_mode(&app.settings),
        app.pane.geo.map_log_scale,
    )?;
    recipe.world_map = WorldMapRecipeSpec {
        time: common.time,
        pinned: common.pinned,
        encoding: common.encoding,
        resolution_mode: common.resolution_mode,
        fixed_resolution: common.fixed_resolution,
        pixel_style: common.pixel_style,
        scan_filter: common.scan_filter,
        opacity: common.opacity,
        show_pics: common.show_pics,
        grid_labels: common.grid_labels,
        auto_fit: false,
        center_longitude: f64::from(app.pane.geo.map_viewport.center[0]),
        center_latitude: f64::from(app.pane.geo.map_viewport.center[1]),
        zoom: f64::from(app.pane.geo.map_viewport.zoom),
        range: common.range,
        visibility: common.visibility,
    };
    recipe.validate()?;
    Ok(recipe)
}

fn globe_recipe_from_app(
    app: &App,
    recipe_dir: &Path,
    mut recipe: FigureRecipe,
) -> Result<FigureRecipe, String> {
    let options = app.pane.geo.globe_controls.applied;
    let common = geo_snapshot_common(
        app,
        recipe_dir,
        &mut recipe,
        FigureRecipeKind::Globe,
        options,
        app.pane.geo.globe_colorbar.selected_mode(&app.settings),
        app.pane.geo.globe_log_scale,
    )?;
    recipe.globe = GlobeRecipeSpec {
        time: common.time,
        pinned: common.pinned,
        encoding: common.encoding,
        resolution_mode: common.resolution_mode,
        fixed_resolution: common.fixed_resolution,
        pixel_style: common.pixel_style,
        scan_filter: common.scan_filter,
        opacity: common.opacity,
        show_pics: common.show_pics,
        grid_labels: common.grid_labels,
        auto_fit: false,
        yaw: f64::from(app.pane.geo.globe_yaw).to_degrees(),
        pitch: f64::from(app.pane.geo.globe_pitch).to_degrees(),
        zoom: f64::from(app.pane.geo.globe_zoom),
        range: common.range,
        visibility: common.visibility,
    };
    recipe.validate()?;
    Ok(recipe)
}

fn validate_canvas(canvas: &FigureCanvasSpec) -> Result<(), String> {
    if canvas.width < 180 || canvas.height < 150 {
        return Err("Figure canvas is below the minimum supported size (180 x 150 px)".into());
    }
    if canvas.width > 8192 || canvas.height > 8192 {
        return Err("Figure canvas exceeds the supported 8192 px dimension limit".into());
    }
    if !(1..=4).contains(&canvas.pixel_ratio) {
        return Err("Figure canvas pixel_ratio must be between 1 and 4".into());
    }
    let pixels =
        u64::from(canvas.width) * u64::from(canvas.height) * u64::from(canvas.pixel_ratio).pow(2);
    if pixels > MAX_RECIPE_FRAMEBUFFER_PIXELS {
        return Err("Figure canvas exceeds the 64-megapixel framebuffer safety limit".into());
    }
    Ok(())
}

fn validate_output(output: &str) -> Result<(), String> {
    if output.trim().is_empty() {
        return Ok(());
    }
    let extension = Path::new(output)
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if matches!(extension.as_str(), "png" | "jpg" | "jpeg" | "pdf") {
        Ok(())
    } else {
        Err(format!(
            "figure.output must use a .png, .jpg, .jpeg, or .pdf extension; found {output:?}"
        ))
    }
}

fn validate_hex_color(value: &str, label: &str) -> Result<[f32; 4], String> {
    parse_hex_color(value).map_err(|error| format!("{label}: {error}"))
}

fn canonical_recipe_colormap(value: &str) -> Result<ColormapPreset, String> {
    let preset = ColormapPreset::from_key(value)
        .ok_or_else(|| format!("Unsupported recipe data colormap: {value}"))?;
    if preset == ColormapPreset::Theme || preset.key() != value {
        return Err(format!(
            "appearance.data.colormap must be a concrete colormap (viridis, plasma, cividis, rdbu, spectral, or greys); found {value:?}"
        ));
    }
    Ok(preset)
}

fn validate_appearance(appearance: &FigureAppearanceSpec) -> Result<(), String> {
    let gui = &appearance.gui;
    if !matches!(gui.base.as_str(), "dark" | "light" | "classic") {
        return Err(format!(
            "appearance.gui.base must be dark, light, or classic; found {:?}",
            gui.base
        ));
    }
    if !gui.rounding.is_finite() || !(0.0..=16.0).contains(&gui.rounding) {
        return Err("appearance.gui.rounding must be between 0 and 16 px".into());
    }
    validate_hex_color(&gui.background, "appearance.gui.background")?;
    validate_hex_color(&gui.panel, "appearance.gui.panel")?;
    validate_hex_color(&gui.border, "appearance.gui.border")?;
    validate_hex_color(&gui.table_row_alt, "appearance.gui.table_row_alt")?;
    validate_hex_color(&gui.muted, "appearance.gui.muted")?;
    validate_hex_color(&gui.text, "appearance.gui.text")?;
    validate_hex_color(&gui.accent, "appearance.gui.accent")?;
    validate_hex_color(&gui.view_hover, "appearance.gui.view_hover")?;
    validate_hex_color(&gui.view_selected, "appearance.gui.view_selected")?;

    let data = &appearance.data;
    let colormap = canonical_recipe_colormap(&data.colormap)?;
    if !data.min_special_chroma.is_finite() || !(20.0..=100.0).contains(&data.min_special_chroma) {
        return Err("appearance.data.min_special_chroma must be between 20 and 100".into());
    }
    let nan = validate_hex_color(&data.nan, "appearance.data.nan")?;
    let positive_inf = validate_hex_color(&data.positive_inf, "appearance.data.positive_inf")?;
    let negative_inf = validate_hex_color(&data.negative_inf, "appearance.data.negative_inf")?;
    let fill = validate_hex_color(&data.fill, "appearance.data.fill")?;
    let series = data
        .series
        .iter()
        .enumerate()
        .map(|(index, color)| {
            validate_hex_color(color, &format!("appearance.data.series_{}", index + 1))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let profile = DataColorProfile {
        min_special_chroma: data.min_special_chroma,
        name: "figure recipe".into(),
        colormap,
        series: series.try_into().expect("six series colors were validated"),
        nan,
        positive_inf,
        negative_inf,
        fill,
    };
    validate_data_color_profile(&profile).map_err(|error| format!("appearance.data: {error}"))?;

    if appearance.labels.display_decimals > 10 {
        return Err("appearance.labels.display_decimals must be between 0 and 10".into());
    }
    Ok(())
}

fn validate_inputs(
    kind: FigureRecipeKind,
    inputs: &BTreeMap<String, FigureInput>,
) -> Result<(), String> {
    let required: &[&str] = match kind {
        FigureRecipeKind::Scalar2d
        | FigureRecipeKind::Rgb
        | FigureRecipeKind::Profile1d
        | FigureRecipeKind::Spatial3d
        | FigureRecipeKind::WorldMap
        | FigureRecipeKind::Globe => &["main"],
        FigureRecipeKind::ValueComparison => &["left", "right"],
    };
    for id in inputs.keys() {
        if !required.contains(&id.as_str()) {
            return Err(format!(
                "figure.inputs contains unsupported input id {id:?} for kind {}",
                kind.key()
            ));
        }
    }
    for id in required {
        let input = inputs
            .get(*id)
            .ok_or_else(|| format!("figure.inputs requires {id:?} for kind {}", kind.key()))?;
        if input.path.trim().is_empty() {
            return Err(format!("figure.inputs[{id}].path must not be empty"));
        }
        if !input.dataset.starts_with('/') || input.dataset.len() < 2 {
            return Err(format!(
                "figure.inputs[{id}].dataset must be an object path beginning with /"
            ));
        }
    }
    Ok(())
}

fn validate_grid_values(grid: &[usize], label: &str, max_cells: usize) -> Result<(), String> {
    if grid.is_empty() {
        return Ok(());
    }
    if grid.len() != 2 {
        return Err(format!("{label} must be empty or contain [rows, columns]"));
    }
    if grid[0] == 0 || grid[1] == 0 {
        return Err(format!("{label} entries must be positive"));
    }
    let cells = grid[0]
        .checked_mul(grid[1])
        .ok_or_else(|| format!("{label} overflows the sampling budget"))?;
    if cells > max_cells {
        return Err(format!(
            "{label} requests {cells} samples, above the supported budget of {max_cells}"
        ));
    }
    Ok(())
}

fn validate_range_spec(range: &FigureRangeSpec, label: &str) -> Result<(), String> {
    if !range.range_min.is_finite() || !range.range_max.is_finite() {
        return Err(format!("{label} range limits must be finite"));
    }
    if range.range_min >= range.range_max {
        return Err(format!("{label}.range_min must be smaller than range_max"));
    }
    match (range.range_mode, range.range_source) {
        (FigureRangeMode::Custom, FigureRangeSource::Frozen)
        | (FigureRangeMode::Auto | FigureRangeMode::Quartile, FigureRangeSource::Recomputed) => {}
        (FigureRangeMode::Custom, FigureRangeSource::Recomputed) => {
            return Err(format!(
                "{label}.range_mode = custom requires range_source = frozen"
            ))
        }
        (_, FigureRangeSource::Frozen) => {
            return Err(format!(
                "{label}.range_source = frozen requires range_mode = custom"
            ))
        }
    }
    if range.range_mode == FigureRangeMode::Custom && range.logarithmic && range.range_min <= 0.0 {
        return Err(format!(
            "{label} custom limits must be positive for a logarithmic scale"
        ));
    }
    Ok(())
}

fn validate_viewport_spec(viewport: &FigureViewportSpec, label: &str) -> Result<(), String> {
    if viewport.limits.is_empty() {
        return Ok(());
    }
    if viewport.limits.len() != 4 {
        return Err(format!(
            "{label}.limits must be empty or [xmin, xmax, ymin, ymax]"
        ));
    }
    if !viewport.limits.iter().all(|value| value.is_finite()) {
        return Err(format!("{label}.limits must be finite"));
    }
    if viewport.limits[0] >= viewport.limits[1] || viewport.limits[2] >= viewport.limits[3] {
        return Err(format!(
            "{label}.limits require xmin < xmax and ymin < ymax"
        ));
    }
    Ok(())
}

fn validate_scalar_spec(spec: &Scalar2dRecipeSpec) -> Result<(), String> {
    if spec.row_axis == spec.column_axis {
        return Err("scalar_2d.row_axis and column_axis must differ".into());
    }
    validate_grid_values(
        &spec.grid,
        "scalar_2d.grid",
        super::compiled_slice_max_cells(),
    )?;
    validate_range_spec(&spec.range, "scalar_2d")?;
    validate_viewport_spec(&spec.viewport, "scalar_2d.viewport")
}

fn validate_rgb_spec(spec: &RgbRecipeSpec) -> Result<(), String> {
    if spec.bounds.len() != 4 && !spec.bounds.is_empty() {
        return Err("rgb.bounds must be empty or [r0, r1, c0, c1]".into());
    }
    if !spec.bounds.is_empty()
        && (spec.bounds[0] >= spec.bounds[1] || spec.bounds[2] >= spec.bounds[3])
    {
        return Err("rgb.bounds require r0 < r1 and c0 < c1".into());
    }
    validate_grid_values(&spec.grid, "rgb.grid", super::compiled_slice_max_cells())?;
    if !spec.lower_percentile.is_finite()
        || !spec.upper_percentile.is_finite()
        || spec.lower_percentile < 0.0
        || spec.upper_percentile > 100.0
        || spec.lower_percentile >= spec.upper_percentile
    {
        return Err("rgb percentiles must satisfy 0 % <= lower < upper <= 100 %".into());
    }
    if !spec.fixed_lower.is_finite()
        || !spec.fixed_upper.is_finite()
        || spec.fixed_lower >= spec.fixed_upper
    {
        return Err("rgb.fixed_lower must be finite and smaller than fixed_upper".into());
    }
    if !spec.gamma.is_finite() || !(0.1..=5.0).contains(&spec.gamma) {
        return Err("rgb.gamma must be between 0.1 and 5.0".into());
    }
    if spec.stretch_sample_budget < 256 {
        return Err("rgb.stretch_sample_budget must be at least 256".into());
    }
    validate_viewport_spec(&spec.viewport, "rgb.viewport")
}

fn validate_comparison_spec(spec: &ValueComparisonRecipeSpec) -> Result<(), String> {
    if spec.row_axis == spec.column_axis {
        return Err("value_comparison.row_axis and column_axis must differ".into());
    }
    validate_grid_values(
        &spec.grid,
        "value_comparison.grid",
        super::compiled_slice_max_cells(),
    )?;
    validate_range_spec(&spec.range, "value_comparison")?;
    validate_viewport_spec(&spec.viewport, "value_comparison.viewport")
}

fn validate_profile_viewport_spec(
    viewport: &ProfileViewportSpec,
    label: &str,
) -> Result<(), String> {
    for (axis, range) in [("x", viewport.x), ("y", viewport.y)] {
        if !range.iter().all(|value| value.is_finite()) {
            return Err(format!("{label} {axis}_min and {axis}_max must be finite"));
        }
        if range[0] < 0.0 || range[1] > 1.0 || range[0] >= range[1] {
            return Err(format!(
                "{label} requires 0 <= {axis}_min < {axis}_max <= 1"
            ));
        }
    }
    Ok(())
}

fn validate_profile_spec(spec: &Profile1dRecipeSpec) -> Result<(), String> {
    if spec.y_axis == Some(spec.x_axis) {
        return Err("profile_1d.x_axis and y_axis must differ".into());
    }
    if spec.y_axis.is_some() {
        if spec.y_indexes.trim().is_empty() {
            return Err(
                "profile_1d.y_indexes must list one or more indexes when y_axis is set".into(),
            );
        }
        let mut indexes = Vec::new();
        for part in spec.y_indexes.split(',') {
            let text = part.trim();
            let index: usize = text
                .parse()
                .map_err(|_| format!("profile_1d.y_indexes contains an invalid index: {text}"))?;
            if !indexes.contains(&index) {
                indexes.push(index);
            }
        }
        if indexes.len() > 16 {
            return Err("profile_1d.y_indexes accepts at most 16 indexes".into());
        }
    }
    if !(1..=100).contains(&spec.fixed_resolution) {
        return Err("profile_1d.fixed_resolution must be between 1 % and 100 %".into());
    }
    validate_profile_viewport_spec(&spec.viewport, "profile_1d.viewport")
}

fn validate_spatial_spec(spec: &Spatial3dRecipeSpec) -> Result<(), String> {
    let mut axes = vec![Some(spec.x_axis), spec.y_axis, spec.z_axis];
    axes.push(spec.hidden_axis);
    let present = axes.into_iter().flatten().collect::<Vec<_>>();
    for (index, axis) in present.iter().enumerate() {
        if present[index + 1..].contains(axis) {
            return Err(format!(
                "spatial_3d axes must be distinct; dimension {axis} is listed more than once"
            ));
        }
    }
    if spec.crop_start.len() != spec.crop_end.len()
        && !(spec.crop_start.is_empty() || spec.crop_end.is_empty())
    {
        return Err("spatial_3d.crop_start and crop_end must have the same length".into());
    }
    if !(1..=100).contains(&spec.fixed_resolution) {
        return Err("spatial_3d.fixed_resolution must be between 1 % and 100 %".into());
    }
    if !spec.opacity.is_finite() || !(0.0..=1.0).contains(&spec.opacity) {
        return Err("spatial_3d.opacity must be between 0 and 1".into());
    }
    if ![
        spec.yaw,
        spec.pitch,
        spec.roll,
        spec.zoom,
        spec.pan[0],
        spec.pan[1],
    ]
    .into_iter()
    .all(f64::is_finite)
    {
        return Err("spatial_3d camera values must be finite".into());
    }
    if !(0.35..=128.0).contains(&spec.zoom) {
        return Err("spatial_3d.zoom must be between 0.35 and 128".into());
    }
    if spec.pinned < -1 {
        return Err("spatial_3d.pinned must be -1 or a nonnegative index".into());
    }
    validate_range_spec(&spec.range, "spatial_3d")
}

fn validate_geo_common(
    time: i64,
    pinned: i64,
    fixed_resolution: usize,
    opacity: f64,
    label: &str,
) -> Result<(), String> {
    if time < -1 {
        return Err(format!("{label}.time must be -1 or a nonnegative index"));
    }
    if pinned < -1 {
        return Err(format!("{label}.pinned must be -1 or a nonnegative index"));
    }
    if !(1..=100).contains(&fixed_resolution) {
        return Err(format!(
            "{label}.fixed_resolution must be between 1 % and 100 %"
        ));
    }
    if !opacity.is_finite() || !(0.0..=1.0).contains(&opacity) {
        return Err(format!("{label}.opacity must be between 0 and 1"));
    }
    Ok(())
}

fn validate_world_map_spec(spec: &WorldMapRecipeSpec) -> Result<(), String> {
    validate_geo_common(
        spec.time,
        spec.pinned,
        spec.fixed_resolution,
        spec.opacity,
        "world_map",
    )?;
    if ![spec.center_longitude, spec.center_latitude, spec.zoom]
        .into_iter()
        .all(f64::is_finite)
    {
        return Err("world_map view values must be finite".into());
    }
    if !(-180.0..=180.0).contains(&spec.center_longitude) {
        return Err("world_map.center_longitude must be between -180 and 180 degrees".into());
    }
    if !(-90.0..=90.0).contains(&spec.center_latitude) {
        return Err("world_map.center_latitude must be between -90 and 90 degrees".into());
    }
    if spec.zoom < 1.0 {
        return Err("world_map.zoom must be at least 1.0".into());
    }
    validate_range_spec(&spec.range, "world_map")
}

fn validate_globe_spec(spec: &GlobeRecipeSpec) -> Result<(), String> {
    validate_geo_common(
        spec.time,
        spec.pinned,
        spec.fixed_resolution,
        spec.opacity,
        "globe",
    )?;
    if ![spec.yaw, spec.pitch, spec.zoom]
        .into_iter()
        .all(f64::is_finite)
    {
        return Err("globe camera values must be finite".into());
    }
    if spec.zoom <= 0.0 {
        return Err("globe.zoom must be positive".into());
    }
    validate_range_spec(&spec.range, "globe")
}

fn escape_dipl_string(value: &str) -> Result<String, String> {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for character in value.chars() {
        match character {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            character if character.is_control() => {
                return Err("Recipe text contains an unsupported control character".into())
            }
            character => out.push(character),
        }
    }
    out.push('"');
    Ok(out)
}

fn format_float(value: f64) -> Result<String, String> {
    if !value.is_finite() {
        return Err("Recipe values must be finite".into());
    }
    Ok(format!("{value:?}"))
}

fn format_usize_array(values: &[usize]) -> String {
    let values = values
        .iter()
        .map(usize::to_string)
        .collect::<Vec<_>>()
        .join(", ");
    format!("[{values}]")
}

fn format_f64_array(values: &[f64]) -> Result<String, String> {
    let values = values
        .iter()
        .map(|value| format_float(*value))
        .collect::<Result<Vec<_>, _>>()?
        .join(", ");
    Ok(format!("[{values}]"))
}

fn format_string_array(values: &[String]) -> Result<String, String> {
    let values = values
        .iter()
        .map(|value| escape_dipl_string(value))
        .collect::<Result<Vec<_>, _>>()?
        .join(", ");
    Ok(format!("[{values}]"))
}

fn write_range(
    out: &mut String,
    indent: &str,
    name: &str,
    range: &FigureRangeSpec,
) -> Result<(), String> {
    out.push_str(&format!("{indent}{name}\n"));
    out.push_str(&format!(
        "{indent}  range_mode = {:?}\n",
        range.range_mode.key()
    ));
    out.push_str(&format!(
        "{indent}  range_source = {:?}\n",
        range.range_source.key()
    ));
    out.push_str(&format!(
        "{indent}  range_min = {}\n",
        format_float(range.range_min)?
    ));
    out.push_str(&format!(
        "{indent}  range_max = {}\n",
        format_float(range.range_max)?
    ));
    out.push_str(&format!(
        "{indent}  quartile_range = {:?}\n",
        range.quartile_range.key()
    ));
    out.push_str(&format!("{indent}  logarithmic = {}\n", range.logarithmic));
    Ok(())
}

fn write_visibility(out: &mut String, indent: &str, name: &str, visibility: &FigureVisibilitySpec) {
    out.push_str(&format!("{indent}{name}\n"));
    out.push_str(&format!("{indent}  positive = {}\n", visibility.positive));
    out.push_str(&format!("{indent}  zero = {}\n", visibility.zero));
    out.push_str(&format!("{indent}  negative = {}\n", visibility.negative));
    out.push_str(&format!("{indent}  nan = {}\n", visibility.nan));
    out.push_str(&format!(
        "{indent}  positive_inf = {}\n",
        visibility.positive_inf
    ));
    out.push_str(&format!(
        "{indent}  negative_inf = {}\n",
        visibility.negative_inf
    ));
    out.push_str(&format!("{indent}  fill = {}\n", visibility.fill));
}

fn write_viewport(
    out: &mut String,
    indent: &str,
    name: &str,
    viewport: &FigureViewportSpec,
) -> Result<(), String> {
    out.push_str(&format!("{indent}{name}\n"));
    out.push_str(&format!(
        "{indent}  limits = {}\n",
        format_f64_array(&viewport.limits)?
    ));
    out.push_str(&format!("{indent}  x_inverted = {}\n", viewport.x_inverted));
    out.push_str(&format!("{indent}  y_inverted = {}\n", viewport.y_inverted));
    Ok(())
}

fn write_profile_viewport(
    out: &mut String,
    indent: &str,
    name: &str,
    viewport: &ProfileViewportSpec,
) -> Result<(), String> {
    out.push_str(&format!("{indent}{name}\n"));
    out.push_str(&format!(
        "{indent}  x_min = {}\n",
        format_float(viewport.x[0])?
    ));
    out.push_str(&format!(
        "{indent}  x_max = {}\n",
        format_float(viewport.x[1])?
    ));
    out.push_str(&format!(
        "{indent}  y_min = {}\n",
        format_float(viewport.y[0])?
    ));
    out.push_str(&format!(
        "{indent}  y_max = {}\n",
        format_float(viewport.y[1])?
    ));
    out.push_str(&format!("{indent}  x_inverted = {}\n", viewport.x_inverted));
    out.push_str(&format!(
        "{indent}  invert_value_axis = {}\n",
        viewport.invert_value_axis
    ));
    Ok(())
}

impl FigureRecipe {
    pub(crate) fn to_dipl(&self) -> Result<String, String> {
        self.validate()?;
        let mut out = String::new();
        out.push_str(&format!("format = {:?}\n", self.format));
        out.push_str(&format!("version = {}\n", self.version));
        out.push_str(&format!("kind = {:?}\n", self.kind.key()));
        out.push_str(&format!(
            "application_version = {}\n",
            escape_dipl_string(&self.application_version)?
        ));
        out.push_str(&format!("output = {}\n", escape_dipl_string(&self.output)?));
        for (id, input) in &self.inputs {
            out.push_str(&format!("inputs[{id}]\n"));
            out.push_str(&format!("  path = {}\n", escape_dipl_string(&input.path)?));
            out.push_str(&format!(
                "  dataset = {}\n",
                escape_dipl_string(&input.dataset)?
            ));
        }
        out.push_str("canvas\n");
        out.push_str(&format!("  width = {} px\n", self.canvas.width));
        out.push_str(&format!("  height = {} px\n", self.canvas.height));
        out.push_str(&format!("  pixel_ratio = {}\n", self.canvas.pixel_ratio));

        out.push_str("appearance\n");
        out.push_str("  gui\n");
        out.push_str(&format!("    base = {:?}\n", self.appearance.gui.base));
        out.push_str(&format!(
            "    rounding = {} px\n",
            format_float(f64::from(self.appearance.gui.rounding))?
        ));
        for (name, color) in [
            ("background", &self.appearance.gui.background),
            ("panel", &self.appearance.gui.panel),
            ("border", &self.appearance.gui.border),
            ("table_row_alt", &self.appearance.gui.table_row_alt),
            ("muted", &self.appearance.gui.muted),
            ("text", &self.appearance.gui.text),
            ("accent", &self.appearance.gui.accent),
            ("view_hover", &self.appearance.gui.view_hover),
            ("view_selected", &self.appearance.gui.view_selected),
        ] {
            out.push_str(&format!("    {name} = {}\n", escape_dipl_string(color)?));
        }
        out.push_str("  data\n");
        out.push_str(&format!(
            "    colormap = {:?}\n",
            self.appearance.data.colormap
        ));
        out.push_str(&format!(
            "    min_special_chroma = {}\n",
            format_float(f64::from(self.appearance.data.min_special_chroma))?
        ));
        for (name, color) in [
            ("nan", &self.appearance.data.nan),
            ("positive_inf", &self.appearance.data.positive_inf),
            ("negative_inf", &self.appearance.data.negative_inf),
            ("fill", &self.appearance.data.fill),
        ] {
            out.push_str(&format!("    {name} = {}\n", escape_dipl_string(color)?));
        }
        for (index, color) in self.appearance.data.series.iter().enumerate() {
            out.push_str(&format!(
                "    series_{} = {}\n",
                index + 1,
                escape_dipl_string(color)?
            ));
        }
        out.push_str("  labels\n");
        out.push_str(&format!(
            "    show_value_units = {}\n",
            self.appearance.labels.show_value_units
        ));
        out.push_str(&format!(
            "    show_axis_units = {}\n",
            self.appearance.labels.show_axis_units
        ));
        out.push_str(&format!(
            "    show_long_name = {}\n",
            self.appearance.labels.show_long_name
        ));
        out.push_str(&format!(
            "    display_decimals = {}\n",
            self.appearance.labels.display_decimals
        ));

        out.push_str("composition\n");
        out.push_str(&format!(
            "  title = {}\n",
            escape_dipl_string(&self.composition.title)?
        ));
        out.push_str(&format!(
            "  caption = {}\n",
            format_string_array(&self.composition.caption)?
        ));
        out.push_str(&format!(
            "  include_title = {}\n",
            self.composition.include_title
        ));
        out.push_str(&format!(
            "  white_background = {}\n",
            self.composition.white_background
        ));

        match self.kind {
            FigureRecipeKind::Scalar2d => {
                let spec = &self.scalar_2d;
                out.push_str("scalar_2d\n");
                out.push_str(&format!("  row_axis = {}\n", spec.row_axis));
                out.push_str(&format!("  column_axis = {}\n", spec.column_axis));
                out.push_str(&format!(
                    "  pinned = {}\n",
                    format_usize_array(&spec.pinned)
                ));
                out.push_str(&format!("  encoding = {:?}\n", spec.encoding.key()));
                out.push_str(&format!("  grid = {}\n", format_usize_array(&spec.grid)));
                out.push_str(&format!("  range_scan = {:?}\n", spec.range_scan.key()));
                write_viewport(&mut out, "  ", "viewport", &spec.viewport)?;
                write_range(&mut out, "  ", "range", &spec.range)?;
                write_visibility(&mut out, "  ", "visibility", &spec.visibility);
            }
            FigureRecipeKind::Rgb => {
                let spec = &self.rgb;
                out.push_str("rgb\n");
                out.push_str(&format!(
                    "  bounds = {}\n",
                    format_usize_array(&spec.bounds)
                ));
                out.push_str(&format!("  grid = {}\n", format_usize_array(&spec.grid)));
                out.push_str(&format!(
                    "  stretch = {:?}\n",
                    RgbStretchPreference::key(spec.stretch)
                ));
                out.push_str(&format!(
                    "  lower_percentile = {} %\n",
                    format_float(spec.lower_percentile)?
                ));
                out.push_str(&format!(
                    "  upper_percentile = {} %\n",
                    format_float(spec.upper_percentile)?
                ));
                out.push_str(&format!(
                    "  fixed_lower = {}\n",
                    format_float(spec.fixed_lower)?
                ));
                out.push_str(&format!(
                    "  fixed_upper = {}\n",
                    format_float(spec.fixed_upper)?
                ));
                out.push_str(&format!(
                    "  transfer = {:?}\n",
                    RgbTransfer::key(spec.transfer)
                ));
                out.push_str(&format!("  gamma = {}\n", format_float(spec.gamma)?));
                out.push_str(&format!(
                    "  stretch_sample_budget = {}\n",
                    spec.stretch_sample_budget
                ));
                out.push_str(&format!("  show_missing = {}\n", spec.show_missing));
                write_viewport(&mut out, "  ", "viewport", &spec.viewport)?;
            }
            FigureRecipeKind::ValueComparison => {
                let spec = &self.value_comparison;
                out.push_str("value_comparison\n");
                out.push_str(&format!(
                    "  operation = {:?}\n",
                    match spec.operation {
                        ValueComparisonOperation::Difference => "difference",
                        ValueComparisonOperation::Ratio => "ratio",
                    }
                ));
                out.push_str(&format!("  row_axis = {}\n", spec.row_axis));
                out.push_str(&format!("  column_axis = {}\n", spec.column_axis));
                out.push_str(&format!(
                    "  pinned = {}\n",
                    format_usize_array(&spec.pinned)
                ));
                out.push_str(&format!("  encoding = {:?}\n", spec.encoding.key()));
                out.push_str(&format!("  grid = {}\n", format_usize_array(&spec.grid)));
                write_viewport(&mut out, "  ", "viewport", &spec.viewport)?;
                write_range(&mut out, "  ", "range", &spec.range)?;
                write_visibility(&mut out, "  ", "visibility", &spec.visibility);
            }
            FigureRecipeKind::Profile1d => {
                let spec = &self.profile_1d;
                out.push_str("profile_1d\n");
                out.push_str(&format!("  x_axis = {}\n", spec.x_axis));
                out.push_str(&format!(
                    "  y_axis = {}\n",
                    spec.y_axis.map_or(-1, |axis| axis as i64)
                ));
                out.push_str(&format!(
                    "  pinned = {}\n",
                    format_usize_array(&spec.pinned)
                ));
                out.push_str(&format!(
                    "  y_indexes = {}\n",
                    escape_dipl_string(&spec.y_indexes)?
                ));
                out.push_str(&format!("  encoding = {:?}\n", spec.encoding.key()));
                out.push_str(&format!(
                    "  resolution_mode = {:?}\n",
                    resolution_mode_key(spec.resolution_mode)
                ));
                out.push_str(&format!(
                    "  fixed_resolution = {} %\n",
                    spec.fixed_resolution
                ));
                out.push_str(&format!("  logarithmic = {}\n", spec.logarithmic));
                write_profile_viewport(&mut out, "  ", "viewport", &spec.viewport)?;
            }
            FigureRecipeKind::Spatial3d => {
                let spec = &self.spatial_3d;
                out.push_str("spatial_3d\n");
                out.push_str(&format!("  x_axis = {}\n", spec.x_axis));
                out.push_str(&format!(
                    "  y_axis = {}\n",
                    spec.y_axis.map_or(-1, |axis| axis as i64)
                ));
                out.push_str(&format!(
                    "  z_axis = {}\n",
                    spec.z_axis.map_or(-1, |axis| axis as i64)
                ));
                out.push_str(&format!(
                    "  hidden_axis = {}\n",
                    spec.hidden_axis.map_or(-1, |axis| axis as i64)
                ));
                out.push_str(&format!("  pinned = {}\n", spec.pinned));
                out.push_str(&format!(
                    "  crop_start = {}\n",
                    format_usize_array(&spec.crop_start)
                ));
                out.push_str(&format!(
                    "  crop_end = {}\n",
                    format_usize_array(&spec.crop_end)
                ));
                out.push_str(&format!("  encoding = {:?}\n", spec.encoding.key()));
                out.push_str(&format!(
                    "  resolution_mode = {:?}\n",
                    resolution_mode_key(spec.resolution_mode)
                ));
                out.push_str(&format!(
                    "  fixed_resolution = {} %\n",
                    spec.fixed_resolution
                ));
                out.push_str(&format!("  opacity = {}\n", format_float(spec.opacity)?));
                out.push_str(&format!(
                    "  projection = {:?}\n",
                    projection_key(spec.projection)
                ));
                out.push_str(&format!("  yaw = {} deg\n", format_float(spec.yaw)?));
                out.push_str(&format!("  pitch = {} deg\n", format_float(spec.pitch)?));
                out.push_str(&format!("  roll = {} deg\n", format_float(spec.roll)?));
                out.push_str(&format!("  zoom = {}\n", format_float(spec.zoom)?));
                out.push_str(&format!("  pan_x = {}\n", format_float(spec.pan[0])?));
                out.push_str(&format!("  pan_y = {}\n", format_float(spec.pan[1])?));
                write_range(&mut out, "  ", "range", &spec.range)?;
                write_visibility(&mut out, "  ", "visibility", &spec.visibility);
            }
            FigureRecipeKind::WorldMap => {
                let spec = &self.world_map;
                out.push_str("world_map\n");
                out.push_str(&format!("  time = {}\n", spec.time));
                out.push_str(&format!("  pinned = {}\n", spec.pinned));
                out.push_str(&format!("  encoding = {:?}\n", spec.encoding.key()));
                out.push_str(&format!(
                    "  resolution_mode = {:?}\n",
                    resolution_mode_key(spec.resolution_mode)
                ));
                out.push_str(&format!(
                    "  fixed_resolution = {} %\n",
                    spec.fixed_resolution
                ));
                out.push_str(&format!("  pixel_style = {:?}\n", spec.pixel_style.key()));
                out.push_str(&format!(
                    "  scan_filter = {:?}\n",
                    scan_filter_key(spec.scan_filter)
                ));
                out.push_str(&format!("  opacity = {}\n", format_float(spec.opacity)?));
                out.push_str(&format!("  show_pics = {}\n", spec.show_pics));
                out.push_str(&format!("  grid_labels = {}\n", spec.grid_labels));
                out.push_str(&format!("  auto_fit = {}\n", spec.auto_fit));
                out.push_str(&format!(
                    "  center_longitude = {} deg\n",
                    format_float(spec.center_longitude)?
                ));
                out.push_str(&format!(
                    "  center_latitude = {} deg\n",
                    format_float(spec.center_latitude)?
                ));
                out.push_str(&format!("  zoom = {}\n", format_float(spec.zoom)?));
                write_range(&mut out, "  ", "range", &spec.range)?;
                write_visibility(&mut out, "  ", "visibility", &spec.visibility);
            }
            FigureRecipeKind::Globe => {
                let spec = &self.globe;
                out.push_str("globe\n");
                out.push_str(&format!("  time = {}\n", spec.time));
                out.push_str(&format!("  pinned = {}\n", spec.pinned));
                out.push_str(&format!("  encoding = {:?}\n", spec.encoding.key()));
                out.push_str(&format!(
                    "  resolution_mode = {:?}\n",
                    resolution_mode_key(spec.resolution_mode)
                ));
                out.push_str(&format!(
                    "  fixed_resolution = {} %\n",
                    spec.fixed_resolution
                ));
                out.push_str(&format!("  pixel_style = {:?}\n", spec.pixel_style.key()));
                out.push_str(&format!(
                    "  scan_filter = {:?}\n",
                    scan_filter_key(spec.scan_filter)
                ));
                out.push_str(&format!("  opacity = {}\n", format_float(spec.opacity)?));
                out.push_str(&format!("  show_pics = {}\n", spec.show_pics));
                out.push_str(&format!("  grid_labels = {}\n", spec.grid_labels));
                out.push_str(&format!("  auto_fit = {}\n", spec.auto_fit));
                out.push_str(&format!("  yaw = {} deg\n", format_float(spec.yaw)?));
                out.push_str(&format!("  pitch = {} deg\n", format_float(spec.pitch)?));
                out.push_str(&format!("  zoom = {}\n", format_float(spec.zoom)?));
                write_range(&mut out, "  ", "range", &spec.range)?;
                write_visibility(&mut out, "  ", "visibility", &spec.visibility);
            }
        }
        Ok(out)
    }
}

fn parse_hex_color(value: &str) -> Result<[f32; 4], String> {
    if value.len() != 7 || !value.starts_with('#') {
        return Err(format!("Invalid RGB hex color: {value}"));
    }
    let rgb = u32::from_str_radix(&value[1..], 16)
        .map_err(|_| format!("Invalid RGB hex color: {value}"))?;
    Ok([
        ((rgb >> 16) & 0xff) as f32 / 255.0,
        ((rgb >> 8) & 0xff) as f32 / 255.0,
        (rgb & 0xff) as f32 / 255.0,
        1.0,
    ])
}

fn color_to_hex(color: [f32; 4]) -> String {
    let channel = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!(
        "#{:02X}{:02X}{:02X}",
        channel(color[0]),
        channel(color[1]),
        channel(color[2])
    )
}

fn apply_recipe_appearance(
    settings: &mut Settings,
    appearance: &FigureAppearanceSpec,
) -> Result<(), String> {
    let base = match appearance.gui.base.as_str() {
        "dark" => Theme::Dark,
        "light" => Theme::Light,
        "classic" => Theme::Classic,
        other => return Err(format!("Unsupported recipe GUI base theme: {other}")),
    };
    let gui = &appearance.gui;
    let background = parse_hex_color(&gui.background)?;
    let panel = parse_hex_color(&gui.panel)?;
    let border = parse_hex_color(&gui.border)?;
    let table_row_alt = parse_hex_color(&gui.table_row_alt)?;
    let muted = parse_hex_color(&gui.muted)?;
    let text = parse_hex_color(&gui.text)?;
    let accent = parse_hex_color(&gui.accent)?;
    let view_hover = parse_hex_color(&gui.view_hover)?;
    let view_selected = parse_hex_color(&gui.view_selected)?;
    let profile = &mut settings.profiles[settings.active_profile];
    profile.base = base;
    profile.rounding = gui.rounding;
    profile.palette.background = background;
    profile.palette.panel = panel;
    profile.palette.border = border;
    profile.palette.table_row_alt = table_row_alt;
    profile.palette.muted = muted;
    profile.palette.text = text;
    profile.palette.accent = accent;
    profile.palette.view_hover = view_hover;
    profile.palette.view_selected = view_selected;
    settings.palette.background = background;
    settings.palette.panel = panel;
    settings.palette.border = border;
    settings.palette.table_row_alt = table_row_alt;
    settings.palette.muted = muted;
    settings.palette.text = text;
    settings.palette.accent = accent;
    settings.palette.view_hover = view_hover;
    settings.palette.view_selected = view_selected;

    let data = &appearance.data;
    let colormap = canonical_recipe_colormap(&data.colormap)?;
    let active = settings.active_data_colors;
    settings.data_color_profiles[active].colormap = colormap;
    settings.data_color_profiles[active].min_special_chroma = data.min_special_chroma;
    settings.data_color_profiles[active].nan = parse_hex_color(&data.nan)?;
    settings.data_color_profiles[active].positive_inf = parse_hex_color(&data.positive_inf)?;
    settings.data_color_profiles[active].negative_inf = parse_hex_color(&data.negative_inf)?;
    settings.data_color_profiles[active].fill = parse_hex_color(&data.fill)?;
    for (index, color) in data.series.iter().enumerate() {
        settings.data_color_profiles[active].series[index] = parse_hex_color(color)?;
    }
    let profile = settings.data_color_profiles[active].clone();
    validate_data_color_profile(&profile)?;
    apply_data_colors(&mut settings.palette, &profile);

    settings.display_decimals = appearance.labels.display_decimals;
    settings.show_value_units = appearance.labels.show_value_units;
    settings.show_axis_units = appearance.labels.show_axis_units;
    settings.show_long_name = appearance.labels.show_long_name;
    Ok(())
}

pub(crate) fn resolve_recipe_input_path(recipe_dir: &Path, value: &str) -> Result<PathBuf, String> {
    if value.trim().is_empty() {
        return Err("Recipe input path is empty".into());
    }
    let path = Path::new(value);
    let joined = if path.is_absolute() {
        path.to_path_buf()
    } else {
        recipe_dir.join(path)
    };
    Ok(canonical_path(&joined))
}

fn open_recipe_file(path: &Path, dataset: &str, settings: &Settings) -> Result<File, String> {
    if !path.is_file() {
        return Err(format!("Input file does not exist: {}", display_path(path)));
    }
    let mut file = File::open_with_options(
        path,
        OpenOptions {
            spectral: settings.rgb.options(),
            max_depth: settings.tree_max_depth,
            max_objects: settings.tree_max_objects,
        },
    )
    .map_err(|error| format!("Could not open {}: {error}", display_path(path)))?;
    if let Some(recipe) = h5jive_data::DerivedRecipe::from_path(dataset) {
        file.add_derived_view(recipe).map_err(|error| {
            format!(
                "Could not restore derived dataset {dataset} from {}: {error}",
                display_path(path)
            )
        })?;
    }
    Ok(file)
}

fn dataset_shape(file: &File, path: &str) -> Result<Vec<usize>, String> {
    let info = file
        .dataset_info(path)
        .map_err(|error| format!("Dataset {path} is unavailable: {error}"))?;
    if !info.numeric {
        return Err(format!("Dataset {path} is not numeric"));
    }
    if info.shape.is_empty() || info.shape.iter().any(|&length| length == 0) {
        return Err(format!("Dataset {path} does not contain nonempty data"));
    }
    Ok(info.shape)
}

fn build_table_slice(
    shape: &[usize],
    row_axis: usize,
    column_axis: usize,
    pinned: &[usize],
    default: PinnedDefault,
    label: &str,
) -> Result<TableSlice, String> {
    if shape.len() < 2 {
        return Err(format!(
            "{label} requires a dataset with at least two dimensions"
        ));
    }
    if row_axis >= shape.len() || column_axis >= shape.len() {
        return Err(format!(
            "{label} axis {row_axis}/{column_axis} is outside the dataset rank {}",
            shape.len()
        ));
    }
    if row_axis == column_axis {
        return Err(format!("{label} row_axis and column_axis must differ"));
    }
    let pinned = if pinned.is_empty() {
        TableSlice::new(shape, default).pinned
    } else {
        if pinned.len() != shape.len() {
            return Err(format!(
                "{label}.pinned requires one index for each of the {} dataset dimensions",
                shape.len()
            ));
        }
        for (axis, (&index, &length)) in pinned.iter().zip(shape).enumerate() {
            if index >= length {
                return Err(format!(
                    "{label}.pinned[{axis}] = {index} is outside dimension length {length}"
                ));
            }
        }
        pinned.to_vec()
    };
    Ok(TableSlice {
        row_axis: Some(row_axis),
        column_axis,
        pinned,
    })
}

fn build_profile_slice(
    shape: &[usize],
    spec: &Profile1dRecipeSpec,
    default: PinnedDefault,
    label: &str,
) -> Result<ProfileSlice, String> {
    if shape.len() > 4 {
        return Err(format!(
            "{label} supports datasets with at most four dimensions; found rank {}",
            shape.len()
        ));
    }
    if spec.x_axis >= shape.len() {
        return Err(format!(
            "{label}.x_axis {} is outside the dataset rank {}",
            spec.x_axis,
            shape.len()
        ));
    }
    if let Some(axis) = spec.y_axis {
        if axis >= shape.len() {
            return Err(format!(
                "{label}.y_axis {axis} is outside the dataset rank {}",
                shape.len()
            ));
        }
        if axis == spec.x_axis {
            return Err(format!("{label}.x_axis and y_axis must differ"));
        }
        parse_profile_indexes(&spec.y_indexes, shape[axis])
            .map_err(|error| format!("{label}.y_indexes: {error}"))?;
    }
    let pinned = if spec.pinned.is_empty() {
        pinned_indices(shape, default)
    } else {
        if spec.pinned.len() != shape.len() {
            return Err(format!(
                "{label}.pinned requires one index for each of the {} dataset dimensions",
                shape.len()
            ));
        }
        for (axis, (&index, &length)) in spec.pinned.iter().zip(shape).enumerate() {
            if index >= length {
                return Err(format!(
                    "{label}.pinned[{axis}] = {index} is outside dimension length {length}"
                ));
            }
        }
        spec.pinned.clone()
    };
    Ok(ProfileSlice {
        x_axis: spec.x_axis,
        y_axis: spec.y_axis,
        pinned,
        y_indexes: spec.y_indexes.clone(),
    })
}

fn build_spatial_slice(
    shape: &[usize],
    spec: &Spatial3dRecipeSpec,
    default: PinnedDefault,
    label: &str,
) -> Result<VolumeSlice, String> {
    if shape.is_empty() || shape.len() > 4 {
        return Err(format!(
            "{label} supports datasets with one to four dimensions; found rank {}",
            shape.len()
        ));
    }
    if spec.x_axis >= shape.len() {
        return Err(format!(
            "{label}.x_axis {} is outside the dataset rank {}",
            spec.x_axis,
            shape.len()
        ));
    }
    for (name, axis) in [
        ("y_axis", spec.y_axis),
        ("z_axis", spec.z_axis),
        ("hidden_axis", spec.hidden_axis),
    ] {
        if let Some(axis) = axis {
            if axis >= shape.len() {
                return Err(format!(
                    "{label}.{name} {axis} is outside the dataset rank {}",
                    shape.len()
                ));
            }
        }
    }
    let mut axes = [Some(spec.x_axis), spec.y_axis, spec.z_axis];
    let mut used = axes.iter().flatten().copied().collect::<Vec<_>>();
    for slot in 0..3 {
        if axes[slot].is_some() {
            continue;
        }
        let axis =
            (0..shape.len()).find(|axis| Some(*axis) != spec.hidden_axis && !used.contains(axis));
        axes[slot] = axis;
        if let Some(axis) = axis {
            used.push(axis);
        }
    }
    let expected_visible = shape.len() - usize::from(spec.hidden_axis.is_some());
    let visible = axes.iter().flatten().count();
    if visible != expected_visible {
        return Err(format!(
            "{label} needs {expected_visible} visible dimensions but only three volume axes are available; set hidden_axis to pin one dimension"
        ));
    }
    for (name, values) in [
        ("crop_start", &spec.crop_start),
        ("crop_end", &spec.crop_end),
    ] {
        if !values.is_empty() && values.len() != shape.len() {
            return Err(format!(
                "{label}.{name} requires one index for each of the {} dataset dimensions",
                shape.len()
            ));
        }
    }
    let mut ranges = Vec::with_capacity(shape.len());
    for (axis, &length) in shape.iter().enumerate() {
        let first = spec.crop_start.get(axis).copied().unwrap_or(0);
        let last = spec
            .crop_end
            .get(axis)
            .copied()
            .unwrap_or(length.saturating_sub(1));
        if first >= length || last >= length || first > last {
            return Err(format!(
                "{label} crop for dimension {axis} must satisfy 0 <= start <= end < {length}"
            ));
        }
        ranges.push([first, last]);
    }
    let pinned = if let Some(hidden) = spec.hidden_axis {
        let index = if spec.pinned < 0 {
            default.index(shape[hidden])
        } else {
            usize::try_from(spec.pinned)
                .map_err(|_| format!("{label}.pinned must be -1 or a nonnegative index"))?
        };
        if index >= shape[hidden] {
            return Err(format!(
                "{label}.pinned = {index} is outside hidden dimension length {}",
                shape[hidden]
            ));
        }
        index
    } else {
        0
    };
    Ok(VolumeSlice {
        axes,
        hidden: spec.hidden_axis,
        pinned,
        ranges,
    })
}

fn build_visibility(spec: &FigureVisibilitySpec, encoding: ValueEncoding) -> ValueVisibility {
    ValueVisibility {
        encoding,
        positive: spec.positive,
        zero: spec.zero,
        negative: spec.negative,
        nan: spec.nan,
        positive_inf: spec.positive_inf,
        negative_inf: spec.negative_inf,
        fill: spec.fill,
    }
}

fn build_color_mode(range: &FigureRangeSpec) -> Result<ColorRangeMode, String> {
    match range.range_mode {
        FigureRangeMode::Auto => Ok(ColorRangeMode::Auto),
        FigureRangeMode::Quartile => Ok(ColorRangeMode::Quartile),
        FigureRangeMode::Custom => {
            if !range.range_min.is_finite() || !range.range_max.is_finite() {
                return Err("Custom color limits must be finite".into());
            }
            if range.range_min >= range.range_max {
                return Err("Custom color limits require range_min < range_max".into());
            }
            if range.logarithmic && range.range_min <= 0.0 {
                return Err("Custom color limits must be positive for a logarithmic scale".into());
            }
            Ok(ColorRangeMode::Custom {
                min: range.range_min,
                max: range.range_max,
            })
        }
    }
}

fn build_viewport(
    viewport: &FigureViewportSpec,
    rows: usize,
    columns: usize,
    label: &str,
) -> Result<FigureViewport, String> {
    let full = [0.0, columns as f64, 0.0, rows as f64];
    let limits = if viewport.limits.is_empty() {
        full
    } else {
        if viewport.limits.len() != 4 {
            return Err(format!("{label}.limits must contain four numbers"));
        }
        let [x0, x1, y0, y1] = [
            viewport.limits[0],
            viewport.limits[1],
            viewport.limits[2],
            viewport.limits[3],
        ];
        if !x0.is_finite() || !x1.is_finite() || !y0.is_finite() || !y1.is_finite() {
            return Err(format!("{label}.limits must be finite"));
        }
        if x0 < -1e-6 || x1 > columns as f64 + 1e-6 || y0 < -1e-6 || y1 > rows as f64 + 1e-6 {
            return Err(format!(
                "{label}.limits exceed the {columns} x {rows} source plane"
            ));
        }
        let limits = [
            x0.clamp(0.0, columns as f64),
            x1.clamp(0.0, columns as f64),
            y0.clamp(0.0, rows as f64),
            y1.clamp(0.0, rows as f64),
        ];
        if limits[0] >= limits[1] || limits[2] >= limits[3] {
            return Err(format!(
                "{label}.limits require xmin < xmax and ymin < ymax"
            ));
        }
        limits
    };
    Ok(FigureViewport {
        limits,
        x_inverted: viewport.x_inverted,
        y_inverted: viewport.y_inverted,
    })
}

fn validate_explicit_grid(
    grid: &[usize],
    rows: usize,
    columns: usize,
    max_cells: usize,
    label: &str,
) -> Result<[usize; 2], String> {
    if grid.len() != 2 || grid[0] == 0 || grid[1] == 0 {
        return Err(format!("{label} must contain two positive entries"));
    }
    if grid[0] > rows || grid[1] > columns {
        return Err(format!(
            "{label} [{}, {}] exceeds the available {rows} x {columns} plane",
            grid[0], grid[1]
        ));
    }
    let cells = grid[0]
        .checked_mul(grid[1])
        .ok_or_else(|| format!("{label} overflows the sampling budget"))?;
    if cells > max_cells {
        return Err(format!(
            "{label} requests {cells} samples, above the supported budget of {max_cells}"
        ));
    }
    Ok([grid[0], grid[1]])
}

fn recipe_plot_size(canvas: FigureCanvas) -> [f32; 2] {
    let logical = canvas.logical_size();
    [(logical[0] - 75.0).max(1.0), (logical[1] - 55.0).max(1.0)]
}

struct GeoRecipeSource {
    file: File,
    shape: Vec<usize>,
    geolocation: Geolocation,
    rgb: bool,
}

fn open_geo_recipe_source(
    recipe_dir: &Path,
    input: &FigureInput,
    settings: &Settings,
    label: &str,
) -> Result<GeoRecipeSource, String> {
    let file = open_recipe_file(
        &resolve_recipe_input_path(recipe_dir, &input.path)?,
        &input.dataset,
        settings,
    )?;
    let shape = dataset_shape(&file, &input.dataset)?;
    if !(2..=4).contains(&shape.len()) {
        return Err(format!(
            "{label} recipes require a dataset with two to four dimensions; {} has rank {}",
            input.dataset,
            shape.len()
        ));
    }
    let rgb = file.derived_semantics(&input.dataset) == Some(h5jive_data::DerivedSemantics::Rgb);
    let mut geolocation = file
        .geolocation_with_rules(&input.dataset, &settings.dataset_rules)
        .map_err(|error| format!("Could not read dataset geolocation: {error}"))?
        .ok_or_else(|| {
            format!("{label} requires a dataset with geographic latitude and longitude coordinates")
        })?;
    let mut shape = shape;
    if rgb {
        if shape.len() != 3 || shape[0] != 3 {
            return Err(format!(
                "{label} RGB composites require a [3, rows, columns] dataset"
            ));
        }
        shape.remove(0);
        if let Some(projected) = geolocation.projected.as_mut() {
            projected.x_axis = projected
                .x_axis
                .checked_sub(1)
                .ok_or_else(|| format!("{label} RGB projected x axis is invalid"))?;
            projected.y_axis = projected
                .y_axis
                .checked_sub(1)
                .ok_or_else(|| format!("{label} RGB projected y axis is invalid"))?;
        }
    }
    Ok(GeoRecipeSource {
        file,
        shape,
        geolocation,
        rgb,
    })
}

fn resolve_geo_time_and_pin(
    spec_time: i64,
    spec_pinned: i64,
    shape: &[usize],
    rgb: bool,
    default_pinned: PinnedDefault,
    label: &str,
) -> Result<(Option<usize>, usize), String> {
    if rgb {
        if spec_time != -1 {
            return Err(format!("{label}.time must be -1 for RGB composites"));
        }
        if spec_pinned != -1 {
            return Err(format!("{label}.pinned must be -1 for RGB composites"));
        }
        return Ok((None, 0));
    }
    let time = if spec_time < 0 {
        None
    } else {
        Some(usize::try_from(spec_time).map_err(|_| format!("{label}.time is out of range"))?)
    };
    if let Some(index) = time {
        if shape.len() < 3 {
            return Err(format!(
                "{label}.time requires a dataset with a leading slice dimension"
            ));
        }
        if index >= shape[0] {
            return Err(format!(
                "{label}.time = {index} is outside the leading dimension length {}",
                shape[0]
            ));
        }
    }
    let pinned = if shape.len() < 4 {
        if spec_pinned != -1 {
            return Err(format!(
                "{label}.pinned requires a dataset with a trailing spectral dimension (rank 4)"
            ));
        }
        0
    } else if spec_pinned == -1 {
        default_pinned.index(shape[3])
    } else {
        let index = usize::try_from(spec_pinned)
            .map_err(|_| format!("{label}.pinned must be -1 or a nonnegative index"))?;
        if index >= shape[3] {
            return Err(format!(
                "{label}.pinned = {index} is outside the trailing dimension length {}",
                shape[3]
            ));
        }
        index
    };
    Ok((time, pinned))
}

#[allow(clippy::too_many_arguments)]
fn build_geo_plan_common(
    recipe_dir: &Path,
    input: &FigureInput,
    settings: &mut Settings,
    label: &str,
    time_spec: i64,
    pinned_spec: i64,
    default_pinned: PinnedDefault,
    encoding_spec: FigureEncoding,
    resolution_mode: ResolutionMode,
    fixed_resolution: usize,
    pixel_style: FigurePixelStyle,
    scan_filter: ScanFilter,
    opacity: f64,
    show_pics: bool,
    grid_labels: bool,
    range: &FigureRangeSpec,
    visibility: &FigureVisibilitySpec,
    view: GeoFigureView,
    cancelled: &dyn Fn() -> bool,
) -> Result<(File, GeoFigureRequest), String> {
    let source = open_geo_recipe_source(recipe_dir, input, settings, label)?;
    let (time, pinned) = resolve_geo_time_and_pin(
        time_spec,
        pinned_spec,
        &source.shape,
        source.rgb,
        default_pinned,
        label,
    )?;
    let native_points = if source.rgb {
        source.shape[0].saturating_mul(source.shape[1])
    } else {
        geospatial_source_points(&source.shape, time)
    };
    let limit = ResolutionLimit::fixed(
        native_points as u128,
        settings.map_render_max_points.max(1),
        "points",
        "map render",
    );
    let max_points = match resolution_mode {
        ResolutionMode::Adaptive => geospatial_point_budget(
            settings.map_max_points,
            settings.map_zoom_detail_factor,
            1.0,
            native_points,
            limit.cap(),
        ),
        ResolutionMode::Fixed => {
            geospatial_fixed_point_budget(native_points, fixed_resolution, limit)
        }
    }
    .max(1);
    let encoding = if source.rgb {
        ValueEncoding::Physical
    } else {
        encoding_spec.value_encoding()
    };
    let quantiles = if !source.rgb && range.range_mode == FigureRangeMode::Quartile {
        if cancelled() {
            return Err("Figure recipe preparation cancelled".into());
        }
        let analysis = source
            .file
            .statistics_and_distribution_with_cancel(
                &input.dataset,
                settings.statistics_sample_values,
                settings.histogram_bins,
                encoding,
                cancelled,
            )
            .map_err(|error| format!("Could not compute quartiles: {error}"))?;
        QuantileRanges {
            quartiles: analysis
                .statistics
                .first_quartile
                .zip(analysis.statistics.third_quartile),
            percentiles: analysis
                .statistics
                .lower_2_percentile
                .zip(analysis.statistics.upper_98_percentile),
        }
    } else {
        QuantileRanges::default()
    };
    settings.heatmap_quartile_preference = match range.quartile_range {
        FigureQuartileRange::Q1Q3 => QuartileRangePreference::Quartiles,
        FigureQuartileRange::P2P98 => QuartileRangePreference::Percentiles2To98,
    };
    let color_mode = build_color_mode(range)?;
    let request = GeoFigureRequest {
        selection: Selection {
            file: 0,
            path: input.dataset.clone(),
        },
        shape: source.shape,
        geolocation: source.geolocation,
        rgb: source.rgb,
        time,
        pinned,
        pixel_style: pixel_style.live_index(),
        scan_filter,
        opacity: opacity as f32,
        show_pics,
        grid_labels,
        max_points,
        encoding,
        color_mode,
        quantiles,
        logarithmic: range.logarithmic,
        visibility: build_visibility(visibility, encoding),
        rgb_display: settings.rgb.rgb_display(),
        rgb_stretch_sample_budget: settings.rgb.stretch_sample_values,
        rgb_show_missing: settings.rgb.show_missing,
        rgb_fill: settings.data_colors().fill,
        view,
    };
    Ok((source.file, request))
}

impl FigureRecipe {
    pub(crate) fn build_plan(
        &self,
        recipe_dir: &Path,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<FigureRecipePlan, String> {
        self.validate()?;
        let mut settings = Settings::for_recipe()
            .map_err(|error| format!("Could not load runtime recipe settings: {error}"))?;
        apply_recipe_appearance(&mut settings, &self.appearance)?;
        let canvas = FigureCanvas::from_logical(
            self.canvas.width,
            self.canvas.height,
            self.canvas.pixel_ratio,
        )?;
        let plot_size = recipe_plot_size(canvas);

        let (files, request) = match self.kind {
            FigureRecipeKind::Scalar2d => {
                let input = self
                    .inputs
                    .get("main")
                    .ok_or("scalar_2d recipes require inputs[main]")?;
                let file_path = resolve_recipe_input_path(recipe_dir, &input.path)?;
                let file = open_recipe_file(&file_path, &input.dataset, &settings)?;
                let shape = dataset_shape(&file, &input.dataset)?;
                let spec = &self.scalar_2d;
                let slice = build_table_slice(
                    &shape,
                    spec.row_axis,
                    spec.column_axis,
                    &spec.pinned,
                    settings.pinned_default,
                    "scalar_2d",
                )?;
                let rows = slice.rows(&shape);
                let columns = slice.columns(&shape);
                let native_cells = rows.saturating_mul(columns);
                let adaptive_budget = settings
                    .heatmap_max_cells
                    .min(settings.slice_max_cells_limit);
                let grid = if spec.grid.is_empty() {
                    heatmap_sample_grid(
                        ResolutionMode::Adaptive,
                        rows,
                        columns,
                        plot_size,
                        settings.heatmap_cell_size,
                        adaptive_budget,
                    )
                } else {
                    validate_explicit_grid(
                        &spec.grid,
                        rows,
                        columns,
                        settings.slice_max_cells_limit,
                        "scalar_2d.grid",
                    )?
                };
                if grid[0] == 0 || grid[1] == 0 {
                    return Err("scalar_2d sampling grid is empty".into());
                }
                let large_plane = native_cells > adaptive_budget;
                let range_source = match spec.range_scan {
                    FigureRangeScan::Auto if large_plane => ScalarRangeSource::Overview,
                    FigureRangeScan::Auto | FigureRangeScan::FullPlane => {
                        ScalarRangeSource::FullPlane
                    }
                    FigureRangeScan::Overview => ScalarRangeSource::Overview,
                };
                let encoding = spec.encoding.value_encoding();
                let visibility = build_visibility(&spec.visibility, encoding);
                let quantiles = if spec.range.range_mode == FigureRangeMode::Quartile {
                    if cancelled() {
                        return Err("Figure recipe preparation cancelled".into());
                    }
                    let analysis = file
                        .statistics_and_distribution_with_cancel(
                            &input.dataset,
                            settings.statistics_sample_values,
                            settings.histogram_bins,
                            encoding,
                            cancelled,
                        )
                        .map_err(|error| format!("Could not compute quartiles: {error}"))?;
                    QuantileRanges {
                        quartiles: analysis
                            .statistics
                            .first_quartile
                            .zip(analysis.statistics.third_quartile),
                        percentiles: analysis
                            .statistics
                            .lower_2_percentile
                            .zip(analysis.statistics.upper_98_percentile),
                    }
                } else {
                    QuantileRanges::default()
                };
                settings.heatmap_quartile_preference = match spec.range.quartile_range {
                    FigureQuartileRange::Q1Q3 => QuartileRangePreference::Quartiles,
                    FigureQuartileRange::P2P98 => QuartileRangePreference::Percentiles2To98,
                };
                let request = FigureConsumerRequest::Scalar2d(Scalar2dFigureRequest {
                    slice: Slice2dRequest::new(
                        Selection {
                            file: 0,
                            path: input.dataset.clone(),
                        },
                        &shape,
                        &slice,
                        encoding,
                    ),
                    grid,
                    presentation: HeatmapFigurePresentation {
                        viewport: build_viewport(
                            &spec.viewport,
                            rows,
                            columns,
                            "scalar_2d.viewport",
                        )?,
                        color_mode: build_color_mode(&spec.range)?,
                        logarithmic: spec.range.logarithmic,
                        visibility,
                    },
                    range_source,
                    quantiles,
                });
                (vec![file], request)
            }
            FigureRecipeKind::Rgb => {
                let input = self
                    .inputs
                    .get("main")
                    .ok_or("rgb recipes require inputs[main]")?;
                let file_path = resolve_recipe_input_path(recipe_dir, &input.path)?;
                let file = open_recipe_file(&file_path, &input.dataset, &settings)?;
                let shape = dataset_shape(&file, &input.dataset)?;
                if shape.len() != 3 || shape[0] != 3 {
                    return Err(format!(
                        "rgb recipe requires a [3, rows, columns] dataset; {} has shape {:?}",
                        input.dataset, shape
                    ));
                }
                let rows = shape[1];
                let columns = shape[2];
                let spec = &self.rgb;
                let bounds = if spec.bounds.is_empty() {
                    [0, rows, 0, columns]
                } else {
                    let [r0, r1, c0, c1] = [
                        spec.bounds[0],
                        spec.bounds[1],
                        spec.bounds[2],
                        spec.bounds[3],
                    ];
                    if r0 >= r1 || c0 >= c1 || r1 > rows || c1 > columns {
                        return Err(format!(
                            "rgb.bounds [{r0}, {r1}, {c0}, {c1}] exceed the {rows} x {columns} plane"
                        ));
                    }
                    [r0, r1, c0, c1]
                };
                let visible_rows = bounds[1] - bounds[0];
                let visible_columns = bounds[3] - bounds[2];
                let adaptive_budget = settings
                    .heatmap_max_cells
                    .min(settings.slice_max_cells_limit);
                let grid = if spec.grid.is_empty() {
                    heatmap_sample_grid(
                        ResolutionMode::Adaptive,
                        visible_rows,
                        visible_columns,
                        plot_size,
                        settings.heatmap_cell_size,
                        adaptive_budget,
                    )
                    .map(|dimension| dimension.min(MAX_RGB_TEXTURE_DIMENSION))
                } else {
                    validate_explicit_grid(
                        &spec.grid,
                        visible_rows,
                        visible_columns,
                        settings.slice_max_cells_limit,
                        "rgb.grid",
                    )?
                };
                if grid[0] == 0 || grid[1] == 0 {
                    return Err("rgb sampling grid is empty".into());
                }
                if grid[0] > MAX_RGB_TEXTURE_DIMENSION || grid[1] > MAX_RGB_TEXTURE_DIMENSION {
                    return Err(format!(
                        "rgb.grid exceeds the compiled {MAX_RGB_TEXTURE_DIMENSION} px texture limit"
                    ));
                }
                if spec.stretch_sample_budget > settings.slice_max_cells_limit {
                    return Err(format!(
                        "rgb.stretch_sample_budget exceeds the compiled limit of {} samples",
                        settings.slice_max_cells_limit
                    ));
                }
                settings.rgb.show_missing = spec.show_missing;
                let request = FigureConsumerRequest::Rgb(RgbFigureRequest {
                    rgb: RgbRequest {
                        selection: Selection {
                            file: 0,
                            path: input.dataset.clone(),
                        },
                        version: DatasetVersion {
                            revision: 0,
                            encoding: ValueEncoding::Physical,
                        },
                        bounds,
                        grid,
                        max_cells: grid[0]
                            .checked_mul(grid[1])
                            .ok_or("RGB sampling grid overflows the sample budget")?,
                        display: RgbDisplayPreference {
                            stretch: spec.stretch,
                            lower_percentile: spec.lower_percentile,
                            upper_percentile: spec.upper_percentile,
                            fixed_lower: spec.fixed_lower,
                            fixed_upper: spec.fixed_upper,
                            transfer: spec.transfer,
                            gamma: spec.gamma,
                        },
                        stretch_sample_budget: spec.stretch_sample_budget,
                    },
                    viewport: build_viewport(&spec.viewport, rows, columns, "rgb.viewport")?,
                });
                (vec![file], request)
            }
            FigureRecipeKind::ValueComparison => {
                let left_input = self
                    .inputs
                    .get("left")
                    .ok_or("value_comparison recipes require inputs[left]")?;
                let right_input = self
                    .inputs
                    .get("right")
                    .ok_or("value_comparison recipes require inputs[right]")?;
                let left_file = open_recipe_file(
                    &resolve_recipe_input_path(recipe_dir, &left_input.path)?,
                    &left_input.dataset,
                    &settings,
                )?;
                let right_file = open_recipe_file(
                    &resolve_recipe_input_path(recipe_dir, &right_input.path)?,
                    &right_input.dataset,
                    &settings,
                )?;
                let left_shape = dataset_shape(&left_file, &left_input.dataset)?;
                let right_shape = dataset_shape(&right_file, &right_input.dataset)?;
                if left_shape != right_shape {
                    return Err(format!(
                        "value_comparison inputs must have the same numeric shape; left is {:?}, right is {:?}",
                        left_shape, right_shape
                    ));
                }
                let spec = &self.value_comparison;
                let slice = build_table_slice(
                    &left_shape,
                    spec.row_axis,
                    spec.column_axis,
                    &spec.pinned,
                    settings.pinned_default,
                    "value_comparison",
                )?;
                let rows = slice.rows(&left_shape);
                let columns = slice.columns(&left_shape);
                let grid = if spec.grid.is_empty() {
                    comparison_grid(&left_shape, &slice, settings.value_comparison_max_cells)
                } else {
                    validate_explicit_grid(
                        &spec.grid,
                        rows,
                        columns,
                        settings.value_comparison_max_cells,
                        "value_comparison.grid",
                    )?
                };
                if grid[0] == 0 || grid[1] == 0 {
                    return Err("value_comparison sampling grid is empty".into());
                }
                let encoding = spec.encoding.value_encoding();
                let visibility = build_visibility(&spec.visibility, encoding);
                settings.heatmap_quartile_preference = match spec.range.quartile_range {
                    FigureQuartileRange::Q1Q3 => QuartileRangePreference::Quartiles,
                    FigureQuartileRange::P2P98 => QuartileRangePreference::Percentiles2To98,
                };
                let request =
                    FigureConsumerRequest::ValueComparison(ValueComparisonFigureRequest {
                        comparison: ValueComparisonRequest {
                            left: DatasetChoice {
                                file: 0,
                                path: left_input.dataset.clone(),
                                shape: left_shape.clone(),
                            },
                            right: DatasetChoice {
                                file: 1,
                                path: right_input.dataset.clone(),
                                shape: right_shape,
                            },
                            slice,
                            operation: spec.operation,
                            grid,
                            encoding,
                        },
                        presentation: HeatmapFigurePresentation {
                            viewport: build_viewport(
                                &spec.viewport,
                                rows,
                                columns,
                                "value_comparison.viewport",
                            )?,
                            color_mode: build_color_mode(&spec.range)?,
                            logarithmic: spec.range.logarithmic,
                            visibility,
                        },
                    });
                (vec![left_file, right_file], request)
            }
            FigureRecipeKind::Profile1d => {
                let input = self
                    .inputs
                    .get("main")
                    .ok_or("profile_1d recipes require inputs[main]")?;
                let file = open_recipe_file(
                    &resolve_recipe_input_path(recipe_dir, &input.path)?,
                    &input.dataset,
                    &settings,
                )?;
                let shape = dataset_shape(&file, &input.dataset)?;
                let spec = &self.profile_1d;
                let slice =
                    build_profile_slice(&shape, spec, settings.pinned_default, "profile_1d")?;
                let x_len = shape[slice.x_axis];
                let resolution = ProfileResolution::for_view(
                    spec.resolution_mode,
                    x_len,
                    spec.fixed_resolution,
                    settings.profile_max_bins,
                    PROFILE_MAX_BINS_LIMIT,
                );
                let request = FigureConsumerRequest::Profile1d(Profile1dFigureRequest {
                    selection: Selection {
                        file: 0,
                        path: input.dataset.clone(),
                    },
                    shape,
                    slice,
                    encoding: spec.encoding.value_encoding(),
                    resolution,
                    viewport: ProfileViewport {
                        x: spec.viewport.x,
                        y: spec.viewport.y,
                    },
                    x_inverted: spec.viewport.x_inverted,
                    invert_value_axis: spec.viewport.invert_value_axis,
                    logarithmic: spec.logarithmic,
                });
                (vec![file], request)
            }
            FigureRecipeKind::Spatial3d => {
                let input = self
                    .inputs
                    .get("main")
                    .ok_or("spatial_3d recipes require inputs[main]")?;
                let file = open_recipe_file(
                    &resolve_recipe_input_path(recipe_dir, &input.path)?,
                    &input.dataset,
                    &settings,
                )?;
                if file.derived_semantics(&input.dataset)
                    == Some(h5jive_data::DerivedSemantics::Rgb)
                {
                    return Err(
                        "spatial_3d recipes support scalar volumes; RGB composites require an rgb recipe"
                            .into(),
                    );
                }
                let shape = dataset_shape(&file, &input.dataset)?;
                let spec = &self.spatial_3d;
                if spec.zoom > f64::from(settings.volume_max_zoom) {
                    return Err(format!(
                        "spatial_3d.zoom {} exceeds the runtime viewer.views.spatial_3d.max_zoom setting ({})",
                        spec.zoom, settings.volume_max_zoom
                    ));
                }
                let slice =
                    build_spatial_slice(&shape, spec, settings.pinned_default, "spatial_3d")?;
                let native_total = slice
                    .axes
                    .iter()
                    .flatten()
                    .try_fold(1u128, |total, &axis| {
                        let length = slice.ranges[axis][1] - slice.ranges[axis][0] + 1;
                        total.checked_mul(length as u128)
                    })
                    .ok_or("spatial_3d volume dimensions overflow")?;
                let resolution = volume_view_resolution(
                    spec.resolution_mode,
                    native_total,
                    spec.fixed_resolution,
                    settings.volume_preview_max_voxels,
                    settings.volume_preview_max_voxels_limit,
                );
                let encoding = spec.encoding.value_encoding();
                let quantiles = if spec.range.range_mode == FigureRangeMode::Quartile {
                    if cancelled() {
                        return Err("Figure recipe preparation cancelled".into());
                    }
                    let analysis = file
                        .statistics_and_distribution_with_cancel(
                            &input.dataset,
                            settings.statistics_sample_values,
                            settings.histogram_bins,
                            encoding,
                            cancelled,
                        )
                        .map_err(|error| format!("Could not compute quartiles: {error}"))?;
                    QuantileRanges {
                        quartiles: analysis
                            .statistics
                            .first_quartile
                            .zip(analysis.statistics.third_quartile),
                        percentiles: analysis
                            .statistics
                            .lower_2_percentile
                            .zip(analysis.statistics.upper_98_percentile),
                    }
                } else {
                    QuantileRanges::default()
                };
                settings.heatmap_quartile_preference = match spec.range.quartile_range {
                    FigureQuartileRange::Q1Q3 => QuartileRangePreference::Quartiles,
                    FigureQuartileRange::P2P98 => QuartileRangePreference::Percentiles2To98,
                };
                let rotation = VolumeRotation::from_euler(
                    spec.yaw.to_radians() as f32,
                    spec.pitch.to_radians() as f32,
                    spec.roll.to_radians() as f32,
                );
                let request = FigureConsumerRequest::Spatial3d(Spatial3dFigureRequest {
                    selection: Selection {
                        file: 0,
                        path: input.dataset.clone(),
                    },
                    shape,
                    slice,
                    encoding,
                    resolution,
                    opacity: spec.opacity as f32,
                    rotation,
                    axis_corner: volume_projection_axis_corner(spec.projection),
                    zoom: spec.zoom as f32,
                    pan: [spec.pan[0] as f32, spec.pan[1] as f32],
                    color_mode: build_color_mode(&spec.range)?,
                    quantiles,
                    logarithmic: spec.range.logarithmic,
                    visibility: build_visibility(&spec.visibility, encoding),
                });
                (vec![file], request)
            }
            FigureRecipeKind::WorldMap => {
                let input = self
                    .inputs
                    .get("main")
                    .ok_or("world_map recipes require inputs[main]")?;
                let spec = &self.world_map;
                if spec.zoom > f64::from(settings.map_max_zoom) {
                    return Err(format!(
                        "world_map.zoom {} exceeds the runtime viewer.views.world_map.max_zoom setting ({})",
                        spec.zoom, settings.map_max_zoom
                    ));
                }
                let view = GeoFigureView::Map {
                    auto_fit: spec.auto_fit,
                    center: [spec.center_longitude as f32, spec.center_latitude as f32],
                    zoom: spec.zoom as f32,
                    max_zoom: settings.map_max_zoom,
                };
                let pinned_default = settings.map_pinned_default;
                let (file, request) = build_geo_plan_common(
                    recipe_dir,
                    input,
                    &mut settings,
                    "world_map",
                    spec.time,
                    spec.pinned,
                    pinned_default,
                    spec.encoding,
                    spec.resolution_mode,
                    spec.fixed_resolution,
                    spec.pixel_style,
                    spec.scan_filter,
                    spec.opacity,
                    spec.show_pics,
                    spec.grid_labels,
                    &spec.range,
                    &spec.visibility,
                    view,
                    cancelled,
                )?;
                (vec![file], FigureConsumerRequest::WorldMap(request))
            }
            FigureRecipeKind::Globe => {
                let input = self
                    .inputs
                    .get("main")
                    .ok_or("globe recipes require inputs[main]")?;
                let spec = &self.globe;
                if spec.zoom < f64::from(settings.globe_zoom_min)
                    || spec.zoom > f64::from(settings.globe_zoom_max)
                {
                    return Err(format!(
                        "globe.zoom {} must be within the runtime viewer.views.globe range ({} to {})",
                        spec.zoom, settings.globe_zoom_min, settings.globe_zoom_max
                    ));
                }
                let view = GeoFigureView::Globe {
                    auto_fit: spec.auto_fit,
                    yaw: spec.yaw.to_radians() as f32,
                    pitch: spec.pitch.to_radians() as f32,
                    zoom: spec.zoom as f32,
                    zoom_min: settings.globe_zoom_min,
                    zoom_max: settings.globe_zoom_max,
                };
                let pinned_default = settings.globe_pinned_default;
                let (file, request) = build_geo_plan_common(
                    recipe_dir,
                    input,
                    &mut settings,
                    "globe",
                    spec.time,
                    spec.pinned,
                    pinned_default,
                    spec.encoding,
                    spec.resolution_mode,
                    spec.fixed_resolution,
                    spec.pixel_style,
                    spec.scan_filter,
                    spec.opacity,
                    spec.show_pics,
                    spec.grid_labels,
                    &spec.range,
                    &spec.visibility,
                    view,
                    cancelled,
                )?;
                (vec![file], FigureConsumerRequest::Globe(request))
            }
        };
        Ok(FigureRecipePlan {
            files,
            request,
            settings,
            canvas,
            composition: self.composition.clone(),
        })
    }
}

pub(crate) fn compose_rendered_figure(
    rendered: &RenderedFigure,
    canvas: FigureCanvas,
    composition: &FigureCompositionSpec,
) -> Result<image::RgbaImage, String> {
    let to_rect = |rect: Option<[f32; 4]>| {
        rect.map(|[x0, y0, x1, y1]| [x0, y0, (x1 - x0).max(1.0), (y1 - y0).max(1.0)])
    };
    let figure_rect =
        to_rect(rendered.geometry.plot).ok_or("The rendered figure did not produce a plot area")?;
    if !figure_rect.iter().all(|value| value.is_finite()) {
        return Err("The rendered figure plot geometry is not finite".into());
    }
    let legend_rect = to_rect(rendered.geometry.legend);
    if legend_rect.is_some_and(|rect| !rect.iter().all(|value| value.is_finite())) {
        return Err("The rendered figure legend geometry is not finite".into());
    }
    let request = FigureCompositionRequest {
        title: &composition.title,
        description: &composition.caption,
        white_background: composition.white_background,
        include_title: composition.include_title,
        figure_rect,
        legend_rect,
        display_size: canvas.logical_size(),
        panel_gap: PANEL_GAP,
    };
    compose_image(&request, &rendered.image)
}

fn publish_recipe_file(path: &Path, contents: &str) -> Result<(), String> {
    let staged = StagedOutput::new(path, "recipe", "dip")
        .map_err(|error| format!("Could not stage recipe {}: {error}", display_path(path)))?;
    let mut file = FileOptions::new()
        .write(true)
        .create_new(true)
        .open(staged.path())
        .map_err(|error| format!("Could not create recipe {}: {error}", display_path(path)))?;
    file.write_all(contents.as_bytes())
        .map_err(|error| format!("Could not write recipe {}: {error}", display_path(path)))?;
    file.sync_all()
        .map_err(|error| format!("Could not sync recipe {}: {error}", display_path(path)))?;
    drop(file);
    staged
        .publish_new(path)
        .map_err(|error| format!("Could not publish recipe {}: {error}", display_path(path)))
}

fn recipe_dialog_path_from_input(input: &str, directory: &Path) -> Result<PathBuf, String> {
    let input = input.trim();
    if input.is_empty() {
        return Err("Enter a filename for the figure recipe.".into());
    }
    let path = PathBuf::from(input);
    let path = if path.is_absolute() {
        path
    } else {
        directory.join(path)
    };
    let path = canonical_path(&path);
    let extension = path
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or("")
        .trim();
    if extension.is_empty() {
        Ok(path.with_extension("dip"))
    } else if extension.eq_ignore_ascii_case("dip") {
        Ok(path)
    } else {
        Err("Use a .dip filename for figure recipes.".into())
    }
}

fn exported_recipe_filename(stem: &str, kind: &str) -> String {
    format!("h5jive-{stem}-{kind}-recipe.dip")
}

fn recipe_output_name(path: &Path, format_extension: &str) -> String {
    let stem = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("figure-recipe");
    let extension = Path::new(stem)
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if matches!(extension.as_str(), "png" | "jpg" | "jpeg" | "pdf") {
        stem.to_owned()
    } else {
        format!("{stem}.{format_extension}")
    }
}

fn path_to_recipe_text(path: &Path) -> Result<String, String> {
    path.to_str()
        .map(|text| text.replace('\\', "/"))
        .ok_or_else(|| format!("Recipe path is not valid UTF-8: {}", display_path(path)))
}

fn portable_recipe_path(target: &Path, base: &Path) -> Result<String, String> {
    let target = canonical_path(target);
    let base = canonical_path(base);
    if let Some(relative) = relative_path_between(&target, &base) {
        if relative.as_os_str().is_empty() {
            return Ok(".".into());
        }
        return path_to_recipe_text(&relative);
    }
    path_to_recipe_text(&target)
}

fn relative_path_between(target: &Path, base: &Path) -> Option<PathBuf> {
    let target_components = target.components().collect::<Vec<_>>();
    let base_components = base.components().collect::<Vec<_>>();
    let mut common = 0;
    while common < target_components.len()
        && common < base_components.len()
        && target_components[common] == base_components[common]
    {
        common += 1;
    }
    if common == 0 {
        return None;
    }
    let mut relative = PathBuf::new();
    for component in &base_components[common..] {
        if matches!(component, Component::Normal(_)) {
            relative.push("..");
        } else {
            return None;
        }
    }
    for component in &target_components[common..] {
        relative.push(component.as_os_str());
    }
    Some(relative)
}

impl App {
    pub(super) fn figure_recipe_export_supported(&self) -> bool {
        if self.session.pending_export.is_some() || self.session.screenshot.is_some() {
            return false;
        }
        if self.workspace.workspace_mode == WorkspaceMode::PluginLab {
            return self.workspace.plugins.help_plugin_key(&self.settings)
                == Some("value_comparison");
        }
        let supported_view = match self.pane.view {
            ViewMode::Slice2d => true,
            ViewMode::Profiles1d | ViewMode::Spatial3d => !self.selected_rgb_composite(),
            ViewMode::WorldMap | ViewMode::Globe => true,
            _ => false,
        };
        self.workspace.workspace_mode == WorkspaceMode::DataInspector
            && self.workspace.dual_view.is_none()
            && supported_view
            && self.session.selection.is_some()
    }

    pub(super) fn figure_recipe_export_available(&self) -> bool {
        if !self.figure_recipe_export_supported() {
            return false;
        }
        if self.workspace.workspace_mode == WorkspaceMode::PluginLab {
            return self.workspace.plugins.value_comparison_preview_ready();
        }
        if self.pane.view == ViewMode::Profiles1d {
            return profile_export_readiness(self).is_ok();
        }
        if self.pane.view == ViewMode::Spatial3d {
            return spatial3d_export_readiness(self).is_ok();
        }
        if self.pane.view == ViewMode::WorldMap {
            return geo_export_readiness(self, ViewMode::WorldMap).is_ok();
        }
        if self.pane.view == ViewMode::Globe {
            return geo_export_readiness(self, ViewMode::Globe).is_ok();
        }
        let Some(selection) = self.session.selection.as_ref() else {
            return false;
        };
        if self.pane.selection_key.as_ref() != Some(selection) {
            return false;
        }
        if self.selected_rgb_composite() {
            self.pane.rgb.has_ready_image()
        } else {
            self.pane.heatmap.applied_slice.is_some()
        }
    }

    pub(super) fn open_export_recipe_dialog(&mut self) {
        let stem = self
            .session
            .selection
            .as_ref()
            .and_then(|selection| selection.path.rsplit('/').find(|part| !part.is_empty()))
            .unwrap_or("figure");
        let stem = stem
            .chars()
            .map(|character| {
                if character.is_ascii_alphanumeric() || character == '-' {
                    character
                } else {
                    '_'
                }
            })
            .collect::<String>();
        let kind = if self.workspace.workspace_mode == WorkspaceMode::PluginLab
            && self.workspace.plugins.help_plugin_key(&self.settings) == Some("value_comparison")
        {
            "value-comparison"
        } else if self.pane.view == ViewMode::Profiles1d {
            "profile"
        } else if self.pane.view == ViewMode::Spatial3d {
            "3d-projection"
        } else if self.pane.view == ViewMode::WorldMap {
            "world-map"
        } else if self.pane.view == ViewMode::Globe {
            "globe"
        } else if self.selected_rgb_composite() {
            "rgb"
        } else {
            "2d-slice"
        };
        let filename = exported_recipe_filename(&stem, kind);
        self.session.export_recipe_dialog = Some(ExportRecipeDialog {
            path: display_path(&self.settings.figure_export_directory.join(filename)),
            message: FigureRecipe::export_readiness(self).err(),
        });
    }

    pub(super) fn draw_export_recipe_dialog(&mut self, ui: &Ui) {
        let Some(dialog) = self.session.export_recipe_dialog.as_mut() else {
            return;
        };
        let mut opened = true;
        let mut save = false;
        let mut save_path = None;
        let mut close = false;
        let mut browse_path = None;
        ui.window("Export figure recipe")
            .size([660.0, 180.0], Condition::FirstUseEver)
            .opened(&mut opened)
            .build(|| {
                ui.text("Export the active figure selection as a versioned DIPL recipe.");
                ui.text("Run it windowlessly with: h5jive plot RECIPE [--output PATH] [--timeout DURATION]");
                if file_path_field(
                    ui,
                    "recipe_export",
                    &mut dialog.path,
                    ui.content_region_avail()[0],
                ) {
                    browse_path = Some(dialog.path.clone());
                }
                if draw_dialog_button(ui, "Export recipe", [0.0, 0.0]) {
                    save = true;
                    save_path = Some(dialog.path.clone());
                }
                ui.same_line();
                if draw_dialog_button(ui, "Close", [0.0, 0.0]) {
                    close = true;
                }
                if let Some(message) = &dialog.message {
                    ui.text_wrapped(message);
                }
            });
        if !opened || close {
            self.session.export_recipe_dialog = None;
            return;
        }
        if save {
            let path_text = save_path.unwrap_or_default();
            match self.save_exported_recipe(&path_text) {
                Ok(path) => {
                    self.session.export_recipe_dialog = None;
                    self.show_notice(
                        NoticeKind::Success,
                        format!("Exported figure recipe {}", display_path(&path)),
                    );
                }
                Err(error) => {
                    if let Some(dialog) = self.session.export_recipe_dialog.as_mut() {
                        dialog.message = Some(error);
                    }
                }
            }
        }
        if let Some(path) = browse_path {
            let path = recipe_dialog_path_from_input(&path, &self.settings.figure_export_directory)
                .map(|path| display_path(&path))
                .unwrap_or_else(|_| display_path(&self.settings.figure_export_directory));
            self.open_file_picker_for(FilePickerTarget::RecipeExport, path);
        }
    }

    fn save_exported_recipe(&mut self, path_text: &str) -> Result<PathBuf, String> {
        let path =
            recipe_dialog_path_from_input(path_text, &self.settings.figure_export_directory)?;
        if path.exists() {
            return Err("That file already exists. Choose a new recipe filename.".into());
        }
        if let Some(parent) = path.parent().filter(|parent| !parent.is_dir()) {
            return Err(format!(
                "The recipe folder does not exist: {}",
                display_path(parent)
            ));
        }
        let recipe_dir = path.parent().unwrap_or_else(|| Path::new("."));
        let stem = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap_or("figure-recipe");
        let recipe = FigureRecipe::from_app(self, recipe_dir, stem)?;
        let output = ExportFormat::from_key(&self.settings.figure_export_format)
            .unwrap_or(ExportFormat::Png)
            .extension();
        let mut recipe = recipe;
        recipe.output = recipe_output_name(&path, output);
        let dipl = recipe.to_dipl()?;
        let reparsed = FigureRecipe::parse_str(&dipl)
            .map_err(|error| format!("Exported recipe failed validation: {error}"))?;
        if reparsed.kind != recipe.kind || reparsed.version != recipe.version {
            return Err("Exported recipe did not preserve its version and kind".into());
        }
        publish_recipe_file(&path, &dipl)?;
        Ok(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use h5jive_data::TempWorkspace;
    use hdf5_metno::types::VarLenUnicode;
    use hdf5_metno::File as H5File;
    use std::str::FromStr;
    use std::sync::{atomic::AtomicBool, Arc};

    const EXTREME_MIN: f64 = 1e-20;
    const EXTREME_MAX: f64 = 1e300;

    fn base_recipe(kind: FigureRecipeKind) -> FigureRecipe {
        let settings = Settings::for_recipe().unwrap();
        let mut inputs = BTreeMap::new();
        match kind {
            FigureRecipeKind::ValueComparison => {
                inputs.insert(
                    "left".to_owned(),
                    FigureInput {
                        path: "a.nc".to_owned(),
                        dataset: "/field/plane".to_owned(),
                    },
                );
                inputs.insert(
                    "right".to_owned(),
                    FigureInput {
                        path: "b.nc".to_owned(),
                        dataset: "/field/plane".to_owned(),
                    },
                );
            }
            FigureRecipeKind::Scalar2d
            | FigureRecipeKind::Rgb
            | FigureRecipeKind::Profile1d
            | FigureRecipeKind::Spatial3d
            | FigureRecipeKind::WorldMap
            | FigureRecipeKind::Globe => {
                inputs.insert(
                    "main".to_owned(),
                    FigureInput {
                        path: "data.nc".to_owned(),
                        dataset: "/data".to_owned(),
                    },
                );
            }
        }
        FigureRecipe {
            format: RECIPE_FORMAT.to_owned(),
            version: RECIPE_VERSION,
            kind,
            application_version: "test".to_owned(),
            output: "figure.png".to_owned(),
            inputs,
            canvas: FigureCanvasSpec {
                width: 1200,
                height: 800,
                pixel_ratio: 1,
            },
            appearance: figure_appearance_from_settings(&settings).unwrap(),
            composition: FigureCompositionSpec {
                title: "Test".to_owned(),
                caption: vec!["Caption line".to_owned()],
                include_title: true,
                white_background: false,
            },
            scalar_2d: default_scalar_2d_spec(),
            rgb: default_rgb_spec(),
            value_comparison: default_value_comparison_spec(),
            profile_1d: default_profile_1d_spec(),
            spatial_3d: default_spatial_3d_spec(),
            world_map: default_world_map_spec(),
            globe: default_globe_spec(),
        }
    }

    fn write_hdf5(path: &Path, name: &str, shape: &[usize], values: &[f64]) {
        let file = H5File::create(path).unwrap();
        file.new_dataset::<f64>()
            .shape(shape.to_vec())
            .create(name)
            .unwrap()
            .write_raw(values)
            .unwrap();
    }

    fn write_georeferenced_hdf5(path: &Path, name: &str, shape: &[usize], values: &[f64]) {
        let (rows, columns) = match shape {
            [rows, columns] => (*rows, *columns),
            [_, rows, columns] | [_, rows, columns, _] => (*rows, *columns),
            _ => panic!("unsupported georeferenced fixture shape {shape:?}"),
        };
        let file = H5File::create(path).unwrap();
        for (coordinate, values, units) in [
            (
                "lat",
                (0..rows)
                    .map(|index| 40.0 + index as f64)
                    .collect::<Vec<_>>(),
                "degrees_north",
            ),
            (
                "lon",
                (0..columns)
                    .map(|index| 10.0 + index as f64)
                    .collect::<Vec<_>>(),
                "degrees_east",
            ),
        ] {
            let dataset = file
                .new_dataset::<f64>()
                .shape([values.len()])
                .create(coordinate)
                .unwrap();
            dataset.write_raw(&values).unwrap();
            dataset
                .new_attr::<VarLenUnicode>()
                .create("units")
                .unwrap()
                .write_scalar(&VarLenUnicode::from_str(units).unwrap())
                .unwrap();
        }
        let dataset = file
            .new_dataset::<f64>()
            .shape(shape.to_vec())
            .create(name)
            .unwrap();
        dataset.write_raw(values).unwrap();
        for (attribute, text) in [
            ("coordinates", "lat lon"),
            ("long_name", "Temperature"),
            ("units", "K"),
        ] {
            dataset
                .new_attr::<VarLenUnicode>()
                .create(attribute)
                .unwrap()
                .write_scalar(&VarLenUnicode::from_str(text).unwrap())
                .unwrap();
        }
    }

    fn test_app(
        files: Vec<File>,
        paths: &[PathBuf],
        selection: Option<Selection>,
        settings: Settings,
        view: ViewMode,
    ) -> App {
        let inputs = paths
            .iter()
            .map(|path| (path.clone(), None))
            .collect::<Vec<_>>();
        App {
            session: SessionState::new(files, &inputs, selection),
            workspace: WorkspaceState::new(&settings),
            dataset: DatasetState::new(),
            metadata: MetadataState::default(),
            pane: PaneState::new(&settings, view),
            resource_monitor: ResourceMonitor::new(),
            gpu_initialized: Arc::new(AtomicBool::new(false)),
            wayland_session: false,
            forwarded_x11: false,
            display_backend: None,
            settings,
        }
    }

    fn assert_plan_roundtrip(recipe: &FigureRecipe, recipe_dir: &Path) {
        let dipl = recipe.to_dipl().unwrap();
        let parsed = FigureRecipe::parse_str(&dipl).unwrap();
        assert_eq!(&parsed, recipe);
        let original = recipe.build_plan(recipe_dir, &|| false).unwrap();
        let roundtrip = parsed.build_plan(recipe_dir, &|| false).unwrap();
        assert_eq!(roundtrip.request, original.request);
        assert_eq!(roundtrip.canvas, original.canvas);
        assert_eq!(roundtrip.composition, original.composition);
    }

    #[test]
    fn figure_recipe_dipl_roundtrip_preserves_precision() {
        for kind in [
            FigureRecipeKind::Scalar2d,
            FigureRecipeKind::Rgb,
            FigureRecipeKind::ValueComparison,
            FigureRecipeKind::Profile1d,
            FigureRecipeKind::Spatial3d,
            FigureRecipeKind::WorldMap,
            FigureRecipeKind::Globe,
        ] {
            let recipe = base_recipe(kind);
            let dipl = recipe.to_dipl().unwrap();
            assert_eq!(FigureRecipe::parse_str(&dipl).unwrap(), recipe);
        }

        let mut scalar = base_recipe(FigureRecipeKind::Scalar2d);
        scalar.scalar_2d.range = FigureRangeSpec {
            range_mode: FigureRangeMode::Custom,
            range_source: FigureRangeSource::Frozen,
            range_min: EXTREME_MIN,
            range_max: EXTREME_MAX,
            quartile_range: FigureQuartileRange::P2P98,
            logarithmic: false,
        };
        let parsed = FigureRecipe::parse_str(&scalar.to_dipl().unwrap()).unwrap();
        assert_eq!(parsed, scalar);
        assert_eq!(
            parsed.scalar_2d.range.range_min.to_bits(),
            EXTREME_MIN.to_bits()
        );
        assert_eq!(
            parsed.scalar_2d.range.range_max.to_bits(),
            EXTREME_MAX.to_bits()
        );

        let mut rgb = base_recipe(FigureRecipeKind::Rgb);
        rgb.rgb.fixed_lower = EXTREME_MIN;
        rgb.rgb.fixed_upper = EXTREME_MAX;
        let parsed = FigureRecipe::parse_str(&rgb.to_dipl().unwrap()).unwrap();
        assert_eq!(parsed, rgb);
        assert_eq!(parsed.rgb.fixed_lower.to_bits(), EXTREME_MIN.to_bits());
        assert_eq!(parsed.rgb.fixed_upper.to_bits(), EXTREME_MAX.to_bits());
    }

    #[test]
    fn figure_recipe_validation_rejects_invalid_contracts() {
        for kind in [
            FigureRecipeKind::Scalar2d,
            FigureRecipeKind::Rgb,
            FigureRecipeKind::ValueComparison,
            FigureRecipeKind::Profile1d,
            FigureRecipeKind::Spatial3d,
            FigureRecipeKind::WorldMap,
            FigureRecipeKind::Globe,
        ] {
            assert!(base_recipe(kind).validate().is_ok(), "{kind:?}");
        }

        let mut recipe = base_recipe(FigureRecipeKind::Scalar2d);
        recipe.output = String::new();
        assert!(recipe.validate().is_ok());
        recipe.output = "figure.pdf".to_owned();
        assert!(recipe.validate().is_ok());
        for output in ["figure.bmp", "figure", "figure.png.bak"] {
            recipe.output = output.to_owned();
            let error = recipe.validate().unwrap_err();
            assert!(error.contains("figure.output"), "{output}: {error}");
        }

        let mut recipe = base_recipe(FigureRecipeKind::Scalar2d);
        recipe.appearance.gui.base = "neon".to_owned();
        assert!(recipe
            .validate()
            .unwrap_err()
            .contains("appearance.gui.base"));

        let mut recipe = base_recipe(FigureRecipeKind::Scalar2d);
        recipe.appearance.gui.rounding = 17.0;
        assert!(recipe.validate().is_err());

        let mut recipe = base_recipe(FigureRecipeKind::Scalar2d);
        recipe.appearance.gui.background = "not-a-color".to_owned();
        assert!(recipe
            .validate()
            .unwrap_err()
            .contains("appearance.gui.background"));

        for colormap in ["theme", "grayscale"] {
            let mut recipe = base_recipe(FigureRecipeKind::Scalar2d);
            recipe.appearance.data.colormap = colormap.to_owned();
            assert!(recipe.validate().unwrap_err().contains("colormap"));
        }

        let mut recipe = base_recipe(FigureRecipeKind::Scalar2d);
        recipe.appearance.data.min_special_chroma = 10.0;
        assert!(recipe.validate().is_err());

        let mut recipe = base_recipe(FigureRecipeKind::Scalar2d);
        recipe.appearance.data.nan = "#FFFFFF".to_owned();
        let error = recipe.validate().unwrap_err();
        assert!(error.contains("CIELAB"), "{error}");

        let mut recipe = base_recipe(FigureRecipeKind::Scalar2d);
        recipe.appearance.labels.display_decimals = 11;
        assert!(recipe.validate().is_err());

        let mut recipe = base_recipe(FigureRecipeKind::Scalar2d);
        recipe.appearance.gui.base = "dark".to_owned();
        let dipl = recipe.to_dipl().unwrap();
        let invalid = dipl.replace("base = \"dark\"", "base = \"neon\"");
        assert_ne!(invalid, dipl);
        assert!(FigureRecipe::parse_str(&invalid).is_err());
        let invalid = dipl.replace("colormap = \"viridis\"", "colormap = \"grayscale\"");
        assert_ne!(invalid, dipl);
        assert!(FigureRecipe::parse_str(&invalid).is_err());

        let mut profile = base_recipe(FigureRecipeKind::Profile1d);
        profile.profile_1d.y_axis = Some(0);
        profile.profile_1d.x_axis = 0;
        assert!(profile.validate().is_err());

        let mut profile = base_recipe(FigureRecipeKind::Profile1d);
        profile.profile_1d.y_axis = Some(1);
        profile.profile_1d.y_indexes = String::new();
        assert!(profile.validate().unwrap_err().contains("y_indexes"));

        let mut profile = base_recipe(FigureRecipeKind::Profile1d);
        profile.profile_1d.y_axis = Some(1);
        profile.profile_1d.y_indexes = "0, nope".to_owned();
        assert!(profile.validate().unwrap_err().contains("y_indexes"));

        for (viewport, expected) in [
            (
                ProfileViewportSpec {
                    x: [0.5, 0.5],
                    y: [0.0, 1.0],
                    x_inverted: false,
                    invert_value_axis: false,
                },
                "viewport",
            ),
            (
                ProfileViewportSpec {
                    x: [0.0, 1.0],
                    y: [-0.1, 1.0],
                    x_inverted: false,
                    invert_value_axis: false,
                },
                "viewport",
            ),
        ] {
            let mut profile = base_recipe(FigureRecipeKind::Profile1d);
            profile.profile_1d.viewport = viewport;
            assert!(profile.validate().unwrap_err().contains(expected));
        }

        let mut profile = base_recipe(FigureRecipeKind::Profile1d);
        profile.profile_1d.fixed_resolution = 0;
        assert!(profile.validate().unwrap_err().contains("fixed_resolution"));

        let mut spatial = base_recipe(FigureRecipeKind::Spatial3d);
        spatial.spatial_3d.hidden_axis = Some(spatial.spatial_3d.x_axis);
        assert!(spatial
            .validate()
            .unwrap_err()
            .contains("spatial_3d axes must be distinct"));

        let mut spatial = base_recipe(FigureRecipeKind::Spatial3d);
        spatial.spatial_3d.crop_start = vec![0, 0];
        spatial.spatial_3d.crop_end = vec![1];
        assert!(spatial.validate().unwrap_err().contains("crop_start"));

        let mut spatial = base_recipe(FigureRecipeKind::Spatial3d);
        spatial.spatial_3d.fixed_resolution = 0;
        assert!(spatial.validate().unwrap_err().contains("fixed_resolution"));

        let mut spatial = base_recipe(FigureRecipeKind::Spatial3d);
        spatial.spatial_3d.opacity = 1.5;
        assert!(spatial.validate().unwrap_err().contains("opacity"));

        let mut spatial = base_recipe(FigureRecipeKind::Spatial3d);
        spatial.spatial_3d.zoom = 0.1;
        assert!(spatial.validate().unwrap_err().contains("zoom"));

        let mut spatial = base_recipe(FigureRecipeKind::Spatial3d);
        spatial.spatial_3d.pinned = -2;
        assert!(spatial.validate().unwrap_err().contains("pinned"));

        for (time, pinned, fixed_resolution, opacity) in [
            (-2, -1, 100, 0.8),
            (-1, -2, 100, 0.8),
            (-1, -1, 0, 0.8),
            (-1, -1, 101, 0.8),
            (-1, -1, 100, -0.1),
            (-1, -1, 100, 1.1),
        ] {
            let mut map = base_recipe(FigureRecipeKind::WorldMap);
            map.world_map.time = time;
            map.world_map.pinned = pinned;
            map.world_map.fixed_resolution = fixed_resolution;
            map.world_map.opacity = opacity;
            let error = map.validate().unwrap_err();
            assert!(
                error.contains("time")
                    || error.contains("pinned")
                    || error.contains("fixed_resolution")
                    || error.contains("opacity"),
                "{error}"
            );

            let mut globe = base_recipe(FigureRecipeKind::Globe);
            globe.globe.time = time;
            globe.globe.pinned = pinned;
            globe.globe.fixed_resolution = fixed_resolution;
            globe.globe.opacity = opacity;
            let error = globe.validate().unwrap_err();
            assert!(
                error.contains("time")
                    || error.contains("pinned")
                    || error.contains("fixed_resolution")
                    || error.contains("opacity"),
                "{error}"
            );
        }

        let mut map = base_recipe(FigureRecipeKind::WorldMap);
        map.world_map.center_longitude = 181.0;
        assert!(map.validate().unwrap_err().contains("center_longitude"));
        let mut map = base_recipe(FigureRecipeKind::WorldMap);
        map.world_map.center_latitude = -91.0;
        assert!(map.validate().unwrap_err().contains("center_latitude"));
        let mut map = base_recipe(FigureRecipeKind::WorldMap);
        map.world_map.zoom = 0.5;
        assert!(map.validate().unwrap_err().contains("zoom"));
        let mut map = base_recipe(FigureRecipeKind::WorldMap);
        map.world_map.zoom = f64::INFINITY;
        assert!(map.validate().unwrap_err().contains("finite"));

        let mut globe = base_recipe(FigureRecipeKind::Globe);
        globe.globe.yaw = f64::NAN;
        assert!(globe.validate().unwrap_err().contains("finite"));
        let mut globe = base_recipe(FigureRecipeKind::Globe);
        globe.globe.zoom = 0.0;
        assert!(globe.validate().unwrap_err().contains("zoom"));
        let mut globe = base_recipe(FigureRecipeKind::Globe);
        globe.globe.zoom = -1.0;
        assert!(globe.validate().unwrap_err().contains("zoom"));
    }

    #[test]
    fn figure_recipe_range_source_semantics() {
        for (mode, source, valid) in [
            (FigureRangeMode::Auto, FigureRangeSource::Recomputed, true),
            (
                FigureRangeMode::Quartile,
                FigureRangeSource::Recomputed,
                true,
            ),
            (FigureRangeMode::Custom, FigureRangeSource::Frozen, true),
            (
                FigureRangeMode::Custom,
                FigureRangeSource::Recomputed,
                false,
            ),
            (FigureRangeMode::Auto, FigureRangeSource::Frozen, false),
            (FigureRangeMode::Quartile, FigureRangeSource::Frozen, false),
        ] {
            let mut recipe = base_recipe(FigureRecipeKind::Scalar2d);
            recipe.scalar_2d.range.range_mode = mode;
            recipe.scalar_2d.range.range_source = source;
            assert_eq!(recipe.validate().is_ok(), valid, "{mode:?}/{source:?}");
        }

        let mut custom = base_recipe(FigureRecipeKind::Scalar2d);
        custom.scalar_2d.range.range_mode = FigureRangeMode::Custom;
        custom.scalar_2d.range.range_source = FigureRangeSource::Frozen;
        custom.scalar_2d.range.range_min = 2.5;
        custom.scalar_2d.range.range_max = 7.5;
        let dipl = custom.to_dipl().unwrap();
        assert!(FigureRecipe::parse_str(&dipl).unwrap().validate().is_ok());
        let invalid = dipl.replace("range_source = \"frozen\"", "range_source = \"recomputed\"");
        assert_ne!(invalid, dipl);
        assert!(FigureRecipe::parse_str(&invalid).is_err());

        let workspace = TempWorkspace::new("recipe-range-semantics").unwrap();
        let data = workspace.path().join("data.h5");
        write_hdf5(
            &data,
            "temperature",
            &[6, 8],
            &(0..48).map(|index| index as f64 * 0.5).collect::<Vec<_>>(),
        );
        let mut frozen = base_recipe(FigureRecipeKind::Scalar2d);
        frozen.inputs.get_mut("main").unwrap().path = "data.h5".to_owned();
        frozen.inputs.get_mut("main").unwrap().dataset = "/temperature".to_owned();
        frozen.scalar_2d.pinned = vec![0, 0];
        frozen.scalar_2d.range.range_mode = FigureRangeMode::Custom;
        frozen.scalar_2d.range.range_source = FigureRangeSource::Frozen;
        frozen.scalar_2d.range.range_min = 2.5;
        frozen.scalar_2d.range.range_max = 17.5;
        let plan = frozen.build_plan(workspace.path(), &|| false).unwrap();
        let FigureConsumerRequest::Scalar2d(request) = plan.request else {
            panic!("expected a scalar 2D request");
        };
        assert_eq!(
            request.presentation.color_mode,
            ColorRangeMode::Custom {
                min: 2.5,
                max: 17.5,
            }
        );

        let mut automatic = frozen.clone();
        automatic.scalar_2d.range.range_mode = FigureRangeMode::Auto;
        automatic.scalar_2d.range.range_source = FigureRangeSource::Recomputed;
        let plan = automatic.build_plan(workspace.path(), &|| false).unwrap();
        let FigureConsumerRequest::Scalar2d(request) = plan.request else {
            panic!("expected a scalar 2D request");
        };
        assert_eq!(request.presentation.color_mode, ColorRangeMode::Auto);
    }

    #[test]
    fn figure_recipe_checked_in_examples_parse_and_plan() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        for (name, kind, files) in [
            ("scalar_2d_tmmn.dip", FigureRecipeKind::Scalar2d, 1),
            ("rgb_value_demo.dip", FigureRecipeKind::Rgb, 1),
            (
                "value_comparison_demo.dip",
                FigureRecipeKind::ValueComparison,
                2,
            ),
            ("profile_1d_tmmn.dip", FigureRecipeKind::Profile1d, 1),
            ("spatial_3d_tmmn.dip", FigureRecipeKind::Spatial3d, 1),
            ("world_map_tmmn.dip", FigureRecipeKind::WorldMap, 1),
            ("globe_tmmn.dip", FigureRecipeKind::Globe, 1),
        ] {
            let path = root.join("examples/recipes").join(name);
            let recipe = FigureRecipe::parse_file(&path).unwrap();
            assert_eq!(recipe.kind, kind, "{name}");
            let plan = recipe
                .build_plan(path.parent().unwrap(), &|| false)
                .unwrap();
            assert_eq!(plan.files.len(), files, "{name}");
            assert_eq!(plan.canvas.width, 1200, "{name}");
            assert_eq!(plan.canvas.height, 800, "{name}");
        }
    }

    #[test]
    fn figure_recipe_relocated_relative_inputs_resolve() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let workspace = TempWorkspace::new("recipe-relocated").unwrap();
        for relative in [
            "examples/recipes/scalar_2d_tmmn.dip",
            "examples/recipes/rgb_value_demo.dip",
            "examples/recipes/value_comparison_demo.dip",
            "examples/recipes/profile_1d_tmmn.dip",
            "examples/recipes/spatial_3d_tmmn.dip",
            "examples/recipes/world_map_tmmn.dip",
            "examples/recipes/globe_tmmn.dip",
            "examples/climate/tmmn_2025.nc",
            "examples/plugins/value_comparison/value_demo_a.hdf5",
            "examples/plugins/value_comparison/value_demo_b.hdf5",
        ] {
            let destination = workspace.path().join(relative);
            std::fs::create_dir_all(destination.parent().unwrap()).unwrap();
            std::fs::copy(root.join(relative), &destination).unwrap();
        }
        let recipe_dir = workspace.path().join("examples/recipes");
        for name in [
            "scalar_2d_tmmn.dip",
            "rgb_value_demo.dip",
            "value_comparison_demo.dip",
            "profile_1d_tmmn.dip",
            "spatial_3d_tmmn.dip",
            "world_map_tmmn.dip",
            "globe_tmmn.dip",
        ] {
            let recipe = FigureRecipe::parse_file(&recipe_dir.join(name)).unwrap();
            for input in recipe.inputs.values() {
                assert!(!Path::new(&input.path).is_absolute(), "{name}");
            }
            let plan = recipe.build_plan(&recipe_dir, &|| false).unwrap();
            assert!(!plan.files.is_empty(), "{name}");
        }
    }

    #[test]
    fn figure_recipe_scalar_gui_snapshot_roundtrips_to_equivalent_plan() {
        let workspace = TempWorkspace::new("recipe-scalar-snapshot").unwrap();
        let data = workspace.path().join("data.h5");
        write_hdf5(
            &data,
            "temperature",
            &[6, 8],
            &(0..48)
                .map(|index| 250.0 + index as f64 * 0.5)
                .collect::<Vec<_>>(),
        );
        let recipe_dir = workspace.path().join("recipes");
        std::fs::create_dir_all(&recipe_dir).unwrap();
        let selection = Selection {
            file: 0,
            path: "/temperature".to_owned(),
        };
        let mut app = test_app(
            vec![File::open(&data).unwrap()],
            std::slice::from_ref(&data),
            Some(selection.clone()),
            Settings::for_screenshot("").unwrap(),
            ViewMode::Slice2d,
        );
        app.refresh_selected_view();
        assert_eq!(app.pane.selection_key.as_ref(), Some(&selection));

        let recipe = FigureRecipe::from_app(&app, &recipe_dir, "scalar").unwrap();
        assert_eq!(recipe.kind, FigureRecipeKind::Scalar2d);
        assert_eq!(recipe.inputs["main"].path, "../data.h5");
        assert_eq!(recipe.inputs["main"].dataset, "/temperature");
        assert_plan_roundtrip(&recipe, &recipe_dir);
    }

    #[test]
    fn figure_recipe_rgb_gui_snapshot_roundtrips_to_equivalent_plan() {
        let workspace = TempWorkspace::new("recipe-rgb-snapshot").unwrap();
        let data = workspace.path().join("rgb.h5");
        write_hdf5(&data, "cube", &[3, 6, 8], &vec![0.5; 3 * 6 * 8]);
        let recipe_dir = workspace.path().join("recipes");
        std::fs::create_dir_all(&recipe_dir).unwrap();
        let settings = Settings::for_screenshot("").unwrap();
        let mut file = File::open(&data).unwrap();
        let derived = file
            .add_derived_view(h5jive_data::DerivedRecipe::rgb("/cube", [0, 1, 2]))
            .unwrap();
        let selection = Selection {
            file: 0,
            path: derived.clone(),
        };
        let mut app = test_app(
            vec![file],
            std::slice::from_ref(&data),
            Some(selection.clone()),
            settings,
            ViewMode::Slice2d,
        );
        app.refresh_selected_view();
        assert_eq!(app.pane.selection_key.as_ref(), Some(&selection));
        assert!(app.selected_rgb_composite());

        let display = app.settings.rgb.rgb_display();
        let request = RgbRequest {
            selection: selection.clone(),
            version: app.dataset_version(0),
            bounds: [0, 6, 0, 8],
            grid: [3, 4],
            max_cells: 12,
            display,
            stretch_sample_budget: app.settings.rgb.stretch_sample_values,
        };
        let samples = RgbSamples {
            bounds: [0, 6, 0, 8],
            grid: [3, 4],
            values: vec![[0.5; 3]; 12],
            missing: vec![false; 12],
        };
        app.pane
            .rgb
            .set_prepared_figure_for_test(&request, samples, vec![128; 12 * 4], [0.0; 4]);
        assert!(app.figure_recipe_export_available());

        let recipe = FigureRecipe::from_app(&app, &recipe_dir, "rgb").unwrap();
        assert_eq!(recipe.kind, FigureRecipeKind::Rgb);
        assert_eq!(recipe.inputs["main"].dataset, derived);
        assert_eq!(recipe.rgb.grid, vec![3, 4]);
        assert_plan_roundtrip(&recipe, &recipe_dir);
        let plan = recipe.build_plan(&recipe_dir, &|| false).unwrap();
        assert_eq!(plan.files.len(), 1);
        assert!(plan.files[0].derived_recipe(&derived).is_some());
    }

    #[test]
    fn figure_recipe_value_comparison_snapshot_roundtrips_to_equivalent_plan() {
        let workspace = TempWorkspace::new("recipe-comparison-snapshot").unwrap();
        let left_path = workspace.path().join("left.h5");
        let right_path = workspace.path().join("right.h5");
        write_hdf5(
            &left_path,
            "plane",
            &[6, 8],
            &(0..48).map(|index| index as f64).collect::<Vec<_>>(),
        );
        write_hdf5(
            &right_path,
            "plane",
            &[6, 8],
            &(0..48).map(|index| index as f64 * 0.5).collect::<Vec<_>>(),
        );
        let recipe_dir = workspace.path().join("recipes");
        std::fs::create_dir_all(&recipe_dir).unwrap();
        let settings = Settings::for_screenshot("").unwrap();
        let paths = vec![left_path.clone(), right_path.clone()];
        let mut app = test_app(
            vec![
                File::open(&left_path).unwrap(),
                File::open(&right_path).unwrap(),
            ],
            &paths,
            None,
            settings,
            ViewMode::Slice2d,
        );
        app.workspace.workspace_mode = WorkspaceMode::PluginLab;
        let left = DatasetChoice {
            file: 0,
            path: "/plane".to_owned(),
            shape: vec![6, 8],
        };
        let right = DatasetChoice {
            file: 1,
            path: "/plane".to_owned(),
            shape: vec![6, 8],
        };
        app.workspace
            .plugins
            .set_value_comparison_preview_for_test(&paths, &app.settings, left, right, [6, 8])
            .unwrap();
        assert!(app.figure_recipe_export_available());

        let recipe = FigureRecipe::from_app(&app, &recipe_dir, "comparison").unwrap();
        assert_eq!(recipe.kind, FigureRecipeKind::ValueComparison);
        assert_eq!(recipe.inputs["left"].path, "../left.h5");
        assert_eq!(recipe.inputs["right"].path, "../right.h5");
        assert_eq!(recipe.value_comparison.grid, vec![6, 8]);
        assert_plan_roundtrip(&recipe, &recipe_dir);
        let plan = recipe.build_plan(&recipe_dir, &|| false).unwrap();
        assert_eq!(plan.files.len(), 2);
    }

    #[test]
    fn figure_recipe_profile_gui_snapshot_roundtrips_to_equivalent_plan() {
        let workspace = TempWorkspace::new("recipe-profile-snapshot").unwrap();
        let data = workspace.path().join("data.h5");
        write_hdf5(
            &data,
            "temperature",
            &[4, 8],
            &(0..32)
                .map(|index| 250.0 + index as f64 * 0.25)
                .collect::<Vec<_>>(),
        );
        let recipe_dir = workspace.path().join("recipes");
        std::fs::create_dir_all(&recipe_dir).unwrap();
        let selection = Selection {
            file: 0,
            path: "/temperature".to_owned(),
        };
        let settings = Settings::for_screenshot("").unwrap();
        let mut app = test_app(
            vec![File::open(&data).unwrap()],
            std::slice::from_ref(&data),
            Some(selection.clone()),
            settings,
            ViewMode::Profiles1d,
        );
        app.refresh_selected_view();
        assert_eq!(app.pane.selection_key.as_ref(), Some(&selection));

        let shape = vec![4, 8];
        let slice = ProfileSlice {
            x_axis: 1,
            y_axis: Some(0),
            pinned: vec![0, 0],
            y_indexes: "0, 2".to_owned(),
        };
        app.pane.profile.draft_slice = Some(slice.clone());
        app.pane.profile.applied_slice = Some(slice.clone());
        app.pane.profile.log_scale = true;
        app.pane.profile.resolution = ResolutionState::new(ResolutionMode::Fixed, 75);
        app.pane.profile.navigation.viewport = ProfileViewport {
            x: [0.0, 1.0],
            y: [0.2, 0.8],
        };
        app.pane.value_visibility.encoding = ValueEncoding::Stored;

        let resolution = ProfileResolution::for_view(
            ResolutionMode::Fixed,
            shape[slice.x_axis],
            75,
            app.settings.profile_max_bins,
            PROFILE_MAX_BINS_LIMIT,
        );
        let deadline = Instant::now() + Duration::from_secs(10);
        while app.pane.profile.full_cache.is_none() || app.pane.profile.job.is_busy() {
            app.poll_profile(&selection, &shape, &slice, resolution);
            assert!(Instant::now() < deadline, "profile worker timed out");
            std::thread::sleep(Duration::from_millis(1));
        }
        app.poll_profile(&selection, &shape, &slice, resolution);
        assert!(app.figure_recipe_export_available());

        let recipe = FigureRecipe::from_app(&app, &recipe_dir, "profile").unwrap();
        assert_eq!(recipe.kind, FigureRecipeKind::Profile1d);
        assert_eq!(recipe.inputs["main"].path, "../data.h5");
        assert_eq!(recipe.profile_1d.x_axis, 1);
        assert_eq!(recipe.profile_1d.y_axis, Some(0));
        assert_eq!(recipe.profile_1d.y_indexes, "0, 2");
        assert_eq!(recipe.profile_1d.encoding, FigureEncoding::Stored);
        assert_eq!(recipe.profile_1d.resolution_mode, ResolutionMode::Fixed);
        assert_eq!(recipe.profile_1d.fixed_resolution, 75);
        assert!(recipe.profile_1d.logarithmic);
        assert_eq!(recipe.profile_1d.viewport.y, [0.2, 0.8]);
        assert_eq!(recipe.composition.title, "1D profiles | H5Jive");
        assert_plan_roundtrip(&recipe, &recipe_dir);
    }

    #[test]
    fn figure_recipe_profile_plan_validates_projected_axes_and_viewport() {
        let workspace = TempWorkspace::new("recipe-profile-plan").unwrap();
        let data = workspace.path().join("data.h5");
        write_hdf5(&data, "temperature", &[4, 8], &vec![280.0; 32]);
        let mut recipe = base_recipe(FigureRecipeKind::Profile1d);
        recipe.inputs.get_mut("main").unwrap().path = "data.h5".to_owned();
        recipe.inputs.get_mut("main").unwrap().dataset = "/temperature".to_owned();
        recipe.profile_1d.x_axis = 1;
        recipe.profile_1d.y_axis = Some(0);
        recipe.profile_1d.pinned = vec![0, 0];
        recipe.profile_1d.y_indexes = "0, 3".to_owned();
        recipe.profile_1d.viewport = ProfileViewportSpec {
            x: [0.25, 0.75],
            y: [0.2, 0.8],
            x_inverted: true,
            invert_value_axis: true,
        };
        let plan = recipe.build_plan(workspace.path(), &|| false).unwrap();
        let FigureConsumerRequest::Profile1d(request) = plan.request else {
            panic!("expected a profile 1D request");
        };
        assert_eq!(request.slice.x_axis, 1);
        assert_eq!(request.slice.y_axis, Some(0));
        assert_eq!(request.slice.y_indexes, "0, 3");
        assert_eq!(request.slice.pinned, vec![0, 0]);
        assert_eq!(
            request.viewport,
            ProfileViewport {
                x: [0.25, 0.75],
                y: [0.2, 0.8]
            }
        );
        assert!(request.x_inverted);
        assert!(request.invert_value_axis);

        let mut invalid = recipe.clone();
        invalid.profile_1d.y_indexes = "4".to_owned();
        assert!(invalid
            .build_plan(workspace.path(), &|| false)
            .err()
            .unwrap()
            .contains("y_indexes"));

        let mut invalid = recipe;
        invalid.profile_1d.pinned = vec![0];
        assert!(invalid
            .build_plan(workspace.path(), &|| false)
            .err()
            .unwrap()
            .contains("pinned"));
    }

    #[test]
    fn figure_recipe_spatial_plan_builds_crop_pin_and_camera() {
        let workspace = TempWorkspace::new("recipe-spatial-plan").unwrap();
        let data = workspace.path().join("data.h5");
        write_hdf5(
            &data,
            "temperature",
            &[2, 3, 4, 5],
            &(0..120)
                .map(|index| 250.0 + index as f64 * 0.25)
                .collect::<Vec<_>>(),
        );
        let mut recipe = base_recipe(FigureRecipeKind::Spatial3d);
        recipe.inputs.get_mut("main").unwrap().path = "data.h5".to_owned();
        recipe.inputs.get_mut("main").unwrap().dataset = "/temperature".to_owned();
        recipe.spatial_3d = Spatial3dRecipeSpec {
            x_axis: 2,
            y_axis: None,
            z_axis: None,
            hidden_axis: Some(0),
            pinned: 1,
            crop_start: vec![0, 0, 1, 1],
            crop_end: vec![1, 2, 3, 4],
            encoding: FigureEncoding::Stored,
            resolution_mode: ResolutionMode::Fixed,
            fixed_resolution: 50,
            opacity: 0.35,
            projection: Some(VolumeProjection::Yz),
            yaw: 12.0,
            pitch: -15.0,
            roll: 30.0,
            zoom: 1.5,
            pan: [0.1, -0.2],
            range: FigureRangeSpec {
                range_mode: FigureRangeMode::Custom,
                range_source: FigureRangeSource::Frozen,
                range_min: 250.0,
                range_max: 280.0,
                quartile_range: FigureQuartileRange::P2P98,
                logarithmic: true,
            },
            visibility: FigureVisibilitySpec {
                zero: false,
                fill: false,
                ..FigureVisibilitySpec::default()
            },
        };
        let plan = recipe.build_plan(workspace.path(), &|| false).unwrap();
        let settings = &plan.settings;
        let FigureConsumerRequest::Spatial3d(request) = plan.request else {
            panic!("expected a 3D request");
        };
        assert_eq!(request.slice.axes, [Some(2), Some(1), Some(3)]);
        assert_eq!(request.slice.hidden, Some(0));
        assert_eq!(request.slice.pinned, 1);
        assert_eq!(request.slice.ranges, vec![[0, 1], [0, 2], [1, 3], [1, 4]]);
        assert_eq!(request.encoding, ValueEncoding::Stored);
        let native_total = 3 * 3 * 4;
        assert_eq!(
            request.resolution,
            volume_view_resolution(
                ResolutionMode::Fixed,
                native_total,
                50,
                settings.volume_preview_max_voxels,
                settings.volume_preview_max_voxels_limit,
            )
        );
        assert!((request.opacity - 0.35).abs() < 1e-6);
        assert_eq!(
            request.rotation,
            VolumeRotation::from_euler(
                12.0_f32.to_radians(),
                (-15.0_f32).to_radians(),
                30.0_f32.to_radians(),
            )
        );
        assert_eq!(request.axis_corner, VolumeProjection::Yz.axis_corner());
        assert_eq!(request.zoom, 1.5);
        assert_eq!(request.pan, [0.1, -0.2]);
        assert_eq!(
            request.color_mode,
            ColorRangeMode::Custom {
                min: 250.0,
                max: 280.0,
            }
        );
        assert!(request.logarithmic);
        assert!(!request.visibility.zero);
        assert!(!request.visibility.fill);
        assert_eq!(request.visibility.encoding, ValueEncoding::Stored);
        assert_plan_roundtrip(&recipe, workspace.path());

        let mut automatic = recipe.clone();
        automatic.spatial_3d.pinned = -1;
        let plan = automatic.build_plan(workspace.path(), &|| false).unwrap();
        let FigureConsumerRequest::Spatial3d(request) = plan.request else {
            panic!("expected a 3D request");
        };
        assert_eq!(request.slice.pinned, plan.settings.pinned_default.index(2));

        let mut invalid = recipe.clone();
        invalid.spatial_3d.hidden_axis = None;
        assert!(invalid
            .build_plan(workspace.path(), &|| false)
            .err()
            .unwrap()
            .contains("hidden_axis"));

        let mut invalid = recipe.clone();
        invalid.spatial_3d.crop_end = vec![1, 2, 3, 5];
        assert!(invalid
            .build_plan(workspace.path(), &|| false)
            .err()
            .unwrap()
            .contains("crop"));

        let mut invalid = recipe.clone();
        invalid.spatial_3d.pinned = 2;
        assert!(invalid
            .build_plan(workspace.path(), &|| false)
            .err()
            .unwrap()
            .contains("pinned"));

        let mut invalid = recipe.clone();
        invalid.spatial_3d.zoom = f64::from(Settings::for_recipe().unwrap().volume_max_zoom) + 1.0;
        assert!(invalid
            .build_plan(workspace.path(), &|| false)
            .err()
            .unwrap()
            .contains("max_zoom"));

        let rgb_data = workspace.path().join("rgb.h5");
        write_hdf5(&rgb_data, "cube", &[3, 2, 2], &vec![0.5; 12]);
        let mut rgb_file = File::open(&rgb_data).unwrap();
        let derived = rgb_file
            .add_derived_view(h5jive_data::DerivedRecipe::rgb("/cube", [0, 1, 2]))
            .unwrap();
        let mut rgb_recipe = base_recipe(FigureRecipeKind::Spatial3d);
        rgb_recipe.inputs.get_mut("main").unwrap().path = "rgb.h5".to_owned();
        rgb_recipe.inputs.get_mut("main").unwrap().dataset = derived;
        rgb_recipe.spatial_3d.x_axis = 1;
        rgb_recipe.spatial_3d.hidden_axis = Some(0);
        assert!(rgb_recipe
            .build_plan(workspace.path(), &|| false)
            .err()
            .unwrap()
            .contains("RGB composites"));
    }

    #[test]
    fn figure_recipe_spatial_gui_snapshot_roundtrips_to_equivalent_plan() {
        let workspace = TempWorkspace::new("recipe-spatial-snapshot").unwrap();
        let data = workspace.path().join("data.h5");
        write_hdf5(
            &data,
            "temperature",
            &[2, 3, 4, 5],
            &(0..120)
                .map(|index| 250.0 + index as f64 * 0.25)
                .collect::<Vec<_>>(),
        );
        let recipe_dir = workspace.path().join("recipes");
        std::fs::create_dir_all(&recipe_dir).unwrap();
        let selection = Selection {
            file: 0,
            path: "/temperature".to_owned(),
        };
        let settings = Settings::for_screenshot("").unwrap();
        let mut app = test_app(
            vec![File::open(&data).unwrap()],
            std::slice::from_ref(&data),
            Some(selection.clone()),
            settings,
            ViewMode::Spatial3d,
        );
        app.refresh_selected_view();
        assert_eq!(app.pane.selection_key.as_ref(), Some(&selection));

        let shape = [2, 3, 4, 5];
        let slice = VolumeSlice {
            axes: [Some(2), Some(1), Some(3)],
            hidden: Some(0),
            pinned: 1,
            ranges: vec![[1, 1], [0, 2], [1, 3], [0, 4]],
        };
        app.pane.volume.draft_slice = Some(slice.clone());
        app.pane.volume.applied_slice = Some(slice.clone());
        app.pane.volume.resolution = ResolutionState::new(ResolutionMode::Fixed, 75);
        app.pane.volume.opacity = 0.35;
        app.pane.volume.log_scale = true;
        app.pane.volume.projection = Some(VolumeProjection::Yz);
        app.pane.volume.rotation = VolumeRotation::from_euler(0.7, 0.4, 0.2);
        app.pane.volume.zoom = 1.5;
        app.pane.volume.pan = [30.0, -15.0];
        app.pane.figure_rect = [10.0, 20.0, 400.0, 300.0];
        app.pane.value_visibility.encoding = ValueEncoding::Stored;
        app.pane.volume.visibility = ValueVisibility {
            encoding: ValueEncoding::Stored,
            zero: false,
            ..ValueVisibility::default()
        };
        let data_view = crate::core::load_volume_data(
            &app.session.files[0],
            "/temperature",
            &shape,
            &slice,
            64,
        )
        .unwrap();
        app.pane.volume.cache = Some((
            VolumeKey {
                version: app.dataset_version(0),
                file: 0,
                path: "/temperature".to_owned(),
                slice: slice.clone(),
                resolution: VolumeResolution::adaptive(64),
                rgb: None,
            },
            Ok(Arc::new(data_view)),
        ));
        assert!(app.figure_recipe_export_available());

        let recipe = FigureRecipe::from_app(&app, &recipe_dir, "spatial").unwrap();
        assert_eq!(recipe.kind, FigureRecipeKind::Spatial3d);
        assert_eq!(recipe.inputs["main"].path, "../data.h5");
        assert_eq!(recipe.spatial_3d.x_axis, 2);
        assert_eq!(recipe.spatial_3d.y_axis, Some(1));
        assert_eq!(recipe.spatial_3d.z_axis, Some(3));
        assert_eq!(recipe.spatial_3d.hidden_axis, Some(0));
        assert_eq!(recipe.spatial_3d.pinned, 1);
        assert_eq!(recipe.spatial_3d.crop_start, [1, 0, 1, 0]);
        assert_eq!(recipe.spatial_3d.crop_end, [1, 2, 3, 4]);
        assert_eq!(recipe.spatial_3d.encoding, FigureEncoding::Stored);
        assert_eq!(recipe.spatial_3d.resolution_mode, ResolutionMode::Fixed);
        assert_eq!(recipe.spatial_3d.fixed_resolution, 75);
        assert!((recipe.spatial_3d.opacity - 0.35).abs() < 1e-6);
        assert_eq!(recipe.spatial_3d.projection, Some(VolumeProjection::Yz));
        assert!((recipe.spatial_3d.yaw - f64::from(0.7_f32.to_degrees())).abs() < 1e-4);
        assert!((recipe.spatial_3d.pitch - f64::from(0.4_f32.to_degrees())).abs() < 1e-4);
        assert!((recipe.spatial_3d.roll - f64::from(0.2_f32.to_degrees())).abs() < 1e-4);
        assert!((recipe.spatial_3d.zoom - 1.5).abs() < 1e-6);
        assert!((recipe.spatial_3d.pan[0] - 0.1).abs() < 1e-6);
        assert!((recipe.spatial_3d.pan[1] + 0.05).abs() < 1e-6);
        assert!(recipe.spatial_3d.range.logarithmic);
        assert!(!recipe.spatial_3d.visibility.zero);
        assert_eq!(recipe.composition.title, "3D projection | H5Jive");
        assert_plan_roundtrip(&recipe, &recipe_dir);
    }

    #[test]
    fn figure_recipe_world_map_plan_builds_view_and_options() {
        let workspace = TempWorkspace::new("recipe-world-map-plan").unwrap();
        let data = workspace.path().join("data.h5");
        write_georeferenced_hdf5(
            &data,
            "temperature",
            &[2, 3, 4],
            &(0..24)
                .map(|index| 250.0 + index as f64)
                .collect::<Vec<_>>(),
        );
        let mut recipe = base_recipe(FigureRecipeKind::WorldMap);
        recipe.inputs.get_mut("main").unwrap().path = "data.h5".to_owned();
        recipe.inputs.get_mut("main").unwrap().dataset = "/temperature".to_owned();
        recipe.world_map = WorldMapRecipeSpec {
            time: 1,
            pinned: -1,
            encoding: FigureEncoding::Stored,
            resolution_mode: ResolutionMode::Fixed,
            fixed_resolution: 60,
            pixel_style: FigurePixelStyle::Outline,
            scan_filter: ScanFilter::Forward,
            opacity: 0.45,
            show_pics: false,
            grid_labels: false,
            auto_fit: false,
            center_longitude: 12.5,
            center_latitude: 45.0,
            zoom: 2.5,
            range: FigureRangeSpec {
                range_mode: FigureRangeMode::Custom,
                range_source: FigureRangeSource::Frozen,
                range_min: 250.0,
                range_max: 270.0,
                quartile_range: FigureQuartileRange::Q1Q3,
                logarithmic: true,
            },
            visibility: FigureVisibilitySpec {
                zero: false,
                fill: false,
                ..FigureVisibilitySpec::default()
            },
        };
        let plan = recipe.build_plan(workspace.path(), &|| false).unwrap();
        let map_max_zoom = plan.settings.map_max_zoom;
        let FigureConsumerRequest::WorldMap(request) = plan.request else {
            panic!("expected a world map request");
        };
        assert_eq!(request.shape, vec![2, 3, 4]);
        assert_eq!(request.time, Some(1));
        assert_eq!(request.pinned, 0);
        assert_eq!(request.pixel_style, FigurePixelStyle::Outline.live_index());
        assert_eq!(request.scan_filter, ScanFilter::Forward);
        assert!((request.opacity - 0.45).abs() < 1e-6);
        assert!(!request.show_pics);
        assert!(!request.grid_labels);
        assert_eq!(request.encoding, ValueEncoding::Stored);
        assert_eq!(
            request.color_mode,
            ColorRangeMode::Custom {
                min: 250.0,
                max: 270.0,
            }
        );
        assert!(request.logarithmic);
        assert!(!request.visibility.zero);
        assert!(!request.visibility.fill);
        assert_eq!(
            request.view,
            GeoFigureView::Map {
                auto_fit: false,
                center: [12.5, 45.0],
                zoom: 2.5,
                max_zoom: map_max_zoom,
            }
        );
        assert!(request.max_points > 0 && request.max_points <= 12);
        assert_plan_roundtrip(&recipe, workspace.path());

        let mut automatic = recipe.clone();
        automatic.world_map.auto_fit = true;
        automatic.world_map.time = -1;
        automatic.world_map.pinned = -1;
        let plan = automatic.build_plan(workspace.path(), &|| false).unwrap();
        let FigureConsumerRequest::WorldMap(request) = plan.request else {
            panic!("expected a world map request");
        };
        assert_eq!(request.time, None);
        assert!(request.max_points > 12);
        assert!(matches!(
            request.view,
            GeoFigureView::Map { auto_fit: true, .. }
        ));

        let mut invalid = recipe.clone();
        invalid.world_map.zoom = f64::from(map_max_zoom) + 1.0;
        assert!(invalid
            .build_plan(workspace.path(), &|| false)
            .err()
            .unwrap()
            .contains("max_zoom"));

        let mut invalid = recipe.clone();
        invalid.world_map.time = 2;
        assert!(invalid
            .build_plan(workspace.path(), &|| false)
            .err()
            .unwrap()
            .contains("leading dimension"));

        let mut invalid = recipe.clone();
        invalid.world_map.pinned = 0;
        assert!(invalid
            .build_plan(workspace.path(), &|| false)
            .err()
            .unwrap()
            .contains("trailing spectral dimension"));

        let plain = workspace.path().join("plain.h5");
        write_hdf5(&plain, "temperature", &[2, 3], &vec![1.0; 6]);
        let mut invalid = base_recipe(FigureRecipeKind::WorldMap);
        invalid.inputs.get_mut("main").unwrap().path = "plain.h5".to_owned();
        invalid.inputs.get_mut("main").unwrap().dataset = "/temperature".to_owned();
        assert!(invalid
            .build_plan(workspace.path(), &|| false)
            .err()
            .unwrap()
            .contains("geographic latitude and longitude"));

        let flat = workspace.path().join("flat.h5");
        write_hdf5(&flat, "temperature", &[4], &[1.0, 2.0, 3.0, 4.0]);
        invalid.inputs.get_mut("main").unwrap().path = "flat.h5".to_owned();
        assert!(invalid
            .build_plan(workspace.path(), &|| false)
            .err()
            .unwrap()
            .contains("two to four dimensions"));

        let rgb_data = workspace.path().join("rgb.h5");
        write_georeferenced_hdf5(&rgb_data, "cube", &[3, 3, 4], &vec![0.5; 36]);
        let mut rgb_file = File::open(&rgb_data).unwrap();
        let derived = rgb_file
            .add_derived_view(h5jive_data::DerivedRecipe::rgb("/cube", [0, 1, 2]))
            .unwrap();
        let mut rgb_recipe = base_recipe(FigureRecipeKind::WorldMap);
        rgb_recipe.inputs.get_mut("main").unwrap().path = "rgb.h5".to_owned();
        rgb_recipe.inputs.get_mut("main").unwrap().dataset = derived;
        rgb_recipe.world_map.time = 0;
        assert!(rgb_recipe
            .build_plan(workspace.path(), &|| false)
            .err()
            .unwrap()
            .contains("RGB composites"));
        rgb_recipe.world_map.time = -1;
        rgb_recipe.world_map.pinned = 0;
        assert!(rgb_recipe
            .build_plan(workspace.path(), &|| false)
            .err()
            .unwrap()
            .contains("RGB composites"));
        rgb_recipe.world_map.pinned = -1;
        let plan = rgb_recipe.build_plan(workspace.path(), &|| false).unwrap();
        let FigureConsumerRequest::WorldMap(request) = plan.request else {
            panic!("expected an RGB world map request");
        };
        assert!(request.rgb);
        assert_eq!(request.shape, vec![3, 4]);
        assert_eq!(request.time, None);
        assert_eq!(request.pinned, 0);
        assert_eq!(request.encoding, ValueEncoding::Physical);
    }

    #[test]
    fn figure_recipe_globe_plan_builds_camera_and_options() {
        let workspace = TempWorkspace::new("recipe-globe-plan").unwrap();
        let data = workspace.path().join("data.h5");
        write_georeferenced_hdf5(
            &data,
            "temperature",
            &[2, 3, 4, 2],
            &(0..48)
                .map(|index| 250.0 + index as f64)
                .collect::<Vec<_>>(),
        );
        let mut recipe = base_recipe(FigureRecipeKind::Globe);
        recipe.inputs.get_mut("main").unwrap().path = "data.h5".to_owned();
        recipe.inputs.get_mut("main").unwrap().dataset = "/temperature".to_owned();
        recipe.globe = GlobeRecipeSpec {
            time: 1,
            pinned: 1,
            encoding: FigureEncoding::Stored,
            resolution_mode: ResolutionMode::Fixed,
            fixed_resolution: 50,
            pixel_style: FigurePixelStyle::Points,
            scan_filter: ScanFilter::Backward,
            opacity: 0.6,
            show_pics: false,
            grid_labels: false,
            auto_fit: false,
            yaw: 30.0,
            pitch: 20.0,
            zoom: 1.8,
            range: FigureRangeSpec {
                range_mode: FigureRangeMode::Custom,
                range_source: FigureRangeSource::Frozen,
                range_min: 250.0,
                range_max: 270.0,
                quartile_range: FigureQuartileRange::P2P98,
                logarithmic: true,
            },
            visibility: FigureVisibilitySpec {
                zero: false,
                fill: false,
                ..FigureVisibilitySpec::default()
            },
        };
        let plan = recipe.build_plan(workspace.path(), &|| false).unwrap();
        let globe_zoom_min = plan.settings.globe_zoom_min;
        let globe_zoom_max = plan.settings.globe_zoom_max;
        let FigureConsumerRequest::Globe(request) = plan.request else {
            panic!("expected a globe request");
        };
        assert_eq!(request.shape, vec![2, 3, 4, 2]);
        assert_eq!(request.time, Some(1));
        assert_eq!(request.pinned, 1);
        assert_eq!(request.pixel_style, FigurePixelStyle::Points.live_index());
        assert_eq!(request.scan_filter, ScanFilter::Backward);
        assert!((request.opacity - 0.6).abs() < 1e-6);
        assert!(!request.show_pics);
        assert!(!request.grid_labels);
        assert_eq!(request.encoding, ValueEncoding::Stored);
        assert_eq!(
            request.color_mode,
            ColorRangeMode::Custom {
                min: 250.0,
                max: 270.0,
            }
        );
        assert!(request.logarithmic);
        assert!(!request.visibility.zero);
        assert!(!request.visibility.fill);
        assert_eq!(
            request.view,
            GeoFigureView::Globe {
                auto_fit: false,
                yaw: 30.0_f64.to_radians() as f32,
                pitch: 20.0_f64.to_radians() as f32,
                zoom: 1.8,
                zoom_min: globe_zoom_min,
                zoom_max: globe_zoom_max,
            }
        );
        assert!(request.max_points > 0 && request.max_points <= 12);
        assert_plan_roundtrip(&recipe, workspace.path());

        let mut automatic = recipe.clone();
        automatic.globe.auto_fit = true;
        automatic.globe.pinned = -1;
        let plan = automatic.build_plan(workspace.path(), &|| false).unwrap();
        let pinned_default = plan.settings.globe_pinned_default.index(2);
        let FigureConsumerRequest::Globe(request) = plan.request else {
            panic!("expected a globe request");
        };
        assert_eq!(request.pinned, pinned_default);
        assert!(matches!(
            request.view,
            GeoFigureView::Globe { auto_fit: true, .. }
        ));

        let mut invalid = recipe.clone();
        invalid.globe.zoom = f64::from(globe_zoom_max) + 1.0;
        assert!(invalid
            .build_plan(workspace.path(), &|| false)
            .err()
            .unwrap()
            .contains("runtime viewer.views.globe range"));
        let mut invalid = recipe.clone();
        invalid.globe.zoom = f64::from(globe_zoom_min) * 0.5;
        assert!(invalid
            .build_plan(workspace.path(), &|| false)
            .err()
            .unwrap()
            .contains("runtime viewer.views.globe range"));

        let mut invalid = recipe.clone();
        invalid.globe.pinned = 2;
        assert!(invalid
            .build_plan(workspace.path(), &|| false)
            .err()
            .unwrap()
            .contains("trailing dimension"));

        let mut invalid = recipe.clone();
        invalid.globe.time = 2;
        assert!(invalid
            .build_plan(workspace.path(), &|| false)
            .err()
            .unwrap()
            .contains("leading dimension"));
    }

    #[test]
    fn figure_recipe_world_map_gui_snapshot_roundtrips_to_equivalent_plan() {
        let workspace = TempWorkspace::new("recipe-world-map-snapshot").unwrap();
        let data = workspace.path().join("data.h5");
        write_georeferenced_hdf5(
            &data,
            "temperature",
            &[2, 3, 4],
            &(0..24)
                .map(|index| 250.0 + index as f64)
                .collect::<Vec<_>>(),
        );
        let recipe_dir = workspace.path().join("recipes");
        std::fs::create_dir_all(&recipe_dir).unwrap();
        let selection = Selection {
            file: 0,
            path: "/temperature".to_owned(),
        };
        let mut app = test_app(
            vec![File::open(&data).unwrap()],
            std::slice::from_ref(&data),
            Some(selection.clone()),
            Settings::for_screenshot("").unwrap(),
            ViewMode::WorldMap,
        );
        app.refresh_selected_view();
        assert_eq!(app.pane.selection_key.as_ref(), Some(&selection));
        app.pane.geo.map_auto_fit_pending = true;
        assert!(!app.figure_recipe_export_available());
        let error = FigureRecipe::from_app(&app, &recipe_dir, "map").unwrap_err();
        assert!(error.contains("map is still loading or fitting"), "{error}");
        app.pane.geo.map_auto_fit_pending = false;
        app.pane.geo.map_controls.applied = GeoViewOptions {
            time: Some(1),
            pinned: 0,
            pixel_style: 1,
            scan_filter: ScanFilter::Forward,
            opacity: 0.55,
            show_pics: false,
        };
        app.pane.geo.map_viewport = MapViewport {
            center: [12.5, 45.0],
            zoom: 2.5,
        };
        app.pane.geo.resolution = ResolutionState::new(ResolutionMode::Fixed, 65);
        app.pane.geo.map_colorbar = ColorbarState::from_mode(ColorRangeMode::Custom {
            min: 250.0,
            max: 270.0,
        });
        app.pane.geo.map_log_scale = true;
        app.settings.map_grid_labels = false;
        app.pane.geo.visibility.zero = false;
        app.pane.value_visibility.encoding = ValueEncoding::Stored;
        assert!(app.figure_recipe_export_available());

        let recipe = FigureRecipe::from_app(&app, &recipe_dir, "map").unwrap();
        assert_eq!(recipe.kind, FigureRecipeKind::WorldMap);
        assert_eq!(recipe.inputs["main"].path, "../data.h5");
        assert_eq!(recipe.inputs["main"].dataset, "/temperature");
        assert_eq!(recipe.world_map.time, 1);
        assert_eq!(recipe.world_map.pinned, -1);
        assert_eq!(recipe.world_map.encoding, FigureEncoding::Stored);
        assert_eq!(recipe.world_map.resolution_mode, ResolutionMode::Fixed);
        assert_eq!(recipe.world_map.fixed_resolution, 65);
        assert_eq!(recipe.world_map.pixel_style, FigurePixelStyle::Outline);
        assert_eq!(recipe.world_map.scan_filter, ScanFilter::Forward);
        assert!((recipe.world_map.opacity - 0.55).abs() < 1e-6);
        assert!(!recipe.world_map.show_pics);
        assert!(!recipe.world_map.grid_labels);
        assert!(!recipe.world_map.auto_fit);
        assert!((recipe.world_map.center_longitude - 12.5).abs() < 1e-6);
        assert!((recipe.world_map.center_latitude - 45.0).abs() < 1e-6);
        assert!((recipe.world_map.zoom - 2.5).abs() < 1e-6);
        assert_eq!(recipe.world_map.range.range_mode, FigureRangeMode::Custom);
        assert_eq!(
            recipe.world_map.range.range_source,
            FigureRangeSource::Frozen
        );
        assert_eq!(recipe.world_map.range.range_min, 250.0);
        assert_eq!(recipe.world_map.range.range_max, 270.0);
        assert!(recipe.world_map.range.logarithmic);
        assert!(!recipe.world_map.visibility.zero);
        assert_eq!(recipe.composition.title, "World map | H5Jive");
        assert_plan_roundtrip(&recipe, &recipe_dir);
    }

    #[test]
    fn figure_recipe_globe_gui_snapshot_roundtrips_to_equivalent_plan() {
        let workspace = TempWorkspace::new("recipe-globe-snapshot").unwrap();
        let data = workspace.path().join("data.h5");
        write_georeferenced_hdf5(
            &data,
            "temperature",
            &[2, 3, 4, 2],
            &(0..48)
                .map(|index| 250.0 + index as f64)
                .collect::<Vec<_>>(),
        );
        let recipe_dir = workspace.path().join("recipes");
        std::fs::create_dir_all(&recipe_dir).unwrap();
        let selection = Selection {
            file: 0,
            path: "/temperature".to_owned(),
        };
        let mut app = test_app(
            vec![File::open(&data).unwrap()],
            std::slice::from_ref(&data),
            Some(selection.clone()),
            Settings::for_screenshot("").unwrap(),
            ViewMode::Globe,
        );
        app.refresh_selected_view();
        assert_eq!(app.pane.selection_key.as_ref(), Some(&selection));
        app.pane.geo.globe_auto_center_pending = true;
        assert!(!app.figure_recipe_export_available());
        let error = FigureRecipe::from_app(&app, &recipe_dir, "globe").unwrap_err();
        assert!(
            error.contains("globe is still loading or centering"),
            "{error}"
        );
        app.pane.geo.globe_auto_center_pending = false;
        app.pane.geo.globe_controls.applied = GeoViewOptions {
            time: Some(1),
            pinned: 1,
            pixel_style: 0,
            scan_filter: ScanFilter::Backward,
            opacity: 0.7,
            show_pics: false,
        };
        app.pane.geo.globe_yaw = 0.5;
        app.pane.geo.globe_pitch = 0.25;
        app.pane.geo.globe_zoom = 1.75;
        app.pane.geo.globe_rotation = None;
        app.pane.geo.resolution = ResolutionState::new(ResolutionMode::Fixed, 55);
        app.pane.geo.globe_colorbar = ColorbarState::from_mode(ColorRangeMode::Custom {
            min: 260.0,
            max: 280.0,
        });
        app.pane.geo.globe_log_scale = true;
        app.settings.map_grid_labels = false;
        app.pane.geo.visibility.zero = false;
        app.pane.value_visibility.encoding = ValueEncoding::Stored;
        assert!(app.figure_recipe_export_available());

        let recipe = FigureRecipe::from_app(&app, &recipe_dir, "globe").unwrap();
        assert_eq!(recipe.kind, FigureRecipeKind::Globe);
        assert_eq!(recipe.inputs["main"].path, "../data.h5");
        assert_eq!(recipe.inputs["main"].dataset, "/temperature");
        assert_eq!(recipe.globe.time, 1);
        assert_eq!(recipe.globe.pinned, 1);
        assert_eq!(recipe.globe.encoding, FigureEncoding::Stored);
        assert_eq!(recipe.globe.resolution_mode, ResolutionMode::Fixed);
        assert_eq!(recipe.globe.fixed_resolution, 55);
        assert_eq!(recipe.globe.pixel_style, FigurePixelStyle::Points);
        assert_eq!(recipe.globe.scan_filter, ScanFilter::Backward);
        assert!((recipe.globe.opacity - 0.7).abs() < 1e-6);
        assert!(!recipe.globe.show_pics);
        assert!(!recipe.globe.grid_labels);
        assert!(!recipe.globe.auto_fit);
        assert!((recipe.globe.yaw - f64::from(0.5_f32.to_degrees())).abs() < 1e-4);
        assert!((recipe.globe.pitch - f64::from(0.25_f32.to_degrees())).abs() < 1e-4);
        assert!((recipe.globe.zoom - 1.75).abs() < 1e-6);
        assert_eq!(recipe.globe.range.range_mode, FigureRangeMode::Custom);
        assert_eq!(recipe.globe.range.range_source, FigureRangeSource::Frozen);
        assert_eq!(recipe.globe.range.range_min, 260.0);
        assert_eq!(recipe.globe.range.range_max, 280.0);
        assert!(recipe.globe.range.logarithmic);
        assert!(!recipe.globe.visibility.zero);
        assert_eq!(recipe.composition.title, "Globe | H5Jive");
        assert_plan_roundtrip(&recipe, &recipe_dir);
    }

    #[test]
    fn figure_recipe_pending_states_explain_before_writing() {
        let workspace = TempWorkspace::new("recipe-pending").unwrap();
        let data = workspace.path().join("data.h5");
        write_hdf5(&data, "temperature", &[6, 8], &vec![0.0; 48]);
        let recipe_dir = workspace.path();
        let selection = Selection {
            file: 0,
            path: "/temperature".to_owned(),
        };

        let mut app = test_app(
            vec![File::open(&data).unwrap()],
            std::slice::from_ref(&data),
            Some(selection.clone()),
            Settings::for_screenshot("").unwrap(),
            ViewMode::Slice2d,
        );
        assert!(app.figure_recipe_export_supported());
        assert!(!app.figure_recipe_export_available());
        let error = FigureRecipe::from_app(&app, recipe_dir, "scalar").unwrap_err();
        assert!(error.contains("not ready"), "{error}");

        app.pane.view = ViewMode::Data;
        assert!(!app.figure_recipe_export_supported());
        app.pane.view = ViewMode::Slice2d;
        app.workspace.dual_view = Some(DualViewState {
            active: 0,
            inactive: None,
            selections: [None, None],
            mode: DualViewMode::Split,
            mirror_file: 0,
        });
        assert!(!app.figure_recipe_export_supported());
        let error = FigureRecipe::from_app(&app, recipe_dir, "scalar").unwrap_err();
        assert!(error.contains("dual view"), "{error}");
        app.workspace.dual_view = None;
        app.session.selection = None;
        assert!(!app.figure_recipe_export_supported());

        let mut app = test_app(
            vec![File::open(&data).unwrap()],
            std::slice::from_ref(&data),
            Some(selection),
            Settings::for_screenshot("").unwrap(),
            ViewMode::Slice2d,
        );
        app.refresh_selected_view();
        app.session.pending_export = Some(PendingExport::for_figure_test(
            workspace.path().join("unused.png"),
        ));
        let error = FigureRecipe::from_app(&app, recipe_dir, "scalar").unwrap_err();
        assert!(error.contains("current export to finish"), "{error}");

        let rgb_data = workspace.path().join("rgb.h5");
        write_hdf5(&rgb_data, "cube", &[3, 6, 8], &vec![0.5; 3 * 6 * 8]);
        let mut rgb_file = File::open(&rgb_data).unwrap();
        let derived = rgb_file
            .add_derived_view(h5jive_data::DerivedRecipe::rgb("/cube", [0, 1, 2]))
            .unwrap();
        let rgb_selection = Selection {
            file: 0,
            path: derived,
        };
        let mut app = test_app(
            vec![rgb_file],
            std::slice::from_ref(&rgb_data),
            Some(rgb_selection),
            Settings::for_screenshot("").unwrap(),
            ViewMode::Slice2d,
        );
        app.refresh_selected_view();
        assert!(!app.figure_recipe_export_available());
        let error = FigureRecipe::from_app(&app, recipe_dir, "rgb").unwrap_err();
        assert!(error.contains("RGB composite"), "{error}");

        let left_path = workspace.path().join("left.h5");
        let right_path = workspace.path().join("right.h5");
        write_hdf5(&left_path, "plane", &[6, 8], &vec![1.0; 48]);
        write_hdf5(&right_path, "plane", &[6, 8], &vec![2.0; 48]);
        let mut app = test_app(
            vec![
                File::open(&left_path).unwrap(),
                File::open(&right_path).unwrap(),
            ],
            &[left_path, right_path],
            None,
            Settings::for_screenshot("").unwrap(),
            ViewMode::Slice2d,
        );
        app.workspace.workspace_mode = WorkspaceMode::PluginLab;
        app.workspace
            .plugins
            .select_plugin_for_test("value_comparison");
        assert!(app.figure_recipe_export_supported());
        assert!(!app.figure_recipe_export_available());
        let error = FigureRecipe::from_app(&app, recipe_dir, "comparison").unwrap_err();
        assert!(error.contains("value comparison preview"), "{error}");
    }

    #[test]
    fn figure_recipe_staged_publication_refuses_overwrite() {
        let workspace = TempWorkspace::new("recipe-publish").unwrap();
        let path = workspace.path().join("figure.dip");
        publish_recipe_file(&path, "format = \"h5jive.figure\"\n").unwrap();
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "format = \"h5jive.figure\"\n"
        );
        let error = publish_recipe_file(&path, "format = \"replacement\"\n").unwrap_err();
        assert!(error.contains("Could not publish recipe"), "{error}");
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "format = \"h5jive.figure\"\n"
        );
        let leftovers = std::fs::read_dir(workspace.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect::<Vec<_>>();
        assert_eq!(leftovers, vec![path.file_name().unwrap().to_string_lossy()]);
    }

    #[test]
    fn figure_recipe_export_names_keep_only_the_dip_extension() {
        assert_eq!(
            exported_recipe_filename("temperature", "3d-projection"),
            "h5jive-temperature-3d-projection-recipe.dip"
        );
        assert_eq!(
            recipe_output_name(Path::new("h5jive-temperature-recipe.dip"), "png"),
            "h5jive-temperature-recipe.png"
        );
        assert_eq!(
            recipe_output_name(Path::new("h5jive-temperature-recipe.png.dip"), "png"),
            "h5jive-temperature-recipe.png"
        );
        assert_eq!(
            recipe_output_name(Path::new("h5jive-temperature-recipe.pdf.dip"), "png"),
            "h5jive-temperature-recipe.pdf"
        );
        assert_eq!(
            recipe_output_name(Path::new("temperature.v1.dip"), "pdf"),
            "temperature.v1.pdf"
        );
    }
}
