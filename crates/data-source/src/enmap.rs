use super::envi::{braced_value, datatype_for, read_scalar};
use super::raster::{
    attribute, coordinate_attributes, coordinate_bounds_attributes, coordinate_bounds_dataset_info,
    coordinate_dataset_info, coordinate_entries, derived_group, derived_path, fwhm_attributes,
    fwhm_entry, projected_axis_attributes, projected_axis_entries,
    read_coordinate_bounds_region as read_raster_bounds_region,
    read_coordinate_region as read_raster_coordinate_region, read_vector_region,
    vector_dataset_info, vector_values, wavelength_attributes, wavelength_entry, CoordinateRole,
    ProjectedAxisRole, ProjectedAxisValues, RasterGeoreference,
};
use super::{
    temp::TempWorkspace, AttributeValue, DataError, DatasetInfo, Entry, Kind, Region,
    REGION_VALUE_LIMIT,
};
use std::{
    fs,
    io::{self, Cursor, Read},
    path::Path,
};

pub(crate) struct EnmapCube {
    pub(crate) path: String,
    pub(crate) name: String,
    pub(crate) samples: usize,
    pub(crate) lines: usize,
    pub(crate) bands: usize,
    pub(crate) data_type: u8,
    pub(crate) element_size: usize,
    pub(crate) datatype: &'static str,
    pub(crate) interleave: String,
    pub(crate) byte_order: u8,
    pub(crate) header_offset: usize,
    pub(crate) map_info: Option<String>,
    pub(crate) coordinate_system: Option<String>,
    pub(crate) band_names: Vec<String>,
    georef: Option<RasterGeoreference>,
    bounding_polygon: Option<BoundingPolygon>,
    pub(crate) wavelengths: Vec<f64>,
    pub(crate) fwhm: Vec<f64>,
    pub(crate) wavelength_units: Option<String>,
    pub(crate) data_format: Option<String>,
    pub(crate) data_unit: Option<String>,
    projected_axes: Option<ProjectedAxisValues>,
    pub(crate) mmap: Option<memmap2::Mmap>,
}

enum EnmapVectorKind {
    Wavelength,
    Fwhm,
    Easting,
    Northing,
}

#[derive(Clone, Copy)]
struct BoundingPolygon {
    upper_left: [f64; 2],
    upper_right: [f64; 2],
    lower_left: [f64; 2],
    lower_right: [f64; 2],
}

struct EnmapLayer {
    name: String,
    path: String,
    width: usize,
    height: usize,
    data: Vec<f64>,
    datatype: &'static str,
    element_size: usize,
}

impl EnmapLayer {
    fn dataset_info(&self) -> DatasetInfo {
        let shape = vec![self.height, self.width];
        let elements = self.height as u128 * self.width as u128;
        let byte_size = elements * self.element_size as u128;
        DatasetInfo {
            shape,
            elements,
            byte_size,
            datatype: self.datatype.to_owned(),
            numeric: true,
            storage_layout: "Contiguous".into(),
            chunk_shape: None,
            compression: "None".into(),
            stored_byte_size: None,
        }
    }

    fn read_region(&self, start: &[usize], count: &[usize]) -> Result<Region, DataError> {
        if start.len() != 2 || count.len() != 2 {
            return Err(DataError(
                "EnMAP layer region must have two dimensions".into(),
            ));
        }
        if start[0] >= self.height || count[0] > self.height - start[0] {
            return Err(DataError("EnMAP layer region exceeds bounds".into()));
        }
        if start[1] >= self.width || count[1] > self.width - start[1] {
            return Err(DataError("EnMAP layer region exceeds bounds".into()));
        }
        let mut data = Vec::with_capacity(count[0] * count[1]);
        for line in start[0]..start[0] + count[0] {
            for sample in start[1]..start[1] + count[1] {
                data.push(self.data[line * self.width + sample]);
            }
        }
        Ok(Region {
            data,
            shape: count.to_vec(),
            fill_value: None,
            missing: None,
        })
    }

    fn values(&self, limit: usize) -> Result<Region, DataError> {
        let total = self.height * self.width;
        if total > limit {
            return Err(DataError(format!(
                "dataset has {total} values; limit is {limit}"
            )));
        }
        self.read_region(&[0, 0], &[self.height, self.width])
    }
}

impl EnmapCube {
    pub(crate) fn shape(&self) -> [usize; 3] {
        [self.bands, self.lines, self.samples]
    }

    pub(crate) fn data_path(&self) -> String {
        format!("{}/data", self.path)
    }

    pub(crate) fn dataset_info(&self) -> Result<DatasetInfo, DataError> {
        let shape = self.shape().to_vec();
        let elements = shape
            .iter()
            .try_fold(1_u128, |total, &length| total.checked_mul(length as u128))
            .ok_or_else(|| DataError("EnMAP dataset element count overflow".into()))?;
        let byte_size = elements
            .checked_mul(self.element_size as u128)
            .ok_or_else(|| DataError("EnMAP dataset byte size overflow".into()))?;
        Ok(DatasetInfo {
            shape,
            elements,
            byte_size,
            datatype: self.datatype.to_owned(),
            numeric: true,
            storage_layout: "Contiguous".into(),
            chunk_shape: None,
            compression: "None".into(),
            stored_byte_size: None,
        })
    }

    pub(crate) fn attributes(&self) -> Vec<AttributeValue> {
        let mut attributes = vec![
            attribute("samples", self.samples.to_string()),
            attribute("lines", self.lines.to_string()),
            attribute("bands", self.bands.to_string()),
            attribute("data type", self.data_type.to_string()),
            attribute("interleave", self.interleave.clone()),
            attribute("byte order", self.byte_order.to_string()),
        ];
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
        }
        if let Some(map_info) = &self.map_info {
            attributes.push(attribute("map info", map_info.clone()));
        }
        if let Some(coordinate_system) = &self.coordinate_system {
            attributes.push(attribute(
                "coordinate system string",
                coordinate_system.clone(),
            ));
        }
        if !self.band_names.is_empty() {
            attributes.push(attribute("band names", self.band_names.join(", ")));
        }
        if !self.wavelengths.is_empty() {
            let minimum = self
                .wavelengths
                .iter()
                .copied()
                .fold(f64::INFINITY, f64::min);
            let maximum = self
                .wavelengths
                .iter()
                .copied()
                .fold(f64::NEG_INFINITY, f64::max);
            attributes.push(attribute(
                "wavelength units",
                self.wavelength_units.as_deref().unwrap_or("nm").to_owned(),
            ));
            attributes.push(attribute("wavelength min", minimum.to_string()));
            attributes.push(attribute("wavelength max", maximum.to_string()));
            if !self.fwhm.is_empty() {
                let minimum = self.fwhm.iter().copied().fold(f64::INFINITY, f64::min);
                let maximum = self.fwhm.iter().copied().fold(f64::NEG_INFINITY, f64::max);
                attributes.push(attribute("fwhm min", minimum.to_string()));
                attributes.push(attribute("fwhm max", maximum.to_string()));
            }
        }
        attributes
    }

    pub(crate) fn axis_names(&self) -> Vec<String> {
        vec![
            if self.wavelengths.len() == self.bands {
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
            (self.wavelengths.len() == self.bands).then(|| self.wavelength_path()),
            self.projected_axes.as_ref().map(|_| self.northing_path()),
            self.projected_axes.as_ref().map(|_| self.easting_path()),
        ]
    }

    pub(crate) fn read_region(
        &self,
        start: &[usize],
        count: &[usize],
    ) -> Result<Region, DataError> {
        if start.len() != 3 || count.len() != 3 {
            return Err(DataError("EnMAP region must have three dimensions".into()));
        }
        let shape = self.shape();
        if start
            .iter()
            .zip(count)
            .zip(&shape)
            .any(|((&first, &length), &total)| first >= total || length > total - first)
        {
            return Err(DataError("EnMAP region exceeds dataset bounds".into()));
        }
        let total = count
            .iter()
            .try_fold(1_usize, |value, &length| value.checked_mul(length))
            .ok_or_else(|| DataError("EnMAP region size overflow".into()))?;
        if total > REGION_VALUE_LIMIT {
            return Err(DataError(format!(
                "EnMAP region exceeds {REGION_VALUE_LIMIT} values"
            )));
        }
        let mmap = self
            .mmap
            .as_ref()
            .ok_or_else(|| DataError("EnMAP cube data is not available".into()))?;
        let [band_start, line_start, sample_start] = [start[0], start[1], start[2]];
        let [band_count, line_count, sample_count] = [count[0], count[1], count[2]];
        let mut data = Vec::with_capacity(total);
        for band in band_start..band_start + band_count {
            for line in line_start..line_start + line_count {
                for sample in sample_start..sample_start + sample_count {
                    let index = band * self.lines * self.samples + line * self.samples + sample;
                    let offset = self.header_offset + index * self.element_size;
                    let end = offset + self.element_size;
                    let bytes = mmap
                        .get(offset..end)
                        .ok_or_else(|| DataError("EnMAP cube data is truncated".into()))?;
                    data.push(
                        read_scalar(bytes, self.data_type, self.byte_order).ok_or_else(|| {
                            DataError(format!("Unsupported EnMAP data type {}", self.data_type))
                        })?,
                    );
                }
            }
        }
        Ok(Region {
            data,
            shape: count.to_vec(),
            fill_value: None,
            missing: None,
        })
    }

    pub(crate) fn values(&self, limit: usize) -> Result<Region, DataError> {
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

    pub(crate) fn latitude_path(&self) -> String {
        format!("{}/latitude", self.derived_path())
    }

    pub(crate) fn longitude_path(&self) -> String {
        format!("{}/longitude", self.derived_path())
    }

    pub(crate) fn latitude_bounds_path(&self) -> String {
        format!("{}/latitude_bounds", self.derived_path())
    }

    pub(crate) fn longitude_bounds_path(&self) -> String {
        format!("{}/longitude_bounds", self.derived_path())
    }

    pub(crate) fn wavelength_path(&self) -> String {
        format!("{}/wavelength", self.derived_path())
    }

    pub(crate) fn fwhm_path(&self) -> String {
        format!("{}/fwhm", self.derived_path())
    }

    pub(crate) fn northing_path(&self) -> String {
        format!("{}/northing", self.derived_path())
    }

    pub(crate) fn easting_path(&self) -> String {
        format!("{}/easting", self.derived_path())
    }

    pub(crate) fn derived_path(&self) -> String {
        derived_path(&self.path)
    }

    fn vector(&self, path: &str) -> Option<(&[f64], EnmapVectorKind)> {
        if path == self.wavelength_path() && self.wavelengths.len() == self.bands {
            return Some((&self.wavelengths, EnmapVectorKind::Wavelength));
        }
        if path == self.fwhm_path() && self.fwhm.len() == self.bands {
            return Some((&self.fwhm, EnmapVectorKind::Fwhm));
        }
        let projected = self.projected_axes.as_ref()?;
        if path == self.northing_path() {
            Some((&projected.northing, EnmapVectorKind::Northing))
        } else if path == self.easting_path() {
            Some((&projected.easting, EnmapVectorKind::Easting))
        } else {
            None
        }
    }
}

pub(crate) struct EnmapArchive {
    pub(crate) cubes: Vec<EnmapCube>,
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
    pub(crate) fn open(path: &Path) -> Result<Self, DataError> {
        let workspace = TempWorkspace::new("enmap")?;
        Self::open_with_workspace(path, workspace)
    }

    fn open_with_workspace(path: &Path, workspace: TempWorkspace) -> Result<Self, DataError> {
        let file = fs::File::open(path)
            .map_err(|error| DataError(format!("Could not open EnMAP zip: {error}")))?;
        let mut archive = zip::ZipArchive::new(file)
            .map_err(|error| DataError(format!("Could not read EnMAP zip: {error}")))?;

        let mut hdr_names = Vec::new();
        let mut bsq_names = Vec::new();
        let mut xml_names = Vec::new();
        let mut tif_names = Vec::new();
        for index in 0..archive.len() {
            let entry = archive
                .by_index(index)
                .map_err(|error| DataError(format!("Could not list EnMAP zip entry: {error}")))?;
            let name = entry.name().to_owned();
            if name.to_ascii_lowercase().ends_with(".hdr") {
                hdr_names.push(name);
            } else if name.to_ascii_lowercase().ends_with(".bsq") {
                bsq_names.push(name);
            } else if name.to_ascii_lowercase().ends_with(".xml") {
                xml_names.push(name);
            } else if name.to_ascii_lowercase().ends_with(".tif")
                || name.to_ascii_lowercase().ends_with(".tiff")
            {
                tif_names.push(name);
            }
        }
        if hdr_names.is_empty() {
            return Err(DataError("The zip contains no EnMAP .HDR files".into()));
        }

        let dir = workspace.path().to_path_buf();

        let mut cubes = Vec::new();
        for hdr_name in hdr_names {
            let mut text = String::new();
            {
                let mut entry = archive
                    .by_name(&hdr_name)
                    .map_err(|error| DataError(format!("Could not read {hdr_name}: {error}")))?;
                entry
                    .read_to_string(&mut text)
                    .map_err(|error| DataError(format!("Could not read {hdr_name}: {error}")))?;
            }
            let mut cube = parse_hdr(&hdr_name, &text)?;
            let cube_stem = hdr_name
                .rsplit_once('.')
                .map(|(stem, _)| stem)
                .unwrap_or(&hdr_name)
                .to_ascii_lowercase();
            let bsq_name = bsq_names
                .iter()
                .find(|name| {
                    name.rsplit_once('.')
                        .map(|(stem, _)| stem.eq_ignore_ascii_case(&cube_stem))
                        .unwrap_or(false)
                })
                .cloned();
            if let Some(bsq_name) = bsq_name {
                let cache_path = dir.join(format!("cube-{}.bsq", cubes.len()));
                {
                    let mut entry = archive.by_name(&bsq_name).map_err(|error| {
                        DataError(format!("Could not read {bsq_name}: {error}"))
                    })?;
                    let mut output = fs::File::create(&cache_path).map_err(|error| {
                        DataError(format!("Could not create EnMAP cache: {error}"))
                    })?;
                    io::copy(&mut entry, &mut output).map_err(|error| {
                        DataError(format!("Could not extract {bsq_name}: {error}"))
                    })?;
                    output.sync_all().map_err(|error| {
                        DataError(format!("Could not flush EnMAP cache: {error}"))
                    })?;
                }
                let mapped_file = fs::File::open(&cache_path)
                    .map_err(|error| DataError(format!("Could not open EnMAP cache: {error}")))?;
                let mmap = unsafe {
                    memmap2::MmapOptions::new()
                        .map(&mapped_file)
                        .map_err(|error| DataError(format!("Could not map EnMAP cache: {error}")))?
                };
                cube.mmap = Some(mmap);
            }
            cubes.push(cube);
        }

        let mut wavelengths = Vec::new();
        let mut fwhm = Vec::new();
        let mut bounding_polygon = None;
        let mut product_formats = Vec::new();
        for xml_name in xml_names {
            let mut text = String::new();
            {
                let mut entry = archive
                    .by_name(&xml_name)
                    .map_err(|error| DataError(format!("Could not read {xml_name}: {error}")))?;
                entry
                    .read_to_string(&mut text)
                    .map_err(|error| DataError(format!("Could not read {xml_name}: {error}")))?;
            }
            let parsed = parse_band_ids(&text);
            if parsed.len() > wavelengths.len() {
                wavelengths = parsed.iter().map(|(center, _)| *center).collect();
                fwhm = parsed.iter().map(|(_, width)| *width).collect();
            }
            if bounding_polygon.is_none() {
                bounding_polygon = parse_bounding_polygon(&text);
            }
            let parsed_formats = parse_product_formats(&text);
            if !parsed_formats.is_empty() {
                product_formats = parsed_formats;
            }
        }
        for cube in &mut cubes {
            if cube.wavelengths.len() != cube.bands && wavelengths.len() == cube.bands {
                cube.wavelengths = wavelengths.clone();
                cube.fwhm = fwhm.clone();
                cube.wavelength_units = Some("nm".into());
            }
            if cube.wavelengths.len() != cube.bands {
                cube.wavelengths.clear();
                cube.fwhm.clear();
                cube.wavelength_units = None;
            }
            if cube.georef.is_none() {
                cube.bounding_polygon = bounding_polygon;
            }
            if let Some((_, format)) = product_formats
                .iter()
                .find(|(stem, _)| stem.eq_ignore_ascii_case(&cube.name))
            {
                cube.data_format = Some(format.clone());
                cube.data_unit = parse_data_unit(format);
            }
        }
        if cubes.len() == 1 && cubes[0].data_format.is_none() && product_formats.len() == 1 {
            let format = &product_formats[0].1;
            cubes[0].data_format = Some(format.clone());
            cubes[0].data_unit = parse_data_unit(format);
        }

        let mut layers = Vec::new();
        for tif_name in tif_names {
            let mut bytes = Vec::new();
            {
                let mut entry = archive
                    .by_name(&tif_name)
                    .map_err(|error| DataError(format!("Could not read {tif_name}: {error}")))?;
                entry
                    .read_to_end(&mut bytes)
                    .map_err(|error| DataError(format!("Could not read {tif_name}: {error}")))?;
            }
            let mut decoder = tiff::decoder::Decoder::new(Cursor::new(bytes))
                .map_err(|error| DataError(format!("Could not open {tif_name}: {error}")))?;
            let Ok((width, height)) = decoder.dimensions() else {
                continue;
            };
            let Ok(decoded) = decoder.read_image() else {
                continue;
            };
            let Ok((data, datatype, element_size)) = decode_tiff_values(decoded) else {
                continue;
            };
            let layer_name = Path::new(&tif_name)
                .file_stem()
                .and_then(|stem| stem.to_str())
                .unwrap_or("quality")
                .to_owned();
            layers.push(EnmapLayer {
                name: layer_name.clone(),
                path: absolute_zip_path(&tif_name),
                width: width as usize,
                height: height as usize,
                data,
                datatype,
                element_size,
            });
        }

        Ok(Self {
            cubes,
            layers,
            _workspace: workspace,
        })
    }

    pub(crate) fn tree_children(&self) -> Vec<Entry> {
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
            if let Some(entry) = wavelength_entry(&derived, cube.bands, &cube.wavelengths) {
                derived_children.push(entry);
            }
            if let Some(entry) = fwhm_entry(&derived, cube.bands, &cube.fwhm) {
                derived_children.push(entry);
            }
            if cube.georef.is_some() || cube.bounding_polygon.is_some() {
                derived_children.extend(coordinate_entries(&derived, cube.lines, cube.samples));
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
        for layer in &self.layers {
            insert_layer_entry(&mut children, layer);
        }
        children
    }

    pub(crate) fn dataset_info(&self, path: &str) -> Result<DatasetInfo, DataError> {
        if let Some((_, values, _)) = self.cube_vector(path) {
            return Ok(vector_dataset_info(values.len()));
        }
        if let Some((cube, _)) = self.coordinate_bounds(path) {
            return Ok(coordinate_bounds_dataset_info(cube.lines, cube.samples));
        }
        if let Some((cube, _)) = self.coordinate(path) {
            return Ok(coordinate_dataset_info(cube.lines, cube.samples));
        }
        if let Some(layer) = self.layer(path) {
            return Ok(layer.dataset_info());
        }
        self.cube(path)?.dataset_info()
    }

    pub(crate) fn attributes(&self, path: &str) -> Result<Vec<AttributeValue>, DataError> {
        if let Some((cube, _, kind)) = self.cube_vector(path) {
            return Ok(match kind {
                EnmapVectorKind::Wavelength => {
                    wavelength_attributes(cube.wavelength_units.as_deref())
                }
                EnmapVectorKind::Fwhm => fwhm_attributes(cube.wavelength_units.as_deref()),
                EnmapVectorKind::Easting => projected_axis_attributes(ProjectedAxisRole::Easting),
                EnmapVectorKind::Northing => projected_axis_attributes(ProjectedAxisRole::Northing),
            });
        }
        if let Some((_, role)) = self.coordinate_bounds(path) {
            return Ok(coordinate_bounds_attributes(role));
        }
        if let Some((cube, role)) = self.coordinate(path) {
            let bounds = match role {
                CoordinateRole::Latitude => cube.latitude_bounds_path(),
                CoordinateRole::Longitude => cube.longitude_bounds_path(),
            };
            return Ok(coordinate_attributes(&bounds, role));
        }
        if let Some(layer) = self.layer(path) {
            return Ok(vec![
                attribute("name", layer.name.clone()),
                attribute("width", layer.width.to_string()),
                attribute("height", layer.height.to_string()),
            ]);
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
        if let Some((_, _, kind)) = self.cube_vector(path) {
            return Ok(vec![match kind {
                EnmapVectorKind::Wavelength | EnmapVectorKind::Fwhm => "band",
                EnmapVectorKind::Easting => "sample",
                EnmapVectorKind::Northing => "line",
            }
            .into()]);
        }
        if self.coordinate_bounds(path).is_some() {
            return Ok(vec!["line".into(), "sample".into(), "corner".into()]);
        }
        if self.coordinate(path).is_some() || self.layer(path).is_some() {
            return Ok(vec!["line".into(), "sample".into()]);
        }
        Ok(self.cube(path)?.axis_names())
    }

    pub(crate) fn read_region(
        &self,
        path: &str,
        start: &[usize],
        count: &[usize],
    ) -> Result<Region, DataError> {
        if let Some((_, values, _)) = self.cube_vector(path) {
            return read_vector_region(values, start, count);
        }
        if let Some((cube, role)) = self.coordinate_bounds(path) {
            return read_coordinate_bounds_region(cube, role, start, count);
        }
        if let Some((cube, role)) = self.coordinate(path) {
            return read_coordinate_region(cube, role, start, count);
        }
        if let Some(layer) = self.layer(path) {
            return layer.read_region(start, count);
        }
        self.cube(path)?.read_region(start, count)
    }

    pub(crate) fn values(&self, path: &str, limit: usize) -> Result<Region, DataError> {
        if let Some((_, values, _)) = self.cube_vector(path) {
            return vector_values(values, limit);
        }
        if let Some((cube, role)) = self.coordinate_bounds(path) {
            let total = cube.lines * cube.samples * 4;
            if total > limit {
                return Err(DataError(format!(
                    "dataset has {total} values; limit is {limit}"
                )));
            }
            return read_coordinate_bounds_region(
                cube,
                role,
                &[0, 0, 0],
                &[cube.lines, cube.samples, 4],
            );
        }
        if let Some((cube, role)) = self.coordinate(path) {
            let total = cube.lines * cube.samples;
            if total > limit {
                return Err(DataError(format!(
                    "dataset has {total} values; limit is {limit}"
                )));
            }
            return read_coordinate_region(cube, role, &[0, 0], &[cube.lines, cube.samples]);
        }
        if let Some(layer) = self.layer(path) {
            return layer.values(limit);
        }
        self.cube(path)?.values(limit)
    }

    fn cube(&self, path: &str) -> Result<&EnmapCube, DataError> {
        self.cubes
            .iter()
            .find(|cube| cube.data_path() == path)
            .ok_or_else(|| DataError(format!("Unknown EnMAP dataset path: {path}")))
    }

    fn cube_vector(&self, path: &str) -> Option<(&EnmapCube, &[f64], EnmapVectorKind)> {
        self.cubes
            .iter()
            .find_map(|cube| cube.vector(path).map(|(values, kind)| (cube, values, kind)))
    }

    pub(crate) fn axis_coordinates(&self, path: &str) -> Vec<Option<String>> {
        if self.coordinate_bounds(path).is_some() {
            return vec![None, None, None];
        }
        if self.coordinate(path).is_some() {
            return vec![None, None];
        }
        if self.cube_vector(path).is_some() {
            return vec![None];
        }
        self.cubes
            .iter()
            .find(|cube| cube.data_path() == path)
            .map_or_else(Vec::new, EnmapCube::axis_coordinates)
    }

    fn layer(&self, path: &str) -> Option<&EnmapLayer> {
        self.layers.iter().find(|layer| layer.path == path)
    }

    fn coordinate(&self, path: &str) -> Option<(&EnmapCube, CoordinateRole)> {
        self.cubes.iter().find_map(|cube| {
            if cube.georef.is_none() && cube.bounding_polygon.is_none() {
                return None;
            }
            if path == cube.latitude_path() {
                Some((cube, CoordinateRole::Latitude))
            } else if path == cube.longitude_path() {
                Some((cube, CoordinateRole::Longitude))
            } else {
                None
            }
        })
    }

    fn coordinate_bounds(&self, path: &str) -> Option<(&EnmapCube, CoordinateRole)> {
        self.cubes.iter().find_map(|cube| {
            if cube.georef.is_none() && cube.bounding_polygon.is_none() {
                return None;
            }
            if path == cube.latitude_bounds_path() {
                Some((cube, CoordinateRole::Latitude))
            } else if path == cube.longitude_bounds_path() {
                Some((cube, CoordinateRole::Longitude))
            } else {
                None
            }
        })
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
            shape: vec![layer.height, layer.width],
            numeric: true,
        },
        is_dimension_scale: false,
        children: Vec::new(),
    });
}

fn read_coordinate_region(
    cube: &EnmapCube,
    role: CoordinateRole,
    start: &[usize],
    count: &[usize],
) -> Result<Region, DataError> {
    if let Some(georef) = &cube.georef {
        return read_raster_coordinate_region(georef, cube.lines, cube.samples, role, start, count);
    }
    if start.len() != 2 || count.len() != 2 {
        return Err(DataError(
            "EnMAP coordinate region must have two dimensions".into(),
        ));
    }
    if start[0] >= cube.lines || count[0] > cube.lines - start[0] {
        return Err(DataError("EnMAP coordinate region exceeds bounds".into()));
    }
    if start[1] >= cube.samples || count[1] > cube.samples - start[1] {
        return Err(DataError("EnMAP coordinate region exceeds bounds".into()));
    }
    let mut data = Vec::with_capacity(count[0] * count[1]);
    for line in start[0]..start[0] + count[0] {
        for sample in start[1]..start[1] + count[1] {
            let (latitude, longitude) = if let Some(polygon) = cube.bounding_polygon {
                polygon.pixel_center(cube.lines, cube.samples, line, sample)
            } else {
                return Err(DataError(
                    "EnMAP geolocation is not available for this cube".into(),
                ));
            };
            data.push(match role {
                CoordinateRole::Latitude => latitude,
                CoordinateRole::Longitude => longitude,
            });
        }
    }
    Ok(Region {
        data,
        shape: count.to_vec(),
        fill_value: None,
        missing: None,
    })
}

fn read_coordinate_bounds_region(
    cube: &EnmapCube,
    role: CoordinateRole,
    start: &[usize],
    count: &[usize],
) -> Result<Region, DataError> {
    if let Some(georef) = &cube.georef {
        return read_raster_bounds_region(georef, cube.lines, cube.samples, role, start, count);
    }
    if start.len() != 3 || count.len() != 3 {
        return Err(DataError(
            "EnMAP coordinate bounds region must have three dimensions".into(),
        ));
    }
    if start[0] >= cube.lines || count[0] > cube.lines - start[0] {
        return Err(DataError("EnMAP bounds region exceeds line bounds".into()));
    }
    if start[1] >= cube.samples || count[1] > cube.samples - start[1] {
        return Err(DataError(
            "EnMAP bounds region exceeds sample bounds".into(),
        ));
    }
    if start[2] >= 4 || count[2] > 4 - start[2] {
        return Err(DataError(
            "EnMAP bounds region exceeds corner bounds".into(),
        ));
    }
    let mut data = Vec::with_capacity(count[0] * count[1] * count[2]);
    for line in start[0]..start[0] + count[0] {
        for sample in start[1]..start[1] + count[1] {
            for corner in start[2]..start[2] + count[2] {
                let (latitude, longitude) = if let Some(polygon) = cube.bounding_polygon {
                    polygon.pixel_corner(cube.lines, cube.samples, line, sample, corner)
                } else {
                    return Err(DataError(
                        "EnMAP geolocation is not available for this cube".into(),
                    ));
                };
                data.push(match role {
                    CoordinateRole::Latitude => latitude,
                    CoordinateRole::Longitude => longitude,
                });
            }
        }
    }
    Ok(Region {
        data,
        shape: count.to_vec(),
        fill_value: None,
        missing: None,
    })
}

fn decode_tiff_values(
    decoded: tiff::decoder::DecodingResult,
) -> Result<(Vec<f64>, &'static str, usize), DataError> {
    match decoded {
        tiff::decoder::DecodingResult::U8(values) => {
            Ok((values.into_iter().map(f64::from).collect(), "uint8", 1))
        }
        tiff::decoder::DecodingResult::U16(values) => {
            Ok((values.into_iter().map(f64::from).collect(), "uint16", 2))
        }
        tiff::decoder::DecodingResult::U32(values) => Ok((
            values.into_iter().map(|value| value as f64).collect(),
            "uint32",
            4,
        )),
        tiff::decoder::DecodingResult::I8(values) => {
            Ok((values.into_iter().map(f64::from).collect(), "int8", 1))
        }
        tiff::decoder::DecodingResult::I16(values) => {
            Ok((values.into_iter().map(f64::from).collect(), "int16", 2))
        }
        tiff::decoder::DecodingResult::I32(values) => Ok((
            values.into_iter().map(|value| value as f64).collect(),
            "int32",
            4,
        )),
        tiff::decoder::DecodingResult::F32(values) => {
            Ok((values.into_iter().map(f64::from).collect(), "float32", 4))
        }
        tiff::decoder::DecodingResult::F64(values) => Ok((values, "float64", 8)),
        other => Err(DataError(format!(
            "Unsupported EnMAP quality TIFF sample type: {other:?}"
        ))),
    }
}

fn parse_band_ids(text: &str) -> Vec<(f64, f64)> {
    let mut result = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find("<bandID") {
        let Some(end) = rest[start..].find("</bandID>") else {
            break;
        };
        let block = &rest[start..start + end + 9];
        let center =
            xml_tag(block, "wavelengthCenterOfBand").and_then(|value| value.parse::<f64>().ok());
        let width = xml_tag(block, "FWHMOfBand").and_then(|value| value.parse::<f64>().ok());
        if let (Some(center), Some(width)) = (center, width) {
            result.push((center, width));
        }
        rest = &rest[start + end + 9..];
    }
    result
}

fn xml_tag<'a>(block: &'a str, tag: &str) -> Option<&'a str> {
    let open = format!("<{tag}");
    let close = format!("</{tag}>");
    let start = block.find(&open)?;
    let start = block[start..].find('>')? + start + 1;
    let end = block[start..].find(&close)? + start;
    Some(&block[start..end])
}

fn parse_bounding_polygon(text: &str) -> Option<BoundingPolygon> {
    let start = text.find("<boundingPolygon>")?;
    let end = text[start..].find("</boundingPolygon>")? + start;
    let block = &text[start..end];
    let mut upper_left = None;
    let mut upper_right = None;
    let mut lower_left = None;
    let mut lower_right = None;
    let mut rest = block;
    while let Some(point_start) = rest.find("<point>") {
        let point_end = rest[point_start..].find("</point>")? + point_start + 8;
        let point = &rest[point_start..point_end];
        let frame = xml_tag(point, "frame")?;
        let latitude = xml_tag(point, "latitude")?.parse::<f64>().ok()?;
        let longitude = xml_tag(point, "longitude")?.parse::<f64>().ok()?;
        match frame {
            "upper_left" if upper_left.is_none() => upper_left = Some([latitude, longitude]),
            "upper_right" if upper_right.is_none() => upper_right = Some([latitude, longitude]),
            "lower_left" if lower_left.is_none() => lower_left = Some([latitude, longitude]),
            "lower_right" if lower_right.is_none() => lower_right = Some([latitude, longitude]),
            _ => {}
        }
        rest = &rest[point_end..];
    }
    Some(BoundingPolygon {
        upper_left: upper_left?,
        upper_right: upper_right?,
        lower_left: lower_left?,
        lower_right: lower_right?,
    })
}

impl BoundingPolygon {
    fn pixel_center(self, lines: usize, samples: usize, line: usize, sample: usize) -> (f64, f64) {
        let x = (sample as f64 + 0.5) / samples as f64;
        let y = (line as f64 + 0.5) / lines as f64;
        interpolate_polygon(self, x, y)
    }

    fn pixel_corner(
        self,
        lines: usize,
        samples: usize,
        line: usize,
        sample: usize,
        corner: usize,
    ) -> (f64, f64) {
        let x = (sample as f64 + usize::from(corner == 1 || corner == 2) as f64) / samples as f64;
        let y = (line as f64 + usize::from(corner == 2 || corner == 3) as f64) / lines as f64;
        interpolate_polygon(self, x, y)
    }
}

fn interpolate_polygon(polygon: BoundingPolygon, x: f64, y: f64) -> (f64, f64) {
    let latitude_top = lerp(polygon.upper_left[0], polygon.upper_right[0], x);
    let latitude_bottom = lerp(polygon.lower_left[0], polygon.lower_right[0], x);
    let latitude = lerp(latitude_top, latitude_bottom, y);
    let longitude_top = lerp_longitude(polygon.upper_left[1], polygon.upper_right[1], x);
    let longitude_bottom = lerp_longitude(polygon.lower_left[1], polygon.lower_right[1], x);
    let longitude = lerp_longitude(longitude_top, longitude_bottom, y);
    (latitude, longitude)
}

fn lerp(start: f64, end: f64, amount: f64) -> f64 {
    start + (end - start) * amount
}

fn lerp_longitude(start: f64, end: f64, amount: f64) -> f64 {
    let delta = (end - start + 180.0).rem_euclid(360.0) - 180.0;
    (start + delta * amount + 180.0).rem_euclid(360.0) - 180.0
}

fn parse_hdr(name: &str, text: &str) -> Result<EnmapCube, DataError> {
    let cube_name = Path::new(name)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("SPECTRAL_IMAGE")
        .to_owned();
    let path = format!("/{cube_name}");
    let mut samples = 0_usize;
    let mut lines = 0_usize;
    let mut bands = 0_usize;
    let mut data_type = 0_u8;
    let mut byte_order = 0_u8;
    let mut header_offset = 0_usize;
    let mut interleave = String::new();
    let mut wavelength_units = None;
    for line in text.lines() {
        let line = line.trim();
        if let Some((key, value)) = line.split_once('=') {
            let key = key.trim().to_ascii_lowercase();
            let value = value.trim().trim_matches('"').to_owned();
            match key.as_str() {
                "samples" => samples = parse_usize(&value, key.as_str())?,
                "lines" => lines = parse_usize(&value, key.as_str())?,
                "bands" => bands = parse_usize(&value, key.as_str())?,
                "data type" => data_type = parse_u8(&value, key.as_str())?,
                "byte order" => byte_order = parse_u8(&value, key.as_str())?,
                "header offset" => header_offset = parse_usize(&value, key.as_str())?,
                "interleave" => interleave = value.to_ascii_lowercase(),
                "wavelength units" => wavelength_units = Some(value.to_ascii_lowercase()),
                _ => {}
            }
        }
    }
    if samples == 0 || lines == 0 || bands == 0 {
        return Err(DataError(format!("Invalid EnMAP .HDR file: {name}")));
    }
    let (datatype, element_size) = datatype_for(data_type)
        .ok_or_else(|| DataError(format!("Unsupported EnMAP data type {data_type}")))?;
    let map_info = braced_value(text, "map info");
    let coordinate_system = braced_value(text, "coordinate system string");
    let band_names = braced_value(text, "band names")
        .map(|value| {
            value
                .split(',')
                .map(|part| part.trim().trim_matches('"').to_owned())
                .collect()
        })
        .unwrap_or_default();
    let georef = map_info.as_deref().and_then(|map_info| {
        RasterGeoreference::from_envi_map_info(map_info, coordinate_system.as_deref())
    });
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
    let wavelength_units = (!wavelengths.is_empty())
        .then(|| normalize_wavelength_units(wavelength_units.as_deref().unwrap_or("nm")));
    let projected_axes = georef
        .as_ref()
        .and_then(|georef| georef.projected_axes(lines, samples));
    Ok(EnmapCube {
        path,
        name: cube_name,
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
        georef,
        bounding_polygon: None,
        wavelengths,
        fwhm,
        wavelength_units,
        data_format: None,
        data_unit: None,
        projected_axes,
        mmap: None,
    })
}

fn parse_number_list(value: &str) -> Vec<f64> {
    value
        .split(|character: char| character == ',' || character.is_whitespace())
        .filter_map(|part| part.trim().parse::<f64>().ok())
        .collect()
}

fn normalize_wavelength_units(value: &str) -> String {
    match value.trim().to_ascii_lowercase().as_str() {
        "micrometers" | "micrometer" | "um" | "µm" => "um".into(),
        "nanometers" | "nanometer" | "nm" => "nm".into(),
        other => other.to_owned(),
    }
}

fn parse_product_formats(text: &str) -> Vec<(String, String)> {
    let Some(image_start) = text.find("<image>") else {
        return Vec::new();
    };
    let image_end = text[image_start..]
        .find("</image>")
        .map_or(text.len(), |offset| image_start + offset);
    let block = &text[image_start..image_end];
    let mut formats = Vec::new();
    let mut rest = block;
    while let Some(name_start) = rest.find("<name>") {
        let after_open = &rest[name_start + "<name>".len()..];
        let Some(name_end) = after_open.find("</name>") else {
            break;
        };
        let raw_name = after_open[..name_end].trim();
        let after_name = &after_open[name_end + "</name>".len()..];
        let scope_end = after_name.find("<name>").unwrap_or(after_name.len());
        if let Some(format) = xml_tag(&after_name[..scope_end], "format") {
            let stem = raw_name.rsplit_once('.').map_or(raw_name, |(stem, _)| stem);
            formats.push((stem.to_ascii_lowercase(), format.trim().to_owned()));
        }
        rest = after_name;
    }
    formats
}

fn parse_data_unit(format: &str) -> Option<String> {
    let lower = format.to_ascii_lowercase();
    let unit_index = lower.find("unit:")?;
    let after = format[unit_index + "unit:".len()..].trim();
    let lower_after = after.to_ascii_lowercase();
    if let Some(index) = lower_after.rfind(" in ") {
        let unit = after[index + 4..].trim();
        return (!unit.is_empty()).then(|| unit.to_owned());
    }
    (!after.is_empty() && !after.chars().any(char::is_whitespace)).then(|| after.to_owned())
}

fn parse_usize(value: &str, key: &str) -> Result<usize, DataError> {
    value
        .parse()
        .map_err(|_| DataError(format!("Invalid EnMAP {key} value")))
}

fn parse_u8(value: &str, key: &str) -> Result<u8, DataError> {
    value
        .parse()
        .map_err(|_| DataError(format!("Invalid EnMAP {key} value")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::Write as _,
        path::PathBuf,
        sync::atomic::{AtomicU64, Ordering},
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
            .read_region(&cube.latitude_path(), &[0, 0], &[1, 1])
            .unwrap()
            .data[0];
        let longitude = archive
            .read_region(&cube.longitude_path(), &[0, 0], &[1, 1])
            .unwrap()
            .data[0];
        assert!((50.0..54.0).contains(&latitude), "{latitude}");
        assert!((4.0..8.0).contains(&longitude), "{longitude}");
        let latitude_bounds = archive
            .read_region(&cube.latitude_bounds_path(), &[0, 0, 0], &[1, 1, 4])
            .unwrap()
            .data;
        let longitude_bounds = archive
            .read_region(&cube.longitude_bounds_path(), &[0, 0, 0], &[1, 1, 4])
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
            width: 2,
            height: 3,
            data: vec![0.0; 6],
            datatype: "uint8",
            element_size: 1,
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
