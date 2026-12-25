//! Public data models shared by the file access and export APIs.

#[derive(Debug, Clone)]
pub enum Kind {
    Group,
    Dataset { shape: Vec<usize>, numeric: bool },
    Other,
}
#[derive(Debug, Clone)]
pub struct Entry {
    pub name: String,
    pub path: String,
    pub kind: Kind,
    pub is_dimension_scale: bool,
    pub children: Vec<Entry>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileFormat {
    Hdf5,
    Enmap,
    Prisma,
    Envi,
    GeoTiff,
    Netcdf4,
    Netcdf4Classic,
    NetcdfClassic,
    Netcdf64BitOffset,
    Cdf5,
}

/// Compiled ceiling for one PRISMA dataset's decoded HDF5 chunk cache.
pub const PRISMA_CHUNK_CACHE_LIMIT: usize = 1024 * 1024 * 1024;

/// Product browser/cache choices. Interpretation and native stored values are
/// fixed by the source metadata; hidden views remain readable by explicit path.
#[derive(Debug, Clone)]
pub struct ProductOptions {
    pub enmap_show_quality: bool,
    /// HCO, HRC, PCO, PRC, respectively.
    pub prisma_swaths: [bool; 4],
    pub prisma_show_quality: bool,
    pub prisma_show_native: bool,
    /// HDF5 decoded chunk cache bytes per PRISMA dataset. Whole-cube chunks
    /// in L1 products need substantially more than the generic 16 MiB cache.
    pub prisma_chunk_cache: usize,
    pub prisma_infer_footprints: bool,
    /// Maximum adjacent-center separation, in metres, for estimated corners.
    pub prisma_footprint_max_spacing: f64,
    pub prisma_footprint_cache_tiles: usize,
}

impl Default for ProductOptions {
    fn default() -> Self {
        Self {
            enmap_show_quality: true,
            prisma_swaths: [true; 4],
            prisma_show_quality: true,
            prisma_show_native: true,
            prisma_chunk_cache: 512 * 1024 * 1024,
            prisma_infer_footprints: true,
            prisma_footprint_max_spacing: 1000.0,
            prisma_footprint_cache_tiles: 32,
        }
    }
}

/// Selects whether numeric samples are exposed exactly as stored or after CF
/// packing attributes (`stored * scale_factor + add_offset`) are applied.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ValueEncoding {
    #[default]
    Stored,
    Physical,
}

/// Reversible linear packing declared by a numeric variable.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NumericPacking {
    pub scale_factor: f64,
    pub add_offset: f64,
}

impl NumericPacking {
    pub fn is_identity(self) -> bool {
        self.scale_factor == 1.0 && self.add_offset == 0.0
    }

    pub fn decode(self, stored: f64) -> f64 {
        stored * self.scale_factor + self.add_offset
    }

    pub fn encode(self, physical: f64) -> Option<f64> {
        if self.scale_factor == 0.0 || !self.scale_factor.is_finite() {
            return None;
        }
        let stored = (physical - self.add_offset) / self.scale_factor;
        stored.is_finite().then_some(stored)
    }
}

impl FileFormat {
    pub fn label(self) -> &'static str {
        match self {
            Self::Hdf5 => "HDF5",
            Self::Enmap => "EnMAP (ZIP)",
            Self::Prisma => "PRISMA L1 (HDF-EOS5)",
            Self::Envi => "ENVI",
            Self::GeoTiff => "GeoTIFF",
            Self::Netcdf4 => "NetCDF-4 (HDF5)",
            Self::Netcdf4Classic => "NetCDF-4 classic model (HDF5)",
            Self::NetcdfClassic => "NetCDF-3 classic",
            Self::Netcdf64BitOffset => "NetCDF-3 64-bit offset",
            Self::Cdf5 => "CDF-5",
        }
    }
}

#[derive(Debug)]
pub struct Values {
    pub data: Vec<f64>,
    pub fill_value: Option<f64>,
}
#[derive(Debug)]
pub struct Region {
    pub data: Vec<f64>,
    pub shape: Vec<usize>,
    pub fill_value: Option<f64>,
    /// Explicit stored-space validity for interpreted reads. Raw reads and
    /// manually constructed regions may omit it and use the fill marker.
    pub missing: Option<Vec<bool>>,
}
impl Region {
    pub fn is_missing(&self, index: usize) -> bool {
        self.missing.as_ref().map_or_else(
            || {
                self.data
                    .get(index)
                    .is_some_and(|value| self.fill_value == Some(*value))
            },
            |mask| mask.get(index).copied().unwrap_or(false),
        )
    }

    /// Per-cell marker for consumers using numeric special-value helpers.
    /// A valid decoded value equal to the original marker has no marker here.
    pub fn fill_at(&self, index: usize) -> Option<f64> {
        if self.missing.is_some() {
            self.is_missing(index).then(|| self.data[index])
        } else {
            self.fill_value
        }
    }

    pub fn finite_at(&self, index: usize) -> Option<f64> {
        self.data
            .get(index)
            .copied()
            .filter(|value| value.is_finite() && !self.is_missing(index))
    }
}
#[derive(Debug, Clone)]
pub struct CellEdit {
    pub coordinates: Vec<usize>,
    pub original: String,
    pub replacement: String,
}
#[derive(Debug)]
pub struct CellApplyOutcome {
    pub applied: usize,
    pub error: Option<String>,
}
#[derive(Debug, Clone)]
pub struct DatasetInfo {
    pub shape: Vec<usize>,
    pub elements: u128,
    pub byte_size: u128,
    pub datatype: String,
    pub numeric: bool,
    pub storage_layout: String,
    pub chunk_shape: Option<Vec<usize>>,
    pub compression: String,
    pub stored_byte_size: Option<u128>,
}
#[derive(Debug, Clone)]
pub struct AttributeValue {
    pub name: String,
    pub value: String,
    pub float_values: Option<Vec<f64>>,
}
#[derive(Debug, Clone)]
pub struct CoordinateAxis {
    pub name: String,
    pub length: usize,
    pub variable: Option<String>,
    pub units: Option<String>,
    pub first: Option<f64>,
    pub last: Option<f64>,
}

/// A coordinate variable associated with a dataset in addition to its
/// dimension axes, such as CF auxiliary latitude/longitude grids, their
/// bounds, or projected x/y coordinates.
#[derive(Debug, Clone)]
pub struct AuxiliaryCoordinate {
    pub name: String,
    pub path: String,
    /// True only for virtual arrays reconstructed by a raster backend.
    /// A native file group named `derived` does not imply reconstruction.
    pub is_derived: bool,
    pub role: String,
    pub shape: Vec<usize>,
    pub units: Option<String>,
    pub standard_name: Option<String>,
    pub long_name: Option<String>,
    pub bounds: Option<String>,
    pub crs: Option<String>,
}
