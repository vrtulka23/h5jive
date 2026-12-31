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
use std::ops::{Deref, DerefMut};
use std::path::{Component, Path, PathBuf};

pub(crate) const RECIPE_FORMAT: &str = "h5jive.figure";
pub(crate) const RECIPE_VERSION: i64 = 1;
const MAX_RECIPE_FRAMEBUFFER_PIXELS: u64 = 64 * 1024 * 1024;
const MAX_RGB_TEXTURE_DIMENSION: usize = 8192;

include!(concat!(env!("OUT_DIR"), "/compiled_recipe_schemas.rs"));

mod parsing;
mod planning;
mod serialization;
mod snapshot;
mod ui;
mod validation;

use planning::*;
use snapshot::*;
use validation::*;

pub(crate) use planning::{compose_rendered_figure, resolve_recipe_input_path};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FigureRecipeKind {
    Scalar2d,
    Rgb,
    ValueComparison,
    Profile1d,
    Plot1d,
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
            Self::Plot1d => "plot_1d",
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
            "plot_1d" => Ok(Self::Plot1d),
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

impl Default for FigureRangeSpec {
    fn default() -> Self {
        Self {
            range_mode: FigureRangeMode::Auto,
            range_source: FigureRangeSource::Recomputed,
            range_min: 0.0,
            range_max: 1.0,
            quartile_range: FigureQuartileRange::Q1Q3,
            logarithmic: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct FigureViewportSpec {
    pub(crate) limits: Vec<f64>,
    pub(crate) x_inverted: bool,
    pub(crate) y_inverted: bool,
}

impl Default for FigureViewportSpec {
    fn default() -> Self {
        Self {
            limits: Vec::new(),
            x_inverted: false,
            y_inverted: true,
        }
    }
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
pub(crate) struct HeatmapRecipeSpec {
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
pub(crate) struct Scalar2dRecipeSpec {
    pub(crate) heatmap: HeatmapRecipeSpec,
    pub(crate) range_scan: FigureRangeScan,
}

impl Deref for Scalar2dRecipeSpec {
    type Target = HeatmapRecipeSpec;

    fn deref(&self) -> &Self::Target {
        &self.heatmap
    }
}

impl DerefMut for Scalar2dRecipeSpec {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.heatmap
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct RgbRecipeSpec {
    pub(crate) bounds: Vec<usize>,
    pub(crate) grid: Vec<usize>,
    pub(crate) display: RgbDisplayPreference,
    pub(crate) stretch_sample_budget: usize,
    pub(crate) show_missing: bool,
    pub(crate) viewport: FigureViewportSpec,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ValueComparisonRecipeSpec {
    pub(crate) mode: h5jive_data::ComparisonMode,
    pub(crate) heatmap: HeatmapRecipeSpec,
    pub(crate) operation: ValueComparisonOperation,
}

impl Deref for ValueComparisonRecipeSpec {
    type Target = HeatmapRecipeSpec;

    fn deref(&self) -> &Self::Target {
        &self.heatmap
    }
}

impl DerefMut for ValueComparisonRecipeSpec {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.heatmap
    }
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
pub(crate) struct GeoRecipeSpec {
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
    pub(crate) zoom: f64,
    pub(crate) range: FigureRangeSpec,
    pub(crate) visibility: FigureVisibilitySpec,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct WorldMapRecipeSpec {
    pub(crate) geo: GeoRecipeSpec,
    pub(crate) center_longitude: f64,
    pub(crate) center_latitude: f64,
}

impl Deref for WorldMapRecipeSpec {
    type Target = GeoRecipeSpec;

    fn deref(&self) -> &Self::Target {
        &self.geo
    }
}

impl DerefMut for WorldMapRecipeSpec {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.geo
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct GlobeRecipeSpec {
    pub(crate) geo: GeoRecipeSpec,
    pub(crate) yaw: f64,
    pub(crate) pitch: f64,
}

impl Deref for GlobeRecipeSpec {
    type Target = GeoRecipeSpec;

    fn deref(&self) -> &Self::Target {
        &self.geo
    }
}

impl DerefMut for GlobeRecipeSpec {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.geo
    }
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
    pub(crate) plot_1d: PlotSpec,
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

#[cfg(test)]
mod tests;
