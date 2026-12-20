//! Standalone GeoTIFF raster support.
use super::numeric::NumericMetadata;
use super::raster::{
    attribute, coordinate_attributes, coordinate_bounds_attributes, coordinate_bounds_dataset_info,
    coordinate_dataset_info, coordinate_entries, derived_group, derived_path,
    numeric_metadata_for_fill, projected_axis_attributes, projected_axis_entries,
    read_coordinate_bounds_region, read_coordinate_region, read_vector_region, vector_dataset_info,
    vector_values, CoordinateRole, ProjectedAxisRole, ProjectedAxisValues, RasterCrs,
    RasterFillValue, RasterGeoreference,
};
use super::{AttributeValue, DataError, DatasetInfo, Entry, Kind, Region, REGION_VALUE_LIMIT};
use crate::{Ellipsoid, ProjectedCrs, TransverseMercator};
use std::{
    fs,
    io::{BufReader, Read, Seek},
    path::Path,
};
use tiff::decoder::ifd::Value as TiffValue;
use tiff::decoder::{Decoder, DecodingResult};
use tiff::tags::Tag;

pub(crate) struct GeoTiffRaster {
    pub(crate) name: String,
    pub(crate) path: String,
    width: usize,
    height: usize,
    bands: usize,
    data: Vec<f64>,
    missing: Option<Vec<bool>>,
    datatype: &'static str,
    element_size: usize,
    compression: String,
    georef: Option<RasterGeoreference>,
    projected_axes: Option<ProjectedAxisValues>,
    fill_value: Option<RasterFillValue>,
}

#[derive(Clone, Copy)]
enum GeoTiffVectorKind {
    Easting,
    Northing,
}

pub(crate) fn looks_like_geotiff(path: &Path) -> bool {
    if path
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            extension.eq_ignore_ascii_case("tif") || extension.eq_ignore_ascii_case("tiff")
        })
    {
        return true;
    }
    let Ok(mut file) = fs::File::open(path) else {
        return false;
    };
    let mut magic = [0_u8; 4];
    file.read_exact(&mut magic).is_ok()
        && matches!(&magic, b"II*\0" | b"MM\0*" | b"II+\0" | b"MM\0+")
}

impl GeoTiffRaster {
    pub(crate) fn open(path: &Path) -> Result<Self, DataError> {
        let file = fs::File::open(path)
            .map_err(|error| DataError(format!("Could not open GeoTIFF: {error}")))?;
        let mut decoder = Decoder::new(BufReader::new(file))
            .map_err(|error| DataError(format!("Could not read GeoTIFF: {error}")))?;
        let (width, height) = decoder
            .dimensions()
            .map_err(|error| DataError(format!("Could not read GeoTIFF dimensions: {error}")))?;
        let width = width as usize;
        let height = height as usize;
        if width == 0 || height == 0 {
            return Err(DataError("GeoTIFF has invalid dimensions".into()));
        }
        let orientation = decoder
            .find_tag_unsigned::<u32>(Tag::Orientation)
            .ok()
            .flatten()
            .unwrap_or(1);
        if orientation != 1 {
            return Err(DataError(format!(
                "Unsupported TIFF orientation {orientation}; only top-left orientation is supported"
            )));
        }
        // The TIFF decoder normalizes WhiteIsZero for display, including a
        // lossy 1-value operation for floats. Such values cannot be exposed as
        // native scientific samples or compared with the stored nodata tag.
        if decoder
            .find_tag_unsigned::<u16>(Tag::PhotometricInterpretation)
            .map_err(|error| {
                DataError(format!(
                    "Could not read TIFF photometric interpretation: {error}"
                ))
            })?
            == Some(0)
        {
            return Err(DataError("Unsupported TIFF WhiteIsZero photometric interpretation: decoding would alter stored scientific values".into()));
        }
        let samples = decoder
            .find_tag_unsigned::<u16>(Tag::SamplesPerPixel)
            .ok()
            .flatten()
            .unwrap_or(1) as usize;
        if samples == 0 {
            return Err(DataError("GeoTIFF has no samples per pixel".into()));
        }
        let planar = decoder
            .find_tag_unsigned::<u16>(Tag::PlanarConfiguration)
            .ok()
            .flatten()
            .unwrap_or(1);
        let compression = compression_label(&mut decoder);
        let georef = parse_georeference(&mut decoder);
        let mut fill_value = parse_gdal_nodata(&mut decoder);

        let expected = width
            .checked_mul(height)
            .and_then(|value| value.checked_mul(samples))
            .ok_or_else(|| DataError("GeoTIFF image size overflow".into()))?;
        let mut decoded = DecodingResult::U8(Vec::new());
        let layout = decoder
            .read_image_to_buffer(&mut decoded)
            .map_err(|error| DataError(format!("Could not decode GeoTIFF pixels: {error}")))?;
        if let Some(fill) = &mut fill_value {
            match &decoded {
                DecodingResult::F16(_) => fill.normalize_float(16),
                DecodingResult::F32(_) => fill.normalize_float(32),
                _ => {}
            }
        }
        let missing = fill_value.as_ref().and_then(|fill| match &decoded {
            DecodingResult::U64(values) => Some(
                values
                    .iter()
                    .map(|value| fill.integer == Some(i128::from(*value)))
                    .collect::<Vec<_>>(),
            ),
            DecodingResult::I64(values) => Some(
                values
                    .iter()
                    .map(|value| fill.integer == Some(i128::from(*value)))
                    .collect::<Vec<_>>(),
            ),
            _ => None,
        });
        let (values, datatype, element_size) = decode_decoding_result(decoded)?;
        if values.len() < expected || layout.complete_len < expected.saturating_mul(element_size) {
            return Err(DataError(format!(
                "GeoTIFF contains {expected} samples, but only {} could be decoded",
                values.len()
            )));
        }
        let (data, missing) = if samples > 1 && planar == 1 {
            let mut data = vec![0.0; expected];
            let mut reordered_missing = missing.as_ref().map(|_| vec![false; expected]);
            for row in 0..height {
                for column in 0..width {
                    let source = (row * width + column) * samples;
                    for band in 0..samples {
                        let destination = (band * height + row) * width + column;
                        data[destination] = values[source + band];
                        if let (Some(mask), Some(reordered)) = (&missing, &mut reordered_missing) {
                            reordered[destination] = mask[source + band];
                        }
                    }
                }
            }
            (data, reordered_missing)
        } else {
            (values, missing)
        };
        let stem = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .filter(|stem| !stem.is_empty())
            .unwrap_or("GeoTIFF")
            .to_owned();
        let projected_axes = georef
            .as_ref()
            .and_then(|georef| georef.projected_axes(height, width));
        Ok(Self {
            name: stem.clone(),
            path: format!("/{stem}"),
            width,
            height,
            bands: samples,
            data,
            missing,
            datatype,
            element_size,
            compression,
            georef,
            projected_axes,
            fill_value,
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
            derived_children.extend(coordinate_entries(&derived, self.height, self.width));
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
        if self.bands == 1 {
            vec![self.height, self.width]
        } else {
            vec![self.bands, self.height, self.width]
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

    fn easting_path(&self) -> String {
        format!("{}/easting", self.derived_path())
    }

    fn northing_path(&self) -> String {
        format!("{}/northing", self.derived_path())
    }

    fn derived_path(&self) -> String {
        derived_path(&self.path)
    }

    fn vector(&self, path: &str) -> Option<(&[f64], GeoTiffVectorKind)> {
        let projected = self.projected_axes.as_ref()?;
        if path == self.easting_path() {
            Some((&projected.easting, GeoTiffVectorKind::Easting))
        } else if path == self.northing_path() {
            Some((&projected.northing, GeoTiffVectorKind::Northing))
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
            return Ok(coordinate_bounds_dataset_info(self.height, self.width));
        }
        if self.coordinate(path).is_some() {
            return Ok(coordinate_dataset_info(self.height, self.width));
        }
        if path != self.data_path() {
            return Err(DataError(format!("Unknown GeoTIFF dataset path: {path}")));
        }
        let shape = self.shape();
        let elements = shape
            .iter()
            .try_fold(1_u128, |total, &length| total.checked_mul(length as u128))
            .ok_or_else(|| DataError("GeoTIFF dataset element count overflow".into()))?;
        let byte_size = elements
            .checked_mul(self.element_size as u128)
            .ok_or_else(|| DataError("GeoTIFF dataset byte size overflow".into()))?;
        Ok(DatasetInfo {
            shape,
            elements,
            byte_size,
            datatype: self.datatype.to_owned(),
            numeric: true,
            storage_layout: "Contiguous".into(),
            chunk_shape: None,
            compression: self.compression.clone(),
            stored_byte_size: None,
        })
    }

    pub(crate) fn attributes(&self, path: &str) -> Result<Vec<AttributeValue>, DataError> {
        if let Some((_, kind)) = self.vector(path) {
            return Ok(match kind {
                GeoTiffVectorKind::Easting => projected_axis_attributes(ProjectedAxisRole::Easting),
                GeoTiffVectorKind::Northing => {
                    projected_axis_attributes(ProjectedAxisRole::Northing)
                }
            });
        }
        if let Some(role) = self.coordinate_bounds(path) {
            return Ok(coordinate_bounds_attributes(role));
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
            return Err(DataError(format!("Unknown GeoTIFF dataset path: {path}")));
        }
        let mut attributes = vec![
            attribute("width", self.width.to_string()),
            attribute("height", self.height.to_string()),
            attribute("bands", self.bands.to_string()),
            attribute("data type", self.datatype.to_owned()),
            attribute("compression", self.compression.clone()),
        ];
        if let Some(fill) = &self.fill_value {
            attributes.push(attribute("_FillValue", fill.text.clone()));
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
                GeoTiffVectorKind::Easting => "sample",
                GeoTiffVectorKind::Northing => "line",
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
            return Err(DataError(format!("Unknown GeoTIFF dataset path: {path}")));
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
        if self.bands == 1 {
            Ok(vec![northing(), easting()])
        } else {
            Ok(vec!["band".into(), northing(), easting()])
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
        if self.bands == 1 {
            vec![northing, easting]
        } else {
            vec![None, northing, easting]
        }
    }

    pub(crate) fn numeric_metadata(&self, path: &str) -> Result<NumericMetadata, DataError> {
        let fill = (path == self.data_path())
            .then(|| self.fill_value.as_ref().map(|fill| fill.value))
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
                DataError("GeoTIFF geolocation is not available for this raster".into())
            })?;
            return read_coordinate_bounds_region(
                georef,
                self.height,
                self.width,
                role,
                start,
                count,
            );
        }
        if let Some(role) = self.coordinate(path) {
            let georef = self.georef.as_ref().ok_or_else(|| {
                DataError("GeoTIFF geolocation is not available for this raster".into())
            })?;
            return read_coordinate_region(georef, self.height, self.width, role, start, count);
        }
        if path != self.data_path() {
            return Err(DataError(format!("Unknown GeoTIFF dataset path: {path}")));
        }
        let shape = self.shape();
        if start.len() != shape.len() || count.len() != shape.len() {
            return Err(DataError(format!(
                "GeoTIFF region must have {} dimensions",
                shape.len()
            )));
        }
        if start
            .iter()
            .zip(count)
            .zip(&shape)
            .any(|((&first, &length), &total)| first >= total || length > total - first)
        {
            return Err(DataError("GeoTIFF region exceeds dataset bounds".into()));
        }
        let total = count
            .iter()
            .try_fold(1_usize, |value, &length| value.checked_mul(length))
            .ok_or_else(|| DataError("GeoTIFF region size overflow".into()))?;
        if total > REGION_VALUE_LIMIT {
            return Err(DataError(format!(
                "GeoTIFF region exceeds {REGION_VALUE_LIMIT} values"
            )));
        }
        let (band_start, line_start, sample_start, band_count, line_count, sample_count) =
            if shape.len() == 2 {
                (0, start[0], start[1], 1, count[0], count[1])
            } else {
                (start[0], start[1], start[2], count[0], count[1], count[2])
            };
        let mut data = Vec::with_capacity(total);
        let mut missing = self.missing.as_ref().map(|_| Vec::with_capacity(total));
        for band in band_start..band_start + band_count {
            for line in line_start..line_start + line_count {
                for sample in sample_start..sample_start + sample_count {
                    let index = (band * self.height + line) * self.width + sample;
                    data.push(self.data[index]);
                    if let (Some(source), Some(mask)) = (&self.missing, &mut missing) {
                        mask.push(source[index]);
                    }
                }
            }
        }
        Ok(Region {
            data,
            shape: count.to_vec(),
            fill_value: self.fill_value.as_ref().map(|fill| fill.value),
            missing,
        })
    }

    pub(crate) fn values(&self, path: &str, limit: usize) -> Result<Region, DataError> {
        if let Some((values, _)) = self.vector(path) {
            return vector_values(values, limit);
        }
        if self.coordinate_bounds(path).is_some() {
            let total = self.height * self.width * 4;
            if total > limit {
                return Err(DataError(format!(
                    "dataset has {total} values; limit is {limit}"
                )));
            }
            return self.read_region(path, &[0, 0, 0], &[self.height, self.width, 4]);
        }
        if self.coordinate(path).is_some() {
            let total = self.height * self.width;
            if total > limit {
                return Err(DataError(format!(
                    "dataset has {total} values; limit is {limit}"
                )));
            }
            return self.read_region(path, &[0, 0], &[self.height, self.width]);
        }
        if path != self.data_path() {
            return Err(DataError(format!("Unknown GeoTIFF dataset path: {path}")));
        }
        let shape = self.shape();
        let total = shape
            .iter()
            .try_fold(1_usize, |value, &length| value.checked_mul(length))
            .ok_or_else(|| DataError("GeoTIFF dataset size overflow".into()))?;
        if total > limit {
            return Err(DataError(format!(
                "dataset has {total} values; limit is {limit}"
            )));
        }
        self.read_region(path, &vec![0; shape.len()], &shape)
    }
}

pub(crate) fn decode_decoding_result(
    decoded: DecodingResult,
) -> Result<(Vec<f64>, &'static str, usize), DataError> {
    match decoded {
        DecodingResult::U8(values) => Ok((values.into_iter().map(f64::from).collect(), "uint8", 1)),
        DecodingResult::U16(values) => {
            Ok((values.into_iter().map(f64::from).collect(), "uint16", 2))
        }
        DecodingResult::U32(values) => Ok((
            values.into_iter().map(|value| value as f64).collect(),
            "uint32",
            4,
        )),
        DecodingResult::U64(values) => Ok((
            values.into_iter().map(|value| value as f64).collect(),
            "uint64",
            8,
        )),
        DecodingResult::I8(values) => Ok((values.into_iter().map(f64::from).collect(), "int8", 1)),
        DecodingResult::I16(values) => {
            Ok((values.into_iter().map(f64::from).collect(), "int16", 2))
        }
        DecodingResult::I32(values) => Ok((
            values.into_iter().map(|value| value as f64).collect(),
            "int32",
            4,
        )),
        DecodingResult::I64(values) => Ok((
            values.into_iter().map(|value| value as f64).collect(),
            "int64",
            8,
        )),
        DecodingResult::F16(values) => Ok((
            values.into_iter().map(|value| value.to_f64()).collect(),
            "float16",
            2,
        )),
        DecodingResult::F32(values) => {
            Ok((values.into_iter().map(f64::from).collect(), "float32", 4))
        }
        DecodingResult::F64(values) => Ok((values, "float64", 8)),
    }
}

fn compression_label<R: Read + Seek>(decoder: &mut Decoder<R>) -> String {
    match decoder
        .find_tag_unsigned::<u16>(Tag::Compression)
        .ok()
        .flatten()
        .unwrap_or(1)
    {
        1 => "None",
        2 => "CCITT",
        5 => "LZW",
        6 | 7 => "JPEG",
        8 | 32946 => "Deflate",
        32773 => "PackBits",
        34925 => "LZMA",
        50000 => "ZSTD",
        50001 => "WebP",
        _ => "Other",
    }
    .to_owned()
}

fn parse_georeference<R: Read + Seek>(decoder: &mut Decoder<R>) -> Option<RasterGeoreference> {
    let keys = read_geo_keys(decoder);
    let crs = crs_from_keys(&keys)?;
    let pixel_is_point = keys.short(1025) == Some(2);
    if let Some(matrix) = f64_tag(decoder, Tag::ModelTransformationTag) {
        if matrix.len() >= 16 {
            if let Some(georef) = RasterGeoreference::new_affine(
                matrix[0],
                matrix[1],
                matrix[3],
                matrix[4],
                matrix[5],
                matrix[7],
                pixel_is_point,
                crs.clone(),
            ) {
                return Some(georef);
            }
        }
    }
    let scale = f64_tag(decoder, Tag::ModelPixelScaleTag)?;
    let tiepoint = f64_tag(decoder, Tag::ModelTiepointTag)?;
    if scale.len() < 2 || tiepoint.len() < 6 {
        return None;
    }
    let (scale_x, scale_y) = (scale[0], scale[1]);
    if !scale_x.is_finite() || !scale_y.is_finite() || scale_x <= 0.0 || scale_y <= 0.0 {
        return None;
    }
    let x0 = tiepoint[3] - tiepoint[0] * scale_x;
    let y0 = tiepoint[4] + tiepoint[1] * scale_y;
    RasterGeoreference::new_affine(scale_x, 0.0, x0, 0.0, -scale_y, y0, pixel_is_point, crs)
}

fn read_geo_keys<R: Read + Seek>(decoder: &mut Decoder<R>) -> GeoKeys {
    GeoKeys {
        directory: u16_tag(decoder, Tag::GeoKeyDirectoryTag),
        doubles: f64_tag(decoder, Tag::GeoDoubleParamsTag).unwrap_or_default(),
    }
}

#[derive(Default)]
struct GeoKeys {
    directory: Vec<u16>,
    doubles: Vec<f64>,
}

impl GeoKeys {
    fn entry(&self, key: u16) -> Option<(u16, u16, usize)> {
        if self.directory.len() < 4 {
            return None;
        }
        let count = self.directory[3] as usize;
        if self.directory.len() < 4 + count * 4 {
            return None;
        }
        for index in 0..count {
            let base = 4 + index * 4;
            if self.directory[base] == key {
                return Some((
                    self.directory[base + 1],
                    self.directory[base + 2],
                    self.directory[base + 3] as usize,
                ));
            }
        }
        None
    }

    fn short(&self, key: u16) -> Option<u16> {
        let (location, _count, offset) = self.entry(key)?;
        match location {
            0 => Some(offset as u16),
            34735 => self.directory.get(offset).copied(),
            34736 => self.doubles.get(offset).map(|value| *value as u16),
            _ => None,
        }
    }

    fn double(&self, key: u16) -> Option<f64> {
        let (location, _count, offset) = self.entry(key)?;
        match location {
            0 => Some(offset as f64),
            34736 => self.doubles.get(offset).copied(),
            34735 => self.directory.get(offset).map(|value| f64::from(*value)),
            _ => None,
        }
    }
}

fn crs_from_keys(keys: &GeoKeys) -> Option<RasterCrs> {
    let model_type = keys.short(1024);
    let geographic_type = keys.short(2048);
    let projected_type = keys.short(3072);
    let linear_units_ok = matches!(keys.short(3076), None | Some(9001));
    let angular_units_ok = matches!(keys.short(2054), None | Some(9102));
    if model_type == Some(2) || (model_type.is_none() && projected_type.is_none()) {
        return (matches!(geographic_type, Some(4326 | 4979)) && angular_units_ok)
            .then_some(RasterCrs::Geographic);
    }
    if matches!(model_type, Some(1) | None) || projected_type.is_some() {
        if let Some(epsg) = projected_type {
            if let Some((zone, north)) = crate::crs::epsg_utm(u32::from(epsg)) {
                if linear_units_ok {
                    return ProjectedCrs::wgs84_utm(zone, north).map(RasterCrs::Projected);
                }
            }
        }
        let transverse_mercator = keys.short(3075) == Some(1);
        let wgs84 = matches!(geographic_type, Some(4326 | 4979));
        if transverse_mercator && wgs84 && linear_units_ok && angular_units_ok {
            let central_meridian = keys
                .double(3080)
                .or_else(|| keys.double(3084))
                .or_else(|| keys.double(3088))?;
            let latitude_of_origin = keys
                .double(3081)
                .or_else(|| keys.double(3085))
                .or_else(|| keys.double(3089))
                .unwrap_or(0.0);
            let false_easting = keys
                .double(3082)
                .or_else(|| keys.double(3086))
                .or_else(|| keys.double(3090))
                .unwrap_or(0.0);
            let false_northing = keys
                .double(3083)
                .or_else(|| keys.double(3087))
                .or_else(|| keys.double(3091))
                .unwrap_or(0.0);
            let scale_factor = keys
                .double(3092)
                .or_else(|| keys.double(3093))
                .unwrap_or(1.0);
            return Some(RasterCrs::Projected(ProjectedCrs::transverse_mercator(
                "GeoTIFF Transverse Mercator",
                None,
                Ellipsoid::WGS84,
                TransverseMercator {
                    latitude_of_origin,
                    central_meridian,
                    scale_factor,
                    false_easting,
                    false_northing,
                },
            )));
        }
    }
    None
}

fn parse_gdal_nodata<R: Read + Seek>(decoder: &mut Decoder<R>) -> Option<RasterFillValue> {
    let value = decoder.find_tag(Tag::GdalNodata).ok().flatten()?;
    match value {
        TiffValue::Ascii(text) => RasterFillValue::parse(&text),
        other => RasterFillValue::parse(&value_as_f64(&other)?.to_string()),
    }
}

fn u16_tag<R: Read + Seek>(decoder: &mut Decoder<R>, tag: Tag) -> Vec<u16> {
    decoder
        .find_tag(tag)
        .ok()
        .flatten()
        .map(value_list)
        .map(|values| {
            values
                .iter()
                .filter_map(value_as_u64)
                .filter_map(|value| u16::try_from(value).ok())
                .collect()
        })
        .unwrap_or_default()
}

fn f64_tag<R: Read + Seek>(decoder: &mut Decoder<R>, tag: Tag) -> Option<Vec<f64>> {
    let value = decoder.find_tag(tag).ok().flatten()?;
    let values: Vec<f64> = value_list(value).iter().filter_map(value_as_f64).collect();
    (!values.is_empty()).then_some(values)
}

fn value_list(value: TiffValue) -> Vec<TiffValue> {
    match value {
        TiffValue::List(values) => values,
        other => vec![other],
    }
}

fn value_as_u64(value: &TiffValue) -> Option<u64> {
    match value {
        TiffValue::Byte(value) => Some(u64::from(*value)),
        TiffValue::Short(value) => Some(u64::from(*value)),
        TiffValue::Unsigned(value) => Some(u64::from(*value)),
        TiffValue::UnsignedBig(value) => Some(*value),
        TiffValue::SignedByte(value) => u64::try_from(*value).ok(),
        TiffValue::SignedShort(value) => u64::try_from(*value).ok(),
        TiffValue::Signed(value) => u64::try_from(*value).ok(),
        TiffValue::SignedBig(value) => u64::try_from(*value).ok(),
        TiffValue::Float(value) => (*value >= 0.0).then_some(*value as u64),
        TiffValue::Double(value) => (*value >= 0.0).then_some(*value as u64),
        _ => None,
    }
}

fn value_as_f64(value: &TiffValue) -> Option<f64> {
    match value {
        TiffValue::Byte(value) => Some(f64::from(*value)),
        TiffValue::Short(value) => Some(f64::from(*value)),
        TiffValue::Unsigned(value) => Some(f64::from(*value)),
        TiffValue::UnsignedBig(value) => Some(*value as f64),
        TiffValue::SignedByte(value) => Some(f64::from(*value)),
        TiffValue::SignedShort(value) => Some(f64::from(*value)),
        TiffValue::Signed(value) => Some(f64::from(*value)),
        TiffValue::SignedBig(value) => Some(*value as f64),
        TiffValue::Float(value) => Some(f64::from(*value)),
        TiffValue::Double(value) => Some(*value),
        TiffValue::Rational(numerator, denominator) if *denominator != 0 => {
            Some(f64::from(*numerator) / f64::from(*denominator))
        }
        TiffValue::SRational(numerator, denominator) if *denominator != 0 => {
            Some(f64::from(*numerator) / f64::from(*denominator))
        }
        TiffValue::Ascii(text) => text
            .trim_matches(|character: char| character == '\0' || character.is_whitespace())
            .parse::<f64>()
            .ok(),
        _ => None,
    }
}
