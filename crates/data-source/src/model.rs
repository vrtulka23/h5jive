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
    Envi,
    GeoTiff,
    Netcdf4,
    Netcdf4Classic,
    NetcdfClassic,
    Netcdf64BitOffset,
    Cdf5,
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
