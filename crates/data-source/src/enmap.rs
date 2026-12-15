use super::{AttributeValue, DataError, DatasetInfo, Entry, Kind, Region};
use std::{
    fs,
    io::{self, Cursor, Read},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy)]
enum CoordinateRole {
    Latitude,
    Longitude,
}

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
    utm: Option<UtmGrid>,
    bounding_polygon: Option<BoundingPolygon>,
    pub(crate) wavelengths: Vec<f64>,
    pub(crate) fwhm: Vec<f64>,
    pub(crate) mmap: Option<memmap2::Mmap>,
}

#[derive(Clone, Copy)]
struct UtmGrid {
    projection: Projection,
    easting: f64,
    northing: f64,
    x_size: f64,
    y_size: f64,
}

#[derive(Clone, Copy)]
enum Projection {
    Utm { zone: u8, north: bool },
    Geographic,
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
            attribute(
                "coordinates",
                format!("{} {}", self.latitude_path(), self.longitude_path()),
            ),
        ];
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
            attributes.push(attribute("wavelength units", "nm".into()));
            attributes.push(attribute("wavelength min", minimum.to_string()));
            attributes.push(attribute("wavelength max", maximum.to_string()));
        }
        attributes
    }

    pub(crate) fn axis_names(&self) -> Vec<String> {
        vec!["band".into(), "line".into(), "sample".into()]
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
        if total > 1_000_000 {
            return Err(DataError("EnMAP region exceeds 1,000,000 values".into()));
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
        format!("{}/latitude", self.path)
    }

    pub(crate) fn longitude_path(&self) -> String {
        format!("{}/longitude", self.path)
    }

    pub(crate) fn latitude_bounds_path(&self) -> String {
        format!("{}/latitude_bounds", self.path)
    }

    pub(crate) fn longitude_bounds_path(&self) -> String {
        format!("{}/longitude_bounds", self.path)
    }
}

pub(crate) struct EnmapArchive {
    pub(crate) cubes: Vec<EnmapCube>,
    layers: Vec<EnmapLayer>,
    cache_dir: PathBuf,
}

impl Drop for EnmapArchive {
    fn drop(&mut self) {
        drop(std::mem::take(&mut self.cubes));
        drop(std::mem::take(&mut self.layers));
        let _ = fs::remove_dir_all(&self.cache_dir);
    }
}

impl EnmapArchive {
    pub(crate) fn open(path: &Path) -> Result<Self, DataError> {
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

        let dir = std::env::temp_dir().join(format!(
            "h5jive-enmap-{}-{}",
            std::process::id(),
            TEMP_COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir)
            .map_err(|error| DataError(format!("Could not create EnMAP cache: {error}")))?;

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
        }
        for cube in &mut cubes {
            if wavelengths.len() == cube.bands {
                cube.wavelengths = wavelengths.clone();
                cube.fwhm = fwhm.clone();
            }
            if cube.utm.is_none() {
                cube.bounding_polygon = bounding_polygon;
            }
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
            cache_dir: dir,
        })
    }

    pub(crate) fn tree_children(&self) -> Vec<Entry> {
        let mut children = Vec::new();
        for cube in &self.cubes {
            let cube_children = vec![
                Entry {
                    name: "data".into(),
                    path: cube.data_path(),
                    kind: Kind::Dataset {
                        shape: cube.shape().to_vec(),
                        numeric: true,
                    },
                    is_dimension_scale: false,
                    children: Vec::new(),
                },
                Entry {
                    name: "latitude".into(),
                    path: cube.latitude_path(),
                    kind: Kind::Dataset {
                        shape: vec![cube.lines, cube.samples],
                        numeric: true,
                    },
                    is_dimension_scale: false,
                    children: Vec::new(),
                },
                Entry {
                    name: "longitude".into(),
                    path: cube.longitude_path(),
                    kind: Kind::Dataset {
                        shape: vec![cube.lines, cube.samples],
                        numeric: true,
                    },
                    is_dimension_scale: false,
                    children: Vec::new(),
                },
                Entry {
                    name: "latitude_bounds".into(),
                    path: cube.latitude_bounds_path(),
                    kind: Kind::Dataset {
                        shape: vec![cube.lines, cube.samples, 4],
                        numeric: true,
                    },
                    is_dimension_scale: false,
                    children: Vec::new(),
                },
                Entry {
                    name: "longitude_bounds".into(),
                    path: cube.longitude_bounds_path(),
                    kind: Kind::Dataset {
                        shape: vec![cube.lines, cube.samples, 4],
                        numeric: true,
                    },
                    is_dimension_scale: false,
                    children: Vec::new(),
                },
            ];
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
        if let Some((cube, _)) = self.coordinate_bounds(path) {
            let shape = vec![cube.lines, cube.samples, 4];
            let elements = cube.lines as u128 * cube.samples as u128 * 4;
            return Ok(DatasetInfo {
                shape,
                elements,
                byte_size: elements * 8,
                datatype: "float64".into(),
                numeric: true,
                storage_layout: "Contiguous".into(),
                chunk_shape: None,
                compression: "None".into(),
                stored_byte_size: None,
            });
        }
        if let Some((cube, _)) = self.coordinate(path) {
            let shape = vec![cube.lines, cube.samples];
            let elements = cube.lines as u128 * cube.samples as u128;
            return Ok(DatasetInfo {
                shape,
                elements,
                byte_size: elements * 8,
                datatype: "float64".into(),
                numeric: true,
                storage_layout: "Contiguous".into(),
                chunk_shape: None,
                compression: "None".into(),
                stored_byte_size: None,
            });
        }
        if let Some(layer) = self.layer(path) {
            return Ok(layer.dataset_info());
        }
        self.cube(path)?.dataset_info()
    }

    pub(crate) fn attributes(&self, path: &str) -> Result<Vec<AttributeValue>, DataError> {
        if let Some((_, role)) = self.coordinate_bounds(path) {
            return Ok(coordinate_bounds_attributes(role));
        }
        if let Some((cube, role)) = self.coordinate(path) {
            return Ok(coordinate_attributes(cube, role));
        }
        if let Some(layer) = self.layer(path) {
            return Ok(vec![
                attribute("name", layer.name.clone()),
                attribute("width", layer.width.to_string()),
                attribute("height", layer.height.to_string()),
            ]);
        }
        Ok(self.cube(path)?.attributes())
    }

    pub(crate) fn axis_names(&self, path: &str) -> Result<Vec<String>, DataError> {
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

    fn layer(&self, path: &str) -> Option<&EnmapLayer> {
        self.layers.iter().find(|layer| layer.path == path)
    }

    fn coordinate(&self, path: &str) -> Option<(&EnmapCube, CoordinateRole)> {
        self.cubes.iter().find_map(|cube| {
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

fn attribute(name: &str, value: String) -> AttributeValue {
    AttributeValue {
        name: name.to_owned(),
        value,
        float_values: None,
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

fn coordinate_attributes(cube: &EnmapCube, role: CoordinateRole) -> Vec<AttributeValue> {
    match role {
        CoordinateRole::Latitude => vec![
            attribute("standard_name", "latitude".into()),
            attribute("units", "degrees_north".into()),
            attribute("bounds", cube.latitude_bounds_path()),
        ],
        CoordinateRole::Longitude => vec![
            attribute("standard_name", "longitude".into()),
            attribute("units", "degrees_east".into()),
            attribute("bounds", cube.longitude_bounds_path()),
        ],
    }
}

fn coordinate_bounds_attributes(role: CoordinateRole) -> Vec<AttributeValue> {
    match role {
        CoordinateRole::Latitude => vec![
            attribute("standard_name", "latitude_bounds".into()),
            attribute("units", "degrees_north".into()),
        ],
        CoordinateRole::Longitude => vec![
            attribute("standard_name", "longitude_bounds".into()),
            attribute("units", "degrees_east".into()),
        ],
    }
}

fn read_coordinate_region(
    cube: &EnmapCube,
    role: CoordinateRole,
    start: &[usize],
    count: &[usize],
) -> Result<Region, DataError> {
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
            let (latitude, longitude) = if let Some(utm) = cube.utm {
                utm.pixel_center(line, sample)
            } else if let Some(polygon) = cube.bounding_polygon {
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
                let (latitude, longitude) = if let Some(utm) = cube.utm {
                    utm.pixel_corner(line, sample, corner)
                } else if let Some(polygon) = cube.bounding_polygon {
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

impl UtmGrid {
    fn parse(map_info: &str) -> Option<Self> {
        let parts: Vec<String> = map_info
            .split(',')
            .map(|part| part.trim().to_owned())
            .collect();
        match parts.first().map(String::as_str) {
            Some("UTM") => {
                let old_style = parts
                    .get(1)
                    .is_some_and(|part| part.parse::<f64>().is_err());
                if old_style {
                    let (zone, north) = parse_utm_zone_north(parts.get(1)?)?;
                    return Some(Self {
                        projection: Projection::Utm { zone, north },
                        easting: parts.get(4)?.parse::<f64>().ok()?,
                        northing: parts.get(5)?.parse::<f64>().ok()?,
                        x_size: parts.get(6)?.parse::<f64>().ok()?,
                        y_size: parts.get(7)?.parse::<f64>().ok()?,
                    });
                }
                if parts.len() < 9 {
                    return None;
                }
                let zone = parts.get(7)?.parse::<u8>().ok()?;
                let north = parts.get(8)?.eq_ignore_ascii_case("North");
                Some(Self {
                    projection: Projection::Utm { zone, north },
                    easting: parts.get(3)?.parse::<f64>().ok()?,
                    northing: parts.get(4)?.parse::<f64>().ok()?,
                    x_size: parts.get(5)?.parse::<f64>().ok()?,
                    y_size: parts.get(6)?.parse::<f64>().ok()?,
                })
            }
            Some("Geographic Lat/Lon") => {
                if parts.len() < 7 {
                    return None;
                }
                Some(Self {
                    projection: Projection::Geographic,
                    easting: parts.get(3)?.parse::<f64>().ok()?,
                    northing: parts.get(4)?.parse::<f64>().ok()?,
                    x_size: parts.get(5)?.parse::<f64>().ok()?,
                    y_size: parts.get(6)?.parse::<f64>().ok()?,
                })
            }
            _ => None,
        }
    }

    fn pixel_center(self, line: usize, sample: usize) -> (f64, f64) {
        let easting = self.easting + (sample as f64 + 0.5) * self.x_size;
        let northing = self.northing - (line as f64 + 0.5) * self.y_size;
        match self.projection {
            Projection::Utm { zone, north } => utm_to_lat_lon(easting, northing, zone, north),
            Projection::Geographic => (northing, easting),
        }
    }

    fn pixel_corner(self, line: usize, sample: usize, corner: usize) -> (f64, f64) {
        let x = sample as f64 + usize::from(corner == 1 || corner == 2) as f64;
        let y = line as f64 + usize::from(corner == 2 || corner == 3) as f64;
        let easting = self.easting + x * self.x_size;
        let northing = self.northing - y * self.y_size;
        match self.projection {
            Projection::Utm { zone, north } => utm_to_lat_lon(easting, northing, zone, north),
            Projection::Geographic => (northing, easting),
        }
    }
}

fn parse_utm_zone_north(value: &str) -> Option<(u8, bool)> {
    let zone = value
        .split_whitespace()
        .find_map(|part| part.parse::<u8>().ok())?;
    let upper = value.to_ascii_uppercase();
    let south = upper.contains("SOUTH") || upper.ends_with('S');
    let north = upper.contains("NORTH") || upper.ends_with('N') || !south;
    Some((zone, north))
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

fn utm_to_lat_lon(easting: f64, northing: f64, zone: u8, north: bool) -> (f64, f64) {
    const SEMI_MAJOR: f64 = 6_378_137.0;
    const FLATTENING: f64 = 1.0 / 298.257_223_563;
    const SCALE: f64 = 0.9996;
    let semi_minor = SEMI_MAJOR * (1.0 - FLATTENING);
    let eccentricity_sq = 1.0 - (semi_minor * semi_minor) / (SEMI_MAJOR * SEMI_MAJOR);
    let ep2 = eccentricity_sq / (1.0 - eccentricity_sq);
    let x = easting - 500_000.0;
    let y = if north {
        northing
    } else {
        northing - 10_000_000.0
    };
    let meridian = ((zone as f64) * 6.0 - 183.0).to_radians();
    let m = y / SCALE;
    let mu = m
        / (SEMI_MAJOR
            * (1.0
                - eccentricity_sq / 4.0
                - 3.0 * eccentricity_sq.powi(2) / 64.0
                - 5.0 * eccentricity_sq.powi(3) / 256.0));
    let e1 = (1.0 - (1.0 - eccentricity_sq).sqrt()) / (1.0 + (1.0 - eccentricity_sq).sqrt());
    let sin_2mu = (2.0 * mu).sin();
    let sin_4mu = (4.0 * mu).sin();
    let sin_6mu = (6.0 * mu).sin();
    let sin_8mu = (8.0 * mu).sin();
    let phi1 = mu
        + (3.0 * e1 / 2.0 - 27.0 * e1.powi(3) / 32.0) * sin_2mu
        + (21.0 * e1.powi(2) / 16.0 - 55.0 * e1.powi(4) / 32.0) * sin_4mu
        + (151.0 * e1.powi(3) / 96.0) * sin_6mu
        + (1097.0 * e1.powi(4) / 512.0) * sin_8mu;
    let sin_phi = phi1.sin();
    let cos_phi = phi1.cos();
    let tan_phi = phi1.tan();
    let n1 = SEMI_MAJOR / (1.0 - eccentricity_sq * sin_phi * sin_phi).sqrt();
    let t1 = tan_phi * tan_phi;
    let c1 = ep2 * cos_phi * cos_phi;
    let r1 = SEMI_MAJOR * (1.0 - eccentricity_sq)
        / (1.0 - eccentricity_sq * sin_phi * sin_phi).powf(1.5);
    let d = x / (n1 * SCALE);
    let latitude = phi1
        - (n1 * tan_phi / r1)
            * (d * d / 2.0
                - (5.0 + 3.0 * t1 + 10.0 * c1 - 4.0 * c1 * c1 - 9.0 * ep2) * d.powi(4) / 24.0
                + (61.0 + 90.0 * t1 + 298.0 * c1 + 45.0 * t1 * t1 - 252.0 * ep2 - 3.0 * c1 * c1)
                    * d.powi(6)
                    / 720.0);
    let longitude = meridian
        + (d - (1.0 + 2.0 * t1 + c1) * d.powi(3) / 6.0
            + (5.0 - 2.0 * c1 + 28.0 * t1 - 3.0 * c1 * c1 + 8.0 * ep2 + 24.0 * t1 * t1)
                * d.powi(5)
                / 120.0)
            / cos_phi;
    let latitude = latitude.to_degrees();
    let longitude = (longitude.to_degrees() + 180.0).rem_euclid(360.0) - 180.0;
    (latitude, longitude)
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
    let utm = map_info.as_deref().and_then(UtmGrid::parse);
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
        utm,
        bounding_polygon: None,
        wavelengths: Vec::new(),
        fwhm: Vec::new(),
        mmap: None,
    })
}

fn braced_value(text: &str, key: &str) -> Option<String> {
    let needle = format!("{key} =");
    let start = text.to_ascii_lowercase().find(&needle)?;
    let rest = &text[start + needle.len()..];
    let open = rest.find('{')?;
    let mut depth = 0_u32;
    for (offset, byte) in rest[open..].bytes().enumerate() {
        match byte {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(rest[open + 1..open + offset].trim().to_owned());
                }
            }
            _ => {}
        }
    }
    None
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

fn datatype_for(data_type: u8) -> Option<(&'static str, usize)> {
    match data_type {
        1 => Some(("uint8", 1)),
        2 => Some(("int16", 2)),
        3 => Some(("int32", 4)),
        4 => Some(("float32", 4)),
        5 => Some(("float64", 8)),
        12 => Some(("uint16", 2)),
        13 => Some(("uint32", 4)),
        _ => None,
    }
}

fn read_scalar(bytes: &[u8], data_type: u8, byte_order: u8) -> Option<f64> {
    let little = byte_order == 0;
    match data_type {
        1 => Some(bytes.first().copied()? as f64),
        2 => {
            let value = if little {
                i16::from_le_bytes(bytes.try_into().ok()?)
            } else {
                i16::from_be_bytes(bytes.try_into().ok()?)
            };
            Some(value as f64)
        }
        3 => {
            let value = if little {
                i32::from_le_bytes(bytes.try_into().ok()?)
            } else {
                i32::from_be_bytes(bytes.try_into().ok()?)
            };
            Some(value as f64)
        }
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
        12 => {
            let value = if little {
                u16::from_le_bytes(bytes.try_into().ok()?)
            } else {
                u16::from_be_bytes(bytes.try_into().ok()?)
            };
            Some(value as f64)
        }
        13 => {
            let value = if little {
                u32::from_le_bytes(bytes.try_into().ok()?)
            } else {
                u32::from_be_bytes(bytes.try_into().ok()?)
            };
            Some(value as f64)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write as _;
    use zip::write::{FileOptions, ZipWriter};

    #[test]
    fn reads_int16_bsq_cube_from_zip() {
        let dir = std::env::temp_dir().join(format!(
            "h5jive-enmap-test-{}-{}",
            std::process::id(),
            TEMP_COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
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
        let grid = UtmGrid::parse(
            "Geographic Lat/Lon, 1, 1, -10.0, 50.0, 0.1, 0.2, WGS-84, units=Degrees",
        )
        .unwrap();
        assert_eq!(grid.pixel_center(0, 0), (49.9, -9.95));
        assert_eq!(grid.pixel_corner(0, 0, 0), (50.0, -10.0));
        assert_eq!(grid.pixel_corner(0, 0, 1), (50.0, -9.9));
        assert_eq!(grid.pixel_corner(0, 0, 2), (49.8, -9.9));
        assert_eq!(grid.pixel_corner(0, 0, 3), (49.8, -10.0));
    }

    #[test]
    fn utm_map_info_with_zone_in_second_field_reads_coordinate_values() {
        let grid = UtmGrid::parse(
            "UTM, Zone 32 North, 1, 1, 315705, 5942535, 30, 30, WGS-84, units=Meters",
        )
        .unwrap();
        assert_eq!(grid.pixel_center(0, 0).0, grid.pixel_center(0, 0).0);
        let (latitude, longitude) = grid.pixel_center(0, 0);
        assert!((50.0..54.0).contains(&latitude), "{latitude}");
        assert!((4.0..8.0).contains(&longitude), "{longitude}");
    }
}
