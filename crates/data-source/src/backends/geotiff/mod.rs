//! Standalone GeoTIFF raster support.
mod geokeys;
mod pixels;
mod tags;
use crate::numeric::NumericMetadata;
use crate::raster::{
    attribute, coordinate_entries, derived_group, derived_path, numeric_metadata_for_fill,
    projected_axis_entries, ProjectedAxisValues, RasterCatalog, RasterGeoreference,
};
use crate::{canonical_path, AttributeValue, DataError, DatasetInfo, Entry, Kind, Region};
use geokeys::parse_georeference;
pub(crate) use pixels::TiffPixels;
use std::{
    fs,
    io::{BufReader, Read},
    path::Path,
};
use tiff::decoder::Decoder;

pub(crate) struct GeoTiffRaster {
    pub(crate) name: String,
    pub(crate) path: String,
    pixels: TiffPixels,
    georef: Option<RasterGeoreference>,
    projected_axes: Option<ProjectedAxisValues>,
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
        let georef = parse_georeference(&mut decoder);
        let pixels = TiffPixels::decode(&mut decoder)?;
        let canonical = canonical_path(path);
        let stem = canonical
            .file_stem()
            .and_then(|stem| stem.to_str())
            .filter(|stem| !stem.is_empty())
            .unwrap_or("GeoTIFF")
            .to_owned();
        let projected_axes = georef
            .as_ref()
            .and_then(|georef| georef.projected_axes(pixels.height, pixels.width));
        Ok(Self {
            name: stem.clone(),
            path: format!("/{stem}"),
            pixels,
            georef,
            projected_axes,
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
                self.pixels.height,
                self.pixels.width,
            ));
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
            shape: [self.pixels.bands, self.pixels.height, self.pixels.width],
            geographic: self.georef.is_some(),
            projected: self.projected_axes.as_ref(),
            wavelengths: &[],
            fwhm: &[],
            wavelength_units: None,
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
        self.pixels.shape()
    }

    fn data_path(&self) -> String {
        format!("{}/data", self.path)
    }

    fn easting_path(&self) -> String {
        self.catalog().path("easting")
    }

    fn northing_path(&self) -> String {
        self.catalog().path("northing")
    }

    pub(crate) fn dataset_info(&self, path: &str) -> Result<DatasetInfo, DataError> {
        if let Some(dataset) = self.catalog().dataset(path) {
            return Ok(dataset.dataset_info());
        }
        if path != self.data_path() {
            return Err(DataError(format!("Unknown GeoTIFF dataset path: {path}")));
        }
        self.pixels.dataset_info()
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
            return Err(DataError(format!("Unknown GeoTIFF dataset path: {path}")));
        }
        let mut attributes = vec![
            attribute("width", self.pixels.width.to_string()),
            attribute("height", self.pixels.height.to_string()),
            attribute("bands", self.pixels.bands.to_string()),
            attribute("data type", self.pixels.datatype.to_owned()),
            attribute("compression", self.pixels.compression.clone()),
        ];
        if let Some(fill) = &self.pixels.fill_value {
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
        if let Some(dataset) = self.catalog().dataset(path) {
            return Ok(dataset.axis_names());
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
        if self.pixels.bands == 1 {
            Ok(vec![northing(), easting()])
        } else {
            Ok(vec!["band".into(), northing(), easting()])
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
        if self.pixels.bands == 1 {
            vec![northing, easting]
        } else {
            vec![None, northing, easting]
        }
    }

    pub(crate) fn numeric_metadata(&self, path: &str) -> Result<NumericMetadata, DataError> {
        let fill = (path == self.data_path())
            .then(|| self.pixels.fill_value.as_ref().map(|fill| fill.value))
            .flatten();
        numeric_metadata_for_fill(fill)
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
            return Err(DataError(format!("Unknown GeoTIFF dataset path: {path}")));
        }
        self.pixels.read_region(start, count)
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

    pub(crate) fn values(&self, path: &str, limit: usize) -> Result<Region, DataError> {
        if let Some(dataset) = self.catalog().dataset(path) {
            return dataset.values(limit, |line, sample, corner| {
                self.coordinate_at(line, sample, corner)
            });
        }
        if path != self.data_path() {
            return Err(DataError(format!("Unknown GeoTIFF dataset path: {path}")));
        }
        self.pixels.values(limit)
    }
}
