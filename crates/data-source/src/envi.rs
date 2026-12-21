//! Standalone ENVI raster support (BSQ, BIL, and BIP interleaves).
use super::numeric::NumericMetadata;
use super::raster::{
    attribute, coordinate_attributes, coordinate_bounds_attributes, coordinate_bounds_dataset_info,
    coordinate_dataset_info, coordinate_entries, derived_group, derived_path, fwhm_attributes,
    fwhm_entry, numeric_metadata_for_fill, projected_axis_attributes, projected_axis_entries,
    read_coordinate_bounds_region, read_coordinate_region, read_vector_region, vector_dataset_info,
    vector_values, wavelength_attributes, wavelength_entry, CoordinateRole, ProjectedAxisRole,
    ProjectedAxisValues, RasterFillValue, RasterGeoreference,
};
use super::REGION_VALUE_LIMIT;
use super::{display_path, AttributeValue, DataError, DatasetInfo, Entry, Kind, Region};
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Interleave {
    Bsq,
    Bil,
    Bip,
}

impl Interleave {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Bsq => "bsq",
            Self::Bil => "bil",
            Self::Bip => "bip",
        }
    }

    fn extension(self) -> &'static str {
        self.as_str()
    }
}

#[derive(Clone)]
pub(crate) struct EnviHeader {
    pub(crate) samples: usize,
    pub(crate) lines: usize,
    pub(crate) bands: usize,
    pub(crate) data_type: u8,
    pub(crate) element_size: usize,
    pub(crate) datatype: &'static str,
    pub(crate) interleave: Interleave,
    pub(crate) byte_order: u8,
    pub(crate) header_offset: usize,
    pub(crate) map_info: Option<String>,
    pub(crate) coordinate_system: Option<String>,
    pub(crate) band_names: Vec<String>,
    pub(crate) data_ignore_value: Option<RasterFillValue>,
    pub(crate) wavelengths: Vec<f64>,
    pub(crate) fwhm: Vec<f64>,
    pub(crate) wavelength_units: Option<String>,
}

impl EnviHeader {
    pub(crate) fn georeference(&self) -> Option<RasterGeoreference> {
        self.map_info.as_deref().and_then(|map_info| {
            RasterGeoreference::from_envi_map_info(map_info, self.coordinate_system.as_deref())
        })
    }

    fn data_index(&self, band: usize, line: usize, sample: usize) -> usize {
        match self.interleave {
            Interleave::Bsq => (band * self.lines + line) * self.samples + sample,
            Interleave::Bil => (line * self.bands + band) * self.samples + sample,
            Interleave::Bip => (line * self.samples + sample) * self.bands + band,
        }
    }

    pub(crate) fn expected_byte_len(&self) -> Result<usize, DataError> {
        self.samples
            .checked_mul(self.lines)
            .and_then(|n| n.checked_mul(self.bands))
            .and_then(|n| n.checked_mul(self.element_size))
            .and_then(|n| n.checked_add(self.header_offset))
            .ok_or_else(|| DataError("ENVI dataset byte size overflow".into()))
    }
    /// Decode a bounded three-axis cube region without losing exact nodata masks.
    /// Both standalone ENVI rasters and EnMAP archive members use this path.
    pub(crate) fn read_cube_region(
        &self,
        bytes: &[u8],
        start: &[usize],
        count: &[usize],
    ) -> Result<Region, DataError> {
        let shape = [self.bands, self.lines, self.samples];
        if start.len() != 3
            || count.len() != 3
            || count.contains(&0)
            || start
                .iter()
                .zip(count)
                .zip(shape)
                .any(|((&first, &length), total)| first >= total || length > total - first)
        {
            return Err(DataError("Invalid ENVI cube region bounds".into()));
        }
        let total = count
            .iter()
            .try_fold(1_usize, |n, &length| n.checked_mul(length))
            .ok_or_else(|| DataError("ENVI region size overflow".into()))?;
        if total > REGION_VALUE_LIMIT {
            return Err(DataError(format!(
                "ENVI region exceeds {REGION_VALUE_LIMIT} values"
            )));
        }
        let [band_start, line_start, sample_start] = [start[0], start[1], start[2]];
        let [band_count, line_count, sample_count] = [count[0], count[1], count[2]];
        let mut data = Vec::with_capacity(total);
        let mut missing = (matches!(self.data_type, 14 | 15) && self.data_ignore_value.is_some())
            .then(|| Vec::with_capacity(total));
        for band in band_start..band_start + band_count {
            for line in line_start..line_start + line_count {
                for sample in sample_start..sample_start + sample_count {
                    let index = self.data_index(band, line, sample);
                    let offset = self.header_offset + index * self.element_size;
                    let end = offset + self.element_size;
                    let bytes = bytes
                        .get(offset..end)
                        .ok_or_else(|| DataError("ENVI data file is truncated".into()))?;
                    if let Some(mask) = &mut missing {
                        let marker = self.data_ignore_value.as_ref().unwrap().integer;
                        let value = read_wide_integer(bytes, self.data_type, self.byte_order);
                        mask.push(marker.is_some() && marker == value);
                    }
                    data.push(
                        read_scalar(bytes, self.data_type, self.byte_order).ok_or_else(|| {
                            DataError(format!("Unsupported ENVI data type {}", self.data_type))
                        })?,
                    );
                }
            }
        }
        Ok(Region {
            data,
            shape: count.to_vec(),
            fill_value: self.data_ignore_value.as_ref().map(|fill| fill.value),
            missing,
        })
    }
}

pub(crate) struct EnviRaster {
    pub(crate) name: String,
    pub(crate) path: String,
    pub(crate) header: EnviHeader,
    georef: Option<RasterGeoreference>,
    projected_axes: Option<ProjectedAxisValues>,
    mmap: memmap2::Mmap,
}

#[derive(Clone, Copy)]
enum EnviVectorKind {
    Wavelength,
    Fwhm,
    Easting,
    Northing,
}

pub(crate) fn is_envi_path(path: &Path) -> bool {
    let extension = path
        .extension()
        .and_then(|extension| extension.to_str())
        .map(str::to_ascii_lowercase);
    match extension.as_deref() {
        Some("hdr" | "bsq" | "bil" | "bip") => true,
        Some("dat" | "img" | "raw" | "bin") => find_sibling(path, "hdr").is_some(),
        _ => false,
    }
}

impl EnviRaster {
    pub(crate) fn open(path: &Path) -> Result<Self, DataError> {
        let extension = path
            .extension()
            .and_then(|extension| extension.to_str())
            .map(str::to_ascii_lowercase);
        let (header_path, header_text) = if extension.as_deref() == Some("hdr") {
            let text = fs::read_to_string(path).map_err(|error| {
                DataError(format!(
                    "Could not read ENVI header {}: {error}",
                    display_path(path)
                ))
            })?;
            (path.to_path_buf(), text)
        } else {
            let header_path = find_sibling(path, "hdr").ok_or_else(|| {
                DataError(format!(
                    "Could not find a matching .hdr file for {}",
                    display_path(path)
                ))
            })?;
            let text = fs::read_to_string(&header_path).map_err(|error| {
                DataError(format!(
                    "Could not read ENVI header {}: {error}",
                    display_path(&header_path)
                ))
            })?;
            (header_path, text)
        };
        let header = parse_header(&header_text, &display_path(&header_path))?;
        let data_path = if extension.as_deref() == Some("hdr") {
            find_envi_data_file(&header_path, &header)?
        } else {
            path.to_path_buf()
        };
        let mapped = fs::File::open(&data_path).map_err(|error| {
            DataError(format!(
                "Could not open ENVI data file {}: {error}",
                display_path(&data_path)
            ))
        })?;
        let data_len = mapped
            .metadata()
            .map_err(|error| DataError(format!("Could not inspect ENVI data file: {error}")))?
            .len();
        let expected_end = header.expected_byte_len()?;
        if expected_end as u128 > data_len as u128 {
            return Err(DataError(format!(
                "ENVI data file {} is truncated: expected at least {expected_end} bytes, found {data_len}",
                display_path(&data_path)
            )));
        }
        let mmap = unsafe {
            memmap2::MmapOptions::new()
                .map(&mapped)
                .map_err(|error| DataError(format!("Could not map ENVI data file: {error}")))?
        };
        let stem = data_path
            .file_stem()
            .or_else(|| header_path.file_stem())
            .and_then(|stem| stem.to_str())
            .filter(|stem| !stem.is_empty())
            .unwrap_or("ENVI")
            .to_owned();
        let georef = header.georeference();
        let projected_axes = georef
            .as_ref()
            .and_then(|georef| georef.projected_axes(header.lines, header.samples));
        Ok(Self {
            name: stem.clone(),
            path: format!("/{stem}"),
            header,
            georef,
            projected_axes,
            mmap,
        })
    }

    pub(crate) fn tree_children(&self) -> Vec<Entry> {
        let mut children = vec![Entry {
            name: "data".into(),
            path: self.data_path(),
            kind: Kind::Dataset {
                shape: self.shape(),
                numeric: true,
            },
            is_dimension_scale: false,
            children: Vec::new(),
        }];
        let derived = derived_path(&self.path);
        let mut derived_children = Vec::new();
        if self.georef.is_some() {
            derived_children.extend(coordinate_entries(
                &derived,
                self.header.lines,
                self.header.samples,
            ));
        }
        if let Some(entry) = wavelength_entry(&derived, self.header.bands, &self.header.wavelengths)
        {
            derived_children.push(entry);
        }
        if let Some(entry) = fwhm_entry(&derived, self.header.bands, &self.header.fwhm) {
            derived_children.push(entry);
        }
        derived_children.extend(projected_axis_entries(
            &derived,
            self.projected_axes.as_ref(),
        ));
        if let Some(group) = derived_group(&self.path, derived_children) {
            children.push(group);
        }
        vec![Entry {
            name: self.name.clone(),
            path: self.path.clone(),
            kind: Kind::Group,
            is_dimension_scale: false,
            children,
        }]
    }

    fn shape(&self) -> Vec<usize> {
        if self.header.bands == 1 {
            vec![self.header.lines, self.header.samples]
        } else {
            vec![self.header.bands, self.header.lines, self.header.samples]
        }
    }

    fn data_path(&self) -> String {
        format!("{}/data", self.path)
    }

    fn latitude_path(&self) -> String {
        format!("{}/latitude", self.derived_path())
    }

    fn longitude_path(&self) -> String {
        format!("{}/longitude", self.derived_path())
    }

    fn latitude_bounds_path(&self) -> String {
        format!("{}/latitude_bounds", self.derived_path())
    }

    fn longitude_bounds_path(&self) -> String {
        format!("{}/longitude_bounds", self.derived_path())
    }

    fn wavelength_path(&self) -> String {
        format!("{}/wavelength", self.derived_path())
    }

    fn fwhm_path(&self) -> String {
        format!("{}/fwhm", self.derived_path())
    }

    fn easting_path(&self) -> String {
        format!("{}/easting", self.derived_path())
    }

    fn northing_path(&self) -> String {
        format!("{}/northing", self.derived_path())
    }

    fn derived_path(&self) -> String {
        derived_path(&self.path)
    }

    fn wavelengths(&self) -> Option<&[f64]> {
        (self.header.bands > 0 && self.header.wavelengths.len() == self.header.bands)
            .then_some(self.header.wavelengths.as_slice())
    }

    fn vector(&self, path: &str) -> Option<(&[f64], EnviVectorKind)> {
        if path == self.wavelength_path() {
            return self
                .wavelengths()
                .map(|values| (values, EnviVectorKind::Wavelength));
        }
        if path == self.fwhm_path()
            && self.header.bands > 0
            && self.header.fwhm.len() == self.header.bands
        {
            return Some((&self.header.fwhm, EnviVectorKind::Fwhm));
        }
        let projected = self.projected_axes.as_ref()?;
        if path == self.easting_path() {
            Some((&projected.easting, EnviVectorKind::Easting))
        } else if path == self.northing_path() {
            Some((&projected.northing, EnviVectorKind::Northing))
        } else {
            None
        }
    }

    fn coordinate(&self, path: &str) -> Option<CoordinateRole> {
        if self.georef.is_none() {
            return None;
        }
        if path == self.latitude_path() {
            Some(CoordinateRole::Latitude)
        } else if path == self.longitude_path() {
            Some(CoordinateRole::Longitude)
        } else {
            None
        }
    }

    fn coordinate_bounds(&self, path: &str) -> Option<CoordinateRole> {
        if self.georef.is_none() {
            return None;
        }
        if path == self.latitude_bounds_path() {
            Some(CoordinateRole::Latitude)
        } else if path == self.longitude_bounds_path() {
            Some(CoordinateRole::Longitude)
        } else {
            None
        }
    }

    pub(crate) fn dataset_info(&self, path: &str) -> Result<DatasetInfo, DataError> {
        if let Some((values, _)) = self.vector(path) {
            return Ok(vector_dataset_info(values.len()));
        }
        if self.coordinate_bounds(path).is_some() {
            return Ok(coordinate_bounds_dataset_info(
                self.header.lines,
                self.header.samples,
            ));
        }
        if self.coordinate(path).is_some() {
            return Ok(coordinate_dataset_info(
                self.header.lines,
                self.header.samples,
            ));
        }
        if path != self.data_path() {
            return Err(DataError(format!("Unknown ENVI dataset path: {path}")));
        }
        let shape = self.shape();
        let elements = shape
            .iter()
            .try_fold(1_u128, |total, &length| total.checked_mul(length as u128))
            .ok_or_else(|| DataError("ENVI dataset element count overflow".into()))?;
        let byte_size = elements
            .checked_mul(self.header.element_size as u128)
            .ok_or_else(|| DataError("ENVI dataset byte size overflow".into()))?;
        Ok(DatasetInfo {
            shape,
            elements,
            byte_size,
            datatype: self.header.datatype.to_owned(),
            numeric: true,
            storage_layout: "Contiguous".into(),
            chunk_shape: None,
            compression: "None".into(),
            stored_byte_size: None,
        })
    }

    pub(crate) fn attributes(&self, path: &str) -> Result<Vec<AttributeValue>, DataError> {
        if let Some((_, kind)) = self.vector(path) {
            return Ok(match kind {
                EnviVectorKind::Wavelength => {
                    wavelength_attributes(self.header.wavelength_units.as_deref())
                }
                EnviVectorKind::Fwhm => fwhm_attributes(self.header.wavelength_units.as_deref()),
                EnviVectorKind::Easting => projected_axis_attributes(ProjectedAxisRole::Easting),
                EnviVectorKind::Northing => projected_axis_attributes(ProjectedAxisRole::Northing),
            });
        }
        if self.coordinate_bounds(path).is_some() {
            return Ok(coordinate_bounds_attributes(
                self.coordinate_bounds(path).unwrap(),
            ));
        }
        if let Some(role) = self.coordinate(path) {
            let bounds = match role {
                CoordinateRole::Latitude => self.latitude_bounds_path(),
                CoordinateRole::Longitude => self.longitude_bounds_path(),
            };
            return Ok(coordinate_attributes(&bounds, role));
        }
        if path == "/" {
            return Ok(Vec::new());
        }
        if path == derived_path(&self.path) {
            return Ok(Vec::new());
        }
        if path != self.data_path() && path != self.path {
            return Err(DataError(format!("Unknown ENVI dataset path: {path}")));
        }
        let mut attributes = vec![
            attribute("samples", self.header.samples.to_string()),
            attribute("lines", self.header.lines.to_string()),
            attribute("bands", self.header.bands.to_string()),
            attribute("data type", self.header.data_type.to_string()),
            attribute("interleave", self.header.interleave.as_str().into()),
            attribute("byte order", self.header.byte_order.to_string()),
        ];
        if self.header.header_offset != 0 {
            attributes.push(attribute(
                "header offset",
                self.header.header_offset.to_string(),
            ));
        }
        if let Some(map_info) = &self.header.map_info {
            attributes.push(attribute("map info", map_info.clone()));
        }
        if let Some(coordinate_system) = &self.header.coordinate_system {
            attributes.push(attribute(
                "coordinate system string",
                coordinate_system.clone(),
            ));
        }
        if !self.header.band_names.is_empty() {
            attributes.push(attribute("band names", self.header.band_names.join(", ")));
        }
        if let Some(fill) = &self.header.data_ignore_value {
            attributes.push(attribute("data ignore value", fill.text.clone()));
            attributes.push(attribute("_FillValue", fill.text.clone()));
        }
        if let Some(wavelengths) = self.wavelengths() {
            let minimum = wavelengths.iter().copied().fold(f64::INFINITY, f64::min);
            let maximum = wavelengths
                .iter()
                .copied()
                .fold(f64::NEG_INFINITY, f64::max);
            if let Some(units) = &self.header.wavelength_units {
                attributes.push(attribute("wavelength units", units.clone()));
            }
            attributes.push(attribute("wavelength min", minimum.to_string()));
            attributes.push(attribute("wavelength max", maximum.to_string()));
            if self.header.fwhm.len() == self.header.bands {
                let minimum = self
                    .header
                    .fwhm
                    .iter()
                    .copied()
                    .fold(f64::INFINITY, f64::min);
                let maximum = self
                    .header
                    .fwhm
                    .iter()
                    .copied()
                    .fold(f64::NEG_INFINITY, f64::max);
                attributes.push(attribute("fwhm min", minimum.to_string()));
                attributes.push(attribute("fwhm max", maximum.to_string()));
            }
        }
        if let Some(georef) = &self.georef {
            attributes.push(attribute(
                "coordinates",
                "derived/latitude derived/longitude".into(),
            ));
            attributes.push(attribute("crs", georef.crs_label()));
        }
        Ok(attributes)
    }

    pub(crate) fn axis_names(&self, path: &str) -> Result<Vec<String>, DataError> {
        if let Some((_, kind)) = self.vector(path) {
            return Ok(vec![match kind {
                EnviVectorKind::Wavelength | EnviVectorKind::Fwhm => "band",
                EnviVectorKind::Easting => "sample",
                EnviVectorKind::Northing => "line",
            }
            .into()]);
        }
        if self.coordinate_bounds(path).is_some() {
            return Ok(vec!["line".into(), "sample".into(), "corner".into()]);
        }
        if self.coordinate(path).is_some() {
            return Ok(vec!["line".into(), "sample".into()]);
        }
        if path != self.data_path() {
            return Err(DataError(format!("Unknown ENVI dataset path: {path}")));
        }
        let projected = self.projected_axes.is_some();
        let northing = || {
            if projected {
                "northing".into()
            } else {
                "line".into()
            }
        };
        let easting = || {
            if projected {
                "easting".into()
            } else {
                "sample".into()
            }
        };
        if self.header.bands == 1 {
            Ok(vec![northing(), easting()])
        } else {
            Ok(vec![
                if self.wavelengths().is_some() {
                    "wavelength".into()
                } else {
                    "band".into()
                },
                northing(),
                easting(),
            ])
        }
    }

    pub(crate) fn axis_coordinates(&self, path: &str) -> Vec<Option<String>> {
        if self.vector(path).is_some() {
            return vec![None];
        }
        if self.coordinate_bounds(path).is_some() {
            return vec![None, None, None];
        }
        if self.coordinate(path).is_some() {
            return vec![None, None];
        }
        if path != self.data_path() {
            return Vec::new();
        }
        let northing = self.projected_axes.is_some().then(|| self.northing_path());
        let easting = self.projected_axes.is_some().then(|| self.easting_path());
        if self.header.bands == 1 {
            vec![northing, easting]
        } else {
            vec![
                self.wavelengths().map(|_| self.wavelength_path()),
                northing,
                easting,
            ]
        }
    }

    pub(crate) fn numeric_metadata(&self, path: &str) -> Result<NumericMetadata, DataError> {
        let fill = (path == self.data_path())
            .then(|| {
                self.header
                    .data_ignore_value
                    .as_ref()
                    .map(|fill| fill.value)
            })
            .flatten();
        numeric_metadata_for_fill(fill)
    }

    pub(crate) fn read_region(
        &self,
        path: &str,
        start: &[usize],
        count: &[usize],
    ) -> Result<Region, DataError> {
        if let Some((values, _)) = self.vector(path) {
            return read_vector_region(values, start, count);
        }
        if let Some(role) = self.coordinate_bounds(path) {
            let georef = self.georef.as_ref().ok_or_else(|| {
                DataError("ENVI geolocation is not available for this raster".into())
            })?;
            return read_coordinate_bounds_region(
                georef,
                self.header.lines,
                self.header.samples,
                role,
                start,
                count,
            );
        }
        if let Some(role) = self.coordinate(path) {
            let georef = self.georef.as_ref().ok_or_else(|| {
                DataError("ENVI geolocation is not available for this raster".into())
            })?;
            return read_coordinate_region(
                georef,
                self.header.lines,
                self.header.samples,
                role,
                start,
                count,
            );
        }
        if path != self.data_path() {
            return Err(DataError(format!("Unknown ENVI dataset path: {path}")));
        }
        self.read_data_region(start, count)
    }

    fn read_data_region(&self, start: &[usize], count: &[usize]) -> Result<Region, DataError> {
        let shape = self.shape();
        if start.len() != shape.len() || count.len() != shape.len() {
            return Err(DataError(format!(
                "ENVI region must have {} dimensions",
                shape.len()
            )));
        }
        let (band_start, line_start, sample_start, band_count, line_count, sample_count) =
            if shape.len() == 2 {
                (0, start[0], start[1], 1, count[0], count[1])
            } else {
                (start[0], start[1], start[2], count[0], count[1], count[2])
            };
        let mut region = self.header.read_cube_region(
            &self.mmap,
            &[band_start, line_start, sample_start],
            &[band_count, line_count, sample_count],
        )?;
        region.shape = count.to_vec();
        Ok(region)
    }

    pub(crate) fn values(&self, path: &str, limit: usize) -> Result<Region, DataError> {
        if let Some((values, _)) = self.vector(path) {
            return vector_values(values, limit);
        }
        if self.coordinate_bounds(path).is_some() {
            let total = self.header.lines * self.header.samples * 4;
            if total > limit {
                return Err(DataError(format!(
                    "dataset has {total} values; limit is {limit}"
                )));
            }
            return self.read_region(
                path,
                &[0, 0, 0],
                &[self.header.lines, self.header.samples, 4],
            );
        }
        if self.coordinate(path).is_some() {
            let total = self.header.lines * self.header.samples;
            if total > limit {
                return Err(DataError(format!(
                    "dataset has {total} values; limit is {limit}"
                )));
            }
            return self.read_region(path, &[0, 0], &[self.header.lines, self.header.samples]);
        }
        if path != self.data_path() {
            return Err(DataError(format!("Unknown ENVI dataset path: {path}")));
        }
        let shape = self.shape();
        let total = shape
            .iter()
            .try_fold(1_usize, |value, &length| value.checked_mul(length))
            .ok_or_else(|| DataError("ENVI dataset size overflow".into()))?;
        if total > limit {
            return Err(DataError(format!(
                "dataset has {total} values; limit is {limit}"
            )));
        }
        self.read_data_region(&vec![0; shape.len()], &shape)
    }
}

fn find_sibling(path: &Path, wanted_extension: &str) -> Option<PathBuf> {
    let parent = path.parent()?;
    let stem = path.file_stem()?.to_str()?;
    let wanted_extension = wanted_extension.to_ascii_lowercase();
    fs::read_dir(parent)
        .ok()?
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .find(|candidate| {
            candidate
                .file_stem()
                .and_then(|value| value.to_str())
                .is_some_and(|value| value.eq_ignore_ascii_case(stem))
                && candidate
                    .extension()
                    .and_then(|value| value.to_str())
                    .is_some_and(|value| value.eq_ignore_ascii_case(&wanted_extension))
                && candidate.is_file()
        })
}

fn find_envi_data_file(header_path: &Path, header: &EnviHeader) -> Result<PathBuf, DataError> {
    let parent = header_path.parent().ok_or_else(|| {
        DataError(format!(
            "ENVI header {} has no parent directory",
            display_path(header_path)
        ))
    })?;
    let stem = header_path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("");
    let candidates: Vec<PathBuf> = fs::read_dir(parent)
        .map_err(|error| {
            DataError(format!(
                "Could not list the directory containing {}: {error}",
                display_path(header_path)
            ))
        })?
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|candidate| {
            candidate
                .file_stem()
                .and_then(|value| value.to_str())
                .is_some_and(|value| value.eq_ignore_ascii_case(stem))
                && !candidate
                    .extension()
                    .and_then(|value| value.to_str())
                    .is_some_and(|value| value.eq_ignore_ascii_case("hdr"))
                && candidate.is_file()
        })
        .collect();
    let preferred = header.interleave.extension();
    candidates
        .iter()
        .find(|candidate| {
            candidate
                .extension()
                .and_then(|value| value.to_str())
                .is_some_and(|value| value.eq_ignore_ascii_case(preferred))
        })
        .or_else(|| {
            ["bsq", "bil", "bip", "dat", "img", "raw", "bin"]
                .into_iter()
                .find_map(|extension| {
                    candidates.iter().find(|candidate| {
                        candidate
                            .extension()
                            .and_then(|value| value.to_str())
                            .is_some_and(|value| value.eq_ignore_ascii_case(extension))
                    })
                })
        })
        .or_else(|| {
            candidates
                .iter()
                .find(|candidate| candidate.extension().is_none())
        })
        .cloned()
        .ok_or_else(|| {
            DataError(format!(
                "Could not find an ENVI data file next to {}",
                display_path(header_path)
            ))
        })
}

pub(crate) fn parse_header(text: &str, source: &str) -> Result<EnviHeader, DataError> {
    parse_header_with_default_units(text, source, "um")
}

pub(crate) fn parse_header_with_default_units(
    text: &str,
    source: &str,
    default_units: &str,
) -> Result<EnviHeader, DataError> {
    let mut samples = 0_usize;
    let mut lines = 0_usize;
    let mut bands = 1_usize;
    let mut data_type = 0_u8;
    let mut byte_order = 0_u8;
    let mut header_offset = 0_usize;
    let mut interleave = Interleave::Bsq;
    let mut ignore_value = None;
    let mut wavelength_units = None;
    for line in text.lines() {
        let line = line.trim();
        if let Some((key, value)) = line.split_once('=') {
            let key = key.trim().to_ascii_lowercase();
            let value = value.trim().trim_matches('"');
            let parse_usize = |key: &str| {
                value
                    .parse::<usize>()
                    .map_err(|_| DataError(format!("Invalid ENVI {key} value in {source}")))
            };
            match key.as_str() {
                "samples" => samples = parse_usize("samples")?,
                "lines" => lines = parse_usize("lines")?,
                "bands" => bands = parse_usize("bands")?,
                "data type" => {
                    data_type = value.parse::<u8>().map_err(|_| {
                        DataError(format!("Invalid ENVI data type value in {source}"))
                    })?
                }
                "byte order" => {
                    byte_order = value.parse::<u8>().map_err(|_| {
                        DataError(format!("Invalid ENVI byte order value in {source}"))
                    })?
                }
                "header offset" => header_offset = parse_usize("header offset")?,
                "interleave" => {
                    interleave = match value.trim().to_ascii_lowercase().as_str() {
                        "bsq" => Interleave::Bsq,
                        "bil" => Interleave::Bil,
                        "bip" => Interleave::Bip,
                        other => {
                            return Err(DataError(format!(
                                "Unsupported ENVI interleave '{other}' in {source}"
                            )))
                        }
                    }
                }
                "data ignore value" => {
                    ignore_value = value
                        .trim_matches(|character| character == '{' || character == '}')
                        .split(|character: char| character == ',' || character.is_whitespace())
                        .find_map(RasterFillValue::parse)
                }
                "wavelength units" => wavelength_units = Some(value.trim().to_owned()),
                _ => {}
            }
        }
    }
    if samples == 0 || lines == 0 || bands == 0 {
        return Err(DataError(format!("Invalid ENVI header: {source}")));
    }
    if byte_order > 1 {
        return Err(DataError(format!(
            "Unsupported ENVI byte order {byte_order} in {source}"
        )));
    }
    let (datatype, element_size) = datatype_for(data_type).ok_or_else(|| {
        DataError(format!(
            "Unsupported ENVI data type {data_type} in {source}"
        ))
    })?;
    if data_type == 4 {
        if let Some(fill) = &mut ignore_value {
            fill.normalize_float(32);
        }
    }
    let map_info = braced_value(text, "map info");
    let coordinate_system = braced_value(text, "coordinate system string");
    let band_names = braced_value(text, "band names")
        .map(|value| {
            value
                .split(',')
                .map(|part| part.trim().trim_matches('"').to_owned())
                .filter(|part| !part.is_empty())
                .collect()
        })
        .unwrap_or_default();
    let mut wavelengths = braced_value(text, "wavelength")
        .map(|value| parse_number_list(&value))
        .unwrap_or_default();
    let mut fwhm = braced_value(text, "fwhm")
        .map(|value| parse_number_list(&value))
        .unwrap_or_default();
    if wavelengths.len() != bands {
        wavelengths.clear();
        fwhm.clear();
    }
    if fwhm.len() != bands {
        fwhm.clear();
    }
    let wavelength_units = if wavelengths.is_empty() {
        None
    } else {
        match wavelength_units {
            Some(value) => normalize_wavelength_units(&value),
            None => Some(default_units.into()),
        }
    };
    Ok(EnviHeader {
        samples,
        lines,
        bands,
        data_type,
        element_size,
        datatype,
        interleave,
        byte_order,
        header_offset,
        map_info,
        coordinate_system,
        band_names,
        data_ignore_value: ignore_value,
        wavelengths,
        fwhm,
        wavelength_units,
    })
}

fn parse_number_list(value: &str) -> Vec<f64> {
    value
        .split(|character: char| character == ',' || character.is_whitespace())
        .filter_map(|part| part.trim().parse::<f64>().ok())
        .collect()
}

fn normalize_wavelength_units(value: &str) -> Option<String> {
    match value.trim().to_ascii_lowercase().as_str() {
        "micrometers" | "micrometer" | "um" | "µm" => Some("um".into()),
        "nanometers" | "nanometer" | "nm" => Some("nm".into()),
        "unknown" | "" => None,
        other => Some(other.to_owned()),
    }
}

pub(crate) fn braced_value(text: &str, key: &str) -> Option<String> {
    let lower = text.to_ascii_lowercase();
    let needle = key.to_ascii_lowercase();
    let mut offset = 0;
    while let Some(relative) = lower[offset..].find(&needle) {
        let start = offset + relative;
        let before_ok = start == 0
            || lower.as_bytes()[start - 1].is_ascii_whitespace()
            || lower.as_bytes()[start - 1] == b'\n';
        if before_ok {
            let after = start + needle.len();
            let rest = text[after..].trim_start();
            if let Some(after_eq) = rest.strip_prefix('=') {
                let after_eq = after_eq.trim_start();
                if !after_eq.starts_with('{') {
                    offset = start + needle.len();
                    continue;
                }
                let mut depth = 0_u32;
                for (index, byte) in after_eq.bytes().enumerate() {
                    match byte {
                        b'{' => depth += 1,
                        b'}' => {
                            depth -= 1;
                            if depth == 0 {
                                return Some(after_eq[1..index].trim().to_owned());
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
        offset = start + needle.len();
    }
    None
}

pub(crate) fn datatype_for(data_type: u8) -> Option<(&'static str, usize)> {
    match data_type {
        1 => Some(("uint8", 1)),
        2 => Some(("int16", 2)),
        3 => Some(("int32", 4)),
        4 => Some(("float32", 4)),
        5 => Some(("float64", 8)),
        12 => Some(("uint16", 2)),
        13 => Some(("uint32", 4)),
        14 => Some(("int64", 8)),
        15 => Some(("uint64", 8)),
        _ => None,
    }
}

pub(crate) fn read_scalar(bytes: &[u8], data_type: u8, byte_order: u8) -> Option<f64> {
    let little = byte_order == 0;
    match data_type {
        1 => Some(bytes.first().copied()? as f64),
        2 => Some(if little {
            i16::from_le_bytes(bytes.try_into().ok()?) as f64
        } else {
            i16::from_be_bytes(bytes.try_into().ok()?) as f64
        }),
        3 => Some(if little {
            i32::from_le_bytes(bytes.try_into().ok()?) as f64
        } else {
            i32::from_be_bytes(bytes.try_into().ok()?) as f64
        }),
        4 => {
            let bits = if little {
                u32::from_le_bytes(bytes.try_into().ok()?)
            } else {
                u32::from_be_bytes(bytes.try_into().ok()?)
            };
            Some(f32::from_bits(bits) as f64)
        }
        5 => {
            let bits = if little {
                u64::from_le_bytes(bytes.try_into().ok()?)
            } else {
                u64::from_be_bytes(bytes.try_into().ok()?)
            };
            Some(f64::from_bits(bits))
        }
        12 => Some(if little {
            u16::from_le_bytes(bytes.try_into().ok()?) as f64
        } else {
            u16::from_be_bytes(bytes.try_into().ok()?) as f64
        }),
        13 => Some(if little {
            u32::from_le_bytes(bytes.try_into().ok()?) as f64
        } else {
            u32::from_be_bytes(bytes.try_into().ok()?) as f64
        }),
        14 | 15 => read_wide_integer(bytes, data_type, byte_order).map(|value| value as f64),
        _ => None,
    }
}

fn read_wide_integer(bytes: &[u8], data_type: u8, byte_order: u8) -> Option<i128> {
    let bytes = bytes.try_into().ok()?;
    match (data_type, byte_order) {
        (14, 0) => Some(i128::from(i64::from_le_bytes(bytes))),
        (14, 1) => Some(i128::from(i64::from_be_bytes(bytes))),
        (15, 0) => Some(i128::from(u64::from_le_bytes(bytes))),
        (15, 1) => Some(i128::from(u64::from_be_bytes(bytes))),
        _ => None,
    }
}
