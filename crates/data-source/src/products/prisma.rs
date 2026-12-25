//! Read-only PRISMA L1 views over the original HDF-EOS5 storage.
//!
//! Rows and samples keep their native order. Only the band axis is permuted:
//! unacquired zero-wavelength slots are omitted and acquired bands ascend in nm.
use crate::numeric::NumericMetadata;
use crate::raster::{
    attribute, coordinate_bounds_dataset_info, fwhm_attributes, read_vector_region,
    vector_dataset_info, wavelength_attributes, CenterGridBounds,
};
use crate::{
    canonical_path, error, AttributeValue, DatasetInfo, Entry, File, H5File, Kind, OpenOptions,
    Region, Result, TempWorkspace, Values, REGION_VALUE_LIMIT,
};
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::Arc,
};

const ROOT: &str = "/PRISMA";
const SWATHS: &str = "/HDFEOS/SWATHS";
// Compiled allocation/extraction safety boundary, not a scientific selection.
const MAX_EXTRACTED_BYTES: u64 = 64 * 1024 * 1024 * 1024;

struct PreparedSource {
    path: PathBuf,
    chunk_cache: usize,
    _workspace: Option<TempWorkspace>,
    footprints: FootprintOptions,
    bounds: CenterGridBounds,
}

#[derive(Clone, Copy)]
struct FootprintOptions {
    enabled: bool,
}

impl From<&crate::ProductOptions> for FootprintOptions {
    fn from(options: &crate::ProductOptions) -> Self {
        Self {
            enabled: options.prisma_infer_footprints,
        }
    }
}

struct View {
    root: String,
    source: String,
    quality: Option<String>,
    shape: Vec<usize>,
    bands: Vec<usize>,
    wavelengths: Vec<f64>,
    fwhm: Vec<f64>,
    source_bands: Vec<f64>,
    latitude: Option<String>,
    longitude: Option<String>,
    scale: f64,
    offset: f64,
}

pub(crate) struct PrismaProduct {
    // Close all native handles before releasing the extraction workspace.
    pub(crate) raw: File,
    views: Vec<View>,
    _prepared: Arc<PreparedSource>,
}

impl PrismaProduct {
    pub(crate) fn open_if_supported(path: &Path, options: &OpenOptions) -> Result<Option<Self>> {
        let is_zip = path
            .extension()
            .and_then(|v| v.to_str())
            .is_some_and(|v| v.eq_ignore_ascii_case("zip"));
        let extracted = if is_zip {
            let mut archive =
                zip::ZipArchive::new(fs::File::open(path).map_err(error)?).map_err(error)?;
            let mut members = Vec::new();
            for index in 0..archive.len() {
                let entry = archive.by_index(index).map_err(error)?;
                if !entry.is_dir()
                    && Path::new(entry.name())
                        .extension()
                        .and_then(|v| v.to_str())
                        .is_some_and(|v| v.eq_ignore_ascii_case("he5"))
                {
                    if entry.enclosed_name().is_none() {
                        return Err(error("Unsafe PRISMA archive member path"));
                    }
                    members.push(index);
                }
            }
            if members.is_empty() {
                return Ok(None);
            }
            if members.len() != 1 {
                return Err(error("PRISMA ZIP must contain exactly one HE5 product"));
            }
            let index = members[0];
            drop(archive);
            Some(crate::prepared::shared_prepared_source(
                &[canonical_path(path)],
                || {
                    let workspace = TempWorkspace::new("prisma")?;
                    let output_path = workspace.path().join("product.he5");
                    let mut archive = zip::ZipArchive::new(fs::File::open(path).map_err(error)?)
                        .map_err(error)?;
                    let mut entry = archive.by_index(index).map_err(error)?;
                    let expected = entry.size();
                    if expected > MAX_EXTRACTED_BYTES {
                        return Err(error(
                            "PRISMA HE5 member exceeds the extraction safety limit",
                        ));
                    }
                    let mut output = fs::File::create(&output_path).map_err(error)?;
                    // Read one byte past the declared size to detect an inconsistent ZIP header.
                    let copied =
                        io::copy(&mut io::Read::take(&mut entry, expected + 1), &mut output)
                            .map_err(error)?;
                    if copied != expected {
                        return Err(error(
                            "PRISMA HE5 archive member is truncated or has an inconsistent size",
                        ));
                    }
                    Ok(PreparedSource {
                        path: output_path,
                        chunk_cache: options.products.prisma_chunk_cache,
                        _workspace: Some(workspace),
                        footprints: (&options.products).into(),
                        bounds: CenterGridBounds::new(
                            options.products.prisma_footprint_max_spacing,
                            options.products.prisma_footprint_cache_tiles,
                        )?,
                    })
                },
            )?)
        } else {
            None
        };
        let native_path = extracted
            .as_ref()
            .map_or(path, |source| source.path.as_path());
        let Ok(hdf5) = H5File::open(native_path) else {
            if is_zip {
                return Err(error("PRISMA HE5 member is not a readable HDF5 file"));
            }
            return Ok(None);
        };
        let recognized = hdf5.group(SWATHS).ok().is_some_and(|group| {
            group
                .member_names()
                .unwrap_or_default()
                .iter()
                .any(|name| name.starts_with("PRS_L1_"))
        });
        drop(hdf5);
        if !recognized {
            if is_zip {
                return Err(error("HE5 archive is not a supported PRISMA L1 product"));
            }
            return Ok(None);
        }
        // Retain the opening reader's cache budget for every worker reopening
        // the same source. Only ZIP readers own an extraction workspace.
        let extracted = match extracted {
            Some(source) => source,
            None => crate::prepared::shared_prepared_source(&[canonical_path(path)], || {
                Ok(PreparedSource {
                    path: canonical_path(path),
                    chunk_cache: options.products.prisma_chunk_cache,
                    _workspace: None,
                    footprints: (&options.products).into(),
                    bounds: CenterGridBounds::new(
                        options.products.prisma_footprint_max_spacing,
                        options.products.prisma_footprint_cache_tiles,
                    )?,
                })
            })?,
        };
        let native_path = extracted.path.as_path();
        let mut native_options = options.clone();
        native_options.spectral = None;
        native_options.products.prisma_chunk_cache = extracted.chunk_cache;
        let raw = File::open_native(native_path, native_options)?;
        if raw.native_path_exists(ROOT) {
            return Err(error(
                "PRISMA view namespace conflicts with a native /PRISMA object",
            ));
        }
        let attributes = raw.attributes("/")?;
        let level = attributes
            .iter()
            .find(|a| a.name == "Processing_Level")
            .map(|a| a.value.trim_matches(['\0', ' ', '"']));
        if level != Some("1") {
            return Err(error(
                "PRISMA adapter requires declared Processing_Level = 1",
            ));
        }
        let mut views = Vec::new();
        for swath in ["HCO", "HRC", "PCO", "PRC"] {
            for detector in if swath.starts_with('H') {
                &["VNIR", "SWIR"][..]
            } else {
                &["PAN"][..]
            } {
                let base = format!("{SWATHS}/PRS_L1_{swath}");
                let source = format!(
                    "{base}/Data Fields/{}",
                    if *detector == "PAN" {
                        "Cube".to_owned()
                    } else {
                        format!("{detector}_Cube")
                    }
                );
                if !raw.native_path_exists(&source) {
                    continue;
                }
                let info = raw.dataset_info(&source)?;
                let spectral = *detector != "PAN";
                if !info.numeric
                    || info.shape.contains(&0)
                    || info.shape.len() != if spectral { 3 } else { 2 }
                {
                    return Err(error(format!(
                        "Unsupported PRISMA array shape/type: {source}"
                    )));
                }
                let suffix = match *detector {
                    "VNIR" => "Vnir",
                    "SWIR" => "Swir",
                    _ => "Pan",
                };
                let scalar = |name: &str| -> Result<f64> {
                    let values = attributes
                        .iter()
                        .find(|a| a.name == name)
                        .and_then(|a| a.float_values.as_ref())
                        .ok_or_else(|| error(format!("Missing PRISMA {name}")))?;
                    if values.len() != 1 || !values[0].is_finite() {
                        return Err(error(format!("Invalid PRISMA {name}")));
                    }
                    Ok(values[0])
                };
                let scale = scalar(&format!("ScaleFactor_{suffix}"))?;
                let offset = scalar(&format!("Offset_{suffix}"))?;
                if scale <= 0.0 || !(1.0 / scale).is_finite() {
                    return Err(error("PRISMA scale factor must be finite and positive"));
                }
                let mut bands = Vec::new();
                let mut wavelengths = Vec::new();
                let mut fwhm = Vec::new();
                let shape = if spectral {
                    let centers = attributes
                        .iter()
                        .find(|a| a.name == format!("List_Cw_{suffix}"))
                        .and_then(|a| a.float_values.as_ref())
                        .ok_or_else(|| error("Missing PRISMA wavelength array"))?;
                    if centers.len() != info.shape[1] {
                        return Err(error(
                            "PRISMA wavelength count does not match the stored band axis",
                        ));
                    }
                    if centers
                        .iter()
                        .any(|value| !value.is_finite() || *value < 0.0)
                    {
                        return Err(error(
                            "PRISMA wavelength slots must be finite and nonnegative",
                        ));
                    }
                    bands = (0..centers.len())
                        .filter(|&i| centers[i].is_finite() && centers[i] > 0.0)
                        .collect();
                    bands.sort_by(|&a, &b| centers[a].total_cmp(&centers[b]));
                    wavelengths = bands.iter().map(|&i| centers[i]).collect();
                    if wavelengths.is_empty() || wavelengths.windows(2).any(|w| w[0] >= w[1]) {
                        return Err(error(
                            "PRISMA acquired wavelengths must be distinct and positive",
                        ));
                    }
                    if let Some(widths) = attributes
                        .iter()
                        .find(|a| a.name == format!("List_Fwhm_{suffix}"))
                        .and_then(|a| a.float_values.as_ref())
                    {
                        if widths.len() != centers.len() {
                            return Err(error(
                                "PRISMA FWHM count does not match the stored band axis",
                            ));
                        }
                        if bands
                            .iter()
                            .all(|&i| widths[i].is_finite() && widths[i] > 0.0)
                        {
                            fwhm = bands.iter().map(|&i| widths[i]).collect();
                        }
                    }
                    vec![bands.len(), info.shape[0], info.shape[2]]
                } else {
                    info.shape.clone()
                };
                let spatial_shape = &shape[shape.len() - 2..];
                let coordinate_suffix = if spectral {
                    format!("_{detector}")
                } else {
                    String::new()
                };
                let latitude = format!("{base}/Geolocation Fields/Latitude{coordinate_suffix}");
                let longitude = format!("{base}/Geolocation Fields/Longitude{coordinate_suffix}");
                let geographic = [&latitude, &longitude].iter().all(|path| {
                    raw.dataset_info(path)
                        .is_ok_and(|info| info.numeric && info.shape == spatial_shape)
                });
                let quality_path = format!(
                    "{base}/Data Fields/{}PIXEL_SAT_ERR_MATRIX",
                    if spectral {
                        format!("{detector}_")
                    } else {
                        String::new()
                    }
                );
                let quality = raw
                    .dataset_info(&quality_path)
                    .ok()
                    .filter(|quality| quality.numeric && quality.shape == info.shape)
                    .map(|_| quality_path);
                views.push(View {
                    root: format!("{ROOT}/{swath}/{detector}"),
                    source,
                    quality,
                    shape,
                    source_bands: bands.iter().map(|&i| (i + 1) as f64).collect(),
                    bands,
                    wavelengths,
                    fwhm,
                    latitude: geographic.then_some(latitude),
                    longitude: geographic.then_some(longitude),
                    scale,
                    offset,
                });
            }
        }
        if views.is_empty() {
            return Err(error("PRISMA L1 contains no supported image cubes"));
        }
        Ok(Some(Self {
            raw,
            views,
            _prepared: extracted,
        }))
    }

    fn view<'a>(&self, path: &'a str) -> Option<(&View, &'a str)> {
        self.views.iter().find_map(|view| {
            path.strip_prefix(&view.root)
                .and_then(|tail| tail.strip_prefix('/'))
                .map(|name| (view, name))
        })
    }

    pub(crate) fn tree_children(&self, options: &OpenOptions) -> Result<Vec<Entry>> {
        let mut swaths = Vec::<Entry>::new();
        for view in &self.views {
            let swath = view.root.rsplit_once('/').unwrap().0;
            let enabled = ["HCO", "HRC", "PCO", "PRC"]
                .iter()
                .position(|name| swath.ends_with(name))
                .is_some_and(|index| options.products.prisma_swaths[index]);
            if !enabled {
                continue;
            }
            let index = match swaths.iter().position(|entry| entry.path == swath) {
                Some(index) => index,
                None => {
                    swaths.push(group(swath, Vec::new()));
                    swaths.len() - 1
                }
            };
            let mut entries = vec![dataset(&format!("{}/data", view.root), view.shape.clone())];
            for name in [
                "wavelength",
                "fwhm",
                "source_band",
                "latitude",
                "longitude",
                "latitude_bounds",
                "longitude_bounds",
                "quality",
            ] {
                if name == "quality" && !options.products.prisma_show_quality {
                    continue;
                }
                let path = format!("{}/{name}", view.root);
                if let Ok(info) = self.dataset_info(&path) {
                    entries.push(dataset(&path, info.shape));
                }
            }
            swaths[index].children.push(group(&view.root, entries));
        }
        let mut entries = vec![group(ROOT, swaths)];
        if options.products.prisma_show_native {
            entries.extend(self.raw.tree.children.clone());
        }
        fn prune(entries: &mut Vec<Entry>, depth: usize, count: &mut usize, options: &OpenOptions) {
            if depth >= options.max_depth {
                entries.clear();
                return;
            }
            entries.truncate(options.max_objects.saturating_sub(*count));
            let mut keep = 0;
            for entry in entries.iter_mut() {
                if *count >= options.max_objects {
                    break;
                }
                *count += 1;
                prune(&mut entry.children, depth + 1, count, options);
                keep += 1;
            }
            entries.truncate(keep);
        }
        prune(&mut entries, 0, &mut 0, options);
        Ok(entries)
    }

    pub(crate) fn dataset_display_name(&self, path: &str) -> Option<String> {
        let (view, name) = self.view(path)?;
        (name == "data")
            .then(|| format!("{} TOA radiance", view.root.trim_start_matches("/PRISMA/")))
    }

    pub(crate) fn is_metadata_vector(&self, path: &str) -> bool {
        self.view(path)
            .is_some_and(|(_, name)| matches!(name, "wavelength" | "fwhm" | "source_band"))
    }

    pub(crate) fn is_derived_coordinate(&self, path: &str) -> bool {
        self.is_metadata_vector(path)
            || self.view(path).is_some_and(|(view, name)| {
                self.bounds_available(view)
                    && matches!(name, "latitude_bounds" | "longitude_bounds")
            })
    }

    fn bounds_available(&self, view: &View) -> bool {
        let shape = &view.shape[view.shape.len() - 2..];
        self._prepared.footprints.enabled
            && view.latitude.is_some()
            && view.longitude.is_some()
            && shape[0] >= 2
            && shape[1] >= 2
    }

    fn bounds_pair(
        &self,
        view: &View,
        start: &[usize],
        count: &[usize],
    ) -> Result<(Region, Region)> {
        if !self.bounds_available(view) {
            return Err(error(
                "Estimated PRISMA footprints are unavailable or disabled",
            ));
        }
        let shape = &view.shape[view.shape.len() - 2..];
        self._prepared.bounds.read_pair(
            &self.raw,
            view.latitude.as_ref().unwrap(),
            view.longitude.as_ref().unwrap(),
            [shape[0], shape[1]],
            start,
            count,
        )
    }

    pub(crate) fn read_geographic_pair(
        &self,
        latitude: &str,
        longitude: &str,
        start: &[usize],
        count: &[usize],
    ) -> Option<Result<(Region, Region)>> {
        let (view, name) = self.view(latitude)?;
        (name == "latitude_bounds" && longitude == format!("{}/longitude_bounds", view.root))
            .then(|| self.bounds_pair(view, start, count))
    }

    pub(crate) fn bounds_block_is_valid(
        &self,
        latitude: &str,
        longitude: &str,
        start: &[usize],
        count: &[usize],
    ) -> Option<Result<bool>> {
        let (view, name) = self.view(latitude)?;
        if name != "latitude_bounds" || longitude != format!("{}/longitude_bounds", view.root) {
            return None;
        }
        if !self.bounds_available(view) {
            return Some(Ok(false));
        }
        let shape = &view.shape[view.shape.len() - 2..];
        Some(self._prepared.bounds.block_is_valid(
            &self.raw,
            view.latitude.as_ref().unwrap(),
            view.longitude.as_ref().unwrap(),
            [shape[0], shape[1]],
            start,
            count,
        ))
    }

    fn vector<'a>(&self, view: &'a View, name: &str) -> Option<&'a [f64]> {
        match name {
            "wavelength" if !view.wavelengths.is_empty() => Some(&view.wavelengths),
            "fwhm" if !view.fwhm.is_empty() => Some(&view.fwhm),
            "source_band" if !view.source_bands.is_empty() => Some(&view.source_bands),
            _ => None,
        }
    }

    fn alias<'a>(&self, view: &'a View, name: &str) -> Option<&'a str> {
        match name {
            "latitude" => view.latitude.as_deref(),
            "longitude" => view.longitude.as_deref(),
            _ => None,
        }
    }

    pub(crate) fn dataset_info(&self, path: &str) -> Result<DatasetInfo> {
        let Some((view, name)) = self.view(path) else {
            return self.raw.dataset_info(path);
        };
        if self.bounds_available(view) && matches!(name, "latitude_bounds" | "longitude_bounds") {
            let shape = &view.shape[view.shape.len() - 2..];
            return Ok(coordinate_bounds_dataset_info(shape[0], shape[1]));
        }
        if let Some(values) = self.vector(view, name) {
            return Ok(vector_dataset_info(values.len()));
        }
        if let Some(source) = self.alias(view, name) {
            return self.raw.dataset_info(source);
        }
        let source = match name {
            "data" => Some(view.source.as_str()),
            "quality" => view.quality.as_deref(),
            _ => None,
        }
        .ok_or_else(|| error("Unknown PRISMA view dataset"))?;
        let mut info = self.raw.dataset_info(source)?;
        let element_size = info.byte_size / info.elements;
        info.shape = view.shape.clone();
        info.elements = info.shape.iter().map(|&n| n as u128).product();
        info.byte_size = info.elements * element_size;
        info.storage_layout = "Virtual PRISMA view over HDF5".into();
        info.chunk_shape = None;
        info.stored_byte_size = None;
        Ok(info)
    }

    pub(crate) fn attributes(&self, path: &str) -> Result<Vec<AttributeValue>> {
        let Some((view, name)) = self.view(path) else {
            if path == ROOT
                || self
                    .views
                    .iter()
                    .any(|v| v.root == path || v.root.rsplit_once('/').unwrap().0 == path)
            {
                return Ok(vec![attribute(
                    "long_name",
                    "Read-only PRISMA L1 views; native rows and samples".into(),
                )]);
            }
            return self.raw.attributes(path);
        };
        let mut attributes = if let Some(source) = self.alias(view, name) {
            let mut attrs = self.raw.attributes(source)?;
            attrs.retain(|a| !matches!(a.name.as_str(), "units" | "standard_name"));
            attrs.push(attribute("standard_name", name.into()));
            attrs.push(attribute(
                "units",
                if name == "latitude" {
                    "degrees_north"
                } else {
                    "degrees_east"
                }
                .into(),
            ));
            attrs.push(attribute("source_dataset", source.into()));
            if self.bounds_available(view) {
                attrs.retain(|a| a.name != "bounds");
                attrs.push(attribute(
                    "bounds",
                    format!("{}/{}_bounds", view.root, name),
                ));
            }
            attrs
        } else if self.bounds_available(view)
            && matches!(name, "latitude_bounds" | "longitude_bounds")
        {
            vec![
                attribute("long_name",format!("Estimated {} pixel corners from native center grid",name.trim_end_matches("_bounds"))),
                attribute("units",if name=="latitude_bounds" { "degrees_north" } else { "degrees_east" }.into()),
                attribute("bounds_method","center_grid_bilinear_v1".into()),
                attribute("boundary_status","estimated".into()),
                attribute("source_coordinates",format!("{} {}",view.latitude.as_ref().unwrap(),view.longitude.as_ref().unwrap())),
                attribute("corner_order","top-left top-right bottom-right bottom-left in native row/sample index space".into()),
                attribute("comment","Geometry inferred from adjacent centers with half-cell edge extrapolation; not supplied instrument footprints, terrain correction or reprojection".into()),
                AttributeValue { name:"_FillValue".into(),value:"NaN".into(),float_values:Some(vec![f64::NAN]) },
            ]
        } else if self.vector(view, name).is_some() {
            match name {
                "wavelength" => wavelength_attributes(Some("nm")),
                "fwhm" => fwhm_attributes(Some("nm")),
                _ => vec![attribute(
                    "long_name",
                    "One-based band index in the original HDF-EOS5 cube".into(),
                )],
            }
        } else {
            let source = match name {
                "data" => Some(view.source.as_str()),
                "quality" => view.quality.as_deref(),
                _ => None,
            }
            .ok_or_else(|| error("Unknown PRISMA view dataset"))?;
            let mut attrs = self.raw.attributes(source)?;
            attrs.push(attribute("source_dataset", source.into()));
            attrs.push(attribute("processing_level", "1".into()));
            if name == "data" {
                attrs.push(attribute(
                    "long_name",
                    self.dataset_display_name(path).unwrap(),
                ));
                attrs.push(attribute("units", "W/m^2/sr/um".into()));
                for (key, value) in [
                    ("scale_factor", 1.0 / view.scale),
                    ("add_offset", -view.offset),
                ] {
                    attrs.push(AttributeValue {
                        name: key.into(),
                        value: value.to_string(),
                        float_values: Some(vec![value]),
                    });
                }
            }
            if view.latitude.is_some() && view.longitude.is_some() {
                attrs.push(attribute(
                    "coordinates",
                    format!("{}/latitude {}/longitude", view.root, view.root),
                ));
            }
            attrs
        };
        if !view.bands.is_empty() && matches!(name, "data" | "quality") {
            attributes.push(attribute(
                "source_band_indices",
                format!("{}/source_band", view.root),
            ));
            attributes.push(attribute(
                "band_order",
                "Ascending positive wavelength; unacquired zero-wavelength slots omitted".into(),
            ));
        }
        Ok(attributes)
    }

    pub(crate) fn numeric_metadata(&self, path: &str) -> Result<NumericMetadata> {
        let Some((view, name)) = self.view(path) else {
            return self.raw.numeric_metadata(path);
        };
        if self.bounds_available(view) && matches!(name, "latitude_bounds" | "longitude_bounds") {
            return crate::raster::numeric_metadata_for_fill(Some(f64::NAN));
        }
        if self.vector(view, name).is_some() {
            return crate::raster::numeric_metadata_for_fill(None);
        }
        if let Some(source) = self.alias(view, name) {
            return self.raw.numeric_metadata(source);
        }
        let source = match name {
            "data" => Some(view.source.as_str()),
            "quality" => view.quality.as_deref(),
            _ => None,
        }
        .ok_or_else(|| error("Unknown PRISMA view dataset"))?;
        let mut metadata = self.raw.numeric_metadata(source)?;
        if name == "data" {
            let packing = crate::NumericPacking {
                scale_factor: 1.0 / view.scale,
                add_offset: -view.offset,
            };
            metadata.packing = (!packing.is_identity()).then_some(packing);
        }
        Ok(metadata)
    }

    pub(crate) fn axis_names(&self, path: &str) -> Result<Vec<String>> {
        if self.view(path).is_none() {
            return self.raw.axis_names(path);
        }
        if path.ends_with("/latitude_bounds") || path.ends_with("/longitude_bounds") {
            self.dataset_info(path)?;
            return Ok(vec!["line".into(), "sample".into(), "corner".into()]);
        }
        Ok(match self.dataset_info(path)?.shape.len() {
            1 => vec!["band"],
            2 => vec!["line", "sample"],
            _ => vec![
                if path.ends_with("/quality") {
                    "band"
                } else {
                    "wavelength"
                },
                "line",
                "sample",
            ],
        }
        .into_iter()
        .map(str::to_owned)
        .collect())
    }

    pub(crate) fn axis_coordinates(&self, path: &str) -> Vec<Option<String>> {
        let Some((view, name)) = self.view(path) else {
            return Vec::new();
        };
        if !view.bands.is_empty() && name == "data" {
            vec![Some(format!("{}/wavelength", view.root)), None, None]
        } else {
            Vec::new()
        }
    }

    pub(crate) fn integer_missing_mask(
        &self,
        path: &str,
        start: &[usize],
        count: &[usize],
    ) -> Result<Option<Vec<bool>>> {
        match self.view(path) {
            None => self.raw.integer_missing_mask(path, start, count),
            Some((view, name)) if view.bands.is_empty() && name == "data" => {
                self.raw.integer_missing_mask(&view.source, start, count)
            }
            Some((view, name)) if self.alias(view, name).is_some() => self
                .raw
                .integer_missing_mask(self.alias(view, name).unwrap(), start, count),
            _ => Ok(None),
        }
    }

    pub(crate) fn read_region(
        &self,
        path: &str,
        start: &[usize],
        count: &[usize],
    ) -> Result<Region> {
        let Some((view, name)) = self.view(path) else {
            return self.raw.region(path, start, count);
        };
        if let Some(values) = self.vector(view, name) {
            return read_vector_region(values, start, count);
        }
        if matches!(name, "latitude_bounds" | "longitude_bounds") {
            let (latitude, longitude) = self.bounds_pair(view, start, count)?;
            return Ok(if name == "latitude_bounds" {
                latitude
            } else {
                longitude
            });
        }
        if let Some(source) = self.alias(view, name) {
            return self.raw.region(source, start, count);
        }
        let source = match name {
            "data" => Some(view.source.as_str()),
            "quality" => view.quality.as_deref(),
            _ => None,
        }
        .ok_or_else(|| error("Unknown PRISMA view dataset"))?;
        if view.bands.is_empty() {
            return self.raw.region(source, start, count);
        }
        let mut data = Vec::with_capacity(count.iter().product());
        let mut missing = Vec::with_capacity(data.capacity());
        let fill_value = self.raw.numeric_metadata(source)?.fill_marker();
        for &band in &view.bands[start[0]..start[0] + count[0]] {
            let first = [start[1], band, start[2]];
            let extent = [count[1], 1, count[2]];
            let validity = self.raw.cf_region_with_encoding(
                source,
                &first,
                &extent,
                crate::ValueEncoding::Stored,
            )?;
            data.extend(validity.values);
            missing.extend(validity.missing);
        }
        Ok(Region {
            data,
            shape: count.to_vec(),
            fill_value,
            missing: Some(missing),
        })
    }

    pub(crate) fn values(&self, path: &str, limit: usize) -> Result<Values> {
        if self.view(path).is_none() {
            return self.raw.values(path, limit);
        }
        let info = self.dataset_info(path)?;
        if info.elements > limit.min(REGION_VALUE_LIMIT) as u128 {
            return Err(error(
                "PRISMA dataset exceeds the requested value limit; read bounded regions",
            ));
        }
        let region = self.read_region(path, &vec![0; info.shape.len()], &info.shape)?;
        Ok(Values {
            data: region.data,
            fill_value: region.fill_value,
        })
    }
}

fn group(path: &str, children: Vec<Entry>) -> Entry {
    Entry {
        name: path.rsplit('/').next().unwrap().into(),
        path: path.into(),
        kind: Kind::Group,
        is_dimension_scale: false,
        children,
    }
}

fn dataset(path: &str, shape: Vec<usize>) -> Entry {
    Entry {
        name: path.rsplit('/').next().unwrap().into(),
        path: path.into(),
        kind: Kind::Dataset {
            shape,
            numeric: true,
        },
        is_dimension_scale: false,
        children: Vec::new(),
    }
}

#[cfg(test)]
#[path = "../../tests/support/prisma.rs"]
#[allow(dead_code)]
mod fixture;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prisma_worker_reopens_preserve_the_inferred_footprint_policy() {
        let workspace = TempWorkspace::new("prisma-footprint-workers").unwrap();
        let source = workspace.path().join("grid.he5");
        fixture::footprint_fixture(&source, 3, 4, |r, c| {
            [50. - r as f64 * 0.0003, 10. + c as f64 * 0.0004]
        });
        let zip = workspace.path().join("grid.zip");
        fixture::bundle(&source, &zip, &["grid.he5"]);
        for path in [&source, &zip] {
            for enabled in [false, true] {
                let first = File::open_with_options(
                    path,
                    OpenOptions {
                        products: crate::ProductOptions {
                            prisma_infer_footprints: enabled,
                            prisma_footprint_max_spacing: 1.,
                            prisma_footprint_cache_tiles: 1,
                            ..Default::default()
                        },
                        ..Default::default()
                    },
                )
                .unwrap();
                let worker = File::open(path).unwrap();
                for file in [&first, &worker] {
                    let geo = file.geolocation("/PRISMA/HCO/VNIR/data").unwrap().unwrap();
                    assert_eq!(geo.latitude_bounds.is_some(), enabled);
                    if let Some(bounds) = geo.latitude_bounds {
                        assert!(file
                            .masked_region(&bounds, &[0, 0, 0], &[3, 4, 4])
                            .unwrap()
                            .missing
                            .unwrap()
                            .iter()
                            .all(|missing| *missing));
                    }
                }
            }
        }
    }

    #[test]
    fn prisma_worker_reopens_retain_the_configured_large_chunk_cache() {
        let workspace = TempWorkspace::new("prisma-chunk-cache").unwrap();
        let source = workspace.path().join("scene.he5");
        fixture::fixture(&source);
        let zip = workspace.path().join("scene.zip");
        fixture::bundle(&source, &zip, &["scene.he5"]);
        for path in [&source, &zip] {
            let first = File::open_with_options(
                path,
                OpenOptions {
                    products: crate::ProductOptions {
                        prisma_chunk_cache: 128 * 1024 * 1024,
                        ..Default::default()
                    },
                    ..Default::default()
                },
            )
            .unwrap();
            let worker = File::open(path).unwrap();
            for file in [&first, &worker] {
                let crate::Backend::Prisma(product) = &file.inner else {
                    panic!("expected PRISMA");
                };
                let crate::Backend::Hdf5(native) = &product.raw.inner else {
                    panic!("expected native HDF5");
                };
                let dataset = native
                    .dataset("/HDFEOS/SWATHS/PRS_L1_HCO/Data Fields/VNIR_Cube")
                    .unwrap();
                assert_eq!(
                    dataset.access_plist().unwrap().chunk_cache().nbytes,
                    128 * 1024 * 1024
                );
                assert_eq!(
                    file.region("/PRISMA/HCO/VNIR/data", &[0, 0, 1], &[1, 1, 1])
                        .unwrap()
                        .data,
                    [31.]
                );
            }
        }
        let capped = File::open_with_options(
            &source,
            OpenOptions {
                products: crate::ProductOptions {
                    prisma_chunk_cache: usize::MAX,
                    ..Default::default()
                },
                ..Default::default()
            },
        )
        .unwrap();
        let crate::Backend::Prisma(product) = &capped.inner else {
            panic!("expected PRISMA");
        };
        let crate::Backend::Hdf5(native) = &product.raw.inner else {
            panic!("expected HDF5");
        };
        assert_eq!(
            native.access_plist().unwrap().chunk_cache().nbytes,
            crate::PRISMA_CHUNK_CACHE_LIMIT
        );
        let generic = workspace.path().join("generic.h5");
        {
            H5File::create(&generic)
                .unwrap()
                .new_dataset::<u16>()
                .shape([1])
                .create("values")
                .unwrap()
                .write_raw(&[31])
                .unwrap();
        }
        let plain = File::open(&generic).unwrap();
        let crate::Backend::Hdf5(native) = &plain.inner else {
            panic!("expected HDF5");
        };
        assert_eq!(
            native.access_plist().unwrap().chunk_cache().nbytes,
            16 * 1024 * 1024
        );
    }

    #[test]
    fn prisma_archive_cache_lifetime_and_source_replacement() {
        let workspace = TempWorkspace::new("prisma-cache-test").unwrap();
        let source = workspace.path().join("source.he5");
        fixture::fixture(&source);
        let zip = workspace.path().join("source.zip");
        fixture::bundle(&source, &zip, &["scene.he5"]);
        let first = File::open(&zip).unwrap();
        let second = File::open(&zip).unwrap();
        let extraction = |file: &File| -> Arc<PreparedSource> {
            let crate::Backend::Prisma(product) = &file.inner else {
                panic!("expected PRISMA");
            };
            product._prepared.clone()
        };
        let a = extraction(&first);
        let b = extraction(&second);
        assert!(Arc::ptr_eq(&a, &b));
        let original_cache = a.path.clone();
        drop(a);
        drop(b);
        fixture::bundle(&source, &zip, &["nested-folder/scene.he5"]);
        let replacement = File::open(&zip).unwrap();
        let c = extraction(&replacement);
        assert_ne!(original_cache, c.path);
        let replacement_cache = c.path.clone();
        drop(c);
        drop(first);
        assert!(original_cache.exists());
        assert_eq!(
            second
                .region("/PRISMA/HCO/VNIR/data", &[0, 0, 1], &[1, 1, 1])
                .unwrap()
                .data,
            [31.]
        );
        drop(second);
        assert!(!original_cache.exists());
        assert!(replacement_cache.exists());
        drop(replacement);
        assert!(!replacement_cache.exists());
    }
}
