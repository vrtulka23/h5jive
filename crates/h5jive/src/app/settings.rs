use super::*;
use crate::platform::directories::{system_pictures_directory, user_home_directory};
use serde::{Deserialize, Serialize};

mod overrides;
mod packaged;
mod paths;
mod view_defaults;

use overrides::*;
use packaged::*;
use paths::*;
use view_defaults::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum WorkspaceMode {
    DatasetBrowser,
    DataInspector,
    PluginLab,
}
impl WorkspaceMode {
    pub(super) const ALL: [Self; 3] = [Self::DatasetBrowser, Self::DataInspector, Self::PluginLab];
    pub(super) fn title(self) -> &'static str {
        match self {
            Self::DatasetBrowser => "Dataset browser",
            Self::DataInspector => "Data inspector",
            Self::PluginLab => "Plugin Lab",
        }
    }
}

pub(super) fn parse_graphics_backend(key: &str) -> Option<wgpu::Backends> {
    match key {
        "auto" => None,
        "metal" => Some(wgpu::Backends::METAL),
        "vulkan" => Some(wgpu::Backends::VULKAN),
        "gl" => Some(wgpu::Backends::GL),
        "vulkan,gl" => Some(wgpu::Backends::VULKAN | wgpu::Backends::GL),
        _ => unreachable!("DIPL validates viewer.graphics backend options"),
    }
}

pub(super) fn default_wgpu_backends(
    forwarded_x11: bool,
    forwarded_backend: wgpu::Backends,
) -> wgpu::Backends {
    #[cfg(target_os = "linux")]
    {
        // SSH forwards X11 windows. Allow the configured backends to try an
        // adapter that the remote host can actually use for that display.
        if forwarded_x11 {
            return forwarded_backend;
        }
        return wgpu::Backends::VULKAN | wgpu::Backends::GL;
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (forwarded_x11, forwarded_backend);
        wgpu::Backends::PRIMARY
    }
}

pub(super) fn is_forwarded_x11() -> bool {
    let wayland = ["WAYLAND_DISPLAY", "WAYLAND_SOCKET"]
        .iter()
        .any(|name| env::var_os(name).is_some_and(|value| !value.is_empty()));
    let ssh_session = ["SSH_CONNECTION", "SSH_CLIENT"]
        .iter()
        .any(|name| env::var_os(name).is_some_and(|value| !value.is_empty()));
    forwarded_x11_from_env(
        cfg!(target_os = "linux"),
        env::var("DISPLAY").ok().as_deref(),
        wayland,
        ssh_session,
    )
}

fn forwarded_x11_from_env(
    linux: bool,
    display: Option<&str>,
    wayland: bool,
    ssh_session: bool,
) -> bool {
    if !linux || wayland {
        return false;
    }
    let Some(display) = display.filter(|display| !display.is_empty()) else {
        return false;
    };
    let loopback_display = display.starts_with("localhost:")
        || display.starts_with("127.0.0.1:")
        || display.starts_with("[::1]:");
    loopback_display || ssh_session
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ViewMode {
    Spatial3d,
    Slice2d,
    Profiles1d,
    WorldMap,
    Globe,
    Data,
    Metadata,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ColorRangePreference {
    Auto,
    Quartile,
    Fixed,
}

impl ColorRangePreference {
    pub(super) fn from_key(key: &str) -> Option<Self> {
        match key {
            "auto" => Some(Self::Auto),
            "quart" => Some(Self::Quartile),
            "fixed" => Some(Self::Fixed),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum QuartileRangePreference {
    Quartiles,
    Percentiles2To98,
}

impl QuartileRangePreference {
    pub(super) fn from_key(key: &str) -> Option<Self> {
        match key {
            "q1_q3" => Some(Self::Quartiles),
            "p2_p98" => Some(Self::Percentiles2To98),
            _ => None,
        }
    }

    pub(super) fn key(self) -> &'static str {
        match self {
            Self::Quartiles => "q1_q3",
            Self::Percentiles2To98 => "p2_p98",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PreferredColorRange {
    Full,
    Percentiles2To98,
    Quartiles,
}

impl PreferredColorRange {
    pub(super) const ALL: [Self; 3] = [Self::Full, Self::Percentiles2To98, Self::Quartiles];

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Full => "Full",
            Self::Percentiles2To98 => "2%-98%",
            Self::Quartiles => "Q1-Q3",
        }
    }

    pub(super) fn range_mode_key(self) -> &'static str {
        match self {
            Self::Full => "auto",
            Self::Percentiles2To98 | Self::Quartiles => "quart",
        }
    }

    pub(super) fn quartile_range(self) -> Option<QuartileRangePreference> {
        match self {
            Self::Full => None,
            Self::Percentiles2To98 => Some(QuartileRangePreference::Percentiles2To98),
            Self::Quartiles => Some(QuartileRangePreference::Quartiles),
        }
    }
}

impl QuantileRanges {
    pub(in crate::app) fn for_quartile_preference(
        self,
        preference: QuartileRangePreference,
    ) -> Option<(f64, f64)> {
        match preference {
            QuartileRangePreference::Quartiles => self.quartiles,
            QuartileRangePreference::Percentiles2To98 => self.percentiles,
        }
    }

    pub(in crate::app) fn for_preferred_range(
        self,
        preference: PreferredColorRange,
    ) -> Option<(f64, f64)> {
        match preference {
            PreferredColorRange::Full => None,
            PreferredColorRange::Percentiles2To98 => self.percentiles,
            PreferredColorRange::Quartiles => self.quartiles,
        }
    }
}

impl ViewMode {
    pub(super) const ALL: [Self; 7] = [
        Self::Spatial3d,
        Self::Slice2d,
        Self::Profiles1d,
        Self::WorldMap,
        Self::Globe,
        Self::Data,
        Self::Metadata,
    ];
    pub(super) fn key(self) -> &'static str {
        match self {
            Self::Spatial3d => "spatial_3d",
            Self::Slice2d => "slice_2d",
            Self::Profiles1d => "profiles_1d",
            Self::WorldMap => "world_map",
            Self::Globe => "globe",
            Self::Data => "data",
            Self::Metadata => "metadata",
        }
    }
    pub(super) fn title(self) -> &'static str {
        match self {
            Self::Spatial3d => "3D projection",
            Self::Slice2d => "2D slice",
            Self::Profiles1d => "1D profiles",
            Self::WorldMap => "World map",
            Self::Globe => "Globe",
            Self::Data => "Data",
            Self::Metadata => "Metadata",
        }
    }
    pub(super) fn requires_array_dataset(self) -> bool {
        matches!(self, Self::Spatial3d | Self::Slice2d | Self::Profiles1d)
    }
    pub(super) fn available_for(
        self,
        has_selection: bool,
        has_dataset: bool,
        has_array_dataset: bool,
        has_geo_source: bool,
        rgb_composite: bool,
    ) -> bool {
        match self {
            Self::Metadata => has_selection,
            Self::WorldMap | Self::Globe => has_geo_source,
            Self::Slice2d => has_array_dataset,
            Self::Spatial3d | Self::Profiles1d => has_array_dataset && !rgb_composite,
            Self::Data => has_dataset,
        }
    }
    pub(super) fn description(self) -> &'static str {
        match self {
            Self::Spatial3d => "Interactive voxel preview",
            Self::Slice2d => "Heat map view",
            Self::Profiles1d => "Line profile view",
            Self::WorldMap => "Flat world map view",
            Self::Globe => "Rotatable geospatial globe",
            Self::Data => "Dataset values and metadata",
            Self::Metadata => "Inspect and edit attributes",
        }
    }
    pub(super) fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|mode| mode.key() == key)
    }
}

#[derive(Clone)]
pub(super) struct Palette {
    pub(super) background: [f32; 4],
    pub(super) panel: [f32; 4],
    pub(super) border: [f32; 4],
    pub(super) table_row_alt: [f32; 4],
    pub(super) muted: [f32; 4],
    pub(super) text: [f32; 4],
    pub(super) accent: [f32; 4],
    pub(super) status_same: [f32; 4],
    pub(super) status_different: [f32; 4],
    pub(super) pics_region: [f32; 4],
    pub(super) notice_info: [f32; 4],
    pub(super) notice_success: [f32; 4],
    pub(super) notice_warning: [f32; 4],
    pub(super) notice_error: [f32; 4],
    pub(super) splitter_idle: [f32; 4],
    pub(super) splitter_active: [f32; 4],
    pub(super) heatmap_low: [f32; 4],
    pub(super) heatmap_mid: [f32; 4],
    pub(super) heatmap_high: [f32; 4],
    pub(super) series: [[f32; 4]; 6],
    pub(super) nan: [f32; 4],
    pub(super) positive_inf: [f32; 4],
    pub(super) negative_inf: [f32; 4],
    pub(super) fill: [f32; 4],
    pub(super) view_idle: [f32; 4],
    pub(super) view_hover: [f32; 4],
    pub(super) view_selected: [f32; 4],
    pub(super) view_stroke: [f32; 4],
    pub(super) view_border_idle: [f32; 4],
    pub(super) view_border_selected: [f32; 4],
    pub(super) box_alpha: f32,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ColormapPreset {
    Theme,
    Viridis,
    Plasma,
    Cividis,
    RdBu,
    Spectral,
    Greys,
}
impl ColormapPreset {
    pub(super) fn from_key(key: &str) -> Option<Self> {
        match key {
            "theme" => Some(Self::Theme),
            "viridis" => Some(Self::Viridis),
            "plasma" => Some(Self::Plasma),
            "cividis" => Some(Self::Cividis),
            "rdbu" => Some(Self::RdBu),
            "spectral" => Some(Self::Spectral),
            "greys" | "grayscale" => Some(Self::Greys),
            _ => None,
        }
    }

    pub(super) fn key(self) -> &'static str {
        match self {
            Self::Theme => "theme",
            Self::Viridis => "viridis",
            Self::Plasma => "plasma",
            Self::Cividis => "cividis",
            Self::RdBu => "rdbu",
            Self::Spectral => "spectral",
            Self::Greys => "greys",
        }
    }

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Theme => "Theme colors",
            Self::Viridis => "Viridis",
            Self::Plasma => "Plasma",
            Self::Cividis => "Cividis (colorblind-safe)",
            Self::RdBu => "RdBu (diverging)",
            Self::Spectral => "Spectral",
            Self::Greys => "Greys",
        }
    }

    fn stops(self) -> Option<&'static [[f32; 4]]> {
        match self {
            Self::Theme => None,
            Self::Viridis => Some(&viridis_stops::COLORS),
            Self::Plasma => Some(&plasma_stops::COLORS),
            Self::Cividis => Some(&cividis_stops::COLORS),
            Self::RdBu => Some(&rdbu_stops::COLORS),
            Self::Spectral => Some(&spectral_stops::COLORS),
            Self::Greys => Some(&greys_stops::COLORS),
        }
    }

    pub(super) fn sample(self, fraction: f32, palette: &Palette) -> [f32; 4] {
        match self.stops() {
            Some(stops) => sample_stops(stops, fraction),
            None => sample_stops(
                &[
                    palette.heatmap_low,
                    palette.heatmap_mid,
                    palette.heatmap_high,
                ],
                fraction,
            ),
        }
    }

    pub(super) fn table(self, palette: &Palette, count: usize) -> Vec<[f32; 4]> {
        let count = count.max(2);
        (0..count)
            .map(|index| self.sample(index as f32 / (count - 1) as f32, palette))
            .collect()
    }
}

fn sample_stops(stops: &[[f32; 4]], fraction: f32) -> [f32; 4] {
    let fraction = fraction.clamp(0.0, 1.0);
    let position = fraction * (stops.len() - 1) as f32;
    let index = (position as usize).min(stops.len() - 2);
    mix_color(stops[index], stops[index + 1], position - index as f32)
}

mod viridis_stops {
    pub(super) const COLORS: [[f32; 4]; 11] = [
        super::rgb8(68, 1, 84),
        super::rgb8(72, 36, 117),
        super::rgb8(65, 68, 135),
        super::rgb8(53, 95, 141),
        super::rgb8(42, 120, 142),
        super::rgb8(33, 145, 140),
        super::rgb8(34, 168, 132),
        super::rgb8(68, 191, 112),
        super::rgb8(122, 209, 81),
        super::rgb8(189, 223, 38),
        super::rgb8(253, 231, 37),
    ];
}

mod plasma_stops {
    pub(super) const COLORS: [[f32; 4]; 11] = [
        super::rgb8(13, 8, 135),
        super::rgb8(65, 4, 157),
        super::rgb8(106, 0, 168),
        super::rgb8(143, 13, 164),
        super::rgb8(177, 42, 144),
        super::rgb8(204, 71, 120),
        super::rgb8(225, 100, 98),
        super::rgb8(242, 132, 75),
        super::rgb8(252, 166, 54),
        super::rgb8(252, 206, 37),
        super::rgb8(240, 249, 33),
    ];
}

mod cividis_stops {
    pub(super) const COLORS: [[f32; 4]; 11] = [
        super::rgb8(0, 32, 77),
        super::rgb8(18, 53, 112),
        super::rgb8(59, 73, 108),
        super::rgb8(87, 93, 109),
        super::rgb8(112, 113, 115),
        super::rgb8(138, 134, 120),
        super::rgb8(165, 156, 116),
        super::rgb8(195, 179, 105),
        super::rgb8(225, 204, 85),
        super::rgb8(254, 232, 56),
        super::rgb8(255, 234, 70),
    ];
}

mod rdbu_stops {
    pub(super) const COLORS: [[f32; 4]; 11] = [
        super::rgb8(103, 0, 31),
        super::rgb8(178, 24, 43),
        super::rgb8(214, 96, 77),
        super::rgb8(244, 165, 130),
        super::rgb8(253, 219, 199),
        super::rgb8(247, 247, 247),
        super::rgb8(209, 229, 240),
        super::rgb8(146, 197, 222),
        super::rgb8(67, 147, 195),
        super::rgb8(33, 102, 172),
        super::rgb8(5, 48, 97),
    ];
}

mod spectral_stops {
    pub(super) const COLORS: [[f32; 4]; 11] = [
        super::rgb8(158, 1, 66),
        super::rgb8(213, 62, 79),
        super::rgb8(244, 109, 67),
        super::rgb8(253, 174, 97),
        super::rgb8(254, 224, 139),
        super::rgb8(255, 255, 191),
        super::rgb8(230, 245, 152),
        super::rgb8(171, 221, 164),
        super::rgb8(102, 194, 165),
        super::rgb8(50, 136, 189),
        super::rgb8(94, 79, 162),
    ];
}

mod greys_stops {
    pub(super) const COLORS: [[f32; 4]; 2] = [super::rgb8(255, 255, 255), super::rgb8(0, 0, 0)];
}

const fn rgb8(r: u8, g: u8, b: u8) -> [f32; 4] {
    [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 1.0]
}

#[derive(Clone)]
pub(super) struct DataColorProfile {
    pub(super) min_special_chroma: f32,
    pub(super) name: String,
    pub(super) colormap: ColormapPreset,
    pub(super) series: [[f32; 4]; 6],
    pub(super) nan: [f32; 4],
    pub(super) positive_inf: [f32; 4],
    pub(super) negative_inf: [f32; 4],
    pub(super) fill: [f32; 4],
}

impl DataColorProfile {
    pub(super) fn label(&self) -> &str {
        match self.name.as_str() {
            "viridis_high_contrast" => "Viridis (high contrast)",
            "plasma_high_contrast" => "Plasma (high contrast)",
            "cividis_accessible" => "Cividis (colorblind-safe)",
            "rdbu_high_contrast" => "RdBu (diverging)",
            "spectral_high_contrast" => "Spectral (high contrast)",
            "greys_high_contrast" => "Greys (high contrast)",
            _ => &self.name,
        }
    }
}

pub(super) fn apply_data_colors(palette: &mut Palette, profile: &DataColorProfile) {
    palette.series = profile.series;
    palette.nan = profile.nan;
    palette.positive_inf = profile.positive_inf;
    palette.negative_inf = profile.negative_inf;
    palette.fill = profile.fill;
}
#[derive(Clone)]
pub(super) struct ThemeProfile {
    pub(super) name: String,
    pub(super) base: Theme,
    pub(super) rounding: f32,
    pub(super) palette: Palette,
}
pub(super) struct ThemeColors<'ui>(pub(super) Vec<ColorStackToken<'ui>>);

#[derive(Clone, Debug)]
pub(super) struct PicsRegion {
    pub(super) name: String,
    pub(super) bounds: [f32; 4], // west, south, east, north
}
#[derive(Clone, Debug)]
pub(super) struct PicsSite {
    pub(super) name: String,
    pub(super) country: String,
    pub(super) category: String,
    pub(super) center: [f32; 2], // longitude, latitude
    pub(super) reference: bool,
    pub(super) regions: Vec<PicsRegion>,
    pub(super) usable: Option<[i64; 2]>,
    pub(super) altitude: Option<i64>,
    pub(super) landsat_wrs_2: Option<String>,
    pub(super) status: String,
    pub(super) notes: String,
    pub(super) source_url: String,
}

#[derive(Clone, Debug)]
pub(super) struct FileShortcut {
    pub(super) label: String,
    pub(super) path: PathBuf,
}

#[derive(Clone, Debug)]
pub(super) struct ExampleFile {
    pub(super) group: &'static str,
    pub(super) label: &'static str,
    pub(super) path: PathBuf,
    pub(super) description: &'static str,
}

pub(super) struct ExamplePair {
    pub(super) group: &'static str,
    pub(super) label: &'static str,
    pub(super) paths: [PathBuf; 2],
    pub(super) description: &'static str,
}

struct BundledExample {
    group: &'static str,
    label: &'static str,
    path: &'static str,
    description: &'static str,
}

struct BundledExamplePair {
    group: &'static str,
    label: &'static str,
    paths: [&'static str; 2],
    description: &'static str,
}

const BUNDLED_EXAMPLES: &[BundledExample] = &[
    BundledExample {
        group: "Arrays and views",
        label: "Space demo (HDF5)",
        path: "arrays/space_demo.hdf5",
        description: "1D-4D datasets for data, slice, profile, and 3D views.",
    },
    BundledExample {
        group: "Arrays and views",
        label: "Lin/Log scaling (NetCDF-4)",
        path: "scaling/lin_log_scaling.nc",
        description:
            "1D, 2D, and 3D fields over nine decades; CF lat/lon opens world map and globe.",
    },
    BundledExample {
        group: "Metadata",
        label: "HDF5 metadata",
        path: "metadata/hdf5_metadata.hdf5",
        description: "Editable scalar, array, and text attributes.",
    },
    BundledExample {
        group: "Metadata",
        label: "NetCDF-4 metadata",
        path: "metadata/netcdf4_metadata.nc",
        description: "Editable NetCDF attributes and convention metadata.",
    },
    BundledExample {
        group: "Geospatial",
        label: "GOME-2 Band 3",
        path: "satellite/gome2_band3_20130106_gome.nc",
        description: "A real satellite swath extract for world map and globe views.",
    },
    BundledExample {
        group: "Geospatial",
        label: "GridMET temperature (2 days)",
        path: "climate/tmmn_2025.nc",
        description: "A packed full-CONUS grid with fill cells and descending latitude.",
    },
    BundledExample {
        group: "Geospatial",
        label: "ENVI raster (BSQ)",
        path: "rasters/envi_geographic.bsq",
        description:
            "Synthetic three-band WGS 84 raster with fill cells for 2D, world map, and globe views.",
    },
    BundledExample {
        group: "Geospatial",
        label: "GeoTIFF raster (UTM)",
        path: "rasters/geotiff_utm.tif",
        description: "Synthetic WGS 84 UTM raster with nodata for 2D, world map, and globe views.",
    },
];

const BUNDLED_EXAMPLE_PAIRS: &[BundledExamplePair] = &[
    BundledExamplePair {
        group: "Plugin Lab",
        label: "Path comparison A + B",
        paths: [
            "plugins/path_comparison/plugin_demo_a.hdf5",
            "plugins/path_comparison/plugin_demo_b.hdf5",
        ],
        description: "Load both structure and metadata comparison examples into files A and B.",
    },
    BundledExamplePair {
        group: "Plugin Lab",
        label: "Value comparison A + B",
        paths: [
            "plugins/value_comparison/value_demo_a.hdf5",
            "plugins/value_comparison/value_demo_b.hdf5",
        ],
        description: "Load both numeric difference and ratio examples into files A and B.",
    },
];

fn setting_path(root: &std::path::Path, value: &str) -> PathBuf {
    let path = PathBuf::from(value);
    let path = if path.is_absolute() {
        path
    } else {
        root.join(path)
    };
    canonical_path(&path)
}

fn read_file_shortcuts(
    dip: &Project,
    root: &std::path::Path,
) -> Result<Vec<FileShortcut>, Box<dyn std::error::Error>> {
    let mut shortcuts = Vec::new();
    for (id, _) in dip.node("viewer.application.file_shortcuts")?.entries()? {
        let prefix = format!("viewer.application.file_shortcuts[{id}]");
        let label = dip.node(&format!("{prefix}.label"))?.as_string()?;
        let path = dip.node(&format!("{prefix}.path"))?.as_string()?;
        if path.trim().is_empty() {
            continue;
        }
        shortcuts.push(FileShortcut {
            label: if label.trim().is_empty() { id } else { label },
            path: setting_path(root, &path),
        });
    }
    shortcuts.sort_by(|left, right| {
        left.label
            .to_lowercase()
            .cmp(&right.label.to_lowercase())
            .then_with(|| left.path.cmp(&right.path))
    });
    Ok(shortcuts)
}

fn read_example_files(project: &std::path::Path) -> Vec<ExampleFile> {
    let Some(root) = bundled_examples_root(project) else {
        return Vec::new();
    };
    BUNDLED_EXAMPLES
        .iter()
        .map(|example| ExampleFile {
            group: example.group,
            label: example.label,
            path: canonical_path(&root.join(example.path)),
            description: example.description,
        })
        .collect()
}

fn read_example_pairs(project: &std::path::Path) -> Vec<ExamplePair> {
    let Some(root) = bundled_examples_root(project) else {
        return Vec::new();
    };
    BUNDLED_EXAMPLE_PAIRS
        .iter()
        .map(|pair| ExamplePair {
            group: pair.group,
            label: pair.label,
            paths: pair.paths.map(|path| canonical_path(&root.join(path))),
            description: pair.description,
        })
        .collect()
}

fn bundled_examples_root(project: &std::path::Path) -> Option<PathBuf> {
    let adjacent = project
        .parent()
        .and_then(std::path::Path::parent)
        .and_then(std::path::Path::parent)
        .map(|root| root.join("examples"))
        .filter(|directory| directory.is_dir());
    if let Some(directory) = adjacent {
        return Some(canonical_path(&directory));
    }

    packaged_examples_root().or_else(|| {
        let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
        source.is_dir().then(|| canonical_path(&source))
    })
}

#[cfg(target_os = "linux")]
fn packaged_examples_root() -> Option<PathBuf> {
    std::env::var_os("APPDIR")
        .map(|directory| PathBuf::from(directory).join("usr/share/h5jive/examples"))
        .filter(|directory| directory.is_dir())
        .map(|directory| canonical_path(&directory))
}

#[cfg(target_os = "macos")]
fn packaged_examples_root() -> Option<PathBuf> {
    let executable = std::env::current_exe().ok()?;
    let directory = executable
        .parent()
        .and_then(std::path::Path::parent)
        .map(|contents| contents.join("Resources/examples"))
        .filter(|directory| directory.is_dir())?;
    Some(canonical_path(&directory))
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn packaged_examples_root() -> Option<PathBuf> {
    None
}

fn remember_recent_file(recent_files: &mut Vec<PathBuf>, path: &std::path::Path, limit: usize) {
    let path = canonical_path(path);
    recent_files.retain(|existing| existing != &path);
    recent_files.insert(0, path);
    recent_files.truncate(limit);
}

const RECENT_FILES_CACHE: &str = ".cache/recent_files.json";
const RECENT_FILES_LIMIT: usize = 12;

#[derive(Default, Deserialize, Serialize)]
struct RecentFilesCache {
    #[serde(default)]
    paths: Vec<PathBuf>,
}

fn recent_files_cache_path(user_directory: &std::path::Path) -> PathBuf {
    user_directory.join(RECENT_FILES_CACHE)
}

fn read_recent_files_cache(path: &std::path::Path, limit: usize) -> Vec<PathBuf> {
    let Ok(contents) = std::fs::read(path) else {
        return Vec::new();
    };
    let Ok(cache) = serde_json::from_slice::<RecentFilesCache>(&contents) else {
        return Vec::new();
    };
    let mut recent_files = Vec::new();
    for path in cache.paths {
        let path = canonical_path(&path);
        if recent_files.len() < limit && !recent_files.contains(&path) {
            recent_files.push(path);
        }
    }
    recent_files
}

fn write_recent_files_cache(
    path: &std::path::Path,
    recent_files: &[PathBuf],
) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let cache = RecentFilesCache {
        paths: recent_files.to_vec(),
    };
    let contents = serde_json::to_vec_pretty(&cache)
        .map_err(|error| std::io::Error::other(error.to_string()))?;
    std::fs::write(path, contents)
}

fn read_pics_sites(dip: &Project) -> Result<Vec<PicsSite>, Box<dyn std::error::Error>> {
    let mut sites = Vec::new();
    for (id, _) in dip.node("pics")?.entries()? {
        let site_node = dip.node(&format!("pics[{id}]"))?;
        let key = |field: &str| format!("pics[{id}].{field}");
        let number = |field: &str| dip.node(&key(field))?.as_f64().map(|value| value as f32);
        let reference = dip.node(&key("ceos_west")).is_ok();
        let general = dip.node(&key("category")).is_ok();
        let region = |prefix: &str, name: &str| -> Result<PicsRegion, Box<dyn std::error::Error>> {
            Ok(PicsRegion {
                name: name.into(),
                bounds: [
                    number(&format!("{prefix}_west"))?,
                    number(&format!("{prefix}_south"))?,
                    number(&format!("{prefix}_east"))?,
                    number(&format!("{prefix}_north"))?,
                ],
            })
        };
        let regions = if general {
            vec![region("roi", &dip.node(&key("roi_name"))?.as_string()?)?]
        } else if reference {
            vec![region("ceos", "CEOS")?, region("cnes", "CNES")?]
        } else {
            let mut regions = vec![region(
                "roi_1",
                &dip.node(&key("roi_1_name"))?.as_string()?,
            )?];
            if let Ok(name) = dip.node(&key("roi_2_name")) {
                regions.push(region("roi_2", &name.as_string()?)?);
            }
            regions
        };
        sites.push(PicsSite {
            name: dip.node(&key("name"))?.as_string()?,
            country: dip.node(&key("country"))?.as_string()?,
            category: if general {
                dip.node(&key("category"))?.as_string()?
            } else {
                "Desert PICS".into()
            },
            center: [number("center_longitude")?, number("center_latitude")?],
            reference,
            regions,
            usable: if general {
                None
            } else {
                Some([
                    dip.node(&key("usable_width"))?.as_i64()?,
                    dip.node(&key("usable_height"))?.as_i64()?,
                ])
            },
            altitude: (!general)
                .then(|| dip.node(&key("altitude"))?.as_i64())
                .transpose()?,
            landsat_wrs_2: (!general)
                .then(|| dip.node(&key("landsat_wrs_2"))?.as_string())
                .transpose()?,
            status: dip.node(&key("status"))?.as_string()?,
            notes: if general {
                dip.node(&key("notes"))?.as_string()?
            } else {
                String::new()
            },
            source_url: site_node.metadata("url")?.ok_or_else(|| {
                std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    format!("missing ?url metadata for pics[{id}]"),
                )
            })?,
        });
    }
    sites.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(sites)
}

fn read_dataset_rules(dip: &Project) -> Result<Vec<GeolocationRule>, Box<dyn std::error::Error>> {
    let mut rules = Vec::new();
    for (id, _) in dip.node("dataset_formats")?.entries()? {
        let field = |name: &str| {
            dip.node(&format!("dataset_formats[{id}].{name}"))?
                .as_string()
        };
        let scan_variable = field("scan_direction.variable")?;
        let groups = |name: &str| -> Result<Vec<String>, Box<dyn std::error::Error>> {
            Ok(dip
                .node(&format!("dataset_formats[{id}].{name}"))?
                .as_string_array()?
                .into_iter()
                .map(|name| name.trim().to_owned())
                .filter(|name| !name.is_empty())
                .collect())
        };
        let forward_groups = groups("scan_direction.forward_groups")?;
        let backward_groups = groups("scan_direction.backward_groups")?;
        if forward_groups
            .iter()
            .any(|group| backward_groups.contains(group))
        {
            return Err(format!("Invalid overlapping scan direction groups for {id}").into());
        }
        let scan_direction = if scan_variable.is_empty()
            && forward_groups.is_empty()
            && backward_groups.is_empty()
        {
            None
        } else {
            let values = |name: &str| -> Result<Vec<i64>, Box<dyn std::error::Error>> {
                let node = dip.node(&format!("dataset_formats[{id}].{name}"))?;
                Ok(if node.has_value()? {
                    node.as_i64_array()?
                } else {
                    Vec::new()
                })
            };
            let forward_values = values("scan_direction.forward_values")?;
            let backward_values = values("scan_direction.backward_values")?;
            if forward_values
                .iter()
                .any(|value| backward_values.contains(value))
            {
                return Err(format!("Invalid scan direction flag values for {id}").into());
            }
            let group = field("scan_direction.group")?;
            Some(h5jive_data::ScanDirectionRule {
                group,
                variable: scan_variable,
                forward_values,
                backward_values,
                forward_groups,
                backward_groups,
                default_filter: match field("scan_direction.default_filter")?.as_str() {
                    "both" => ScanFilter::Both,
                    "forward" => ScanFilter::Forward,
                    "backward" => ScanFilter::Backward,
                    _ => unreachable!("DIPL validates scan_direction.default_filter"),
                },
            })
        };
        let satellite = Some(h5jive_data::SatelliteRule {
            group: field("satellite.group")?,
            time_group: field("satellite.time_group")?,
            delta_time: field("satellite.delta_time")?,
            subsatellite_latitude: field("satellite.subsatellite_latitude")?,
            subsatellite_longitude: field("satellite.subsatellite_longitude")?,
            altitude: field("satellite.altitude")?,
            scanner_angle: field("satellite.scanner_angle")?,
            solar_zenith_angle: field("satellite.solar_zenith_angle")?,
            solar_azimuth_angle: field("satellite.solar_azimuth_angle")?,
            satellite_zenith_angle: field("satellite.satellite_zenith_angle")?,
            satellite_azimuth_angle: field("satellite.satellite_azimuth_angle")?,
            angle_sample_index: dip
                .node(&format!(
                    "dataset_formats[{id}].satellite.angle_sample_index"
                ))?
                .as_i64()?
                .try_into()?,
            time_reference_attribute: field("satellite.time_reference_attribute")?,
            coverage_start_attribute: field("satellite.coverage_start_attribute")?,
            coverage_end_attribute: field("satellite.coverage_end_attribute")?,
        });
        let base = GeolocationRule {
            file_glob: field("identification.file_glob")?,
            platform: field("identification.platform")?,
            sensor: field("identification.sensor")?,
            product_type: field("identification.product_type")?,
            observation_group: field("observation_group")?,
            coordinate_group: field("coordinate_group")?,
            latitude: field("latitude")?,
            longitude: field("longitude")?,
            latitude_bounds: field("latitude_bounds")?,
            longitude_bounds: field("longitude_bounds")?,
            time_coordinate: field("time_coordinate")?,
            deduce_bounds: dip
                .node(&format!("dataset_formats[{id}].deduce_bounds"))?
                .as_bool()?,
            default_time: dip
                .node(&format!("dataset_formats[{id}].default_time"))?
                .as_i64()? as usize,
            scan_direction,
            satellite,
        };
        let layout_node = dip.node(&format!("dataset_formats[{id}].layouts"))?;
        let layouts = layout_node.entries()?;
        if layouts.is_empty() {
            rules.push(base);
        } else {
            for (index, _) in layouts.into_iter().enumerate() {
                let layout = |name: &str| {
                    dip.node(&format!("dataset_formats[{id}].layouts[{index}].{name}"))?
                        .as_string()
                };
                let mut rule = base.clone();
                rule.file_glob = layout("file_glob")?;
                rule.observation_group = layout("observation_group")?;
                rule.coordinate_group = layout("coordinate_group")?;
                rule.latitude = layout("latitude")?;
                rule.longitude = layout("longitude")?;
                rule.latitude_bounds = layout("latitude_bounds")?;
                rule.longitude_bounds = layout("longitude_bounds")?;
                let time = layout("time_coordinate")?;
                if !time.is_empty() {
                    rule.time_coordinate = time;
                }
                rule.deduce_bounds = dip
                    .node(&format!(
                        "dataset_formats[{id}].layouts[{index}].deduce_bounds"
                    ))?
                    .as_bool()?;
                rule.default_time = dip
                    .node(&format!(
                        "dataset_formats[{id}].layouts[{index}].default_time"
                    ))?
                    .as_i64()? as usize;
                rules.push(rule);
            }
        }
    }
    Ok(rules)
}
impl Drop for ThemeColors<'_> {
    fn drop(&mut self) {
        while let Some(token) = self.0.pop() {
            drop(token);
        }
    }
}
pub(super) fn mix_color(a: [f32; 4], b: [f32; 4], fraction: f32) -> [f32; 4] {
    [
        a[0] + (b[0] - a[0]) * fraction,
        a[1] + (b[1] - a[1]) * fraction,
        a[2] + (b[2] - a[2]) * fraction,
        1.0,
    ]
}
fn read_profile(dip: &Project, name: &str) -> Result<ThemeProfile, Box<dyn std::error::Error>> {
    let key = |field: &str| format!("themes[{name}].{field}");
    let base = match dip.node(&key("base"))?.as_string()?.as_str() {
        "dark" => Theme::Dark,
        "light" => Theme::Light,
        "classic" => Theme::Classic,
        _ => unreachable!("DIPL validates appearance_profile.base"),
    };
    let background = read_color(dip, &key("background"))?;
    let panel = read_color(dip, &key("panel"))?;
    let text = read_color(dip, &key("text"))?;
    let border = read_color(dip, &key("border"))?;
    let muted = read_color(dip, &key("muted"))?;
    let accent = read_color(dip, &key("accent"))?;
    Ok(ThemeProfile {
        name: name.to_owned(),
        base,
        rounding: dip.node(&key("rounding"))?.as_f64()? as f32,
        palette: Palette {
            background,
            panel,
            border,
            table_row_alt: read_color(dip, &key("table_row_alt"))?,
            muted,
            text,
            accent,
            status_same: read_color(dip, &key("status_same"))?,
            status_different: read_color(dip, &key("status_different"))?,
            pics_region: read_color(dip, &key("fill"))?,
            notice_info: read_color(dip, &key("notice_info"))?,
            notice_success: read_color(dip, &key("notice_success"))?,
            notice_warning: read_color(dip, &key("notice_warning"))?,
            notice_error: read_color(dip, &key("notice_error"))?,
            splitter_idle: border,
            splitter_active: accent,
            heatmap_low: read_color(dip, &key("heatmap_low"))?,
            heatmap_mid: read_color(dip, &key("heatmap_mid"))?,
            heatmap_high: read_color(dip, &key("heatmap_high"))?,
            series: [[0.0; 4]; 6],
            nan: read_color(dip, &key("nan"))?,
            positive_inf: read_color(dip, &key("positive_inf"))?,
            negative_inf: read_color(dip, &key("negative_inf"))?,
            fill: read_color(dip, &key("fill"))?,
            view_idle: panel,
            view_hover: mix_color(panel, accent, 0.25),
            view_selected: accent,
            view_stroke: text,
            view_border_idle: border,
            view_border_selected: accent,
            box_alpha: 0.65,
        },
    })
}
fn read_color(dip: &Project, path: &str) -> Result<[f32; 4], Box<dyn std::error::Error>> {
    let value = dip.node(path)?.as_string()?;
    let rgb = u32::from_str_radix(&value[1..], 16)?;
    Ok([
        ((rgb >> 16) & 0xff) as f32 / 255.0,
        ((rgb >> 8) & 0xff) as f32 / 255.0,
        (rgb & 0xff) as f32 / 255.0,
        1.0,
    ])
}

fn read_data_color_profiles(
    dip: &Project,
) -> Result<Vec<DataColorProfile>, Box<dyn std::error::Error>> {
    let mut profiles = dip
        .node("data_color_profiles")?
        .entries()?
        .into_iter()
        .map(|(name, _)| read_data_color_profile(dip, &name))
        .collect::<Result<Vec<_>, _>>()?;
    profiles.sort_by_key(|profile| data_color_profile_order(&profile.name));
    for profile in &profiles {
        validate_data_color_profile(profile).map_err(|error| {
            std::io::Error::other(format!("Data color profile {}: {error}", profile.name))
        })?;
    }
    Ok(profiles)
}

fn data_color_profile_order(name: &str) -> usize {
    match name {
        "viridis_high_contrast" => 0,
        "plasma_high_contrast" => 1,
        "cividis_accessible" => 2,
        "rdbu_high_contrast" => 3,
        "spectral_high_contrast" => 4,
        "greys_high_contrast" => 5,
        _ => usize::MAX,
    }
}

fn read_data_color_profile(
    dip: &Project,
    name: &str,
) -> Result<DataColorProfile, Box<dyn std::error::Error>> {
    let key = |field: &str| format!("data_color_profiles[{name}].{field}");
    let colormap = dip.node(&key("colormap"))?.as_string()?;
    let colormap = ColormapPreset::from_key(&colormap)
        .filter(|preset| *preset != ColormapPreset::Theme)
        .ok_or_else(|| {
            std::io::Error::other(format!(
                "Data color profile {name} uses unsupported colormap {colormap}"
            ))
        })?;
    Ok(DataColorProfile {
        min_special_chroma: dip.node(&key("min_special_chroma"))?.as_f64()? as f32,
        name: name.to_owned(),
        colormap,
        series: [
            read_color(dip, &key("series_1"))?,
            read_color(dip, &key("series_2"))?,
            read_color(dip, &key("series_3"))?,
            read_color(dip, &key("series_4"))?,
            read_color(dip, &key("series_5"))?,
            read_color(dip, &key("series_6"))?,
        ],
        nan: read_color(dip, &key("nan"))?,
        positive_inf: read_color(dip, &key("positive_inf"))?,
        negative_inf: read_color(dip, &key("negative_inf"))?,
        fill: read_color(dip, &key("fill"))?,
    })
}

const MIN_DATA_COLOR_CONTRAST: f32 = 30.0;

pub(super) fn validate_data_color_profile(profile: &DataColorProfile) -> Result<(), String> {
    let stops = profile
        .colormap
        .stops()
        .ok_or_else(|| "Theme colors are not a concrete colormap".to_owned())?;
    let colormap_lab = (0..256)
        .map(|index| color_lab(sample_stops(stops, index as f32 / 255.0)))
        .collect::<Vec<_>>();
    let specials = [
        ("NaN", profile.nan),
        ("+Inf", profile.positive_inf),
        ("-Inf", profile.negative_inf),
        ("Fill", profile.fill),
    ];
    for (name, color) in specials {
        let lab = color_lab(color);
        let chroma = lab[1].hypot(lab[2]);
        if chroma < profile.min_special_chroma {
            return Err(format!(
                "{name} color has only {chroma:.1} CIELAB chroma; at least {:.1} is required (use a chromatic color, not grey, white, or black)",
                profile.min_special_chroma
            ));
        }
        let minimum = colormap_lab
            .iter()
            .copied()
            .map(|sample| lab_distance(lab, sample))
            .fold(f32::INFINITY, f32::min);
        if minimum < MIN_DATA_COLOR_CONTRAST {
            return Err(format!(
                "{name} color is only {minimum:.1} dE from the {} colormap",
                profile.colormap.label()
            ));
        }
    }
    for (index, (name, color)) in specials.iter().enumerate() {
        for (other_name, other) in &specials[index + 1..] {
            let distance = lab_distance(color_lab(*color), color_lab(*other));
            if distance < MIN_DATA_COLOR_CONTRAST {
                return Err(format!(
                    "{name} and {other_name} colors are only {distance:.1} dE apart"
                ));
            }
        }
    }
    Ok(())
}

fn color_lab(color: [f32; 4]) -> [f32; 3] {
    let linear = |channel: f32| {
        if channel <= 0.04045 {
            channel / 12.92
        } else {
            ((channel + 0.055) / 1.055).powf(2.4)
        }
    };
    let r = linear(color[0]);
    let g = linear(color[1]);
    let b = linear(color[2]);
    let x = 0.4124564 * r + 0.3575761 * g + 0.1804375 * b;
    let y = 0.2126729 * r + 0.7151522 * g + 0.0721750 * b;
    let z = 0.0193339 * r + 0.1191920 * g + 0.9503041 * b;
    let f = |value: f32| {
        if value > 0.008856 {
            value.cbrt()
        } else {
            7.787 * value + 16.0 / 116.0
        }
    };
    let fx = f(x / 0.95047);
    let fy = f(y);
    let fz = f(z / 1.08883);
    [116.0 * fy - 16.0, 500.0 * (fx - fy), 200.0 * (fy - fz)]
}

fn lab_distance(left: [f32; 3], right: [f32; 3]) -> f32 {
    ((left[0] - right[0]).powi(2) + (left[1] - right[1]).powi(2) + (left[2] - right[2]).powi(2))
        .sqrt()
}

struct ViewerValues<'a>(&'a Project);

mod compiled_limits {
    include!(concat!(env!("OUT_DIR"), "/compiled_limits.rs"));
}

pub(super) fn compiled_slice_max_cells() -> usize {
    compiled_limits::RESOURCE_LIMITS.slice_max_cells
}

pub(super) struct ResourceLimits {
    pub(super) tree_max_depth: usize,
    pub(super) tree_max_objects: usize,
    pub(super) statistics_sample_values: usize,
    pub(super) slice_max_cells: usize,
    pub(super) volume_preview_max_voxels: usize,
    pub(super) map_render_max_points: usize,
}

fn check_compiled_limit(path: &str, value: usize, max: usize) -> Result<usize, String> {
    if value > max {
        return Err(format!(
            "viewer.{path} is {value}, above the compiled maximum of {max}"
        ));
    }
    Ok(value)
}

fn bounded_count(
    values: &ViewerValues<'_>,
    path: &str,
    max: usize,
) -> Result<usize, Box<dyn std::error::Error>> {
    Ok(check_compiled_limit(path, values.count(path)?, max)?)
}

fn resolution_mode(
    values: &ViewerValues<'_>,
    path: &str,
) -> Result<ResolutionMode, Box<dyn std::error::Error>> {
    let key = values.string(path)?;
    ResolutionMode::from_key(&key)
        .ok_or_else(|| format!("viewer.{path} must be adaptive or fixed").into())
}

fn resolution_percent(
    values: &ViewerValues<'_>,
    path: &str,
) -> Result<usize, Box<dyn std::error::Error>> {
    let value = values.count(path)?;
    if (1..=100).contains(&value) {
        Ok(value)
    } else {
        Err(format!("viewer.{path} must be between 1 and 100").into())
    }
}

impl ViewerValues<'_> {
    fn string(&self, path: &str) -> Result<String, Box<dyn std::error::Error>> {
        Ok(self.0.node(&format!("viewer.{path}"))?.as_string()?)
    }

    fn boolean(&self, path: &str) -> Result<bool, Box<dyn std::error::Error>> {
        Ok(self.0.node(&format!("viewer.{path}"))?.as_bool()?)
    }

    fn integer(&self, path: &str) -> Result<i64, Box<dyn std::error::Error>> {
        Ok(self.0.node(&format!("viewer.{path}"))?.as_i64()?)
    }

    fn count(&self, path: &str) -> Result<usize, Box<dyn std::error::Error>> {
        Ok(self.integer(path)?.try_into()?)
    }

    fn pixels(&self, path: &str) -> Result<f32, Box<dyn std::error::Error>> {
        Ok(self.integer(path)? as f32)
    }

    fn decimal(&self, path: &str) -> Result<f64, Box<dyn std::error::Error>> {
        Ok(self.0.node(&format!("viewer.{path}"))?.as_f64()?)
    }

    fn fraction(&self, path: &str) -> Result<f32, Box<dyn std::error::Error>> {
        Ok(self.decimal(path)? as f32)
    }
}

#[derive(Clone, Debug)]
pub(super) struct RgbSettings {
    pub(super) enabled: bool,
    pub(super) presets: Vec<h5jive_data::RgbPreset>,
    pub(super) tolerance: f64,
    pub(super) stretch: RgbStretchPreference,
    pub(super) lower: f64,
    pub(super) upper: f64,
    pub(super) stretch_sample_values: usize,
    pub(super) fixed_lower: f64,
    pub(super) fixed_upper: f64,
    pub(super) transfer: RgbTransfer,
    pub(super) gamma: f64,
    pub(super) show_missing: bool,
}

impl RgbSettings {
    pub(super) fn options(&self) -> Option<h5jive_data::SpectralDefaults> {
        self.enabled.then_some(h5jive_data::SpectralDefaults {
            rgb_presets: self.presets.clone(),
            tolerance: self.tolerance,
        })
    }

    pub(super) fn rgb_display(&self) -> RgbDisplayPreference {
        RgbDisplayPreference {
            stretch: self.stretch,
            lower_percentile: self.lower,
            upper_percentile: self.upper,
            fixed_lower: self.fixed_lower,
            fixed_upper: self.fixed_upper,
            transfer: self.transfer,
            gamma: self.gamma,
        }
    }
}

#[derive(Clone, Debug)]
pub(super) struct SpectrumSettings {
    pub(super) width: f32,
    pub(super) height: f32,
    pub(super) opacity: f32,
    pub(super) max_cells: usize,
    pub(super) max_bands: usize,
    pub(super) pick_radius: f32,
    pub(super) hover_radius: f32,
}

fn read_rgb_settings(
    dip: &Project,
    values: &ViewerValues<'_>,
) -> Result<RgbSettings, Box<dyn std::error::Error>> {
    let mut rgb_presets = Vec::new();
    let mut labels: Vec<String> = Vec::new();
    for (id, _) in dip.node("viewer.rgb.presets")?.entries()? {
        let prefix = format!("viewer.rgb.presets[{id}]");
        if !dip.node(&format!("{prefix}.enabled"))?.as_bool()? {
            continue;
        }
        let configured_label = dip.node(&format!("{prefix}.label"))?.as_string()?;
        let label = if configured_label.trim().is_empty() {
            id
        } else {
            configured_label
        };
        let wavelengths = [
            dip.node(&format!("{prefix}.red_wavelength"))?.as_f64()?,
            dip.node(&format!("{prefix}.green_wavelength"))?.as_f64()?,
            dip.node(&format!("{prefix}.blue_wavelength"))?.as_f64()?,
        ];
        let preset = h5jive_data::RgbPreset::new(label, wavelengths)
            .map_err(|error| format!("{prefix}: {error}"))?;
        if labels
            .iter()
            .any(|existing| existing.eq_ignore_ascii_case(preset.label()))
        {
            return Err(format!("Duplicate RGB preset label: {}", preset.label()).into());
        }
        labels.push(preset.label().to_owned());
        rgb_presets.push(preset);
    }
    let stretch = RgbStretchPreference::from_key(&values.string("rgb.stretch")?)
        .expect("DIPL validates viewer.rgb.stretch");
    let transfer = RgbTransfer::from_key(&values.string("rgb.transfer")?)
        .expect("DIPL validates viewer.rgb.transfer");
    Ok(RgbSettings {
        enabled: values.boolean("rgb.enabled")?,
        presets: rgb_presets,
        tolerance: values.decimal("rgb.wavelength_tolerance")?,
        stretch,
        lower: values.decimal("rgb.lower_percentile")?,
        upper: values.decimal("rgb.upper_percentile")?,
        stretch_sample_values: bounded_count(
            values,
            "rgb.stretch_sample_values",
            compiled_limits::RESOURCE_LIMITS.slice_max_cells,
        )?,
        fixed_lower: values.decimal("rgb.fixed_lower")?,
        fixed_upper: values.decimal("rgb.fixed_upper")?,
        transfer,
        gamma: values.decimal("rgb.gamma")?,
        show_missing: values.boolean("rgb.show_missing")?,
    })
}

fn read_spectrum_settings(
    values: &ViewerValues<'_>,
) -> Result<SpectrumSettings, Box<dyn std::error::Error>> {
    Ok(SpectrumSettings {
        width: values.fraction("spectrum.width")?,
        height: values.fraction("spectrum.height")?,
        opacity: values.fraction("spectrum.opacity")?,
        max_cells: values.count("spectrum.max_cells")?,
        max_bands: values.count("spectrum.max_bands")?,
        pick_radius: values.fraction("spectrum.pick_radius")?,
        hover_radius: values.fraction("spectrum.hover_radius")?,
    })
}

pub(super) struct Settings {
    pub(super) rgb: RgbSettings,
    pub(super) spectrum: SpectrumSettings,
    pub(super) tutorial_tips: bool,
    pub(super) show_hidden_files: bool,
    pub(super) update_check_on_startup: bool,
    pub(super) update_repository: String,
    pub(super) figure_export_directory: PathBuf,
    pub(super) figure_export_format: String,
    pub(super) figure_export_white_background: bool,
    pub(super) figure_export_include_title: bool,
    pub(super) figure_plot_timeout: Duration,
    pub(super) recipe_canvas_width: u32,
    pub(super) recipe_canvas_height: u32,
    pub(super) recipe_pixel_ratio: u32,
    user_override_path: PathBuf,
    user_directory: PathBuf,
    pub(super) recent_files: Vec<PathBuf>,
    recent_files_cache_path: PathBuf,
    pub(super) file_shortcuts: Vec<FileShortcut>,
    pub(super) example_files: Vec<ExampleFile>,
    pub(super) example_pairs: Vec<ExamplePair>,
    pub(super) path_comparison_enabled: bool,
    pub(super) path_comparison_show_groups: bool,
    pub(super) value_comparison_enabled: bool,
    pub(super) value_comparison_max_cells: usize,
    pub(super) dataset_manipulation_enabled: bool,
    pub(super) dataset_manipulation_chunk_elements: usize,
    pub(super) spatiotemporal_subset_enabled: bool,
    pub(super) spatiotemporal_subset_preview_max_points: usize,
    pub(super) spatiotemporal_subset_mosaic_max_cells: usize,
    pub(super) spatiotemporal_subset_mosaic_max_values: usize,
    pub(super) dipl_data_pattern_enabled: bool,
    pub(super) dipl_data_pattern_include_dataset_values: bool,
    pub(super) dipl_data_pattern_include_attributes: bool,
    pub(super) dipl_data_pattern_include_attribute_values: bool,
    pub(super) dipl_data_pattern_include_dimensions: bool,
    pub(super) dipl_data_pattern_include_unlimited_dimensions: bool,
    pub(super) dipl_data_pattern_max_dataset_values: usize,
    pub(super) dipl_data_pattern_max_attribute_values: usize,
    pub(super) dataset_rules: Vec<GeolocationRule>,
    pub(super) dataset_sources: Vec<DatasetSource>,
    pub(super) profiles: Vec<ThemeProfile>,
    pub(super) active_profile: usize,
    pub(super) data_color_profiles: Vec<DataColorProfile>,
    pub(super) active_data_colors: usize,
    pub(super) default_view: ViewMode,
    pub(super) graphics_backend: Option<wgpu::Backends>,
    pub(super) forwarded_x11_backend: wgpu::Backends,
    pub(super) forwarded_x11_redraw_interval: Duration,
    pub(super) sidebar_width: f32,
    pub(super) sidebar_min_width: f32,
    pub(super) sidebar_max_width: f32,
    pub(super) viewer_min_width: f32,
    pub(super) details_panel_fraction: f32,
    pub(super) panel_min_height: f32,
    pub(super) splitter_width: f32,
    pub(super) dual_split_fraction: f32,
    pub(super) dual_min_pane_fraction: f32,
    pub(super) view_button_height: f32,
    pub(super) view_button_gap: f32,
    pub(super) update_button_width: f32,
    pub(super) update_button_height: f32,
    pub(super) tree_max_depth: usize,
    pub(super) tree_max_objects: usize,
    pub(super) pinned_default: PinnedDefault,
    pub(super) value_encoding: h5jive_data::ValueEncoding,
    pub(super) display_decimals: usize,
    pub(super) show_value_units: bool,
    pub(super) show_axis_units: bool,
    pub(super) show_long_name: bool,
    pub(super) tree_metadata_tooltips: bool,
    pub(super) hover_tooltip_delay: Duration,
    pub(super) region_cache_entries: usize,
    pub(super) table_text_value_limit: usize,
    pub(super) coordinate_cache_entries: usize,
    pub(super) statistics_sample_values: usize,
    pub(super) histogram_bins: usize,
    pub(super) details_max_width: f32,
    pub(super) table_columns_per_page: usize,
    pub(super) table_row_header_width: f32,
    pub(super) table_value_column_width: f32,
    pub(super) table_scrollbar_padding: f32,
    pub(super) heatmap_cell_size: f32,
    pub(super) heatmap_invert_row_axis: bool,
    pub(super) heatmap_range_preference: ColorRangePreference,
    pub(super) heatmap_quartile_preference: QuartileRangePreference,
    pub(super) heatmap_value_min: f64,
    pub(super) heatmap_value_max: f64,
    pub(super) colorbar_range_drag: bool,
    pub(super) heatmap_max_cells: usize,
    pub(super) slice_max_cells_limit: usize,
    pub(super) distribution_min_width: f32,
    pub(super) distribution_min_height: f32,
    pub(super) distribution_x_tick_spacing: f32,
    pub(super) distribution_y_tick_intervals: usize,
    pub(super) profile_invert_value_axis: bool,
    pub(super) profile_max_zoom: f64,
    pub(super) profile_zoom_factor: f64,
    pub(super) profile_max_bins: usize,
    pub(super) profile_box_zoom_min: f32,
    pub(super) profile_hover_tooltip: bool,
    pub(super) profile_hover_radius: f32,
    pub(super) profile_refinement_delay: Duration,
    pub(super) volume_hover_tooltip: bool,
    pub(super) volume_axis_label_gap: f32,
    pub(super) volume_axis_tick_length: f32,
    pub(super) volume_max_zoom: f32,
    pub(super) volume_back_brightness: f32,
    pub(super) volume_preview_max_voxels: usize,
    pub(super) volume_preview_max_voxels_limit: usize,
    pub(super) map_max_points: usize,
    pub(super) map_render_max_points: usize,
    pub(super) map_auto_fit: bool,
    pub(super) map_zoom_detail_factor: f32,
    pub(super) map_screen_samples: usize,
    pub(super) map_point_radius: f32,
    pub(super) map_show_pics: bool,
    pub(super) map_grid_labels: bool,
    pub(super) map_pinned_default: PinnedDefault,
    pub(super) globe_pinned_default: PinnedDefault,
    pub(super) globe_auto_fit: bool,
    pub(super) map_max_zoom: f32,
    pub(super) map_site_zoom: f32,
    pub(super) map_zoom_factor: f32,
    pub(super) globe_zoom_min: f32,
    pub(super) globe_zoom_max: f32,
    pub(super) globe_zoom_factor: f32,
    pub(super) globe_texture_error: f32,
    pub(super) globe_satellite_radius_factor: f32,
    pub(super) globe_satellite_playback_duration: Duration,
    pub(super) globe_satellite_loop: bool,
    pub(super) globe_satellite_max_samples: usize,
    pub(super) globe_satellite_marker_radius: f32,
    pub(super) earth_background_enabled: bool,
    pub(super) earth_background_path: Option<PathBuf>,
    pub(super) earth_background_download_url: String,
    pub(super) earth_background_max_width: u32,
    pub(super) earth_background_map_zoom: f32,
    pub(super) earth_background_globe_zoom: f32,
    pub(super) earth_background_detail_buffer: f32,
    pub(super) pics_sites: Vec<PicsSite>,
    pub(super) show_dataset_shape: bool,
    pub(super) title: String,
    pub(super) palette: Palette,
    pub(super) view_defaults: ViewDefaults,
}

fn runtime_project_path() -> Result<PathBuf, Box<dyn std::error::Error>> {
    let local_project = std::path::Path::new("settings/runtime/DIPfile");
    // An extracted release keeps its settings tree beside the executable.
    let executable = std::env::current_exe()?;
    // Keep executable paths canonical with platform-native spelling for the
    // bundled settings lookup and any user-visible path text.
    let executable = dunce::canonicalize(&executable).unwrap_or(executable);
    let bundled = executable
        .parent()
        .map(|directory| directory.join("settings/runtime/DIPfile"));
    // A curl-installed macOS app keeps its user settings beside the bundle
    // so overrides and caches survive upgrades and uninstalls.
    let adjacent_bundle = adjacent_bundle_project(&executable).filter(|path| path.is_file());
    let project = if let Some(settings_dir) = std::env::var_os("H5JIVE_SETTINGS_DIR") {
        let directory = std::path::PathBuf::from(settings_dir);
        let direct = directory.join("DIPfile");
        if direct.exists() {
            direct
        } else {
            directory.join("runtime/DIPfile")
        }
    } else if let Some(adjacent) = adjacent_bundle {
        adjacent
    } else if let Some(packaged) = packaged_settings_project(&executable)? {
        packaged
    } else if local_project.exists() {
        local_project.to_path_buf()
    } else if let Some(bundled) = bundled.filter(|path| path.exists()) {
        bundled
    } else {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../settings/runtime/DIPfile")
    };
    let project = dunce::simplified(&project);
    Ok(canonical_path(project))
}

fn load_runtime_project() -> Result<(Project, PathBuf), Box<dyn std::error::Error>> {
    let project = runtime_project_path()?;
    let user_directory = user_settings_directory(&project);
    ensure_user_project(&project, &user_directory)?;
    let project_data = load_project_with_user_resources(&project, &user_directory)?;
    Ok((project_data, project))
}

const USER_DIPFILE: &str = "DIPfile";
const USER_OVERRIDE: &str = "overrides.dip";
const USER_OVERRIDE_HEADER: &str = concat!(
    "# Local settings overrides\n",
    "# Set a source's enabled switch to false to hide it from the Dataset Browser.\n",
    "# These switches are created on first install; later launches preserve your edits.\n",
    "\n",
    "# Example: point a bundled source at your dataset directory.\n",
    "# Use an absolute path, or a path relative to settings/runtime/.\n",
    "# dataset_sources[gome].root = \"/data/GOME\"\n",
    "\n",
    "# Bundled dataset sources\n",
);
const USER_DIPFILE_TEMPLATE: &str = concat!(
    "# Local H5Jive state for this installation.\n",
    "# Paths resolve relative to this file.\n",
    "# Keep bundled dataset sources and formats in the runtime project; register\n",
    "# only machine-local additions here.\n",
    "#\n",
    "# code[]\n",
    "#   file = \"dataset/formats/my_format.dip\"\n",
    "#\n",
    "# code[]\n",
    "#   file = \"dataset/sources/my_source.dip\"\n",
    "\n",
    "overrides[]\n",
    "  file = \"overrides.dip\"\n",
);
const RENAMED_OVERRIDE_PATHS: &[(&str, &str)] = &[
    (
        "viewer.graphics.forwarded_x11_redraw_hz",
        "viewer.graphics.forwarded_x11_redraw_rate",
    ),
    (
        "viewer.labels.hover_tooltip_delay_ms",
        "viewer.labels.hover_tooltip_delay",
    ),
    (
        "viewer.views.globe.texture_error_pixels",
        "viewer.views.globe.texture_error",
    ),
    (
        "viewer.views.profiles_1d.fixed_resolution_percent",
        "viewer.views.profiles_1d.fixed_resolution",
    ),
    (
        "viewer.views.profiles_1d.box_zoom_min_pixels",
        "viewer.views.profiles_1d.box_zoom_min",
    ),
    (
        "viewer.views.profiles_1d.refinement_delay_ms",
        "viewer.views.profiles_1d.refinement_delay",
    ),
    (
        "viewer.views.slice_2d.fixed_resolution_percent",
        "viewer.views.slice_2d.fixed_resolution",
    ),
    (
        "viewer.views.spatial_3d.fixed_resolution_percent",
        "viewer.views.spatial_3d.fixed_resolution",
    ),
    (
        "viewer.views.world_map.fixed_resolution_percent",
        "viewer.views.world_map.fixed_resolution",
    ),
    (
        "viewer.views.slice_2d.spectral.green_wavelength",
        "viewer.rgb.presets[true_color].green_wavelength",
    ),
    (
        "viewer.views.slice_2d.spectral.blue_wavelength",
        "viewer.rgb.presets[true_color].blue_wavelength",
    ),
    ("viewer.views.slice_2d.spectral", "viewer.spectral"),
    ("viewer.spectral.rgb_presets", "viewer.rgb.presets"),
    ("viewer.spectral.spectrum_width", "viewer.spectrum.width"),
    ("viewer.spectral.spectrum_height", "viewer.spectrum.height"),
    (
        "viewer.spectral.spectrum_opacity",
        "viewer.spectrum.opacity",
    ),
    (
        "viewer.spectral.spectrum_max_cells",
        "viewer.spectrum.max_cells",
    ),
    (
        "viewer.spectral.spectrum_max_bands",
        "viewer.spectrum.max_bands",
    ),
    (
        "viewer.spectral.spectrum_pick_radius",
        "viewer.spectrum.pick_radius",
    ),
    ("viewer.spectral", "viewer.rgb"),
    ("usable_km_1", "usable_width"),
    ("usable_km_2", "usable_height"),
    ("altitude_m", "altitude"),
];

fn user_settings_directory(project: &std::path::Path) -> PathBuf {
    let directory = project.parent().unwrap_or_else(|| std::path::Path::new(""));
    if directory.file_name().is_some_and(|name| name == "runtime") {
        directory.parent().unwrap_or(directory).join("user")
    } else {
        directory.join("user")
    }
}

fn initial_user_overrides(project_file: &std::path::Path) -> std::io::Result<String> {
    // Read the runtime catalog rather than maintaining a second list of source IDs.
    let mut defaults = Project::new().map_err(|error| std::io::Error::other(error.to_string()))?;
    defaults
        .add_project(project_file)
        .map_err(|error| std::io::Error::other(error.to_string()))?;
    defaults
        .parse()
        .map_err(|error| std::io::Error::other(error.to_string()))?;
    let mut contents = USER_OVERRIDE_HEADER.to_owned();
    if let Ok(sources) = defaults.node("dataset_sources") {
        let mut ids: Vec<_> = sources
            .entries()
            .map_err(|error| std::io::Error::other(error.to_string()))?
            .into_iter()
            .map(|(id, _)| id)
            .collect();
        ids.sort();
        for id in ids {
            contents.push_str(&format!("dataset_sources[{id}].enabled = true\n"));
        }
    }
    Ok(contents)
}

fn ensure_user_project(
    project: &std::path::Path,
    directory: &std::path::Path,
) -> std::io::Result<()> {
    for resource in [".cache", "dataset/formats", "dataset/sources"] {
        std::fs::create_dir_all(directory.join(resource))?;
    }
    let dipfile = directory.join(USER_DIPFILE);
    if !dipfile.exists() {
        std::fs::write(dipfile, USER_DIPFILE_TEMPLATE)?;
    } else {
        let contents = std::fs::read_to_string(&dipfile)?;
        if !contents.lines().any(|line| line.trim() == "overrides[]") {
            std::fs::write(
                &dipfile,
                format!(
                    "{}\noverrides[]\n  file = \"{USER_OVERRIDE}\"\n",
                    contents.trim_end()
                ),
            )?;
        }
    }
    migrate_legacy_user_state(project, directory)?;
    migrate_renamed_override_paths(directory)?;
    remove_legacy_runtime_tree(project, directory)?;
    Ok(())
}

fn migrate_renamed_override_paths(user_directory: &std::path::Path) -> std::io::Result<()> {
    let path = user_directory.join(USER_OVERRIDE);
    if !path.is_file() {
        return Ok(());
    }
    let original = std::fs::read_to_string(&path)?;
    let migrated = migrate_override_source(&original);
    if migrated != original {
        std::fs::write(path, migrated)?;
    }
    Ok(())
}

fn migrate_override_path(path: &str) -> String {
    let mut migrated = path.to_owned();
    for (old, new) in RENAMED_OVERRIDE_PATHS {
        if old.starts_with("viewer.") {
            if let Some(suffix) = migrated.strip_prefix(old) {
                if suffix.is_empty() || suffix.starts_with(['.', '[']) {
                    migrated = format!("{new}{suffix}");
                }
            }
        } else {
            migrated = migrated
                .split('.')
                .map(|part| if part == *old { *new } else { part })
                .collect::<Vec<_>>()
                .join(".");
        }
    }
    migrated
}

/// Keep value continuations opaque while resolving indented declaration paths.
#[derive(Default)]
struct OverrideValueSyntax {
    triple: bool,
    quote: Option<u8>,
    depth: usize,
}

impl OverrideValueSyntax {
    fn continuing(&self) -> bool {
        self.triple || self.quote.is_some() || self.depth > 0
    }

    fn scan(&mut self, line: &str) {
        if self.triple {
            if line.contains("\"\"\"") {
                self.triple = false;
            }
            return;
        }
        let bytes = line.as_bytes();
        let mut index = 0;
        while let Some(&byte) = bytes.get(index) {
            if let Some(quote) = self.quote {
                if byte == b'\\' {
                    index += 2;
                    continue;
                }
                if byte == quote {
                    self.quote = None;
                }
            } else if bytes[index..].starts_with(b"\"\"\"") {
                let rest = &line[index + 3..];
                if let Some(end) = rest.find("\"\"\"") {
                    index += 3 + end + 3;
                    continue;
                }
                self.triple = true;
                return;
            } else {
                match byte {
                    b'#' => return,
                    b'\'' | b'"' => self.quote = Some(byte),
                    b'[' | b'{' | b'(' => self.depth += 1,
                    b']' | b'}' | b')' => self.depth = self.depth.saturating_sub(1),
                    _ => {}
                }
            }
            index += 1;
        }
    }
}

struct OverrideScope {
    original_indent: usize,
    output_indent: usize,
    path: String,
    line: usize,
    group: bool,
    has_child: bool,
}

fn migrate_override_array_value(path: &str, tail: &str) -> String {
    let numeric = path.starts_with("dataset_formats[")
        && (path.ends_with(".scan_direction.forward_values")
            || path.ends_with(".scan_direction.backward_values"));
    let strings = path.starts_with("dataset_sources[") && path.ends_with(".tags")
        || path.starts_with("dataset_formats[")
            && (path.ends_with(".scan_direction.forward_groups")
                || path.ends_with(".scan_direction.backward_groups"));
    if !numeric && !strings {
        return tail.to_owned();
    }
    let Some((left, right)) = tail.split_once('=') else {
        return tail.to_owned();
    };
    let value = right.trim_start();
    let mut stream = serde_json::Deserializer::from_str(value).into_iter::<String>();
    let Some(Ok(csv)) = stream.next() else {
        return tail.to_owned();
    };
    let items = csv
        .split(',')
        .map(str::trim)
        .filter(|item| !item.is_empty());
    let replacement = if numeric {
        let Ok(items) = items.map(str::parse::<i64>).collect::<Result<Vec<_>, _>>() else {
            return tail.to_owned();
        };
        if items.is_empty() {
            "none".to_owned()
        } else {
            serde_json::to_string(&items).expect("integer arrays serialize")
        }
    } else {
        serde_json::to_string(&items.collect::<Vec<_>>()).expect("string arrays serialize")
    };
    format!(
        "{left}={}{}{}",
        &right[..right.len() - value.len()],
        replacement,
        &value[stream.byte_offset()..]
    )
}

fn close_override_scope(scopes: &mut Vec<OverrideScope>, lines: &mut [Option<String>]) {
    let scope = scopes.pop().expect("an open override scope");
    if scope.group && !scope.has_child {
        // DIPL overrides reject empty path groups. Relocating their last child
        // can empty several ancestors, so prune them from the inside out.
        lines[scope.line] = lines[scope.line].as_ref().and_then(|line| {
            line.split_once('#')
                .map(|(_, comment)| format!("{}#{comment}", " ".repeat(scope.output_indent)))
        });
    } else if let Some(parent) = scopes.last_mut() {
        parent.has_child = true;
    }
}

fn migrate_override_source(source: &str) -> String {
    let mut original_scopes: Vec<(usize, String)> = Vec::new();
    let mut emitted_scopes: Vec<OverrideScope> = Vec::new();
    let mut syntax = OverrideValueSyntax::default();
    let mut lines = Vec::new();
    for line in source.lines() {
        let trimmed = line.trim_start();
        let indent = line.len() - trimmed.len();
        let end = trimmed
            .find(|c: char| c.is_whitespace() || matches!(c, '=' | ':' | '#'))
            .unwrap_or(trimmed.len());
        let key = &trimmed[..end];
        let declaration = !syntax.continuing()
            && key.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
            && key
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '[' | ']' | '-'));
        let mut emitted = line.to_owned();
        if declaration {
            while original_scopes
                .last()
                .is_some_and(|(level, _)| *level >= indent)
            {
                original_scopes.pop();
            }
            let step = original_scopes
                .last()
                .map_or(indent, |(level, _)| indent - level);
            let path = original_scopes
                .last()
                .map_or_else(|| key.to_owned(), |(_, parent)| format!("{parent}.{key}"));
            let migrated = migrate_override_path(&path);
            // A spectrum child may move outside its former RGB parent. Close
            // scopes until its new parent is representable, then emit the
            // remaining dotted path at that level. Subsequent siblings use
            // the same rule, so no setting is left under a closed old block.
            while emitted_scopes.last().is_some_and(|scope| {
                scope.original_indent >= indent
                    || !migrated
                        .strip_prefix(&scope.path)
                        .is_some_and(|tail| tail.starts_with('.'))
            }) {
                close_override_scope(&mut emitted_scopes, &mut lines);
            }
            let (output_indent, output_key) =
                emitted_scopes
                    .last()
                    .map_or((0, migrated.as_str()), |scope| {
                        (
                            scope.output_indent + step,
                            &migrated[scope.path.len() + 1..],
                        )
                    });
            let padding = if output_indent == indent {
                line[..indent].to_owned()
            } else {
                " ".repeat(output_indent)
            };
            emitted = format!(
                "{padding}{output_key}{}",
                migrate_override_array_value(&migrated, &trimmed[end..])
            );
            original_scopes.push((indent, path));
            let tail = trimmed[end..].trim_start();
            emitted_scopes.push(OverrideScope {
                original_indent: indent,
                output_indent,
                path: migrated,
                line: lines.len(),
                group: !key.ends_with(']') && (tail.is_empty() || tail.starts_with('#')),
                has_child: false,
            });
        } else if !syntax.continuing() && trimmed.starts_with(['?', '!']) {
            if let (Some((level, _)), Some(scope)) = (original_scopes.last(), emitted_scopes.last())
            {
                if indent > *level && *level != scope.output_indent {
                    emitted = format!(
                        "{}{trimmed}",
                        " ".repeat(scope.output_indent + indent - level)
                    );
                }
            }
        }
        syntax.scan(line);
        lines.push(Some(emitted));
    }
    while !emitted_scopes.is_empty() {
        close_override_scope(&mut emitted_scopes, &mut lines);
    }
    lines.into_iter().flatten().collect::<Vec<_>>().join("\n")
        + if source.ends_with('\n') { "\n" } else { "" }
}

fn migrate_legacy_user_state(
    project: &std::path::Path,
    user_directory: &std::path::Path,
) -> std::io::Result<()> {
    let runtime_directory = project.parent().unwrap_or(project);
    let settings_directory = user_directory.parent().unwrap_or(user_directory);
    let project_is_settings_root = runtime_directory == settings_directory;
    let user_override = user_directory.join(USER_OVERRIDE);
    let legacy_overrides = [
        runtime_directory.join(USER_OVERRIDE),
        settings_directory.join(USER_OVERRIDE),
    ];
    if let Some(legacy) = legacy_overrides
        .iter()
        .find(|legacy| **legacy != user_override && legacy.is_file() && !override_is_blank(legacy))
    {
        // Release archives already contain the starter file. It must not block
        // migration of an older installation's actual user choices.
        let pristine = override_is_blank(&user_override)
            || std::fs::read_to_string(&user_override)? == initial_user_overrides(project)?;
        if pristine {
            std::fs::copy(legacy, &user_override)?;
        }
    }
    if !user_override.exists() {
        std::fs::write(&user_override, initial_user_overrides(project)?)?;
    }
    for legacy in legacy_overrides {
        if !project_is_settings_root && legacy != user_override && legacy.is_file() {
            let _ = std::fs::remove_file(legacy);
        }
    }
    let user_cache = user_directory.join(".cache");
    let legacy_caches = [
        runtime_directory.join(".cache"),
        settings_directory.join(".cache"),
    ];
    let mut has_user_cache = std::fs::read_dir(&user_cache)?.next().is_some();
    if !has_user_cache {
        for legacy in &legacy_caches {
            if legacy != &user_cache && legacy.is_dir() {
                copy_directory_contents(legacy, &user_cache)?;
                has_user_cache = std::fs::read_dir(&user_cache)?.next().is_some();
                break;
            }
        }
    }
    if has_user_cache {
        for legacy in legacy_caches {
            if legacy != user_cache && legacy.is_dir() {
                let _ = std::fs::remove_dir_all(legacy);
            }
        }
    }
    Ok(())
}

fn copy_directory_contents(
    source: &std::path::Path,
    destination: &std::path::Path,
) -> std::io::Result<()> {
    std::fs::create_dir_all(destination)?;
    for entry in std::fs::read_dir(source)? {
        let entry = entry?;
        let target = destination.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_directory_contents(&entry.path(), &target)?;
        } else if entry.file_type()?.is_file() {
            std::fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

fn override_is_blank(path: &std::path::Path) -> bool {
    let Ok(contents) = std::fs::read_to_string(path) else {
        return true;
    };
    !contents
        .lines()
        .map(str::trim)
        .any(|line| !line.is_empty() && !line.starts_with('#'))
}

fn remove_legacy_runtime_tree(
    project: &std::path::Path,
    user_directory: &std::path::Path,
) -> std::io::Result<()> {
    let runtime_directory = project.parent().unwrap_or(project);
    let settings_directory = user_directory.parent().unwrap_or(user_directory);
    if runtime_directory == settings_directory || !settings_directory.join("DIPfile").is_file() {
        return Ok(());
    }
    for name in [
        "DIPfile",
        "README.md",
        "dataset",
        "overrides.dip",
        "pics",
        "plugins",
        "plugins.dip",
        "schemas",
        "settings-report.pdf",
        "themes",
        "viewer.dip",
        "viewers",
    ] {
        let path = settings_directory.join(name);
        if path.is_dir() {
            std::fs::remove_dir_all(path)?;
        } else if path.is_file() {
            std::fs::remove_file(path)?;
        }
    }
    Ok(())
}

fn load_project_with_user_resources(
    project_file: &std::path::Path,
    user_directory: &std::path::Path,
) -> Result<Project, Box<dyn std::error::Error>> {
    let mut project = Project::new()?;
    project.add_project(project_file)?;
    let user_dipfile = user_directory.join(USER_DIPFILE);
    if user_dipfile.is_file() {
        let user_dipfile = dunce::canonicalize(&user_dipfile).unwrap_or(user_dipfile);
        project.add_project(user_dipfile)?;
    }
    project.parse()?;
    Ok(project)
}

pub(super) fn settings_help(path: &str) -> Result<String, Box<dyn std::error::Error>> {
    let (project, _) = load_runtime_project()?;
    let node = project.node(path)?;
    let mut help = path.to_owned();
    for (key, label) in [("descr", "Description"), ("url", "Source")] {
        if let Some(value) = node.metadata(key)? {
            help.push_str(&format!("\n{label}: {value}"));
        }
    }
    Ok(help)
}

impl Settings {
    pub(super) fn load() -> Result<Self, Box<dyn std::error::Error>> {
        let (dip, project) = load_runtime_project()?;
        Self::from_project(dip, project, true)
    }

    /// Capture scenes use release defaults plus explicit scene overrides,
    /// without importing or writing personal preferences and resources.
    pub(super) fn for_screenshot(overrides: &str) -> Result<Self, Box<dyn std::error::Error>> {
        let project = runtime_project_path()?;
        let mut dip = Project::new()?;
        dip.add_project(&project)?;
        dip.add_override(overrides)?;
        dip.parse()?;
        Self::from_project(dip, project, false)
    }

    /// Windowless plotting uses release-owned defaults only. Persistent user
    /// overrides, recent files, caches, and machine-local catalogs stay untouched.
    pub(super) fn for_recipe() -> Result<Self, Box<dyn std::error::Error>> {
        let project = runtime_project_path()?;
        let mut dip = Project::new()?;
        dip.add_project(&project)?;
        dip.parse()?;
        Self::from_project(dip, project, false)
    }

    fn from_project(
        dip: Project,
        project: PathBuf,
        load_user_state: bool,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let user_directory = user_settings_directory(&project);
        let values = ViewerValues(&dip);
        let default_view = values.string("application.default_view")?;
        let default_view = ViewMode::from_key(&default_view)
            .expect("DIPL validates viewer.application.default_view");
        let graphics_backend = parse_graphics_backend(&values.string("graphics.backend")?);
        let forwarded_x11_backend =
            parse_graphics_backend(&values.string("graphics.forwarded_x11_backend")?)
                .expect("DIPL validates viewer.graphics.forwarded_x11_backend");
        let forwarded_x11_redraw_rate = values.count("graphics.forwarded_x11_redraw_rate")?;
        let forwarded_x11_redraw_interval =
            Duration::from_millis((1000 / forwarded_x11_redraw_rate as u64).max(1));
        let pinned_default = values.string("data.pinned_default")?;
        let pinned_default = PinnedDefault::from_key(&pinned_default)
            .expect("DIPL validates viewer.data.pinned_default");
        let value_encoding = match values.string("data.value_encoding")?.as_str() {
            "stored" => h5jive_data::ValueEncoding::Stored,
            "physical" => h5jive_data::ValueEncoding::Physical,
            _ => unreachable!("DIPL validates viewer.data.value_encoding"),
        };
        let heatmap_value_min = values.decimal("views.slice_2d.value_min")?;
        let heatmap_value_max = values.decimal("views.slice_2d.value_max")?;
        let heatmap_range_preference =
            ColorRangePreference::from_key(&values.string("views.slice_2d.range_mode")?)
                .expect("DIPL validates viewer.views.slice_2d.range_mode");
        let heatmap_quartile_preference =
            QuartileRangePreference::from_key(&values.string("views.slice_2d.quartile_range")?)
                .expect("DIPL validates viewer.views.slice_2d.quartile_range");
        let colorbar_range_drag = values.boolean("views.slice_2d.colorbar_range_drag")?;
        let sidebar_min_width = values.pixels("layout.sidebar_min_width")?;
        let sidebar_max_width = values.pixels("layout.sidebar_max_width")?;
        let sidebar_width = values.pixels("layout.sidebar_width")?;
        let update_repository =
            super::update::normalize_repository(&values.string("application.update_repository")?)
                .map_err(|error| format!("viewer.application.update_repository: {error}"))?;
        let profiles = dip
            .node("themes")?
            .entries()?
            .into_iter()
            .map(|(name, _)| read_profile(&dip, &name))
            .collect::<Result<Vec<_>, _>>()?;
        let data_color_profiles = read_data_color_profiles(&dip)?;
        let profile_name = values.string("appearance.profile")?;
        let active_profile = profiles
            .iter()
            .position(|profile| profile.name == profile_name)
            .ok_or_else(|| format!("Appearance profile {profile_name} is not loaded"))?;
        let data_profile_name = values.string("data_colors.profile")?;
        let active_data_colors = data_color_profiles
            .iter()
            .position(|profile| profile.name == data_profile_name)
            .ok_or_else(|| format!("Data color profile {data_profile_name} is not loaded"))?;
        let mut palette = profiles[active_profile].palette.clone();
        apply_data_colors(&mut palette, &data_color_profiles[active_data_colors]);
        let settings_root = project.parent().unwrap_or(std::path::Path::new("."));
        let recent_files_cache_path = recent_files_cache_path(&user_directory);
        let recent_files = if load_user_state {
            read_recent_files_cache(&recent_files_cache_path, RECENT_FILES_LIMIT)
        } else {
            Vec::new()
        };
        let file_shortcuts = read_file_shortcuts(&dip, settings_root)?;
        let example_files = read_example_files(&project);
        let example_pairs = read_example_pairs(&project);
        let home_directory = user_home_directory();
        let earth_background_enabled = values.boolean("views.earth_background.enabled")?;
        let earth_background_path = resolve_configured_file(
            &values.string("views.earth_background.path")?,
            home_directory.as_deref(),
        );
        let earth_background_download_url = values.string("views.earth_background.download_url")?;
        let pictures_directory = system_pictures_directory(home_directory.as_deref());
        let figure_export_directory = resolve_export_directory(
            &values.string("export.figure_directory")?,
            home_directory.as_deref(),
            pictures_directory.as_deref(),
        );
        let settings = Self {
            tutorial_tips: values.boolean("application.tutorial_tips")?,
            show_hidden_files: values.boolean("application.show_hidden_files")?,
            update_check_on_startup: values.boolean("application.update_check_on_startup")?,
            update_repository,
            figure_export_directory,
            figure_export_format: values.string("export.format")?,
            figure_export_white_background: values.boolean("export.white_background")?,
            figure_export_include_title: values.boolean("export.include_title")?,
            figure_plot_timeout: Duration::from_secs(
                values
                    .count("export.plot_timeout")?
                    .try_into()
                    .map_err(|_| "viewer.export.plot_timeout exceeds the supported duration")?,
            ),
            recipe_canvas_width: values
                .count("export.recipe_width")?
                .try_into()
                .map_err(|_| "viewer.export.recipe_width exceeds the supported canvas width")?,
            recipe_canvas_height: values
                .count("export.recipe_height")?
                .try_into()
                .map_err(|_| "viewer.export.recipe_height exceeds the supported canvas height")?,
            recipe_pixel_ratio: values
                .count("export.recipe_pixel_ratio")?
                .try_into()
                .map_err(|_| "viewer.export.recipe_pixel_ratio exceeds the supported density")?,
            user_override_path: user_directory.join(USER_OVERRIDE),
            user_directory: canonical_path(&user_directory),
            recent_files,
            recent_files_cache_path,
            file_shortcuts,
            example_files,
            example_pairs,
            path_comparison_enabled: values.boolean("plugins.path_comparison_enabled")?,
            path_comparison_show_groups: values.boolean("plugins.path_comparison.show_groups")?,
            value_comparison_enabled: values.boolean("plugins.value_comparison_enabled")?,
            value_comparison_max_cells: values
                .count("plugins.value_comparison.preview_max_cells")?,
            dataset_manipulation_enabled: values.boolean("plugins.dataset_manipulation_enabled")?,
            dataset_manipulation_chunk_elements: values
                .count("plugins.dataset_manipulation.chunk_elements")?,
            spatiotemporal_subset_enabled: values
                .boolean("plugins.spatiotemporal_subset_enabled")?,
            spatiotemporal_subset_preview_max_points: values
                .count("plugins.spatiotemporal_subset.preview_max_points")?,
            spatiotemporal_subset_mosaic_max_cells: values
                .count("plugins.spatiotemporal_subset.mosaic_max_cells")?,
            spatiotemporal_subset_mosaic_max_values: values
                .count("plugins.spatiotemporal_subset.mosaic_max_values")?,
            dipl_data_pattern_enabled: values.boolean("plugins.dipl_data_pattern_enabled")?,
            dipl_data_pattern_include_dataset_values: values
                .boolean("plugins.dipl_data_pattern.include_dataset_values")?,
            dipl_data_pattern_include_attributes: values
                .boolean("plugins.dipl_data_pattern.include_attributes")?,
            dipl_data_pattern_include_attribute_values: values
                .boolean("plugins.dipl_data_pattern.include_attribute_values")?,
            dipl_data_pattern_include_dimensions: values
                .boolean("plugins.dipl_data_pattern.include_dimensions")?,
            dipl_data_pattern_include_unlimited_dimensions: values
                .boolean("plugins.dipl_data_pattern.include_unlimited_dimensions")?,
            dipl_data_pattern_max_dataset_values: values
                .count("plugins.dipl_data_pattern.max_dataset_values")?,
            dipl_data_pattern_max_attribute_values: values
                .count("plugins.dipl_data_pattern.max_attribute_values")?,
            dataset_rules: read_dataset_rules(&dip)?,
            dataset_sources: read_dataset_sources(
                &dip,
                project.parent().unwrap(),
                &user_directory,
            )?,
            profiles,
            active_profile,
            data_color_profiles,
            active_data_colors,
            default_view,
            graphics_backend,
            forwarded_x11_backend,
            forwarded_x11_redraw_interval,
            sidebar_width,
            sidebar_min_width,
            sidebar_max_width,
            viewer_min_width: values.pixels("layout.viewer_min_width")?,
            details_panel_fraction: values.fraction("layout.details_fraction")?,
            panel_min_height: values.pixels("layout.panel_min_height")?,
            splitter_width: values.pixels("layout.splitter_width")?,
            dual_split_fraction: values.fraction("layout.dual_split_fraction")?,
            dual_min_pane_fraction: values.fraction("layout.dual_min_pane_fraction")?,
            view_button_height: values.pixels("layout.view_button_height")?,
            view_button_gap: values.pixels("layout.view_button_gap")?,
            update_button_width: values.pixels("layout.refresh_button_width")?,
            update_button_height: values.pixels("layout.refresh_button_height")?,
            tree_max_depth: bounded_count(
                &values,
                "tree.max_depth",
                compiled_limits::RESOURCE_LIMITS.tree_max_depth,
            )?,
            tree_max_objects: bounded_count(
                &values,
                "tree.max_objects",
                compiled_limits::RESOURCE_LIMITS.tree_max_objects,
            )?,
            pinned_default,
            value_encoding,
            display_decimals: values.count("format.decimals")?,
            show_value_units: values.boolean("labels.show_value_units")?,
            show_axis_units: values.boolean("labels.show_axis_units")?,
            show_long_name: values.boolean("labels.show_long_name")?,
            tree_metadata_tooltips: values.boolean("labels.tree_metadata_tooltips")?,
            hover_tooltip_delay: Duration::from_millis(
                values.count("labels.hover_tooltip_delay")? as u64
            ),
            region_cache_entries: values.count("data.region_cache_entries")?,
            table_text_value_limit: values.count("data.table_text_value_limit")?,
            coordinate_cache_entries: values.count("data.coordinate_cache_entries")?,
            statistics_sample_values: bounded_count(
                &values,
                "statistics.sample_values",
                compiled_limits::RESOURCE_LIMITS.statistics_sample_values,
            )?,
            histogram_bins: values.count("statistics.histogram_bins")?,
            details_max_width: values.pixels("layout.details_max_width")?,
            table_columns_per_page: values.count("views.data.table.columns_per_page")?,
            table_row_header_width: values.pixels("views.data.table.row_header_width")?,
            table_value_column_width: values.pixels("views.data.table.value_column_width")?,
            table_scrollbar_padding: values.pixels("views.data.table.scrollbar_padding")?,
            heatmap_cell_size: values.pixels("views.slice_2d.cell_size")?,
            rgb: read_rgb_settings(&dip, &values)?,
            spectrum: read_spectrum_settings(&values)?,
            heatmap_range_preference,
            heatmap_quartile_preference,
            heatmap_value_min,
            heatmap_value_max,
            colorbar_range_drag,
            heatmap_invert_row_axis: values.boolean("views.slice_2d.invert_row_axis")?,
            heatmap_max_cells: bounded_count(
                &values,
                "views.slice_2d.max_cells",
                compiled_limits::RESOURCE_LIMITS.slice_max_cells,
            )?,
            slice_max_cells_limit: compiled_limits::RESOURCE_LIMITS.slice_max_cells,
            distribution_min_width: values.pixels("views.profiles_1d.min_width")?,
            distribution_min_height: values.pixels("views.profiles_1d.min_height")?,
            distribution_x_tick_spacing: values.pixels("views.profiles_1d.x_tick_spacing")?,
            distribution_y_tick_intervals: values.count("views.profiles_1d.y_tick_intervals")?,
            profile_invert_value_axis: values.boolean("views.profiles_1d.invert_value_axis")?,
            profile_max_zoom: f64::from(values.fraction("views.profiles_1d.max_zoom")?),
            profile_zoom_factor: f64::from(values.fraction("views.profiles_1d.zoom_factor")?),
            profile_max_bins: values.count("views.profiles_1d.max_bins")?,
            profile_box_zoom_min: values.fraction("views.profiles_1d.box_zoom_min")?,
            profile_hover_tooltip: values.boolean("views.profiles_1d.hover_tooltip")?,
            profile_hover_radius: values.fraction("views.profiles_1d.hover_radius")?,
            profile_refinement_delay: Duration::from_millis(
                values.count("views.profiles_1d.refinement_delay")? as u64,
            ),
            volume_hover_tooltip: values.boolean("views.spatial_3d.hover_tooltip")?,
            volume_axis_label_gap: values.fraction("views.spatial_3d.axis_label_gap")?,
            volume_axis_tick_length: values.fraction("views.spatial_3d.axis_tick_length")?,
            volume_max_zoom: values.fraction("views.spatial_3d.max_zoom")?,
            volume_back_brightness: values.fraction("views.spatial_3d.back_brightness")?,
            volume_preview_max_voxels: bounded_count(
                &values,
                "views.spatial_3d.preview_max_voxels",
                compiled_limits::RESOURCE_LIMITS.volume_preview_max_voxels,
            )?,
            volume_preview_max_voxels_limit: compiled_limits::RESOURCE_LIMITS
                .volume_preview_max_voxels,
            map_max_points: values.count("views.world_map.max_points")?,
            map_render_max_points: compiled_limits::RESOURCE_LIMITS.map_render_max_points,
            map_auto_fit: values.boolean("views.world_map.auto_fit")?,
            map_zoom_detail_factor: values.fraction("views.world_map.zoom_detail_factor")?,
            map_screen_samples: values.count("views.world_map.screen_samples")?,
            map_point_radius: values.fraction("views.world_map.point_radius")?,
            map_show_pics: values.boolean("views.world_map.show_pics")?,
            map_grid_labels: values.boolean("views.world_map.grid_labels")?,
            map_pinned_default: PinnedDefault::from_key(
                &values.string("views.world_map.pinned_default")?,
            )
            .expect("DIPL validates world map pinned_default"),
            globe_pinned_default: PinnedDefault::from_key(
                &values.string("views.globe.pinned_default")?,
            )
            .expect("DIPL validates globe pinned_default"),
            globe_auto_fit: values.boolean("views.globe.auto_fit")?,
            map_max_zoom: values.fraction("views.world_map.max_zoom")?,
            map_site_zoom: values.fraction("views.world_map.site_zoom")?,
            map_zoom_factor: values.fraction("views.world_map.zoom_factor")?,
            globe_zoom_min: values.fraction("views.globe.zoom_min")?,
            globe_zoom_max: values.fraction("views.globe.zoom_max")?,
            globe_zoom_factor: values.fraction("views.globe.zoom_factor")?,
            globe_texture_error: values.fraction("views.globe.texture_error")?,
            globe_satellite_radius_factor: values
                .fraction("views.globe.satellite_radius_factor")?,
            globe_satellite_playback_duration: Duration::from_secs_f32(
                values
                    .fraction("views.globe.satellite_playback_duration")?
                    .max(0.1),
            ),
            globe_satellite_loop: values.boolean("views.globe.satellite_loop")?,
            globe_satellite_max_samples: values.count("views.globe.satellite_max_samples")?,
            globe_satellite_marker_radius: values.pixels("views.globe.satellite_marker_radius")?,
            earth_background_enabled,
            earth_background_path,
            earth_background_download_url,
            earth_background_max_width: u32::try_from(
                values.count("views.earth_background.max_width")?,
            )
            .expect("DIPL bounds views.earth_background.max_width"),
            earth_background_map_zoom: values.fraction("views.earth_background.map_zoom")?,
            earth_background_globe_zoom: values.fraction("views.earth_background.globe_zoom")?,
            earth_background_detail_buffer: values
                .fraction("views.earth_background.detail_buffer")?,
            pics_sites: read_pics_sites(&dip)?,
            show_dataset_shape: values.boolean("tree.show_dataset_shape")?,
            title: values.string("application.title")?,
            palette,
            view_defaults: ViewDefaults {
                heatmap_log_scale: values.boolean("views.slice_2d.default_log_scale")?,
                heatmap_resolution: ResolutionDefaults {
                    mode: resolution_mode(&values, "views.slice_2d.resolution_mode")?,
                    fixed_percent: resolution_percent(&values, "views.slice_2d.fixed_resolution")?,
                },
                profile_log_scale: values.boolean("views.profiles_1d.default_log_scale")?,
                profile_resolution: ResolutionDefaults {
                    mode: resolution_mode(&values, "views.profiles_1d.resolution_mode")?,
                    fixed_percent: resolution_percent(
                        &values,
                        "views.profiles_1d.fixed_resolution",
                    )?,
                },
                volume_opacity: values.fraction("views.spatial_3d.default_opacity")?,
                volume_log_scale: values.boolean("views.spatial_3d.default_log_scale")?,
                volume_resolution: ResolutionDefaults {
                    mode: resolution_mode(&values, "views.spatial_3d.resolution_mode")?,
                    fixed_percent: resolution_percent(
                        &values,
                        "views.spatial_3d.fixed_resolution",
                    )?,
                },
                map_resolution: ResolutionDefaults {
                    mode: resolution_mode(&values, "views.world_map.resolution_mode")?,
                    fixed_percent: resolution_percent(&values, "views.world_map.fixed_resolution")?,
                },
                map_log_scale: values.boolean("views.world_map.default_log_scale")?,
                map_opacity: values.fraction("views.world_map.default_opacity")?,
                globe_log_scale: values.boolean("views.globe.default_log_scale")?,
                globe_opacity: values.fraction("views.globe.default_opacity")?,
            },
        };
        Ok(settings)
    }

    pub(super) fn set_tutorial_tips(&mut self, enabled: bool) -> std::io::Result<()> {
        write_tutorial_tip_override(&self.user_override_path, enabled)?;
        self.tutorial_tips = enabled;
        Ok(())
    }

    pub(super) fn set_update_check_on_startup(&mut self, enabled: bool) -> std::io::Result<()> {
        write_update_check_override(&self.user_override_path, enabled)?;
        self.update_check_on_startup = enabled;
        Ok(())
    }

    pub(super) fn set_show_hidden_files(&mut self, enabled: bool) -> std::io::Result<()> {
        write_show_hidden_files_override(&self.user_override_path, enabled)?;
        self.show_hidden_files = enabled;
        Ok(())
    }

    pub(super) fn set_globe_satellite_loop(&mut self, enabled: bool) -> std::io::Result<()> {
        write_globe_satellite_loop_override(&self.user_override_path, enabled)?;
        self.globe_satellite_loop = enabled;
        Ok(())
    }

    pub(super) fn colorbar_preferred_range(&self) -> PreferredColorRange {
        match self.heatmap_range_preference {
            ColorRangePreference::Auto | ColorRangePreference::Fixed => PreferredColorRange::Full,
            ColorRangePreference::Quartile => match self.heatmap_quartile_preference {
                QuartileRangePreference::Quartiles => PreferredColorRange::Quartiles,
                QuartileRangePreference::Percentiles2To98 => PreferredColorRange::Percentiles2To98,
            },
        }
    }

    pub(super) fn set_colorbar_preferred_range(
        &mut self,
        preference: PreferredColorRange,
    ) -> std::io::Result<()> {
        let quartile_range = preference.quartile_range();
        write_color_range_preference_override(
            &self.user_override_path,
            preference.range_mode_key(),
            quartile_range.map(QuartileRangePreference::key),
        )?;
        self.heatmap_range_preference = match preference {
            PreferredColorRange::Full => ColorRangePreference::Auto,
            PreferredColorRange::Percentiles2To98 | PreferredColorRange::Quartiles => {
                ColorRangePreference::Quartile
            }
        };
        if let Some(quartile_range) = quartile_range {
            self.heatmap_quartile_preference = quartile_range;
        }
        Ok(())
    }

    pub(super) fn set_earth_background_path(&mut self, path: PathBuf) -> std::io::Result<()> {
        let path = canonical_path(&path);
        write_earth_background_selection_override(&self.user_override_path, &path)?;
        self.earth_background_path = Some(path);
        self.earth_background_enabled = true;
        Ok(())
    }

    pub(super) fn set_earth_background_enabled(&mut self, enabled: bool) -> std::io::Result<()> {
        write_earth_background_enabled_override(&self.user_override_path, enabled)?;
        self.earth_background_enabled = enabled;
        Ok(())
    }

    pub(super) fn set_active_profile(&mut self, index: usize) -> std::io::Result<()> {
        let Some(profile) = self.profiles.get(index) else {
            return Ok(());
        };
        write_profile_override(&self.user_override_path, &profile.name)?;
        self.active_profile = index;
        self.palette = self.profiles[index].palette.clone();
        self.apply_data_colors_to_palette();
        Ok(())
    }

    pub(super) fn set_data_color_profile(&mut self, index: usize) -> std::io::Result<()> {
        let Some(profile) = self.data_color_profiles.get(index) else {
            return Ok(());
        };
        write_data_color_profile_override(&self.user_override_path, &profile.name)?;
        self.active_data_colors = index;
        self.apply_data_colors_to_palette();
        Ok(())
    }

    pub(super) fn data_colors(&self) -> &DataColorProfile {
        &self.data_color_profiles[self.active_data_colors]
    }

    pub(super) fn data_colormap(&self) -> ColormapPreset {
        self.data_colors().colormap
    }

    fn apply_data_colors_to_palette(&mut self) {
        let colors = self.data_colors().clone();
        apply_data_colors(&mut self.palette, &colors);
    }

    pub(super) fn record_recent_file(&mut self, path: &std::path::Path) -> std::io::Result<()> {
        self.record_recent_files(std::iter::once(path.to_path_buf()))
    }

    pub(super) fn record_recent_files(
        &mut self,
        paths: impl IntoIterator<Item = PathBuf>,
    ) -> std::io::Result<()> {
        let previous = self.recent_files.clone();
        for path in paths {
            remember_recent_file(&mut self.recent_files, &path, RECENT_FILES_LIMIT);
        }
        if self.recent_files == previous {
            return Ok(());
        }
        write_recent_files_cache(&self.recent_files_cache_path, &self.recent_files)
    }

    pub(super) fn user_settings_directory(&self) -> PathBuf {
        self.user_directory.clone()
    }
}

#[cfg(test)]
mod settings_tests {
    use super::{
        default_wgpu_backends, ensure_user_project, forwarded_x11_from_env, initial_user_overrides,
        load_project_with_user_resources, migrate_override_source, migrate_renamed_override_paths,
        read_example_files, read_example_pairs, read_file_shortcuts, read_recent_files_cache,
        recent_files_cache_path, remember_recent_file, resolve_configured_file,
        resolve_export_directory, user_settings_directory, write_recent_files_cache,
        ResolutionMode, Settings, ViewerValues,
    };
    use crate::core::{RgbDisplayPreference, RgbStretchPreference, RgbTransfer};
    use dear_app::wgpu;
    use scinumtools3::Project;
    use std::path::Path;
    use std::time::Duration;

    #[test]
    fn profile_and_slice_origin_defaults_match_conventions() {
        let settings = Settings::load().unwrap();
        assert!(!settings.profile_invert_value_axis);
        assert!(settings.heatmap_invert_row_axis);
    }

    #[test]
    fn hover_tooltip_delay_defaults_to_250_ms() {
        let settings = Settings::load().unwrap();
        assert_eq!(settings.hover_tooltip_delay, Duration::from_millis(250));
    }

    #[test]
    fn profile_hover_defaults_load_from_dipl() {
        let settings = Settings::for_screenshot("").unwrap();
        assert!(settings.profile_hover_tooltip);
        assert_eq!(settings.profile_hover_radius, 6.0);
    }

    #[test]
    fn view_resolution_defaults_are_loaded_from_dipl() {
        let settings = Settings::load().unwrap();
        assert_eq!(
            settings.view_defaults.heatmap_resolution.mode,
            ResolutionMode::Adaptive
        );
        assert_eq!(settings.view_defaults.heatmap_resolution.fixed_percent, 100);
        assert_eq!(
            settings.view_defaults.profile_resolution.mode,
            ResolutionMode::Adaptive
        );
        assert_eq!(settings.view_defaults.profile_resolution.fixed_percent, 100);
        assert_eq!(
            settings.view_defaults.volume_resolution.mode,
            ResolutionMode::Adaptive
        );
        assert_eq!(settings.view_defaults.volume_resolution.fixed_percent, 100);
        assert_eq!(
            settings.view_defaults.map_resolution.mode,
            ResolutionMode::Adaptive
        );
        assert_eq!(settings.view_defaults.map_resolution.fixed_percent, 100);
    }

    #[test]
    fn forwarded_x11_detection_uses_loopback_displays_and_ssh_sessions() {
        for display in ["localhost:10.0", "127.0.0.1:10.0", "[::1]:10.0"] {
            assert!(forwarded_x11_from_env(true, Some(display), false, false));
        }
        assert!(forwarded_x11_from_env(true, Some(":0"), false, true));
        assert!(!forwarded_x11_from_env(true, Some(":0"), false, false));
        assert!(!forwarded_x11_from_env(
            true,
            Some("localhost:10.0"),
            true,
            true
        ));
        assert!(!forwarded_x11_from_env(
            false,
            Some("localhost:10.0"),
            false,
            true
        ));
        assert!(!forwarded_x11_from_env(true, None, false, true));
        assert!(!forwarded_x11_from_env(true, Some(""), false, true));
    }

    #[test]
    fn forwarded_x11_uses_the_configured_backend_only_on_linux() {
        let forwarded = wgpu::Backends::GL;
        if cfg!(target_os = "linux") {
            assert_eq!(default_wgpu_backends(true, forwarded), wgpu::Backends::GL);
            assert_eq!(
                default_wgpu_backends(false, forwarded),
                wgpu::Backends::VULKAN | wgpu::Backends::GL
            );
        } else {
            assert_eq!(
                default_wgpu_backends(true, forwarded),
                wgpu::Backends::PRIMARY
            );
        }
    }

    #[test]
    fn file_picker_hides_dot_prefixed_entries_by_default() {
        assert!(!Settings::load().unwrap().show_hidden_files);
    }

    #[test]
    fn update_defaults_are_loaded_from_dipl() {
        let settings = Settings::load().unwrap();
        assert!(settings.update_check_on_startup);
        assert_eq!(settings.update_repository, "vrtulka23/h5jive");
    }

    #[test]
    fn figure_export_defaults_are_loaded_from_dipl() {
        let settings = Settings::load().unwrap();
        assert_eq!(settings.figure_export_format, "png");
        assert!(!settings.figure_export_white_background);
        assert!(settings.figure_export_include_title);
    }

    #[test]
    fn earth_background_defaults_and_path_resolution_load_from_dipl() {
        let root = std::env::temp_dir().join(format!(
            "h5jive-earth-background-settings-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let home = root.join("home");
        std::fs::create_dir_all(&home).unwrap();
        let user_directory = root.join("user");
        std::fs::create_dir_all(&user_directory).unwrap();

        let runtime = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../settings/runtime/DIPfile");
        let project = load_project_with_user_resources(&runtime, &user_directory).unwrap();
        let values = ViewerValues(&project);
        let configured_path = values.string("views.earth_background.path").unwrap();
        assert_eq!(configured_path, "");
        assert!(resolve_configured_file(&configured_path, Some(&home)).is_none());
        assert_eq!(
            values
                .string("views.earth_background.download_url")
                .unwrap(),
            "https://naciscdn.org/naturalearth/10m/raster/NE2_HR_LC_SR_W_DR.zip"
        );
        assert!(values.boolean("views.earth_background.enabled").unwrap());
        assert_eq!(
            values.count("views.earth_background.max_width").unwrap(),
            8192
        );
        assert_eq!(
            values.fraction("views.earth_background.map_zoom").unwrap(),
            8.0
        );
        assert_eq!(
            values
                .fraction("views.earth_background.globe_zoom")
                .unwrap(),
            2.0
        );
        assert_eq!(
            values
                .fraction("views.earth_background.detail_buffer")
                .unwrap(),
            0.25
        );

        assert_eq!(resolve_configured_file("", Some(&home)), None);
        assert_eq!(
            resolve_configured_file("maps/earth.tif", Some(&home)),
            Some(super::canonical_path(&home.join("maps/earth.tif")))
        );
        assert_eq!(
            resolve_configured_file("~/maps/earth.tif", Some(&home)),
            Some(super::canonical_path(&home.join("maps/earth.tif")))
        );
        let absolute = root.join("absolute.tif");
        assert_eq!(
            resolve_configured_file(&absolute.to_string_lossy(), Some(&home)),
            Some(super::canonical_path(&absolute))
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn figure_export_directory_prefers_pictures_then_home() {
        let root = std::env::temp_dir().join(format!(
            "h5jive-export-directory-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let home = root.join("home");
        let pictures = home.join("Pictures");
        std::fs::create_dir_all(&pictures).unwrap();

        assert_eq!(
            resolve_export_directory("", Some(&home), Some(&pictures)),
            super::canonical_path(&pictures)
        );
        assert_eq!(
            resolve_export_directory("", Some(&home), Some(&root.join("missing"))),
            super::canonical_path(&home)
        );
        assert_eq!(
            resolve_export_directory("figures/exports", Some(&home), Some(&pictures)),
            super::canonical_path(&home.join("figures/exports"))
        );

        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn user_settings_follow_the_installed_or_source_settings_root() {
        assert_eq!(
            user_settings_directory(Path::new("/opt/h5jive/settings/DIPfile")),
            Path::new("/opt/h5jive/settings/user")
        );
        assert_eq!(
            user_settings_directory(Path::new("/repo/settings/runtime/DIPfile")),
            Path::new("/repo/settings/user")
        );
    }

    #[test]
    fn active_user_settings_directory_is_canonical_and_exists() {
        let settings = Settings::load().unwrap();
        let directory = settings.user_settings_directory();
        assert!(directory.is_absolute());
        assert!(directory.is_dir());
        assert_eq!(directory.file_name(), Some(std::ffi::OsStr::new("user")));
        assert_eq!(
            super::canonical_path(settings.user_override_path.parent().unwrap()),
            directory
        );
    }

    #[test]
    fn recent_files_cache_keeps_newest_unique_paths_up_to_the_limit() {
        let root = std::env::temp_dir().join(format!(
            "h5jive-recent-files-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let cache_path = recent_files_cache_path(&root);
        let first = root.join("h5jive-recent-a.h5");
        let second = root.join("h5jive-recent-b.h5");
        let third = root.join("h5jive-recent-c.h5");
        let fourth = root.join("h5jive-recent-d.h5");
        let mut recent = Vec::new();
        remember_recent_file(&mut recent, &first, 3);
        remember_recent_file(&mut recent, &second, 3);
        remember_recent_file(&mut recent, &first, 3);
        assert_eq!(
            recent,
            vec![
                super::canonical_path(&first),
                super::canonical_path(&second)
            ]
        );

        remember_recent_file(&mut recent, &third, 3);
        remember_recent_file(&mut recent, &fourth, 3);
        write_recent_files_cache(&cache_path, &recent).unwrap();
        assert_eq!(
            read_recent_files_cache(&cache_path, 3),
            vec![
                super::canonical_path(&fourth),
                super::canonical_path(&third),
                super::canonical_path(&first),
            ]
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn file_shortcuts_are_loaded_from_the_dipl_collection() {
        let runtime = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../settings/runtime/DIPfile");
        let root = runtime.parent().unwrap();
        let mut project = Project::new().unwrap();
        project.add_project(&runtime).unwrap();
        project
            .add_override(
                "viewer.application.file_shortcuts[zeta]\n  label = \"Zulu\"\n  path = \"relative/data.h5\"\n\nviewer.application.file_shortcuts[alpha]\n  label = \"Alpha\"\n  path = \"/tmp/alpha.h5\"\n\nviewer.application.file_shortcuts[fallback]\n  path = \"/tmp/fallback.h5\"\n",
            )
            .unwrap();
        project.parse().unwrap();

        let shortcuts = read_file_shortcuts(&project, root).unwrap();
        assert_eq!(
            shortcuts
                .iter()
                .map(|shortcut| shortcut.label.as_str())
                .collect::<Vec<_>>(),
            ["Alpha", "fallback", "Zulu"]
        );
        assert_eq!(
            shortcuts[0].path,
            super::canonical_path(Path::new("/tmp/alpha.h5"))
        );
        assert_eq!(
            shortcuts[2].path,
            super::canonical_path(&root.join("relative/data.h5"))
        );
    }

    #[test]
    fn rgb_presets_are_loaded_from_the_dipl_collection() {
        let defaults = Settings::for_screenshot("").unwrap();
        assert!(!defaults.rgb.show_missing);
        assert_eq!(defaults.rgb.stretch, RgbStretchPreference::Auto);
        assert_eq!((defaults.rgb.lower, defaults.rgb.upper), (2.0, 98.0));
        assert_eq!(
            (defaults.rgb.fixed_lower, defaults.rgb.fixed_upper),
            (0.0, 1.0)
        );
        assert_eq!(defaults.rgb.transfer, RgbTransfer::Srgb);
        assert_eq!(defaults.rgb.gamma, 2.2);
        assert_eq!(defaults.rgb.stretch_sample_values, 65_536);
        let visible_fill = Settings::for_screenshot("viewer.rgb.show_missing = true\n").unwrap();
        assert!(visible_fill.rgb.show_missing);
        let overridden = Settings::for_screenshot(
            "viewer.rgb.stretch = \"fixed\"\nviewer.rgb.lower_percentile = 1\nviewer.rgb.upper_percentile = 99\nviewer.rgb.stretch_sample_values = 1024\nviewer.rgb.fixed_lower = 0.05\nviewer.rgb.fixed_upper = 0.95\nviewer.rgb.transfer = \"gamma\"\nviewer.rgb.gamma = 1.0\n",
        )
        .unwrap();
        assert_eq!(overridden.rgb.stretch, RgbStretchPreference::Fixed);
        assert_eq!((overridden.rgb.lower, overridden.rgb.upper), (1.0, 99.0));
        assert_eq!(
            (overridden.rgb.fixed_lower, overridden.rgb.fixed_upper),
            (0.05, 0.95)
        );
        assert_eq!(overridden.rgb.transfer, RgbTransfer::Gamma);
        assert_eq!(overridden.rgb.gamma, 1.0);
        assert_eq!(overridden.rgb.stretch_sample_values, 1024);
        assert!(Settings::for_screenshot("viewer.rgb.stretch_sample_values = 16").is_err());
        assert_eq!(
            overridden.rgb.rgb_display(),
            RgbDisplayPreference {
                stretch: RgbStretchPreference::Fixed,
                lower_percentile: 1.0,
                upper_percentile: 99.0,
                fixed_lower: 0.05,
                fixed_upper: 0.95,
                transfer: RgbTransfer::Gamma,
                gamma: 1.0,
            }
        );
        let presets = &defaults.rgb.presets;
        assert_eq!(
            presets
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
        assert_eq!(presets[0].wavelengths(), [665.0, 560.0, 490.0]);
        assert_eq!(presets[1].wavelengths(), [842.0, 665.0, 560.0]);
        assert_eq!(presets[2].wavelengths(), [842.0, 560.0, 490.0]);
        assert_eq!(presets[3].wavelengths(), [2200.0, 1650.0, 1200.0]);
        assert_eq!(presets[4].wavelengths(), [1600.0, 842.0, 665.0]);

        let custom = Settings::for_screenshot(
            "viewer.rgb.presets[agriculture].enabled = false\n\nviewer.rgb.presets[true_color].red_wavelength = 0.7 um\n\nviewer.rgb.presets[red_edge]\n  label = \"Red Edge\"\n  red_wavelength = 842 nm\n  green_wavelength = 665 nm\n  blue_wavelength = 560 nm\n",
        )
        .unwrap();
        assert!(!custom
            .rgb
            .presets
            .iter()
            .any(|preset| preset.label() == "Agriculture"));
        let overridden = custom
            .rgb
            .presets
            .iter()
            .find(|preset| preset.label() == "True Color")
            .unwrap()
            .wavelengths();
        assert!((overridden[0] - 700.0).abs() < 1e-9);
        assert_eq!([overridden[1], overridden[2]], [560.0, 490.0]);
        let red_edge = custom
            .rgb
            .presets
            .iter()
            .find(|preset| preset.label() == "Red Edge")
            .unwrap();
        assert_eq!(red_edge.wavelengths(), [842.0, 665.0, 560.0]);

        let fallback = Settings::for_screenshot(
            "viewer.rgb.presets[unlabeled]\n  red_wavelength = 900 nm\n  green_wavelength = 800 nm\n  blue_wavelength = 700 nm\n",
        )
        .unwrap();
        assert!(fallback
            .rgb
            .presets
            .iter()
            .any(|preset| preset.label() == "unlabeled"
                && preset.wavelengths() == [900.0, 800.0, 700.0]));

        assert!(Settings::for_screenshot(
            "viewer.rgb.presets[duplicate]\n  label = \"True Color\"\n  red_wavelength = 900 nm\n  green_wavelength = 800 nm\n  blue_wavelength = 700 nm\n",
        )
        .is_err());
        assert!(Settings::for_screenshot("viewer.rgb.enabled = false")
            .unwrap()
            .rgb
            .options()
            .is_none());
    }

    #[test]
    fn bundled_example_catalog_resolves_to_existing_files() {
        let runtime = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../settings/runtime/DIPfile");
        let examples = read_example_files(&runtime);

        assert!(!examples.is_empty());
        for example in &examples {
            assert!(
                example.path.is_file(),
                "missing bundled example {} at {}",
                example.label,
                example.path.display()
            );
            assert!(!example.description.is_empty());
        }
        assert_eq!(examples.first().unwrap().group, "Arrays and views");
        assert_eq!(examples.last().unwrap().group, "Geospatial");

        let pairs = read_example_pairs(&runtime);
        assert_eq!(pairs.len(), 2);
        for pair in &pairs {
            assert_eq!(pair.group, "Plugin Lab");
            for path in &pair.paths {
                assert!(
                    path.is_file(),
                    "missing bundled example pair {} path {}",
                    pair.label,
                    path.display()
                );
            }
            assert!(!pair.description.is_empty());
        }
    }

    #[test]
    fn user_project_is_created_with_resource_and_override_examples() {
        let root = std::env::temp_dir().join(format!(
            "h5jive-user-dipfile-template-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let runtime = root.join("runtime");
        let user = root.join("user");
        std::fs::create_dir_all(&runtime).unwrap();
        std::fs::write(runtime.join("DIPfile"), "").unwrap();

        ensure_user_project(&runtime.join("DIPfile"), &user).unwrap();

        let dipfile = std::fs::read_to_string(user.join("DIPfile")).unwrap();
        assert!(dipfile.contains("code[]"));
        assert!(dipfile.contains("dataset/sources/my_source.dip"));
        assert!(dipfile.contains("overrides[]\n  file = \"overrides.dip\"\n"));
        assert!(user.join("overrides.dip").is_file());
        assert!(user.join(".cache").is_dir());
        assert!(user.join("dataset/formats").is_dir());
        assert!(user.join("dataset/sources").is_dir());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn renamed_override_paths_are_migrated() {
        let root = std::env::temp_dir().join(format!(
            "h5jive-renamed-override-migration-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let runtime = root.join("runtime");
        let user = root.join("user");
        std::fs::create_dir_all(&runtime).unwrap();
        std::fs::create_dir_all(&user).unwrap();
        std::fs::write(runtime.join("DIPfile"), "").unwrap();
        let overrides = user.join("overrides.dip");
        std::fs::write(
            &overrides,
            concat!(
                "# Keep comments and unrelated settings intact.\n",
                "# viewer.labels.hover_tooltip_delay_ms = 999\n",
                "viewer.labels.hover_tooltip_delay_ms = 500\n",
                "viewer.views.world_map.fixed_resolution_percent = 50\n",
                "viewer.views.profiles_1d.box_zoom_min_pixels = 8\n",
                "viewer.views.slice_2d.spectral.green_wavelength = 550\n",
                "viewer.views.slice_2d.spectral.blue_wavelength = 470\n",
                "viewer.views.slice_2d.spectral.gamma = 1.2\n",
                "viewer.spectral.spectrum_opacity = 0.85\n",
                "viewer.spectral.show_missing = true\n",
                "pics[algeria_3].usable_km_1 = 100\n",
                "pics[algeria_3].altitude_m = 245\n",
                "viewer.application.file_shortcuts[example].path = \"/data/altitude_m\"\n",
                "dataset_sources[gome].enabled = false\n",
            ),
        )
        .unwrap();

        ensure_user_project(&runtime.join("DIPfile"), &user).unwrap();

        assert_eq!(
            std::fs::read_to_string(&overrides).unwrap(),
            concat!(
                "# Keep comments and unrelated settings intact.\n",
                "# viewer.labels.hover_tooltip_delay_ms = 999\n",
                "viewer.labels.hover_tooltip_delay = 500\n",
                "viewer.views.world_map.fixed_resolution = 50\n",
                "viewer.views.profiles_1d.box_zoom_min = 8\n",
                "viewer.rgb.presets[true_color].green_wavelength = 550\n",
                "viewer.rgb.presets[true_color].blue_wavelength = 470\n",
                "viewer.rgb.gamma = 1.2\n",
                "viewer.spectrum.opacity = 0.85\n",
                "viewer.rgb.show_missing = true\n",
                "pics[algeria_3].usable_width = 100\n",
                "pics[algeria_3].altitude = 245\n",
                "viewer.application.file_shortcuts[example].path = \"/data/altitude_m\"\n",
                "dataset_sources[gome].enabled = false\n",
            )
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn legacy_spectral_blocks_migrate_and_load_rgb_and_spectrum_settings() {
        let workspace = h5jive_data::TempWorkspace::new("spectral-override-migration").unwrap();
        let overrides = workspace.path().join("overrides.dip");
        for (header, indent, sibling) in [
            (
                "viewer.spectral",
                0,
                "viewer.application.tutorial_tips = false\n",
            ),
            (
                "viewer\n  spectral",
                2,
                "  application\n    tutorial_tips = false\n",
            ),
            (
                "viewer\n  views\n    slice_2d\n      spectral",
                6,
                "      invert_row_axis = false\n  application\n    tutorial_tips = false\n",
            ),
        ] {
            let children = concat!(
                "show_missing = true\n",
                "spectrum_width = 600 px\n",
                "spectrum_opacity = 0.8\n",
                "gamma = 1.4\n",
                "rgb_presets[true_color]\n",
                "  red_wavelength = 700 nm\n",
            );
            let source = format!(
                "{header}\n{}{sibling}",
                children
                    .lines()
                    .map(|line| format!("{}{line}\n", " ".repeat(indent + 2)))
                    .collect::<String>()
            );
            std::fs::write(&overrides, &source).unwrap();
            migrate_renamed_override_paths(workspace.path()).unwrap();
            let migrated = std::fs::read_to_string(&overrides).unwrap();
            let settings = Settings::for_screenshot(&migrated).unwrap_or_else(|error| {
                panic!("Could not load migrated overrides: {error}\n{migrated}")
            });
            assert!(settings.rgb.show_missing);
            assert_eq!(settings.spectrum.width, 600.0);
            assert!((settings.spectrum.opacity - 0.8).abs() < 1e-6);
            assert_eq!(settings.rgb.gamma, 1.4);
            let preset = settings
                .rgb
                .presets
                .iter()
                .find(|preset| preset.label() == "True Color")
                .unwrap();
            assert_eq!(preset.wavelengths()[0], 700.0);
            assert!(!settings.tutorial_tips);
            if indent == 6 {
                assert!(!settings.heatmap_invert_row_axis);
            }
            migrate_renamed_override_paths(workspace.path()).unwrap();
            assert_eq!(
                std::fs::read_to_string(&overrides).unwrap(),
                migrated,
                "migration must be idempotent"
            );
        }
        // A block containing only spectrum controls must not leave an empty
        // RGB prefix, which DIPL rejects even when the moved values are valid.
        std::fs::write(
            &overrides,
            "viewer.spectral # Spectrum sizing\n  spectrum_width = 700 px\n  spectrum_height = 400 px\n",
        )
        .unwrap();
        migrate_renamed_override_paths(workspace.path()).unwrap();
        let migrated = std::fs::read_to_string(&overrides).unwrap();
        assert_eq!(
            migrated,
            "# Spectrum sizing\nviewer.spectrum.width = 700 px\nviewer.spectrum.height = 400 px\n"
        );
        let settings = Settings::for_screenshot(&migrated).unwrap();
        assert_eq!(settings.spectrum.width, 700.0);
        assert_eq!(settings.spectrum.height, 400.0);
    }

    #[test]
    fn override_migration_preserves_comments_multiline_values_and_unrelated_paths() {
        let source = concat!(
            "# viewer.spectral.show_missing = false\n",
            "viewer.spectral_custom.name = \"viewer.spectral.gamma\"\n",
            "notes str = \"\"\"\n",
            "viewer.spectral\n",
            "  spectrum_width = 700 px\n",
            "\"\"\"\n",
            "names str[] = [\n",
            "  \"viewer.spectral.gamma\",\n",
            "  'viewer.spectral.spectrum_width'\n",
            "]\n",
            "viewer.spectral\n",
            "  spectrum_width = 600 px # keep this comment\n",
            "    ?descr \"viewer.spectral.spectrum_width\"\n",
            "  show_missing = true",
        );
        let migrated = migrate_override_source(source);
        let (unchanged, _) = source.rsplit_once("viewer.spectral\n").unwrap();
        assert!(migrated.starts_with(unchanged));
        assert!(migrated.ends_with(concat!(
            "viewer.spectrum.width = 600 px # keep this comment\n",
            "  ?descr \"viewer.spectral.spectrum_width\"\n",
            "viewer.rgb.show_missing = true",
        )));
        assert_eq!(migrate_override_source(&migrated), migrated);
    }

    #[test]
    fn legacy_csv_overrides_migrate_to_typed_arrays_and_preserve_rules() {
        let legacy = concat!(
            "dataset_formats[gome2_l1b].scan_direction\n",
            "  forward_values = \"1, 3\" # forward codes\n",
            "  backward_values = \"2, 4\"\n",
            "dataset_formats[gome_l1b].scan_direction.forward_groups = \"MODE_NADIR, CUSTOM\"\n",
            "dataset_sources[gome2].tags = \" Satellite, UVN \"\n",
        );
        let migrated = migrate_override_source(legacy);
        assert!(migrated.contains("forward_values = [1,3] # forward codes"));
        let settings = Settings::for_screenshot(&migrated).unwrap();
        let scan = settings
            .dataset_rules
            .iter()
            .find(|rule| rule.sensor == "GOME-2")
            .unwrap()
            .scan_direction
            .as_ref()
            .unwrap();
        assert_eq!(scan.forward_values, [1, 3]);
        assert_eq!(scan.backward_values, [2, 4]);
        let source = settings
            .dataset_sources
            .iter()
            .find(|source| source.id == "gome2")
            .unwrap();
        assert_eq!(source.tags, ["satellite", "uvn"]);
        assert_eq!(migrate_override_source(&migrated), migrated);
        let disabled = migrate_override_source(
            "dataset_formats[gome2_l1b].scan_direction.variable = \"\"\ndataset_formats[gome2_l1b].scan_direction.forward_values = \"\"\ndataset_formats[gome2_l1b].scan_direction.backward_values = \"\"\n"
        );
        assert!(Settings::for_screenshot(&disabled).is_ok());
        assert_eq!(
            migrate_override_source("dataset_sources[gome2].tags = [\"ocean,color\"]"),
            "dataset_sources[gome2].tags = [\"ocean,color\"]"
        );
    }

    #[test]
    fn typed_scan_arrays_validate_missing_flags_and_overlapping_codes() {
        for value in ["[]", "none", "[\"wrong\"]", "\"1,3\""] {
            let overrides =
                format!("dataset_formats[gome2_l1b].scan_direction.forward_values = {value}\n");
            assert!(
                Settings::for_screenshot(&overrides).is_err(),
                "accepted {value}"
            );
        }
        assert!(Settings::for_screenshot(
            "dataset_formats[gome2_l1b].scan_direction.forward_values = [1,2]\n"
        )
        .is_err());
        let settings = Settings::for_screenshot(
            "dataset_formats[gome2_l1b].scan_direction.forward_values = [-1,0,3]\n",
        )
        .unwrap();
        let scan = settings
            .dataset_rules
            .iter()
            .find(|rule| rule.sensor == "GOME-2")
            .unwrap()
            .scan_direction
            .as_ref()
            .unwrap();
        assert_eq!(scan.forward_values, [-1, 0, 3]);
    }

    #[test]
    fn format_layout_items_inherit_schema_defaults_and_constraints() {
        let layout = concat!(
            "dataset_formats[s5p_tropomi].layouts[]\n",
            "  file_glob = \"CUSTOM_*.nc\"\n",
            "  observation_group = \"SCIENCE\"\n",
            "  coordinate_group = \"NAVIGATION\"\n",
        );
        let settings = Settings::for_screenshot(layout).unwrap();
        let rule = settings
            .dataset_rules
            .iter()
            .find(|rule| rule.file_glob == "CUSTOM_*.nc")
            .unwrap();
        assert_eq!(rule.latitude, "latitude");
        assert_eq!(rule.longitude, "longitude");
        assert_eq!(rule.time_coordinate, "time");
        assert_eq!(rule.default_time, 0);
        assert!(Settings::for_screenshot(&format!("{layout}  default_time = -1\n")).is_err());
        assert!(Settings::for_screenshot(
            &layout.replace("  observation_group = \"SCIENCE\"\n", "")
        )
        .is_err());
    }

    #[test]
    fn calibration_catalogs_require_nonempty_url_metadata() {
        let runtime = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../settings/runtime/DIPfile");
        for annotation in [
            "",
            "  ?url \"\"\n",
            "  ?url \"   \"\n",
            "  ?url \"https://example.org/site\"\n",
        ] {
            let mut dip = Project::new().unwrap();
            dip.add_project(&runtime).unwrap();
            dip.add_source(&format!(
                "pics[audit_site] : calibration_site\n{annotation}  name = \"Example site\"\n  country = \"Example\"\n  category = \"Desert PICS\"\n  center_latitude = 0 deg\n  center_longitude = 0 deg\n  roi_name = \"Example ROI\"\n  roi_south = -1 deg\n  roi_north = 1 deg\n  roi_west = -1 deg\n  roi_east = 1 deg\n  status = \"Reference\"\n  notes = \"\"\n"
            )).unwrap();
            assert_eq!(
                dip.parse().is_ok(),
                annotation.contains("https://example.org")
            );
        }
    }

    #[test]
    fn registered_custom_gui_theme_can_be_selected_and_unknown_theme_is_rejected() {
        let runtime = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../settings/runtime/DIPfile");
        let custom = include_str!("../../../../settings/runtime/themes/h5jive.dip")
            .replace("themes[h5jive]", "themes[custom]");
        let mut dip = Project::new().unwrap();
        dip.add_project(&runtime).unwrap();
        dip.add_source(&custom).unwrap();
        dip.add_override("viewer.appearance.profile = \"custom\"\n")
            .unwrap();
        dip.parse().unwrap();
        let settings = Settings::from_project(dip, runtime, false).unwrap();
        assert_eq!(settings.profiles[settings.active_profile].name, "custom");
        assert!(
            Settings::for_screenshot("viewer.appearance.profile = \"missing_theme\"\n").is_err()
        );
    }

    #[test]
    fn first_install_seeds_all_bundled_source_switches_and_preserves_user_choices() {
        let root = std::env::temp_dir().join(format!(
            "h5jive-source-switches-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let runtime = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../settings/runtime/DIPfile");
        let user = root.join("user");
        ensure_user_project(&runtime, &user).unwrap();
        let override_path = user.join("overrides.dip");
        let contents = std::fs::read_to_string(&override_path).unwrap();
        assert!(contents.contains("# dataset_sources[gome].root = \"/data/GOME\""));
        let project = load_project_with_user_resources(&runtime, &user).unwrap();
        let sources_node = project.node("dataset_sources").unwrap();
        let sources = sources_node.entries().unwrap();
        assert!(!sources.is_empty());
        assert_eq!(
            contents
                .lines()
                .filter(|line| line.starts_with("dataset_sources["))
                .count(),
            sources.len()
        );
        for (id, _) in sources {
            assert!(contents.contains(&format!("dataset_sources[{id}].enabled = true\n")));
            assert!(project
                .node(&format!("dataset_sources[{id}].enabled"))
                .unwrap()
                .as_bool()
                .unwrap());
        }
        drop(sources_node);
        drop(project);
        let edited = contents.replace(
            "dataset_sources[gome].enabled = true",
            "dataset_sources[gome].enabled = false",
        );
        std::fs::write(&override_path, &edited).unwrap();
        ensure_user_project(&runtime, &user).unwrap();
        assert_eq!(std::fs::read_to_string(&override_path).unwrap(), edited);
        let project = load_project_with_user_resources(&runtime, &user).unwrap();
        assert!(!project
            .node("dataset_sources[gome].enabled")
            .unwrap()
            .as_bool()
            .unwrap());
        drop(project);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn legacy_override_migrates_over_starter_but_preserves_user_edits() {
        let root = std::env::temp_dir().join(format!(
            "h5jive-user-override-migration-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let runtime = root.join("runtime");
        let user = root.join("user");
        std::fs::create_dir_all(&runtime).unwrap();
        std::fs::write(runtime.join("DIPfile"), "").unwrap();
        std::fs::write(
            runtime.join("overrides.dip"),
            "viewer.data.pinned_default = \"end\"\n",
        )
        .unwrap();

        // Simulate the untouched starter file shipped in a release archive.
        std::fs::create_dir_all(&user).unwrap();
        std::fs::write(
            user.join("overrides.dip"),
            initial_user_overrides(&runtime.join("DIPfile")).unwrap(),
        )
        .unwrap();

        ensure_user_project(&runtime.join("DIPfile"), &user).unwrap();

        assert_eq!(
            std::fs::read_to_string(user.join("overrides.dip")).unwrap(),
            "viewer.data.pinned_default = \"end\"\n"
        );
        assert!(!runtime.join("overrides.dip").exists());

        let edited = "dataset_sources[gome].enabled = false\n";
        std::fs::write(user.join("overrides.dip"), edited).unwrap();
        std::fs::write(
            runtime.join("overrides.dip"),
            "viewer.data.pinned_default = \"end\"\n",
        )
        .unwrap();
        ensure_user_project(&runtime.join("DIPfile"), &user).unwrap();
        assert_eq!(
            std::fs::read_to_string(user.join("overrides.dip")).unwrap(),
            edited
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn legacy_flat_install_moves_state_and_removes_old_runtime_files() {
        let root = std::env::temp_dir().join(format!(
            "h5jive-flat-layout-migration-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let runtime = root.join("runtime");
        let user = root.join("user");
        std::fs::create_dir_all(runtime.join("schemas")).unwrap();
        std::fs::create_dir_all(root.join(".cache/datasets")).unwrap();
        std::fs::write(runtime.join("DIPfile"), "").unwrap();
        std::fs::write(root.join("DIPfile"), "legacy").unwrap();
        std::fs::write(root.join("viewer.dip"), "legacy").unwrap();
        std::fs::write(root.join("overrides.dip"), "base = 7\n").unwrap();
        std::fs::write(root.join(".cache/datasets/index.json"), "cached").unwrap();

        ensure_user_project(&runtime.join("DIPfile"), &user).unwrap();

        assert_eq!(
            std::fs::read_to_string(user.join("overrides.dip")).unwrap(),
            "base = 7\n"
        );
        assert!(user.join(".cache/datasets/index.json").is_file());
        assert!(!root.join(".cache").exists());
        assert!(!root.join("DIPfile").exists());
        assert!(!root.join("viewer.dip").exists());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn active_legacy_flat_project_keeps_its_override_file() {
        let root = std::env::temp_dir().join(format!(
            "h5jive-active-flat-settings-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let user = root.join("user");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(
            root.join("DIPfile"),
            "overrides[]\n  file = \"overrides.dip\"\n",
        )
        .unwrap();
        std::fs::write(root.join("overrides.dip"), "base = 7\n").unwrap();

        ensure_user_project(&root.join("DIPfile"), &user).unwrap();

        assert_eq!(
            std::fs::read_to_string(user.join("overrides.dip")).unwrap(),
            "base = 7\n"
        );
        assert!(root.join("overrides.dip").is_file());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn user_dipfile_registers_only_schema_aware_resources() {
        let root = std::env::temp_dir().join(format!(
            "h5jive-user-settings-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let project_directory = root.join("project");
        let user_directory = root.join("user");
        std::fs::create_dir_all(&project_directory).unwrap();
        std::fs::create_dir_all(user_directory.join("dataset/sources")).unwrap();
        let project_file = project_directory.join("DIPfile");
        std::fs::write(
            &project_file,
            "schemas[]\n  name = \"custom_item\"\n  string = \"value int\"\n\ncode[]\n  file = \"base.dip\"\n",
        )
        .unwrap();
        std::fs::write(project_directory.join("base.dip"), "base int = 1\n").unwrap();
        std::fs::write(
            user_directory.join("DIPfile"),
            "code[]\n  file = \"dataset/sources/custom.dip\"\n\noverrides[]\n  file = \"overrides.dip\"\n",
        )
        .unwrap();
        std::fs::write(user_directory.join("overrides.dip"), "base = 3\n").unwrap();
        std::fs::write(
            user_directory.join("dataset/sources/custom.dip"),
            "custom[example] : custom_item\n  value = 5\n",
        )
        .unwrap();
        std::fs::write(user_directory.join("stray.dip"), "stray int = 9\n").unwrap();

        let project = load_project_with_user_resources(&project_file, &user_directory).unwrap();

        assert_eq!(project.node("base").unwrap().as_i64().unwrap(), 3);
        assert_eq!(
            project
                .node("custom[example].value")
                .unwrap()
                .as_i64()
                .unwrap(),
            5
        );
        assert!(project.node("stray").is_err());
        std::fs::remove_dir_all(root).unwrap();
    }
}

#[cfg(test)]
mod limit_tests {
    use super::{check_compiled_limit, compiled_limits, Settings};

    #[test]
    fn runtime_budgets_fit_compiled_ceilings() {
        let settings = Settings::load().unwrap();
        let limits = compiled_limits::RESOURCE_LIMITS;
        assert!(settings.tree_max_depth <= limits.tree_max_depth);
        assert!(settings.tree_max_objects <= limits.tree_max_objects);
        assert!(settings.statistics_sample_values <= limits.statistics_sample_values);
        assert!(settings.heatmap_max_cells <= limits.slice_max_cells);
        assert!(settings.volume_preview_max_voxels <= limits.volume_preview_max_voxels);
        assert_eq!(settings.map_render_max_points, limits.map_render_max_points);
        assert_eq!(
            check_compiled_limit(
                "tree.max_depth",
                limits.tree_max_depth + 1,
                limits.tree_max_depth
            )
            .unwrap_err(),
            format!(
                "viewer.tree.max_depth is {}, above the compiled maximum of {}",
                limits.tree_max_depth + 1,
                limits.tree_max_depth
            )
        );
    }
}

#[cfg(test)]
mod package_tests {
    use super::{
        copy_packaged_settings, write_data_color_profile_override,
        write_globe_satellite_loop_override, write_profile_override,
        write_show_hidden_files_override, write_tutorial_tip_override,
    };

    #[cfg(target_os = "macos")]
    #[test]
    fn app_bundle_uses_sibling_settings() {
        use std::path::{Path, PathBuf};

        assert_eq!(
            super::adjacent_bundle_project(Path::new(
                "/tmp/h5jive/H5Jive.app/Contents/MacOS/h5jive"
            )),
            Some(PathBuf::from("/tmp/h5jive/settings/runtime/DIPfile"))
        );
        assert_eq!(
            super::adjacent_bundle_project(Path::new("/tmp/h5jive")),
            None
        );
    }

    #[test]
    fn tutorial_tip_choice_preserves_other_dipl_overrides() {
        let path = std::env::temp_dir().join(format!(
            "h5jive-tutorial-overrides-{}-{}.dip",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::write(&path, "# keep this\nviewer.appearance.profile = \"light\"\nviewer.application.tutorial_tips = true\n").unwrap();
        write_tutorial_tip_override(&path, false).unwrap();
        write_tutorial_tip_override(&path, true).unwrap();
        let result = std::fs::read_to_string(&path).unwrap();
        assert!(result.contains("# keep this"));
        assert!(result.contains("viewer.appearance.profile = \"light\""));
        assert_eq!(
            result
                .matches("viewer.application.tutorial_tips = true")
                .count(),
            1
        );
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn hidden_file_choice_preserves_other_dipl_overrides() {
        let path = std::env::temp_dir().join(format!(
            "h5jive-hidden-file-overrides-{}-{}.dip",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::write(
            &path,
            "# keep this\nviewer.appearance.profile = \"light\"\nviewer.application.show_hidden_files = false\n",
        )
        .unwrap();
        write_show_hidden_files_override(&path, true).unwrap();
        write_show_hidden_files_override(&path, false).unwrap();
        let result = std::fs::read_to_string(&path).unwrap();
        assert!(result.contains("# keep this"));
        assert!(result.contains("viewer.appearance.profile = \"light\""));
        assert_eq!(
            result
                .matches("viewer.application.show_hidden_files = false")
                .count(),
            1
        );
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn satellite_loop_choice_preserves_other_dipl_overrides() {
        let path = std::env::temp_dir().join(format!(
            "h5jive-satellite-loop-overrides-{}-{}.dip",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::write(
            &path,
            "# keep this\nviewer.appearance.profile = \"light\"\nviewer.views.globe.satellite_loop = false\n",
        )
        .unwrap();
        write_globe_satellite_loop_override(&path, true).unwrap();
        let result = std::fs::read_to_string(&path).unwrap();
        assert!(result.contains("# keep this"));
        assert!(result.contains("viewer.appearance.profile = \"light\""));
        assert_eq!(
            result
                .matches("viewer.views.globe.satellite_loop = true")
                .count(),
            1
        );
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn color_range_choice_persists_preferred_mode_and_quartile_span() {
        let path = std::env::temp_dir().join(format!(
            "h5jive-color-range-overrides-{}-{}.dip",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::write(
            &path,
            "# keep this\nviewer.appearance.profile = \"dark\"\nviewer.views.slice_2d.range_mode = \"auto\"\n",
        )
        .unwrap();
        let mut settings = super::Settings::load().unwrap();
        settings.user_override_path = path.clone();

        settings
            .set_colorbar_preferred_range(super::PreferredColorRange::Percentiles2To98)
            .unwrap();
        assert_eq!(
            settings.heatmap_range_preference,
            super::ColorRangePreference::Quartile
        );
        assert_eq!(
            settings.heatmap_quartile_preference,
            super::QuartileRangePreference::Percentiles2To98
        );
        assert_eq!(
            settings.colorbar_preferred_range(),
            super::PreferredColorRange::Percentiles2To98
        );
        let result = std::fs::read_to_string(&path).unwrap();
        assert!(result.contains("# keep this"));
        assert!(result.contains("viewer.appearance.profile = \"dark\""));
        assert_eq!(
            result
                .matches("viewer.views.slice_2d.range_mode = \"quart\"")
                .count(),
            1
        );
        assert_eq!(
            result
                .matches("viewer.views.slice_2d.quartile_range = \"p2_p98\"")
                .count(),
            1
        );

        settings
            .set_colorbar_preferred_range(super::PreferredColorRange::Quartiles)
            .unwrap();
        let result = std::fs::read_to_string(&path).unwrap();
        assert_eq!(
            result
                .matches("viewer.views.slice_2d.quartile_range = \"q1_q3\"")
                .count(),
            1
        );
        assert!(!result.contains("viewer.views.slice_2d.quartile_range = \"p2_p98\""));

        settings
            .set_colorbar_preferred_range(super::PreferredColorRange::Full)
            .unwrap();
        assert_eq!(
            settings.heatmap_range_preference,
            super::ColorRangePreference::Auto
        );
        assert_eq!(
            settings.colorbar_preferred_range(),
            super::PreferredColorRange::Full
        );
        let result = std::fs::read_to_string(&path).unwrap();
        assert_eq!(
            result
                .matches("viewer.views.slice_2d.range_mode = \"auto\"")
                .count(),
            1
        );
        assert!(result.contains("viewer.views.slice_2d.quartile_range = \"q1_q3\""));
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn earth_background_selection_override_preserves_other_dipl_overrides() {
        let path = std::env::temp_dir().join(format!(
            "h5jive-earth-background-overrides-{}-{}.dip",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::write(
            &path,
            "# keep this\nviewer.appearance.profile = \"dark\"\nviewer.views.earth_background.path = \"/old/earth.tif\"\nviewer.views.earth_background.enabled = false\n",
        )
        .unwrap();
        let background = std::path::Path::new("/tmp/h5jive-cache/earth background.tif");
        super::write_earth_background_selection_override(&path, background).unwrap();
        let result = std::fs::read_to_string(&path).unwrap();
        assert!(result.contains("# keep this"));
        assert!(result.contains("viewer.appearance.profile = \"dark\""));
        assert_eq!(
            result
                .matches("viewer.views.earth_background.enabled = true")
                .count(),
            1
        );
        assert_eq!(
            result
                .matches("viewer.views.earth_background.path = \"/tmp/h5jive-cache/earth background.tif\"")
                .count(),
            1
        );
        assert!(!result.contains("/old/earth.tif"));

        super::write_earth_background_enabled_override(&path, false).unwrap();
        let result = std::fs::read_to_string(&path).unwrap();
        assert!(result.contains("viewer.appearance.profile = \"dark\""));
        assert!(result.contains(
            "viewer.views.earth_background.path = \"/tmp/h5jive-cache/earth background.tif\""
        ));
        assert_eq!(
            result
                .matches("viewer.views.earth_background.enabled = false")
                .count(),
            1
        );
        assert!(!result.contains("viewer.views.earth_background.enabled = true"));
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn appearance_choice_preserves_other_dipl_overrides() {
        let path = std::env::temp_dir().join(format!(
            "h5jive-appearance-overrides-{}-{}.dip",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::write(
            &path,
            "# keep this\nviewer.appearance.profile = \"dark\"\nviewer.application.tutorial_tips = false\n",
        )
        .unwrap();
        write_profile_override(&path, "dark").unwrap();
        write_profile_override(&path, "light").unwrap();
        write_tutorial_tip_override(&path, false).unwrap();
        write_profile_override(&path, "soft_slate").unwrap();
        let result = std::fs::read_to_string(&path).unwrap();
        assert!(result.contains("# keep this"));
        assert!(result.contains("viewer.application.tutorial_tips = false"));
        assert_eq!(
            result
                .matches("viewer.appearance.profile = \"soft_slate\"")
                .count(),
            1
        );
        assert!(!result.contains("viewer.appearance.profile = \"light\""));
        assert!(!result.contains("viewer.appearance.profile = \"dark\""));
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn data_color_choice_preserves_other_dipl_overrides() {
        let path = std::env::temp_dir().join(format!(
            "h5jive-data-color-overrides-{}-{}.dip",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::write(
            &path,
            "# keep this\nviewer.appearance.profile = \"dark\"\nviewer.data_colors.profile = \"viridis_high_contrast\"\n",
        )
        .unwrap();
        write_data_color_profile_override(&path, "plasma_high_contrast").unwrap();
        write_data_color_profile_override(&path, "cividis_accessible").unwrap();
        let result = std::fs::read_to_string(&path).unwrap();
        assert!(result.contains("# keep this"));
        assert!(result.contains("viewer.appearance.profile = \"dark\""));
        assert_eq!(
            result
                .matches("viewer.data_colors.profile = \"cividis_accessible\"")
                .count(),
            1
        );
        assert!(!result.contains("viewer.data_colors.profile = \"viridis_high_contrast\""));
        assert!(!result.contains("viewer.data_colors.profile = \"plasma_high_contrast\""));
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn data_color_profile_override_is_accepted() {
        use scinumtools3::Project;

        let runtime =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../settings/runtime/DIPfile");
        let parse = |override_text: &str| {
            let mut project = Project::new().unwrap();
            project.add_project(&runtime).unwrap();
            project.add_override(override_text).unwrap();
            project.parse()
        };
        assert!(parse("viewer.data_colors.profile = \"cividis_accessible\"\n").is_ok());
    }

    #[test]
    fn colorbar_range_mode_accepts_quart_via_dipl() {
        use super::{ColorRangePreference, QuartileRangePreference, ViewerValues};
        use scinumtools3::Project;

        let runtime =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../settings/runtime/DIPfile");
        let mut project = Project::new().unwrap();
        project.add_project(&runtime).unwrap();
        project
            .add_override(
                "viewer.views.slice_2d.range_mode = \"quart\"\nviewer.views.slice_2d.quartile_range = \"p2_p98\"\n",
            )
            .unwrap();
        project.parse().unwrap();
        let values = ViewerValues(&project);
        assert_eq!(
            ColorRangePreference::from_key(&values.string("views.slice_2d.range_mode").unwrap()),
            Some(ColorRangePreference::Quartile)
        );
        assert_eq!(
            QuartileRangePreference::from_key(
                &values.string("views.slice_2d.quartile_range").unwrap()
            ),
            Some(QuartileRangePreference::Percentiles2To98)
        );
    }

    #[test]
    fn special_colors_reject_neutrals_and_colormap_collisions() {
        let settings = super::Settings::load().unwrap();
        let original = &settings.data_color_profiles[0];
        for neutral in [
            super::rgb8(0, 0, 0),
            super::rgb8(255, 255, 255),
            super::rgb8(80, 80, 80),
        ] {
            for index in 0..4 {
                let mut profile = original.clone();
                match index {
                    0 => profile.nan = neutral,
                    1 => profile.positive_inf = neutral,
                    2 => profile.negative_inf = neutral,
                    _ => profile.fill = neutral,
                }
                assert!(super::validate_data_color_profile(&profile)
                    .unwrap_err()
                    .contains("chroma"));
            }
        }
        let mut profile = original.clone();
        profile.nan = profile.colormap.sample(0.0, &settings.palette);
        assert!(super::validate_data_color_profile(&profile)
            .unwrap_err()
            .contains("colormap"));
        profile = original.clone();
        profile.fill = profile.nan;
        assert!(super::validate_data_color_profile(&profile)
            .unwrap_err()
            .contains("apart"));
    }

    #[test]
    fn comparison_colors_and_chroma_are_runtime_dipl_parameters() {
        let runtime =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../settings/runtime/DIPfile");
        let mut project = scinumtools3::Project::new().unwrap();
        project.add_project(&runtime).unwrap();
        project.add_override(
            "themes[dark].status_same = \"#00AA00\"\nthemes[dark].status_different = \"#CC0000\"\nthemes[dark].heatmap_mid = \"#FFFFFF\"\nthemes[dark].positive_inf = \"#000000\"\ndata_color_profiles[viridis_high_contrast].min_special_chroma = 31.0\n",
        ).unwrap();
        project.parse().unwrap();
        let theme = super::read_profile(&project, "dark").unwrap();
        assert_eq!(theme.palette.status_same, super::rgb8(0, 170, 0));
        assert_eq!(theme.palette.status_different, super::rgb8(204, 0, 0));
        let data = super::read_data_color_profile(&project, "viridis_high_contrast").unwrap();
        assert_eq!(data.min_special_chroma, 31.0);
        super::validate_data_color_profile(&data).unwrap();
    }

    #[test]
    fn profile_series_colors_are_loaded_from_runtime_overrides() {
        let runtime =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../settings/runtime/DIPfile");
        let mut project = scinumtools3::Project::new().unwrap();
        project.add_project(&runtime).unwrap();
        project
            .add_override("data_color_profiles[viridis_high_contrast].series_1 = \"#123456\"\n")
            .unwrap();
        project.parse().unwrap();
        let data = super::read_data_color_profile(&project, "viridis_high_contrast").unwrap();
        assert_eq!(
            data.series[0],
            [18.0 / 255.0, 52.0 / 255.0, 86.0 / 255.0, 1.0]
        );
        let settings = super::Settings::load().unwrap();
        for theme in &settings.profiles {
            let mut palette = theme.palette.clone();
            super::apply_data_colors(&mut palette, &data);
            assert_eq!(palette.series, data.series);
            assert_eq!(palette.nan, data.nan);
        }
    }

    #[test]
    fn packaged_defaults_update_without_replacing_user_overrides_or_cache() {
        let root = std::env::temp_dir().join(format!(
            "h5jive-package-settings-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let source = root.join("source");
        let destination = root.join("user");
        std::fs::create_dir_all(source.join("runtime/schemas")).unwrap();
        std::fs::create_dir_all(source.join("user/dataset/sources")).unwrap();
        std::fs::create_dir_all(destination.join("user/.cache/datasets")).unwrap();
        std::fs::create_dir_all(destination.join("user/dataset/sources")).unwrap();
        std::fs::write(source.join("runtime/DIPfile"), "first").unwrap();
        std::fs::write(source.join("overrides.dip"), "bundled").unwrap();
        std::fs::write(source.join("runtime/schemas/viewer.dip"), "schema").unwrap();
        std::fs::write(source.join("user/dataset/sources/local.dip"), "bundled").unwrap();
        std::fs::write(destination.join("overrides.dip"), "user").unwrap();
        std::fs::write(destination.join("user/overrides.dip"), "local override").unwrap();
        std::fs::write(
            destination.join("user/.cache/datasets/index.json"),
            "cached",
        )
        .unwrap();
        std::fs::write(
            destination.join("user/dataset/sources/local.dip"),
            "local user source",
        )
        .unwrap();
        copy_packaged_settings(&source, &destination).unwrap();
        std::fs::write(source.join("runtime/DIPfile"), "second").unwrap();
        copy_packaged_settings(&source, &destination).unwrap();
        assert_eq!(
            std::fs::read_to_string(destination.join("runtime/DIPfile")).unwrap(),
            "second"
        );
        assert_eq!(
            std::fs::read_to_string(destination.join("user/overrides.dip")).unwrap(),
            "local override"
        );
        assert_eq!(
            std::fs::read_to_string(destination.join("user/.cache/datasets/index.json")).unwrap(),
            "cached"
        );
        assert_eq!(
            std::fs::read_to_string(destination.join("runtime/schemas/viewer.dip")).unwrap(),
            "schema"
        );
        assert_eq!(
            std::fs::read_to_string(destination.join("user/dataset/sources/local.dip")).unwrap(),
            "local user source"
        );
        std::fs::remove_dir_all(root).unwrap();
    }
}
