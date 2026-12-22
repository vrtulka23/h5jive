//! Standalone ENVI raster support (BSQ, BIL, and BIP interleaves).
mod header;
mod samples;
use crate::numeric::NumericMetadata;
use crate::raster::{
    attribute, coordinate_entries, derived_group, derived_path, fwhm_entry,
    numeric_metadata_for_fill, projected_axis_entries, wavelength_entry, ProjectedAxisValues,
    RasterCatalog, RasterGeoreference,
};
use crate::{
    canonical_path, display_path, AttributeValue, DataError, DatasetInfo, Entry, Kind, Region,
};
use header::parse_header;
pub(crate) use header::{parse_header_with_default_units, EnviHeader};
use std::{
    fs,
    path::{Path, PathBuf},
};

pub(crate) struct EnviRaster {
    pub(crate) name: String,
    pub(crate) path: String,
    pub(crate) header: EnviHeader,
    georef: Option<RasterGeoreference>,
    projected_axes: Option<ProjectedAxisValues>,
    mmap: memmap2::Mmap,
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

pub(crate) fn calibration_attributes(header: &EnviHeader) -> Vec<AttributeValue> {
    let mut attributes = Vec::new();
    if !header.data_gain_values.is_empty() {
        attributes.push(attribute(
            "data gain values",
            header
                .data_gain_values
                .iter()
                .map(f64::to_string)
                .collect::<Vec<_>>()
                .join(", "),
        ));
    }
    if !header.data_offset_values.is_empty() {
        attributes.push(attribute(
            "data offset values",
            header
                .data_offset_values
                .iter()
                .map(f64::to_string)
                .collect::<Vec<_>>()
                .join(", "),
        ));
    }
    attributes
}

impl EnviRaster {
    pub(crate) fn open(path: &Path) -> Result<Self, DataError> {
        let (header_path, header_text) = read_header(path)?;
        let header = parse_header(&header_text, &display_path(&header_path))?;
        let data_path = resolve_data_path(path, &header_path, &header)?;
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
        let canonical_data_path = canonical_path(&data_path);
        let canonical_header_path = canonical_path(&header_path);
        let stem = canonical_data_path
            .file_stem()
            .or_else(|| canonical_header_path.file_stem())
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

    fn catalog(&self) -> RasterCatalog<'_> {
        RasterCatalog {
            root: &self.path,
            shape: [self.header.bands, self.header.lines, self.header.samples],
            geographic: self.georef.is_some(),
            projected: self.projected_axes.as_ref(),
            wavelengths: &self.header.wavelengths,
            fwhm: &self.header.fwhm,
            wavelength_units: self.header.wavelength_units.as_deref(),
        }
    }

    fn coordinate_at(
        &self,
        line: usize,
        sample: usize,
        corner: Option<usize>,
    ) -> Option<(f64, f64)> {
        let georef = self.georef.as_ref()?;
        match corner {
            Some(corner) => georef.pixel_corner(line, sample, corner),
            None => georef.pixel_center(line, sample),
        }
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

    fn wavelength_path(&self) -> String {
        self.catalog().path("wavelength")
    }

    fn easting_path(&self) -> String {
        self.catalog().path("easting")
    }

    fn northing_path(&self) -> String {
        self.catalog().path("northing")
    }

    fn wavelengths(&self) -> Option<&[f64]> {
        (self.header.bands > 0 && self.header.wavelengths.len() == self.header.bands)
            .then_some(self.header.wavelengths.as_slice())
    }

    pub(crate) fn dataset_info(&self, path: &str) -> Result<DatasetInfo, DataError> {
        if let Some(dataset) = self.catalog().dataset(path) {
            return Ok(dataset.dataset_info());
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
        if let Some(dataset) = self.catalog().dataset(path) {
            return Ok(dataset.attributes());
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
        attributes.extend(calibration_attributes(&self.header));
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
        if let Some(dataset) = self.catalog().dataset(path) {
            return Ok(dataset.axis_names());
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
        if let Some(dataset) = self.catalog().dataset(path) {
            return dataset.axis_coordinates();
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
        let mut metadata = numeric_metadata_for_fill(fill)?;
        if path == self.data_path() {
            if let Some(packings) = self.header.band_packing() {
                metadata.set_band_packing(packings);
            }
        }
        Ok(metadata)
    }

    pub(crate) fn read_region(
        &self,
        path: &str,
        start: &[usize],
        count: &[usize],
    ) -> Result<Region, DataError> {
        if let Some(dataset) = self.catalog().dataset(path) {
            return dataset.read_region(start, count, |line, sample, corner| {
                self.coordinate_at(line, sample, corner)
            });
        }
        if path != self.data_path() {
            return Err(DataError(format!("Unknown ENVI dataset path: {path}")));
        }
        self.read_data_region(start, count)
    }

    pub(crate) fn read_geographic_pair(
        &self,
        latitude_path: &str,
        longitude_path: &str,
        start: &[usize],
        count: &[usize],
    ) -> Option<Result<(Region, Region), DataError>> {
        self.catalog().read_geographic_pair_region(
            latitude_path,
            longitude_path,
            start,
            count,
            |line, sample, corner| self.coordinate_at(line, sample, corner),
        )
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
        if let Some(dataset) = self.catalog().dataset(path) {
            return dataset.values(limit, |line, sample, corner| {
                self.coordinate_at(line, sample, corner)
            });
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

pub(crate) fn source_paths(path: &Path) -> Result<Vec<PathBuf>, DataError> {
    let (header_path, header_text) = read_header(path)?;
    let header = parse_header(&header_text, &display_path(&header_path))?;
    let data_path = resolve_data_path(path, &header_path, &header)?;
    Ok(vec![header_path, data_path])
}

fn read_header(path: &Path) -> Result<(PathBuf, String), DataError> {
    let extension = path
        .extension()
        .and_then(|extension| extension.to_str())
        .map(str::to_ascii_lowercase);
    if extension.as_deref() == Some("hdr") {
        let text = fs::read_to_string(path).map_err(|error| {
            DataError(format!(
                "Could not read ENVI header {}: {error}",
                display_path(path)
            ))
        })?;
        return Ok((path.to_path_buf(), text));
    }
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
    Ok((header_path, text))
}

fn resolve_data_path(
    path: &Path,
    header_path: &Path,
    header: &EnviHeader,
) -> Result<PathBuf, DataError> {
    if path
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("hdr"))
    {
        find_envi_data_file(header_path, header)
    } else {
        Ok(path.to_path_buf())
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
    let preferred = header.interleave.as_str();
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
