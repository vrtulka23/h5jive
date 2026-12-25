//! EnMAP product adapter over ENVI cubes, TIFF layers, and product metadata.
mod archive;
mod footprint;
mod metadata;
use crate::backends::envi::{calibration_attributes, EnviHeader};
use crate::backends::geotiff::TiffPixels;
use crate::numeric::NumericMetadata;
use crate::raster::{
    attribute, coordinate_entries, derived_group, derived_path, fwhm_entry,
    numeric_metadata_for_fill, projected_axis_entries, wavelength_entry, ProjectedAxisValues,
    RasterCatalog, RasterDataset, RasterGeoreference,
};
use crate::{temp::TempWorkspace, AttributeValue, DataError, DatasetInfo, Entry, Kind, Region};
use footprint::BoundingPolygon;

struct EnmapCube {
    path: String,
    name: String,
    header: EnviHeader,
    georef: Option<RasterGeoreference>,
    bounding_polygon: Option<BoundingPolygon>,
    data_format: Option<String>,
    data_unit: Option<String>,
    processing_level: Option<String>,
    projected_axes: Option<ProjectedAxisValues>,
    mmap: Option<memmap2::Mmap>,
}

struct EnmapLayer {
    name: String,
    path: String,
    pixels: TiffPixels,
}

impl EnmapLayer {
    fn dataset_info(&self) -> Result<DatasetInfo, DataError> {
        self.pixels.dataset_info()
    }

    fn read_region(&self, start: &[usize], count: &[usize]) -> Result<Region, DataError> {
        self.pixels.read_region(start, count)
    }

    fn values(&self, limit: usize) -> Result<Region, DataError> {
        self.pixels.values(limit)
    }
}

impl EnmapCube {
    fn quantity_label(&self) -> Option<String> {
        metadata::quantity_label(
            self.data_format.as_deref(),
            self.processing_level.as_deref(),
        )
    }

    fn catalog(&self) -> RasterCatalog<'_> {
        RasterCatalog {
            root: &self.path,
            shape: self.shape(),
            geographic: self.georef.is_some() || self.bounding_polygon.is_some(),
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
        if let Some(georef) = &self.georef {
            return match corner {
                Some(corner) => georef.pixel_corner(line, sample, corner),
                None => georef.pixel_center(line, sample),
            };
        }
        let polygon = self.bounding_polygon?;
        Some(match corner {
            Some(corner) => {
                polygon.pixel_corner(self.header.lines, self.header.samples, line, sample, corner)
            }
            None => polygon.pixel_center(self.header.lines, self.header.samples, line, sample),
        })
    }

    fn shape(&self) -> [usize; 3] {
        [self.header.bands, self.header.lines, self.header.samples]
    }

    fn data_path(&self) -> String {
        format!("{}/data", self.path)
    }

    fn dataset_info(&self) -> Result<DatasetInfo, DataError> {
        let shape = self.shape().to_vec();
        let elements = shape
            .iter()
            .try_fold(1_u128, |total, &length| total.checked_mul(length as u128))
            .ok_or_else(|| DataError("EnMAP dataset element count overflow".into()))?;
        let byte_size = elements
            .checked_mul(self.header.element_size as u128)
            .ok_or_else(|| DataError("EnMAP dataset byte size overflow".into()))?;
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

    fn attributes(&self) -> Vec<AttributeValue> {
        let mut attributes = vec![
            attribute("samples", self.header.samples.to_string()),
            attribute("lines", self.header.lines.to_string()),
            attribute("bands", self.header.bands.to_string()),
            attribute("data type", self.header.data_type.to_string()),
            attribute("interleave", self.header.interleave.as_str().into()),
            attribute("byte order", self.header.byte_order.to_string()),
        ];
        if let Some(fill) = &self.header.data_ignore_value {
            attributes.push(attribute("data ignore value", fill.text.clone()));
            attributes.push(attribute("_FillValue", fill.text.clone()));
        }
        attributes.extend(calibration_attributes(&self.header));
        if let Some(name) = self.quantity_label() {
            attributes.push(attribute("long_name", name));
        }
        if let Some(level) = &self.processing_level {
            attributes.push(attribute("processing_level", level.clone()));
        }
        if let Some(format) = &self.data_format {
            attributes.push(attribute("data format", format.clone()));
        }
        if let Some(units) = &self.data_unit {
            attributes.push(attribute("units", units.clone()));
        }
        if self.georef.is_some() || self.bounding_polygon.is_some() {
            attributes.push(attribute(
                "coordinates",
                "derived/latitude derived/longitude".into(),
            ));
        }
        if let Some(georef) = &self.georef {
            attributes.push(attribute("crs", georef.crs_label()));
        } else if self.bounding_polygon.is_some() {
            attributes.push(attribute(
                "geolocation_method",
                "Approximate product bounding polygon; detector grids are not co-registered".into(),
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
        if !self.header.wavelengths.is_empty() {
            let minimum = self
                .header
                .wavelengths
                .iter()
                .copied()
                .fold(f64::INFINITY, f64::min);
            let maximum = self
                .header
                .wavelengths
                .iter()
                .copied()
                .fold(f64::NEG_INFINITY, f64::max);
            attributes.push(attribute(
                "wavelength units",
                self.header
                    .wavelength_units
                    .as_deref()
                    .unwrap_or("nm")
                    .to_owned(),
            ));
            attributes.push(attribute("wavelength min", minimum.to_string()));
            attributes.push(attribute("wavelength max", maximum.to_string()));
            if !self.header.fwhm.is_empty() {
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
        attributes
    }

    fn axis_names(&self) -> Vec<String> {
        vec![
            if self.header.wavelengths.len() == self.header.bands {
                "wavelength".into()
            } else {
                "band".into()
            },
            if self.projected_axes.is_some() {
                "northing".into()
            } else {
                "line".into()
            },
            if self.projected_axes.is_some() {
                "easting".into()
            } else {
                "sample".into()
            },
        ]
    }

    fn axis_coordinates(&self) -> Vec<Option<String>> {
        vec![
            (self.header.wavelengths.len() == self.header.bands).then(|| self.wavelength_path()),
            self.projected_axes.as_ref().map(|_| self.northing_path()),
            self.projected_axes.as_ref().map(|_| self.easting_path()),
        ]
    }

    fn read_region(&self, start: &[usize], count: &[usize]) -> Result<Region, DataError> {
        let mmap = self
            .mmap
            .as_ref()
            .ok_or_else(|| DataError("EnMAP cube data is not available".into()))?;
        self.header.read_cube_region(mmap, start, count)
    }

    fn values(&self, limit: usize) -> Result<Region, DataError> {
        let shape = self.shape();
        let total = shape
            .iter()
            .try_fold(1_usize, |value, &length| value.checked_mul(length))
            .ok_or_else(|| DataError("EnMAP dataset size overflow".into()))?;
        if total > limit {
            return Err(DataError(format!(
                "dataset has {total} values; limit is {limit}"
            )));
        }
        self.read_region(&[0, 0, 0], &shape)
    }

    fn wavelength_path(&self) -> String {
        self.catalog().path("wavelength")
    }

    fn northing_path(&self) -> String {
        self.catalog().path("northing")
    }

    fn easting_path(&self) -> String {
        self.catalog().path("easting")
    }

    fn derived_path(&self) -> String {
        derived_path(&self.path)
    }
}

pub(crate) struct EnmapArchive {
    cubes: Vec<EnmapCube>,
    layers: Vec<EnmapLayer>,
    _workspace: TempWorkspace,
}

impl Drop for EnmapArchive {
    fn drop(&mut self) {
        drop(std::mem::take(&mut self.cubes));
        drop(std::mem::take(&mut self.layers));
    }
}

impl EnmapArchive {
    pub(crate) fn dataset_display_name(&self, path: &str) -> Option<String> {
        self.cubes
            .iter()
            .find(|cube| cube.data_path() == path)?
            .quantity_label()
    }

    pub(crate) fn is_derived_coordinate(&self, path: &str) -> bool {
        self.cubes
            .iter()
            .any(|cube| path.starts_with(&format!("{}/derived/", cube.path)))
    }

    pub(crate) fn spatial_grid_allows_collocation(&self, path: &str) -> bool {
        // L1B detector images are independent sensor grids. Giving both the
        // product polygon as an approximate preview does not align their pixels.
        self.cube(path).is_ok_and(|cube| cube.georef.is_some())
    }

    #[cfg(test)]
    pub(crate) fn tree_children(&self) -> Vec<Entry> {
        self.tree_children_with_quality(true)
    }

    pub(crate) fn tree_children_with_quality(&self, show_quality: bool) -> Vec<Entry> {
        let mut children = Vec::new();
        for cube in &self.cubes {
            let mut cube_children = vec![Entry {
                name: "data".into(),
                path: cube.data_path(),
                kind: Kind::Dataset {
                    shape: cube.shape().to_vec(),
                    numeric: true,
                },
                is_dimension_scale: false,
                children: Vec::new(),
            }];
            let derived = derived_path(&cube.path);
            let mut derived_children = Vec::new();
            if let Some(entry) =
                wavelength_entry(&derived, cube.header.bands, &cube.header.wavelengths)
            {
                derived_children.push(entry);
            }
            if let Some(entry) = fwhm_entry(&derived, cube.header.bands, &cube.header.fwhm) {
                derived_children.push(entry);
            }
            if cube.georef.is_some() || cube.bounding_polygon.is_some() {
                derived_children.extend(coordinate_entries(
                    &derived,
                    cube.header.lines,
                    cube.header.samples,
                ));
            }
            derived_children.extend(projected_axis_entries(
                &derived,
                cube.projected_axes.as_ref(),
            ));
            if let Some(group) = derived_group(&cube.path, derived_children) {
                cube_children.push(group);
            }
            children.push(Entry {
                name: cube.name.clone(),
                path: cube.path.clone(),
                kind: Kind::Group,
                is_dimension_scale: false,
                children: cube_children,
            });
        }
        if show_quality {
            for layer in &self.layers {
                insert_layer_entry(&mut children, layer);
            }
        }
        children
    }

    pub(crate) fn numeric_metadata(&self, path: &str) -> Result<NumericMetadata, DataError> {
        if let Some(layer) = self.layer(path) {
            return numeric_metadata_for_fill(
                layer.pixels.fill_value.as_ref().map(|fill| fill.value),
            );
        }
        let cube = self.cubes.iter().find(|cube| cube.data_path() == path);
        let fill = cube
            .and_then(|cube| cube.header.data_ignore_value.as_ref())
            .map(|fill| fill.value);
        let mut metadata = numeric_metadata_for_fill(fill)?;
        if let Some(packings) = cube.and_then(|cube| cube.header.band_packing()) {
            metadata.set_band_packing(packings);
        }
        Ok(metadata)
    }

    pub(crate) fn dataset_info(&self, path: &str) -> Result<DatasetInfo, DataError> {
        if let Some((_, dataset)) = self.metadata_dataset(path) {
            return Ok(dataset.dataset_info());
        }
        if let Some(layer) = self.layer(path) {
            return layer.dataset_info();
        }
        self.cube(path)?.dataset_info()
    }

    pub(crate) fn attributes(&self, path: &str) -> Result<Vec<AttributeValue>, DataError> {
        if let Some((_, dataset)) = self.metadata_dataset(path) {
            return Ok(dataset.attributes());
        }
        if let Some(layer) = self.layer(path) {
            let mut attributes = vec![
                attribute("name", layer.name.clone()),
                attribute("width", layer.pixels.width.to_string()),
                attribute("height", layer.pixels.height.to_string()),
                attribute("bands", layer.pixels.bands.to_string()),
                attribute("compression", layer.pixels.compression.clone()),
            ];
            if let Some(fill) = &layer.pixels.fill_value {
                attributes.push(attribute("_FillValue", fill.text.clone()));
            }
            return Ok(attributes);
        }
        if path == "/" {
            return Ok(Vec::new());
        }
        if self.cubes.iter().any(|cube| path == cube.derived_path()) {
            return Ok(Vec::new());
        }
        if let Some(cube) = self.cubes.iter().find(|cube| cube.path == path) {
            return Ok(cube.attributes());
        }
        Ok(self.cube(path)?.attributes())
    }

    pub(crate) fn axis_names(&self, path: &str) -> Result<Vec<String>, DataError> {
        if let Some((_, dataset)) = self.metadata_dataset(path) {
            return Ok(dataset.axis_names());
        }
        if let Some(layer) = self.layer(path) {
            let mut names = vec!["line".into(), "sample".into()];
            if layer.pixels.bands > 1 {
                names.insert(0, "band".into());
            }
            return Ok(names);
        }
        Ok(self.cube(path)?.axis_names())
    }

    pub(crate) fn read_region(
        &self,
        path: &str,
        start: &[usize],
        count: &[usize],
    ) -> Result<Region, DataError> {
        if let Some((cube, dataset)) = self.metadata_dataset(path) {
            return dataset.read_region(start, count, |line, sample, corner| {
                cube.coordinate_at(line, sample, corner)
            });
        }
        if let Some(layer) = self.layer(path) {
            return layer.read_region(start, count);
        }
        self.cube(path)?.read_region(start, count)
    }

    pub(crate) fn read_geographic_pair(
        &self,
        latitude_path: &str,
        longitude_path: &str,
        start: &[usize],
        count: &[usize],
    ) -> Option<Result<(Region, Region), DataError>> {
        let cube = self.cubes.iter().find(|cube| {
            let catalog = cube.catalog();
            catalog.dataset(latitude_path).is_some() && catalog.dataset(longitude_path).is_some()
        })?;
        cube.catalog().read_geographic_pair_region(
            latitude_path,
            longitude_path,
            start,
            count,
            |line, sample, corner| cube.coordinate_at(line, sample, corner),
        )
    }

    pub(crate) fn values(&self, path: &str, limit: usize) -> Result<Region, DataError> {
        if let Some((cube, dataset)) = self.metadata_dataset(path) {
            return dataset.values(limit, |line, sample, corner| {
                cube.coordinate_at(line, sample, corner)
            });
        }
        if let Some(layer) = self.layer(path) {
            return layer.values(limit);
        }
        self.cube(path)?.values(limit)
    }

    fn metadata_dataset(&self, path: &str) -> Option<(&EnmapCube, RasterDataset<'_>)> {
        self.cubes
            .iter()
            .find_map(|cube| cube.catalog().dataset(path).map(|dataset| (cube, dataset)))
    }

    fn cube(&self, path: &str) -> Result<&EnmapCube, DataError> {
        self.cubes
            .iter()
            .find(|cube| cube.data_path() == path)
            .ok_or_else(|| DataError(format!("Unknown EnMAP dataset path: {path}")))
    }

    pub(crate) fn axis_coordinates(&self, path: &str) -> Vec<Option<String>> {
        if let Some((_, dataset)) = self.metadata_dataset(path) {
            return dataset.axis_coordinates();
        }
        if let Some(layer) = self.layer(path) {
            return vec![None; layer.pixels.shape().len()];
        }
        self.cubes
            .iter()
            .find(|cube| cube.data_path() == path)
            .map_or_else(Vec::new, EnmapCube::axis_coordinates)
    }

    fn layer(&self, path: &str) -> Option<&EnmapLayer> {
        self.layers.iter().find(|layer| layer.path == path)
    }
}

fn absolute_zip_path(entry_name: &str) -> String {
    let stem = entry_name
        .rsplit_once('.')
        .map(|(stem, _)| stem)
        .unwrap_or(entry_name);
    let parts: Vec<&str> = stem.split('/').filter(|part| !part.is_empty()).collect();
    if parts.is_empty() {
        "/".into()
    } else {
        format!("/{}", parts.join("/"))
    }
}

fn insert_layer_entry(children: &mut Vec<Entry>, layer: &EnmapLayer) {
    let mut parts: Vec<&str> = layer
        .path
        .split('/')
        .filter(|part| !part.is_empty())
        .collect();
    parts.pop();
    let mut current = children;
    let mut path = String::new();
    for part in parts.iter().copied() {
        path.push('/');
        path.push_str(part);
        let index = match current
            .iter()
            .position(|entry| entry.path == path && matches!(entry.kind, Kind::Group))
        {
            Some(index) => index,
            None => {
                current.push(Entry {
                    name: part.to_owned(),
                    path: path.clone(),
                    kind: Kind::Group,
                    is_dimension_scale: false,
                    children: Vec::new(),
                });
                current.len() - 1
            }
        };
        current = &mut current[index].children;
    }
    current.push(Entry {
        name: layer.name.clone(),
        path: layer.path.clone(),
        kind: Kind::Dataset {
            shape: layer.pixels.shape(),
            numeric: true,
        },
        is_dimension_scale: false,
        children: Vec::new(),
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs,
        io::Write as _,
        path::PathBuf,
        sync::{
            atomic::{AtomicU64, Ordering},
            Arc,
        },
    };
    use zip::write::{FileOptions, ZipWriter};

    static TEST_COUNTER: AtomicU64 = AtomicU64::new(0);

    fn temp_test_dir(label: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "h5jive-enmap-test-{label}-{}-{}",
            std::process::id(),
            TEST_COUNTER.fetch_add(1, Ordering::Relaxed)
        ))
    }

    #[test]
    fn reads_int16_bsq_cube_from_zip() {
        let dir = temp_test_dir("read");
        fs::create_dir_all(&dir).unwrap();
        let zip_path = dir.join("cube.zip");
        let file = fs::File::create(&zip_path).unwrap();
        let mut writer = ZipWriter::new(file);
        writer
            .start_file(
                "cube.hdr",
                FileOptions::<()>::default().compression_method(zip::CompressionMethod::Deflated),
            )
            .unwrap();
        writer
            .write_all(
                b"ENVI\nsamples = 3\nlines = 2\nbands = 1\nheader offset = 0\ndata type = 2\ninterleave = bsq\nbyte order = 0\nmap info = {UTM, 1, 1, 315705, 5942535, 30, 30, 32, North, WGS-84}\n",
            )
            .unwrap();
        writer
            .start_file(
                "cube.bsq",
                FileOptions::<()>::default().compression_method(zip::CompressionMethod::Deflated),
            )
            .unwrap();
        for value in [10_i16, 20, 30, 40, 50, 60] {
            writer.write_all(&value.to_le_bytes()).unwrap();
        }
        writer.finish().unwrap();

        let archive = EnmapArchive::open(&zip_path).unwrap();
        let workspace_path = archive._workspace.path().to_path_buf();
        assert_eq!(archive.tree_children().len(), 1);
        let cube = &archive.cubes[0];
        let path = cube.data_path();
        let info = archive.dataset_info(&path).unwrap();
        assert_eq!(info.shape, vec![1, 2, 3]);
        let region = archive.read_region(&path, &[0, 0, 0], &[1, 2, 3]).unwrap();
        assert_eq!(region.data, vec![10.0, 20.0, 30.0, 40.0, 50.0, 60.0]);
        let latitude = archive
            .read_region(&cube.catalog().path("latitude"), &[0, 0], &[1, 1])
            .unwrap()
            .data[0];
        let longitude = archive
            .read_region(&cube.catalog().path("longitude"), &[0, 0], &[1, 1])
            .unwrap()
            .data[0];
        assert!((50.0..54.0).contains(&latitude), "{latitude}");
        assert!((4.0..8.0).contains(&longitude), "{longitude}");
        let latitude_bounds = archive
            .read_region(
                &cube.catalog().path("latitude_bounds"),
                &[0, 0, 0],
                &[1, 1, 4],
            )
            .unwrap()
            .data;
        let longitude_bounds = archive
            .read_region(
                &cube.catalog().path("longitude_bounds"),
                &[0, 0, 0],
                &[1, 1, 4],
            )
            .unwrap()
            .data;
        assert_eq!(latitude_bounds.len(), 4);
        assert_eq!(longitude_bounds.len(), 4);
        assert!(latitude_bounds
            .iter()
            .all(|value| (50.0..54.0).contains(value)));
        assert!(longitude_bounds
            .iter()
            .all(|value| (4.0..8.0).contains(value)));
        drop(archive);
        assert!(!workspace_path.exists());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn file_opens_share_prepared_archive_and_release_workspace() {
        let dir = temp_test_dir("shared-file");
        fs::create_dir_all(&dir).unwrap();
        let zip_path = dir.join("cube.zip");
        let mut writer = ZipWriter::new(fs::File::create(&zip_path).unwrap());
        writer
            .start_file(
                "cube.hdr",
                FileOptions::<()>::default().compression_method(zip::CompressionMethod::Deflated),
            )
            .unwrap();
        writer
            .write_all(
                b"ENVI\nsamples = 2\nlines = 1\nbands = 1\ndata type = 1\ninterleave = bsq\nbyte order = 0\n",
            )
            .unwrap();
        writer
            .start_file(
                "cube.bsq",
                FileOptions::<()>::default().compression_method(zip::CompressionMethod::Deflated),
            )
            .unwrap();
        writer.write_all(&[4_u8, 5]).unwrap();
        writer.finish().unwrap();

        let first = crate::File::open(&zip_path).unwrap();
        let second = crate::File::open_with_options(
            &zip_path,
            crate::OpenOptions {
                products: Default::default(),
                spectral: None,
                max_depth: 1,
                max_objects: 1,
            },
        )
        .unwrap();
        let (first_archive, second_archive) = match (&first.inner, &second.inner) {
            (crate::Backend::Enmap(first), crate::Backend::Enmap(second)) => (first, second),
            _ => panic!("expected EnMAP backends"),
        };
        assert!(Arc::ptr_eq(first_archive, second_archive));
        let workspace_path = first_archive._workspace.path().to_path_buf();
        assert!(workspace_path.exists());

        drop(first);
        assert!(workspace_path.exists());
        drop(second);
        assert!(!workspace_path.exists());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn failed_archive_open_removes_its_workspace() {
        let root = temp_test_dir("failed-open");
        fs::create_dir_all(&root).unwrap();
        let zip_path = root.join("bad.zip");
        let file = fs::File::create(&zip_path).unwrap();
        let mut writer = ZipWriter::new(file);
        writer
            .start_file(
                "bad.hdr",
                FileOptions::<()>::default().compression_method(zip::CompressionMethod::Deflated),
            )
            .unwrap();
        writer.write_all(b"ENVI\nsamples = 0\n").unwrap();
        writer.finish().unwrap();

        let workspace = TempWorkspace::new_in(&root, "enmap").unwrap();
        let workspace_path = workspace.path().to_path_buf();
        assert!(EnmapArchive::open_with_workspace(&zip_path, workspace).is_err());
        assert!(!workspace_path.exists());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn layer_paths_preserve_zip_subdirectories() {
        assert_eq!(absolute_zip_path("QUALITY/classes.tif"), "/QUALITY/classes");
        assert_eq!(absolute_zip_path("classes.tif"), "/classes");
    }

    #[test]
    fn quality_layers_nest_under_their_parent_group() {
        let layer = EnmapLayer {
            name: "classes".into(),
            path: "/QUALITY/classes".into(),
            pixels: TiffPixels::test_u8(2, 3, 1, vec![0; 6]),
        };
        let mut children = Vec::new();
        insert_layer_entry(&mut children, &layer);
        assert_eq!(children.len(), 1);
        assert_eq!(children[0].name, "QUALITY");
        assert_eq!(children[0].path, "/QUALITY");
        assert!(matches!(children[0].kind, Kind::Group));
        assert_eq!(children[0].children.len(), 1);
        assert_eq!(children[0].children[0].name, "classes");
        assert_eq!(children[0].children[0].path, "/QUALITY/classes");
    }

    #[test]
    fn geographic_lat_lon_map_info_reads_coordinate_values() {
        let grid = RasterGeoreference::from_envi_map_info(
            "Geographic Lat/Lon, 1, 1, -10.0, 50.0, 0.1, 0.2, WGS-84, units=Degrees",
            None,
        )
        .unwrap();
        let center = grid.pixel_center(0, 0).unwrap();
        assert!((center.0 - 49.9).abs() < 1e-12);
        assert!((center.1 + 9.95).abs() < 1e-12);
        let upper_left = grid.pixel_corner(0, 0, 0).unwrap();
        assert!((upper_left.0 - 50.0).abs() < 1e-12);
        assert!((upper_left.1 + 10.0).abs() < 1e-12);
        let upper_right = grid.pixel_corner(0, 0, 1).unwrap();
        assert!((upper_right.0 - 50.0).abs() < 1e-12);
        assert!((upper_right.1 + 9.9).abs() < 1e-12);
        let lower_right = grid.pixel_corner(0, 0, 2).unwrap();
        assert!((lower_right.0 - 49.8).abs() < 1e-12);
        assert!((lower_right.1 + 9.9).abs() < 1e-12);
        let lower_left = grid.pixel_corner(0, 0, 3).unwrap();
        assert!((lower_left.0 - 49.8).abs() < 1e-12);
        assert!((lower_left.1 + 10.0).abs() < 1e-12);
    }

    #[test]
    fn utm_map_info_with_zone_in_second_field_reads_coordinate_values() {
        let grid = RasterGeoreference::from_envi_map_info(
            "UTM, Zone 32 North, 1, 1, 315705, 5942535, 30, 30, WGS-84, units=Meters",
            None,
        )
        .unwrap();
        let (latitude, longitude) = grid.pixel_center(0, 0).unwrap();
        assert!((50.0..54.0).contains(&latitude), "{latitude}");
        assert!((4.0..8.0).contains(&longitude), "{longitude}");
    }
}
