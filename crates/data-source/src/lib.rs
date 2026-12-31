//! HDF5/NetCDF access and bounded NetCDF export for H5Jive.
use hdf5_metno::{
    dataset::Layout as H5Layout,
    filters::Filter as H5Filter,
    types::{FloatSize, IntSize, TypeDescriptor, VarLenArray, VarLenAscii, VarLenUnicode},
    Dataset as H5Dataset, File as H5File, Hyperslab, ObjectReference1, ReferencedObject,
    SliceOrIndex,
};
use ndarray::{ArrayD, IxDyn};
use netcdf_reader::{
    NcAttrValue, NcAttribute, NcFile, NcFormat, NcSliceInfo, NcSliceInfoElem, NcType,
};
use std::{
    cell::RefCell,
    collections::HashMap,
    error::Error,
    fmt,
    path::{Component, Path, PathBuf},
    sync::{Arc, OnceLock, RwLock},
};
mod axis_edges;
mod backends;
pub mod cf;
mod comparison;
mod crs;
pub use comparison::{validate_physical_comparison, ComparisonMode};
mod dataset_content;
mod dataset_operations;
mod derived;
mod dipl_data_pattern;
mod file;
mod file_operations;
mod find_replace;
mod formats;
mod geolocation;
mod metadata;
mod model;
mod numeric;
mod plotting;
mod prepared;
pub use plotting::{
    prepare_plot, PlotData, PlotMapping, PlotNormalization, PlotRequest, PlotSource, PlotSpec,
    PlotXMode, PLOT_BIN_CEILING, PLOT_POINT_CEILING,
};
mod products;
mod raster;
use numeric::NumericMetadata;
mod satellite;
mod spectrum_export;
mod statistics;
mod subset;
mod temp;
mod traversal;
pub use axis_edges::{axis_cell_edges, AxisEdgeKind};
use backends::envi::EnviRaster;
use backends::geotiff::GeoTiffRaster;
pub use crs::{
    Ellipsoid, ProjectedCrs, ProjectionMethod, TransverseMercator, WGS84_INVERSE_FLATTENING,
    WGS84_SEMI_MAJOR_AXIS,
};
pub use dataset_content::{compare_dataset_contents, DatasetContentComparison};
pub use dataset_operations::{
    execute_dataset_operation, AxisRange, DatasetOperation, DatasetOperationRequest,
    DatasetOutputTarget,
};
pub use derived::{
    nearest_spectral_band, DerivedPlan, DerivedRecipe, DerivedSemantics, RgbPreset,
    SpectralDefaults,
};
pub use dipl_data_pattern::{
    check_dipl_data_pattern_with_snt, extract_classic_netcdf_data_pattern,
    extract_dipl_data_pattern_with_snt, DataPatternAttribute, DataPatternCheck,
    DataPatternCheckDifference, DataPatternDataset, DataPatternDimension, DataPatternFlags,
    DataPatternFormat, DataPatternGroup, DataPatternGroupNode, DataPatternOptions, DataPatternType,
    DataPatternValue, DiplDataPattern,
};
pub use file_operations::{
    copy_hdf5_object, copy_missing_objects, copy_plan, dataset_path_parts, replace_hdf5_object,
    same_file, CopyItem, CopyOutcome, Hdf5ObjectKind, PublishPolicy, StagedOutput, WritableFile,
};
pub use find_replace::{
    NumericMatch, NumericReplaceOutcome, NumericSearchMatch, NumericSearchSummary,
};
pub use geolocation::{
    geographic_coordinate_role, select_geographic_axes, CoordinateCandidate, CoordinateRole,
    GeographicAxes, Geolocation, GeolocationRule, ProjectedGeolocation, ScanDirection,
    ScanDirectionClass, ScanDirectionRule, ScanFilter, SpatialAxes,
};
pub use metadata::{
    apply_metadata_delete, apply_metadata_edit, attribute_copy_restriction,
    copy_metadata_attribute, inspect_metadata, inspect_metadata_batch, validate_metadata_delete,
    validate_metadata_edit, FixedString, MetadataAttribute, MetadataDelete, MetadataEdit,
    MetadataFormat, MetadataKind, MetadataSnapshot,
};
pub use model::*;
use products::enmap::EnmapArchive;
use products::prisma::PrismaProduct;
pub use satellite::{
    read_satellite_observation, read_satellite_track, read_satellite_track_with_sampling,
    satellite_spatial_dimensions, SatelliteGeometry, SatelliteRule, SatelliteSample,
    SatelliteSampling, SatelliteTrack,
};
pub use spectrum_export::{export_spectrum_csv, SpectrumCsvRow};
pub use statistics::{percentile, DatasetAnalysis, DatasetDistribution, DatasetStatistics};
pub use subset::{
    export_subset, export_subset_with_limits, export_subset_with_options, inspect_subset_product,
    inspect_subset_product_with_rules, preview_subset_coverage,
    preview_subset_coverage_with_filter, CoveragePreview, MosaicChannelRange, MosaicLimits,
    MosaicMethod, MosaicSampling, SubsetBounds, SubsetMode, SubsetRequest, SubsetVariable,
};
pub use temp::{cleanup_stale_temp_workspaces, TempWorkspace};

#[derive(Debug)]
pub struct DataError(pub String);
impl fmt::Display for DataError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
impl Error for DataError {}
type Result<T> = std::result::Result<T, DataError>;
fn error(value: impl fmt::Display) -> DataError {
    DataError(value.to_string())
}

/// Maximum number of values returned by one rectangular region read.
///
/// This is a compiled safety ceiling for single-request allocations. Callers
/// with larger selections must tile their reads. It admits a large 2-D
/// scientific raster plane while keeping peak output bounded.
pub const REGION_VALUE_LIMIT: usize = 4_000_000;

/// Resolve a filesystem path without Windows verbatim prefixes.
///
/// If the path cannot be resolved, normalize it lexically so displayed paths
/// are still absolute and do not contain parent-directory segments.
pub fn canonical_path(path: &Path) -> PathBuf {
    let resolved = dunce::canonicalize(path).unwrap_or_else(|_| {
        let absolute = if path.is_absolute() {
            path.to_path_buf()
        } else {
            std::env::current_dir()
                .map(|directory| directory.join(path))
                .unwrap_or_else(|_| path.to_path_buf())
        };
        lexical_path(&absolute)
    });
    dunce::simplified(&resolved).to_path_buf()
}

/// Format a filesystem path for user-visible messages.
pub fn display_path(path: &Path) -> String {
    let canonical = canonical_path(path);
    match display_path_replacement()
        .read()
        .ok()
        .and_then(|replacement| replacement.clone())
    {
        Some(replacement) => apply_display_path_replacement(&canonical, &replacement)
            .display()
            .to_string(),
        None => canonical.display().to_string(),
    }
}

#[derive(Clone)]
struct DisplayPathReplacement {
    home_prefix: PathBuf,
    neutral_prefix: PathBuf,
}

static DISPLAY_PATH_REPLACEMENT: OnceLock<RwLock<Option<DisplayPathReplacement>>> = OnceLock::new();

fn display_path_replacement() -> &'static RwLock<Option<DisplayPathReplacement>> {
    DISPLAY_PATH_REPLACEMENT.get_or_init(|| RwLock::new(None))
}

fn apply_display_path_replacement(
    canonical: &Path,
    replacement: &DisplayPathReplacement,
) -> PathBuf {
    let Ok(relative) = canonical.strip_prefix(&replacement.home_prefix) else {
        return canonical.to_path_buf();
    };
    if relative.as_os_str().is_empty() {
        replacement.neutral_prefix.clone()
    } else {
        replacement.neutral_prefix.join(relative)
    }
}

/// Replace a local home-directory prefix in user-visible paths.
///
/// Screenshot processes install this before constructing UI state so captures
/// never contain the machine's real home directory. Normal launches leave the
/// replacement unset.
pub fn set_display_path_replacement(home_prefix: &Path, neutral_prefix: &Path) {
    let home_prefix = canonical_path(home_prefix);
    if home_prefix.as_os_str().is_empty() || home_prefix.parent().is_none() {
        return;
    }
    if let Ok(mut replacement) = display_path_replacement().write() {
        *replacement = Some(DisplayPathReplacement {
            home_prefix,
            neutral_prefix: neutral_prefix.to_path_buf(),
        });
    }
}

/// Remove any configured home-directory display replacement.
pub fn clear_display_path_replacement() {
    if let Ok(mut replacement) = display_path_replacement().write() {
        *replacement = None;
    }
}

fn lexical_path(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Prefix(_) | Component::RootDir | Component::Normal(_) => {
                normalized.push(component.as_os_str());
            }
            Component::CurDir => {}
            Component::ParentDir => {
                if normalized
                    .components()
                    .next_back()
                    .is_some_and(|last| matches!(last, Component::Normal(_)))
                {
                    normalized.pop();
                }
            }
        }
    }
    normalized
}

enum Backend {
    Hdf5(H5File),
    ClassicNetcdf(NcFile),
    Enmap(Arc<EnmapArchive>),
    Prisma(Box<PrismaProduct>),
    Envi(Arc<EnviRaster>),
    GeoTiff(Arc<GeoTiffRaster>),
    Unavailable,
}

fn file_format_from_netcdf(format: NcFormat) -> FileFormat {
    match format {
        NcFormat::Nc4 => FileFormat::Netcdf4,
        NcFormat::Nc4Classic => FileFormat::Netcdf4Classic,
        NcFormat::Classic => FileFormat::NetcdfClassic,
        NcFormat::Offset64 => FileFormat::Netcdf64BitOffset,
        NcFormat::Cdf5 => FileFormat::Cdf5,
    }
}

pub struct File {
    derived: Vec<DerivedRecipe>,
    // Last successful immutable recipe validation; never caches source values.
    derived_plan_cache: RefCell<Option<Arc<DerivedPlan>>>,
    derived_groups: std::collections::HashSet<String>,
    inner: Backend,
    source_path: PathBuf,
    source_paths: Vec<PathBuf>,
    region_datasets: RefCell<Vec<(String, H5Dataset)>>,
    spatial_signatures: RefCell<HashMap<String, derived::SpatialSignature>>,
    spatial_compatibility: RefCell<HashMap<(String, String), bool>>,
    netcdf_metadata: Option<NcFile>,
    pub format: FileFormat,
    pub name: String,
    pub tree: Entry,
}
#[derive(Debug, Clone)]
pub struct OpenOptions {
    pub products: ProductOptions,
    pub spectral: Option<SpectralDefaults>,
    pub max_depth: usize,
    pub max_objects: usize,
}
impl Default for OpenOptions {
    fn default() -> Self {
        Self {
            products: ProductOptions::default(),
            spectral: None,
            max_depth: 24,
            max_objects: 10_000,
        }
    }
}
fn hdf5_layout_label(layout: H5Layout) -> String {
    if layout == H5Layout::Compact {
        "Compact".to_owned()
    } else if layout == H5Layout::Contiguous {
        "Contiguous".to_owned()
    } else if layout == H5Layout::Chunked {
        "Chunked".to_owned()
    } else {
        format!("{layout:?}")
    }
}

fn hdf5_filter_summary(filters: &[H5Filter]) -> String {
    if filters.is_empty() {
        return "None".to_owned();
    }
    filters
        .iter()
        .map(hdf5_filter_label)
        .collect::<Vec<_>>()
        .join(" + ")
}

fn hdf5_filter_label(filter: &H5Filter) -> String {
    match filter {
        H5Filter::Deflate(level) => format!("GZIP (level {level})"),
        H5Filter::Shuffle => "Shuffle".to_owned(),
        H5Filter::Fletcher32 => "Fletcher32 checksum".to_owned(),
        H5Filter::SZip(coding, pixels) => format!("SZIP ({coding:?}, {pixels} px/block)"),
        H5Filter::NBit => "N-bit".to_owned(),
        H5Filter::ScaleOffset(mode) => format!("Scale-offset ({mode:?})"),
        other => format!("{other:?}"),
    }
}

#[cfg(test)]
mod path_tests {
    use super::*;

    #[test]
    fn missing_paths_are_absolute_and_have_no_parent_segments() {
        let path = std::env::temp_dir()
            .join("h5jive-path-display-test")
            .join("..")
            .join("missing.nc");
        let displayed = display_path(&path);
        let displayed = Path::new(&displayed);
        assert!(displayed.is_absolute());
        assert!(!displayed
            .components()
            .any(|part| part == Component::ParentDir));
    }

    struct ReplacementGuard;

    impl Drop for ReplacementGuard {
        fn drop(&mut self) {
            clear_display_path_replacement();
        }
    }

    #[test]
    fn display_path_replacement_preserves_suffix_and_component_boundaries() {
        let home = std::env::temp_dir().join(format!(
            "h5jive-display-home-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let neutral = if cfg!(windows) {
            PathBuf::from(r"C:\Users\user")
        } else {
            PathBuf::from("/home/user")
        };
        set_display_path_replacement(&home, &neutral);
        let _guard = ReplacementGuard;
        let canonical_home = canonical_path(&home);
        let nested = canonical_home
            .join("Projects")
            .join("h5jive")
            .join("examples");
        assert_eq!(
            display_path(&nested),
            neutral
                .join("Projects")
                .join("h5jive")
                .join("examples")
                .display()
                .to_string()
        );
        assert_eq!(display_path(&canonical_home), neutral.display().to_string());
        let sibling = PathBuf::from(format!("{}2", canonical_home.display()));
        assert_eq!(
            display_path(&sibling),
            canonical_path(&sibling).display().to_string()
        );
        let outside = std::env::temp_dir().join("h5jive-display-outside.nc");
        assert_eq!(
            display_path(&outside),
            canonical_path(&outside).display().to_string()
        );
    }

    #[cfg(windows)]
    #[test]
    fn lexical_windows_paths_keep_drive_and_unc_roots() {
        assert_eq!(
            lexical_path(Path::new(r"C:\data\products\..\missing.nc")),
            PathBuf::from(r"C:\data\missing.nc")
        );
        assert_eq!(
            lexical_path(Path::new(r"C:/data/products/../missing.nc")),
            PathBuf::from(r"C:\data\missing.nc")
        );
        assert_eq!(
            lexical_path(Path::new(r"\\server\share\products\..\missing.nc")),
            PathBuf::from(r"\\server\share\missing.nc")
        );
        assert_eq!(
            dunce::simplified(&lexical_path(Path::new(
                r"\\?\C:\data\products\..\missing.nc"
            ))),
            Path::new(r"C:\data\missing.nc")
        );
    }

    #[cfg(windows)]
    #[test]
    fn displayed_windows_paths_have_no_verbatim_prefix() {
        let root = std::env::temp_dir().join(format!(
            "h5jive-display-path-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let file = root.join("sample.nc");
        std::fs::write(&file, b"test").unwrap();

        let displayed = display_path(&file);
        assert!(!displayed.starts_with(r"\\?\"));
        assert!(!displayed.contains('/'));

        std::fs::remove_file(file).unwrap();
        std::fs::remove_dir(root).unwrap();
    }
}

#[cfg(test)]
mod file_format_tests {
    use super::*;

    #[test]
    fn netcdf_container_formats_map_to_user_facing_labels() {
        assert_eq!(file_format_from_netcdf(NcFormat::Nc4), FileFormat::Netcdf4);
        assert_eq!(
            file_format_from_netcdf(NcFormat::Nc4Classic),
            FileFormat::Netcdf4Classic
        );
        assert_eq!(
            file_format_from_netcdf(NcFormat::Classic),
            FileFormat::NetcdfClassic
        );
        assert_eq!(
            file_format_from_netcdf(NcFormat::Offset64),
            FileFormat::Netcdf64BitOffset
        );
        assert_eq!(file_format_from_netcdf(NcFormat::Cdf5), FileFormat::Cdf5);
        assert_eq!(FileFormat::Hdf5.label(), "HDF5");
        assert_eq!(FileFormat::Netcdf4.label(), "NetCDF-4 (HDF5)");
    }
}

#[cfg(test)]
mod dataset_info_tests {
    use super::*;

    fn temporary_file() -> PathBuf {
        std::env::temp_dir().join(format!(
            "h5jive-dataset-info-{}-{}.h5",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ))
    }

    #[test]
    fn hdf5_dataset_info_reports_storage_and_filter_pipeline() {
        let path = temporary_file();
        let writer = H5File::create(&path).unwrap();
        writer
            .new_dataset_builder()
            .with_data(&[7.5_f64; 4096])
            .chunk([64])
            .shuffle()
            .deflate(6)
            .create("compressed")
            .unwrap();
        writer
            .new_dataset_builder()
            .with_data(&[1.0_f64, 2.0, 3.0, 4.0])
            .create("plain")
            .unwrap();
        drop(writer);

        let file = File::open(&path).unwrap();
        let compressed = file.dataset_info("/compressed").unwrap();
        assert_eq!(compressed.storage_layout, "Chunked");
        assert_eq!(compressed.chunk_shape.as_deref(), Some(&[64_usize][..]));
        assert!(compressed.compression.contains("Shuffle"));
        assert!(compressed.compression.contains("GZIP (level 6)"));
        assert!(compressed.stored_byte_size.unwrap() < compressed.byte_size);

        let plain = file.dataset_info("/plain").unwrap();
        assert_eq!(plain.storage_layout, "Contiguous");
        assert_eq!(plain.chunk_shape, None);
        assert_eq!(plain.compression, "None");
        assert_eq!(plain.stored_byte_size, Some(32));

        drop(file);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn bundled_gridmet_example_preserves_packing_and_coordinate_order() {
        let path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/climate/tmmn_2025.nc");
        let file = File::open(&path).unwrap();

        let info = file.dataset_info("/air_temperature").unwrap();
        assert_eq!(info.shape, vec![2, 585, 1386]);
        assert_eq!(info.compression, "Shuffle + GZIP (level 9)");
        assert_eq!(
            file.numeric_packing("/air_temperature").unwrap(),
            Some(NumericPacking {
                scale_factor: 0.1,
                add_offset: 210.0,
            })
        );

        let start = [0, 300, 700];
        let count = [1, 1, 1];
        let stored = file.region("/air_temperature", &start, &count).unwrap();
        let physical = file
            .region_with_encoding("/air_temperature", &start, &count, ValueEncoding::Physical)
            .unwrap();
        assert_eq!(physical.data[0], stored.data[0] * 0.1 + 210.0);

        let latitude = file.values("/lat", 1000).unwrap();
        let longitude = file.values("/lon", 2000).unwrap();
        assert!(latitude.data[0] > latitude.data[1]);
        assert!(longitude.data[0] < longitude.data[1]);
    }

    #[test]
    fn bundled_lin_log_example_covers_profiles_slices_volumes_and_maps() {
        let path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/scaling/lin_log_scaling.nc");
        let file = File::open(&path).unwrap();

        assert_eq!(file.dataset_info("/lin_log_1d").unwrap().shape, vec![256]);
        assert_eq!(
            file.dataset_info("/lin_log_2d").unwrap().shape,
            vec![73, 145]
        );
        assert_eq!(
            file.dataset_info("/lin_log_3d").unwrap().shape,
            vec![24, 73, 145]
        );
        assert_eq!(
            file.dataset_info("/constant_2d").unwrap().shape,
            vec![73, 145]
        );

        for path in ["/lin_log_1d", "/lin_log_2d", "/lin_log_3d"] {
            let values = file.values(path, 1_000_000).unwrap();
            let finite = values
                .data
                .iter()
                .copied()
                .filter(|value| value.is_finite())
                .collect::<Vec<_>>();
            assert!(finite.iter().copied().fold(f64::INFINITY, f64::min) <= 1.01e-3);
            assert!(finite.iter().copied().fold(f64::NEG_INFINITY, f64::max) >= 9.9e5);
        }

        let constant = file.values("/constant_2d", 1_000_000).unwrap();
        assert_eq!(constant.data.len(), 73 * 145);
        assert!(constant.data.iter().all(|&value| value == 1.0));

        for path in ["/lin_log_2d", "/lin_log_3d"] {
            let geolocation = file.geolocation(path).unwrap().unwrap();
            assert_eq!(geolocation.latitude, "/lat");
            assert_eq!(geolocation.longitude, "/lon");
        }

        let mixed = file.values("/mixed_specials_2d", 1_000_000).unwrap();
        assert!(mixed.data.contains(&-9999.0));
        assert!(mixed.data.contains(&0.0));
        assert!(mixed.data.iter().any(|value| *value == -1.0));
        assert!(mixed.data.iter().any(|value| value.is_nan()));
        assert!(mixed.data.iter().any(|value| *value == f64::INFINITY));
        assert!(mixed.data.iter().any(|value| *value == f64::NEG_INFINITY));
    }
}
