//! Native spectral sampling. Display RGB values and overview cells are never samples.
use super::*;
use h5jive_data::ValueEncoding;

#[cfg(test)]
#[path = "../../../data-source/tests/support/prisma.rs"]
#[allow(dead_code)]
mod prisma_fixture;

const READ_VALUES: usize = 16_384;
const MARKER_LIMIT: usize = 512;
pub(crate) const SPECTRUM_BAND_CEILING: usize = 65_536;
pub(crate) const SPECTRUM_CELL_CEILING: usize = 4_000_000;

fn reservoir_slot(index: usize) -> usize {
    let mut value = (index as u64).wrapping_add(0x9E37_79B9_7F4A_7C15);
    value = (value ^ (value >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    value ^= value >> 31;
    (value as usize) % (index + 1)
}

fn push_marker_sample(markers: &mut Vec<[f32; 2]>, marker: [f32; 2], index: usize) {
    if index < MARKER_LIMIT {
        markers.push(marker);
    } else {
        let slot = reservoir_slot(index);
        if slot < MARKER_LIMIT {
            markers[slot] = marker;
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum SpectrumProjection {
    Map {
        origin: [f32; 2],
        size: [f32; 2],
        view: MapViewport,
    },
    Globe(GlobeProjection),
}
impl SpectrumProjection {
    pub(crate) fn project(&self, lon: f32, lat: f32) -> Option<[f32; 2]> {
        match *self {
            Self::Map { origin, size, view } => Some(view.project(origin, size, lon, lat)),
            Self::Globe(view) => {
                let p = view.project(lon, lat);
                (p.depth > 0.0).then_some(p.point)
            }
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) enum SpectrumPick {
    Image([usize; 4]), // exclusive row and column ends
    Geographic {
        geolocation: Geolocation,
        projection: SpectrumProjection,
        screen: [f32; 4], // min/max pixel coordinates
        pixel: bool,
        radius: f32,
    },
}

#[derive(Clone, Debug)]
pub(crate) struct SpectrumRequest {
    pub(crate) path: String,
    pub(crate) pick: SpectrumPick,
    pub(crate) encoding: ValueEncoding,
    pub(crate) max_bands: usize,
    pub(crate) max_cells: usize,
}

#[derive(Clone, Debug)]
pub(crate) struct SpectrumCurve {
    pub(crate) source: String,
    pub(crate) label: String,
    pub(crate) units: Option<String>,
    pub(crate) wavelengths: Vec<f64>,
    pub(crate) values: Vec<Option<f64>>,
    pub(crate) counts: Vec<usize>,
}
#[derive(Clone, Debug)]
pub(crate) struct SpectrumData {
    pub(crate) curves: Vec<SpectrumCurve>,
    pub(crate) bounds: [usize; 4],
    pub(crate) selection: String,
    pub(crate) markers: Vec<[f32; 2]>, // geographic native centers, bounded display sample
    pub(crate) encoding: ValueEncoding,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum SpectrumSupport {
    Supported,
    Unavailable(String),
}

struct ValidatedSpectrumSources {
    anchor: String,
    shape: Vec<usize>,
    rgb_derived: bool,
    definitions: Vec<(String, Vec<f64>)>,
}

fn validate_spectrum_sources(
    file: &File,
    path: &str,
    max_bands: usize,
) -> Result<ValidatedSpectrumSources, String> {
    let max_bands = max_bands.min(SPECTRUM_BAND_CEILING);
    let sources = file.spectrum_sources(path).map_err(|e| e.to_string())?;
    let rgb_derived = file.derived_semantics(path) == Some(h5jive_data::DerivedSemantics::Rgb);
    let anchor = sources.first().ok_or("No spectral source")?.clone();
    let anchor_info = file.dataset_info(&anchor).map_err(|e| e.to_string())?;
    let shape = anchor_info.shape;
    if !anchor_info.numeric || shape.len() != 3 || shape.contains(&0) {
        return Err("Spectrum requires a nonempty numeric [wavelength, row, column] source".into());
    }
    let mut definitions = Vec::new();
    for source in &sources {
        let info = file.dataset_info(source).map_err(|e| e.to_string())?;
        if !info.numeric
            || info.shape.len() != 3
            || info.shape[1..] != shape[1..]
            || info.shape[0] > max_bands
        {
            return Err("Unsupported spectral shape or band limit exceeded".into());
        }
        let waves = file
            .spectral_wavelengths(source)
            .map_err(|e| e.to_string())?
            .ok_or("A leading wavelength coordinate with nm or um units is required")?;
        if waves.len() != info.shape[0]
            || waves.iter().any(|v| !v.is_finite() || *v <= 0.0)
            || waves.windows(2).any(|w| w[0] >= w[1])
        {
            return Err("Wavelengths must be finite, positive, and strictly increasing".into());
        }
        definitions.push((source.clone(), waves));
    }
    Ok(ValidatedSpectrumSources {
        anchor,
        shape,
        rgb_derived,
        definitions,
    })
}

/// Lightweight preflight for enabling the spectrum control without reading bands.
pub(crate) fn spectrum_support(file: &File, path: &str, max_bands: usize) -> SpectrumSupport {
    match validate_spectrum_sources(file, path, max_bands) {
        Ok(_) => SpectrumSupport::Supported,
        Err(reason) => SpectrumSupport::Unavailable(reason),
    }
}

pub(crate) fn spectrum_spatial_slice(slice: &TableSlice, shape: &[usize]) -> bool {
    shape.len() == 3
        && matches!(
            (slice.row_axis, slice.column_axis),
            (Some(1), 2) | (Some(2), 1)
        )
}

/// No file reads: turn an explicit image-space rectangle into native index bounds.
pub(crate) fn spectrum_image_bounds(
    a: [f64; 2],
    b: [f64; 2],
    shape: [usize; 2],
) -> Option<[usize; 4]> {
    if a.iter().chain(&b).any(|v| !v.is_finite()) || shape.contains(&0) {
        return None;
    }
    let axis = |axis: usize| {
        let low = a[axis]
            .min(b[axis])
            .floor()
            .max(0.0)
            .min(shape[axis] as f64) as usize;
        let high = (a[axis].max(b[axis]).floor() + 1.0)
            .max(0.0)
            .min(shape[axis] as f64) as usize;
        (low, high)
    };
    let (r0, r1) = axis(0);
    let (c0, c1) = axis(1);
    (r0 < r1 && c0 < c1).then_some([r0, r1, c0, c1])
}

pub(crate) fn load_spectrum(
    file: &File,
    request: &SpectrumRequest,
    cancelled: &dyn Fn() -> bool,
) -> Result<SpectrumData, String> {
    let check = || {
        if cancelled() {
            Err("Spectrum reading cancelled".to_owned())
        } else {
            Ok(())
        }
    };
    check()?;
    let validated = validate_spectrum_sources(file, &request.path, request.max_bands)?;
    let anchor = validated.anchor;
    let shape = validated.shape;
    let rgb_derived = validated.rgb_derived;
    let definitions = validated.definitions;
    let max_cells = request.max_cells.min(SPECTRUM_CELL_CEILING);
    let mut pixels: Option<Vec<(usize, usize)>> = None;
    let mut markers = Vec::new();
    let bounds = match &request.pick {
        SpectrumPick::Image(bounds) => *bounds,
        SpectrumPick::Geographic {
            geolocation,
            projection,
            screen,
            pixel,
            radius,
        } => {
            if file
                .attributes(&anchor)
                .map_err(|e| e.to_string())?
                .iter()
                .any(|a| {
                    a.name == "geolocation_method" && a.value.to_lowercase().contains("approximate")
                })
            {
                return Err("Approximate product corners cannot locate native spectra. Select pixels in the image view.".into());
            }
            for path in [&geolocation.latitude, &geolocation.longitude]
                .into_iter()
                .filter(|path| !path.is_empty())
            {
                let dims = file.dataset_info(path).map_err(|e| e.to_string())?.shape;
                if dims.len() > 2 {
                    return Err(
                        "Band-varying geolocation is not supported for spectrum picking".into(),
                    );
                }
            }
            let mut geo = geolocation.clone();
            if rgb_derived {
                if let Some(projected) = geo.projected.as_mut() {
                    projected.x_axis = projected
                        .x_axis
                        .checked_add(1)
                        .ok_or("Invalid projected RGB spectrum axis")?;
                    projected.y_axis = projected
                        .y_axis
                        .checked_add(1)
                        .ok_or("Invalid projected RGB spectrum axis")?;
                }
            }
            geo.latitude_bounds = None;
            geo.longitude_bounds = None;
            geo.scan_direction = None;
            geo.deduce_bounds = false;
            let mut selected = Vec::new();
            let mut best: Option<(f32, usize, usize, [f32; 2])> = None;
            // Scan native centers in bounded tiles, never use aggregated preview values.
            for row in 0..shape[1] {
                for col in (0..shape[2]).step_by(READ_VALUES) {
                    check()?;
                    let end = (col + READ_VALUES).min(shape[2]);
                    let window = MapSourceWindow {
                        row_start: row,
                        row_end: row + 1,
                        column_start: col,
                        column_end: end,
                    };
                    let map = load_map_data_with_cancel(
                        file,
                        &MapLoadRequest::new(&anchor, &shape, &geo, end - col)
                            .time(Some(0))
                            .window(window)
                            .encoding(ValueEncoding::Physical),
                        cancelled,
                    )?;
                    let cells = map
                        .source_cells
                        .as_ref()
                        .ok_or("Native geolocation has no source indices")?;
                    for (point, cell) in map.points.iter().zip(cells) {
                        let Some(p) = projection.project(point.longitude, point.latitude) else {
                            continue;
                        };
                        let geo_center = [point.longitude, point.latitude];
                        if *pixel {
                            let distance = (p[0] - screen[0]).hypot(p[1] - screen[1]);
                            if distance <= *radius && best.as_ref().is_none_or(|b| distance < b.0) {
                                best =
                                    Some((distance, cell.row_start, cell.column_start, geo_center));
                            }
                        } else if p[0] >= screen[0]
                            && p[0] <= screen[2]
                            && p[1] >= screen[1]
                            && p[1] <= screen[3]
                        {
                            if selected.len() >= max_cells {
                                return Err("Area exceeds the spectrum pixel limit. Select a smaller area or increase viewer.spectrum.max_cells.".into());
                            }
                            let index = selected.len();
                            selected.push((cell.row_start, cell.column_start));
                            push_marker_sample(&mut markers, geo_center, index);
                        }
                    }
                }
            }
            if *pixel {
                if let Some((_, r, c, geo)) = best {
                    selected.push((r, c));
                    markers.push(geo);
                }
            }
            if selected.is_empty() {
                return Err("No native pixel centers in the selection".into());
            }
            let bounds = [
                selected.iter().map(|p| p.0).min().unwrap(),
                selected.iter().map(|p| p.0).max().unwrap() + 1,
                selected.iter().map(|p| p.1).min().unwrap(),
                selected.iter().map(|p| p.1).max().unwrap() + 1,
            ];
            pixels = Some(selected);
            bounds
        }
    };
    let [r0, r1, c0, c1] = bounds;
    if r0 >= r1 || c0 >= c1 || r1 > shape[1] || c1 > shape[2] {
        return Err("Spectrum selection is outside the source".into());
    }
    let cells = pixels.as_ref().map_or_else(
        || (r1 - r0).checked_mul(c1 - c0).unwrap_or(usize::MAX),
        Vec::len,
    );
    if cells == 0 || cells > max_cells {
        return Err("Spectrum pixel limit exceeded; select a smaller area".into());
    }
    // Contiguous runs avoid reading a large bounding box for sparse geographic selections.
    let runs: Vec<(usize, usize, usize)> = if let Some(mut pixels) = pixels {
        pixels.sort_unstable();
        pixels.dedup();
        let mut runs: Vec<(usize, usize, usize)> = Vec::new();
        for (r, c) in pixels {
            if let Some(last) = runs.last_mut().filter(|last| last.0 == r && last.2 == c) {
                last.2 += 1;
            } else {
                runs.push((r, c, c + 1));
            }
        }
        runs
    } else {
        (r0..r1).map(|r| (r, c0, c1)).collect()
    };
    let selection = format!(
        "Rows {r0}..{r1}, columns {c0}..{c1}; {cells} native pixel{}{}",
        if cells == 1 { "" } else { "s" },
        if matches!(request.pick, SpectrumPick::Geographic { pixel: false, .. }) {
            " (selected centers only)"
        } else {
            ""
        }
    );
    let mut curves = Vec::new();
    for (source, wavelengths) in definitions {
        let attributes = file.attributes(&source).map_err(|e| e.to_string())?;
        let attr = |name| {
            attributes
                .iter()
                .find(|a| a.name == name)
                .map(|a| a.value.clone())
        };
        let label = attr("long_name")
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| source.clone());
        let units = (request.encoding == ValueEncoding::Physical)
            .then(|| attr("units"))
            .flatten()
            .filter(|u| !u.trim().is_empty() && u.trim() != "1");
        let mut values = Vec::with_capacity(wavelengths.len());
        let mut counts = Vec::with_capacity(wavelengths.len());
        for band in 0..wavelengths.len() {
            check()?;
            let mut mean = 0.0;
            let mut count = 0usize;
            for &(row, start, end) in &runs {
                for col in (start..end).step_by(READ_VALUES) {
                    check()?;
                    let width = (end - col).min(READ_VALUES);
                    let data = file
                        .masked_region_with_encoding(
                            &source,
                            &[band, row, col],
                            &[1, 1, width],
                            request.encoding,
                        )
                        .map_err(|e| e.to_string())?;
                    for (i, &v) in data.data.iter().enumerate() {
                        if !data.is_missing(i) && v.is_finite() {
                            count += 1;
                            let delta = v - mean;
                            mean = if delta.is_finite() {
                                mean + delta / count as f64
                            } else {
                                // Avoid overflow for opposite finite extremes.
                                mean * ((count - 1) as f64 / count as f64) + v / count as f64
                            };
                        }
                    }
                }
            }
            values.push((count > 0).then_some(mean));
            counts.push(count);
        }
        curves.push(SpectrumCurve {
            source,
            label,
            units,
            wavelengths,
            values,
            counts,
        });
    }
    let duplicate_labels = curves
        .iter()
        .enumerate()
        .map(|(index, curve)| {
            curves
                .iter()
                .enumerate()
                .any(|(other, candidate)| other != index && candidate.label == curve.label)
        })
        .collect::<Vec<_>>();
    for (curve, duplicate) in curves.iter_mut().zip(duplicate_labels) {
        if duplicate && !curve.label.contains(&curve.source) {
            curve.label = format!("{} [{}]", curve.label, curve.source);
        }
    }
    if curves.iter().any(|curve| curve.units != curves[0].units) {
        return Err("The source cubes declare different units; select an individual cube to inspect its spectrum".into());
    }
    Ok(SpectrumData {
        curves,
        bounds,
        selection,
        markers,
        encoding: request.encoding,
    })
}

impl SpectrumData {
    pub(crate) fn csv_rows(&self) -> Vec<h5jive_data::SpectrumCsvRow> {
        self.curves
            .iter()
            .flat_map(|curve| {
                curve
                    .wavelengths
                    .iter()
                    .enumerate()
                    .map(|(i, &wave)| h5jive_data::SpectrumCsvRow {
                        source: curve.source.clone(),
                        band: i + 1,
                        wavelength_nm: wave,
                        value: curve.values[i],
                        valid_count: curve.counts[i],
                        units: curve.units.clone().unwrap_or_default(),
                        encoding: self.encoding,
                        selection: self.selection.clone(),
                    })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use h5jive_data::{DerivedRecipe, TempWorkspace};
    use std::cell::Cell;

    fn fixture() -> (TempWorkspace, File) {
        let workspace = TempWorkspace::new("spectrum-tests").unwrap();
        let path = workspace.path().join("scene.bsq");
        std::fs::write(workspace.path().join("scene.hdr"),"ENVI\nsamples = 3\nlines = 2\nbands = 4\ndata type = 5\ninterleave = bsq\nbyte order = 0\ndata ignore value = -999\nwavelength = {0.45, 0.55, 0.65, 0.85}\nwavelength units = um\ndata gain values = {2, 0.1, 1, 1}\ndata offset values = {-1000, 1, 0, 0}\nmap info = {UTM, 1, 1, 500000, 5100000, 30, 30, 32, North, WGS-84}\n").unwrap();
        let values = [
            0.5_f64,
            2.,
            -999.,
            4.,
            5.,
            6.,
            10.,
            f64::NAN,
            12.,
            13.,
            14.,
            15.,
            -999.,
            -999.,
            -999.,
            -999.,
            -999.,
            -999.,
            20.,
            f64::INFINITY,
            22.,
            23.,
            f64::NEG_INFINITY,
            25.,
        ];
        std::fs::write(
            &path,
            values
                .into_iter()
                .flat_map(f64::to_le_bytes)
                .collect::<Vec<_>>(),
        )
        .unwrap();
        let file = File::open(&path).unwrap();
        (workspace, file)
    }
    fn request(bounds: [usize; 4]) -> SpectrumRequest {
        SpectrumRequest {
            path: "/scene/data".into(),
            pick: SpectrumPick::Image(bounds),
            encoding: ValueEncoding::Physical,
            max_bands: 100,
            max_cells: 100,
        }
    }

    #[test]
    fn spectrum_prisma_reads_normalized_native_radiance_and_coordinates() {
        let workspace = TempWorkspace::new("spectrum-prisma").unwrap();
        let path = workspace.path().join("scene.he5");
        prisma_fixture::fixture(&path);
        let bundled_path = workspace.path().join("scene.zip");
        prisma_fixture::bundle(&path, &bundled_path, &["scene.he5"]);
        for path in [&path, &bundled_path] {
            let file = File::open(path).unwrap();
            let source = "/PRISMA/HCO/VNIR/data";
            let mut req = request([0, 1, 0, 1]);
            req.path = source.into();
            let result = load_spectrum(&file, &req, &|| false).unwrap();
            assert_eq!(result.curves[0].wavelengths, [450., 550., 700.]);
            assert_eq!(result.curves[0].values, [Some(-2.), Some(0.), Some(-1.)]);
            assert_eq!(result.curves[0].counts, [1, 1, 1]);
            assert_eq!(result.curves[0].units.as_deref(), Some("W/m^2/sr/um"));
            req.path = DerivedRecipe::rgb(source, [2, 1, 0]).path();
            let rgb = load_spectrum(&file, &req, &|| false).unwrap();
            assert_eq!(rgb.curves[0].values, result.curves[0].values);
            let shape = file.dataset_info(source).unwrap().shape;
            let geo = file.geolocation(source).unwrap().unwrap();
            let map = load_map_data(
                &file,
                &MapLoadRequest::new(source, &shape, &geo, 6).time(Some(0)),
            )
            .unwrap();
            assert_eq!(map.points.len(), 6);
            let center = &map.points[0];
            assert_eq!([center.longitude, center.latitude], [10., 50.]);
            let projection = SpectrumProjection::Map {
                origin: [0., 0.],
                size: [1024., 512.],
                view: MapViewport {
                    center: [center.longitude, center.latitude],
                    zoom: 100.,
                },
            };
            let p = projection
                .project(center.longitude, center.latitude)
                .unwrap();
            req.pick = SpectrumPick::Geographic {
                geolocation: file.geolocation(&req.path).unwrap().unwrap(),
                projection,
                screen: [p[0], p[1], p[0], p[1]],
                pixel: true,
                radius: 1.,
            };
            let geographic = load_spectrum(&file, &req, &|| false).unwrap();
            assert_eq!(geographic.curves[0].values, result.curves[0].values);
            assert_eq!(
                file.geolocation(source).unwrap().unwrap().latitude,
                "/PRISMA/HCO/VNIR/latitude"
            );
            req.path = source.into();
            req.pick = SpectrumPick::Image([1, 2, 2, 3]);
            let missing = load_spectrum(&file, &req, &|| false).unwrap();
            assert_eq!(missing.curves[0].values[1], None);
            assert_eq!(missing.curves[0].counts[1], 0);
        }
    }

    #[test]
    fn spectrum_pixel_reads_calibrated_native_bands_and_retains_fill_collisions() {
        let (_workspace, file) = fixture();
        let result = load_spectrum(&file, &request([0, 1, 0, 1]), &|| false).unwrap();
        let c = &result.curves[0];
        assert_eq!(c.wavelengths, [450., 550., 650., 850.]);
        assert_eq!(c.values, [Some(-999.), Some(2.), None, Some(20.)]);
        assert_eq!(c.counts, [1, 1, 0, 1]);
        assert_eq!(result.bounds, [0, 1, 0, 1]);
        let mut stored = request([0, 1, 0, 1]);
        stored.encoding = ValueEncoding::Stored;
        let result = load_spectrum(&file, &stored, &|| false).unwrap();
        assert_eq!(
            result.curves[0].values,
            [Some(0.5), Some(10.), None, Some(20.)]
        );
        assert!(result.curves[0].units.is_none());
    }

    #[test]
    fn spectrum_area_means_exclude_each_bands_missing_and_nonfinite_values() {
        let (_workspace, file) = fixture();
        let data = load_spectrum(&file, &request([0, 2, 0, 3]), &|| false).unwrap();
        let c = &data.curves[0];
        assert_eq!(c.counts, [5, 5, 0, 4]);
        for (got, want) in c
            .values
            .iter()
            .zip([Some(-993.), Some(2.28), None, Some(22.5)])
        {
            match (got, want) {
                (Some(a), Some(b)) => assert!((a - b).abs() < 1e-10, "{a} != {b}"),
                (None, None) => {}
                _ => panic!("Unexpected band mean"),
            }
        }
        assert_eq!(data.csv_rows()[2].valid_count, 0);
        assert_eq!(data.csv_rows()[2].value, None);
    }

    #[test]
    fn spectrum_means_stay_finite_for_high_offset_and_extreme_values() {
        let workspace = TempWorkspace::new("spectrum-extremes").unwrap();
        let path = workspace.path().join("extreme.bsq");
        std::fs::write(
            workspace.path().join("extreme.hdr"),
            "ENVI\nsamples = 3\nlines = 1\nbands = 4\ndata type = 5\ninterleave = bsq\nbyte order = 0\nwavelength = {450, 550, 650, 850}\nwavelength units = nm\n",
        )
        .unwrap();
        let values = [
            f64::MAX,
            f64::MAX,
            f64::MAX,
            f64::MAX,
            -f64::MAX,
            f64::MAX,
            1e300,
            1e300,
            -1e300,
            1e16,
            1.0,
            1.0,
        ];
        std::fs::write(
            &path,
            values
                .into_iter()
                .flat_map(f64::to_le_bytes)
                .collect::<Vec<_>>(),
        )
        .unwrap();
        let file = File::open(&path).unwrap();
        let mut req = request([0, 1, 0, 3]);
        req.path = "/extreme/data".into();
        req.max_cells = 3;
        let data = load_spectrum(&file, &req, &|| false).unwrap();
        let curve = &data.curves[0];
        assert_eq!(curve.counts, [3, 3, 3, 3]);
        assert!(curve
            .values
            .iter()
            .all(|value| value.is_some_and(f64::is_finite)));
        assert_eq!(curve.values[0], Some(f64::MAX));
        let opposite_extremes = curve.values[1].unwrap();
        assert!((opposite_extremes - f64::MAX / 3.0).abs() <= f64::MAX / 3.0 * 1e-15);
        let extreme = curve.values[2].unwrap();
        assert!((extreme - 1e300 / 3.0).abs() <= 1e300 / 3.0 * 1e-15);
        let high_offset = curve.values[3].unwrap();
        assert!((high_offset - 1e16 / 3.0).abs() <= 1e16 / 3.0 * 1e-14);
    }

    #[test]
    fn spectrum_rgb_uses_all_original_bands_without_joint_rgb_mask_or_stretch() {
        let (_workspace, file) = fixture();
        let mut req = request([0, 1, 0, 1]);
        req.path = DerivedRecipe::rgb("/scene/data", [3, 1, 0]).path();
        let data = load_spectrum(&file, &req, &|| false).unwrap();
        assert_eq!(data.curves.len(), 1);
        assert_eq!(
            data.curves[0].values,
            [Some(-999.), Some(2.), None, Some(20.)]
        );
        assert_eq!(file.spectrum_sources(&req.path).unwrap(), ["/scene/data"]);
    }

    #[test]
    fn spectrum_limits_cancellation_and_wavelength_views_are_explicit() {
        let (_workspace, file) = fixture();
        assert_eq!(
            spectrum_support(&file, "/scene/data", 100),
            SpectrumSupport::Supported
        );
        assert!(matches!(
            spectrum_support(&file, "/scene/data", 3),
            SpectrumSupport::Unavailable(reason) if reason.contains("band limit")
        ));
        let mut req = request([0, 2, 0, 3]);
        req.max_cells = 5;
        assert!(load_spectrum(&file, &req, &|| false)
            .unwrap_err()
            .contains("limit"));
        req.max_cells = 6;
        req.max_bands = 3;
        assert!(load_spectrum(&file, &req, &|| false)
            .unwrap_err()
            .contains("band limit"));
        req.max_bands = 4;
        assert!(load_spectrum(&file, &req, &|| true)
            .unwrap_err()
            .contains("cancelled"));
        let calls = Cell::new(0);
        assert!(load_spectrum(&file, &req, &|| {
            calls.set(calls.get() + 1);
            calls.get() > 4
        })
        .unwrap_err()
        .contains("cancelled"));
        assert!(!spectrum_spatial_slice(
            &TableSlice {
                row_axis: Some(1),
                column_axis: 0,
                pinned: vec![0; 3]
            },
            &[4, 2, 3]
        ));
        assert!(spectrum_spatial_slice(
            &TableSlice {
                row_axis: Some(2),
                column_axis: 1,
                pinned: vec![0; 3]
            },
            &[4, 2, 3]
        ));
        assert_eq!(
            spectrum_image_bounds([1.2, 2.7], [0.2, 0.1], [2, 3]),
            Some([0, 2, 0, 3])
        );
        assert_eq!(spectrum_image_bounds([2.0, 1.0], [2.0, 1.0], [2, 3]), None);
    }

    #[test]
    fn spectrum_support_preflight_rejects_rank_three_cubes_without_wavelengths() {
        let workspace = TempWorkspace::new("spectrum-preflight").unwrap();
        let path = workspace.path().join("plain.bsq");
        std::fs::write(
            workspace.path().join("plain.hdr"),
            "ENVI\nsamples = 2\nlines = 2\nbands = 2\ndata type = 4\ninterleave = bsq\nbyte order = 0\n",
        )
        .unwrap();
        std::fs::write(
            &path,
            (0..8)
                .flat_map(|value| (value as f32).to_le_bytes())
                .collect::<Vec<_>>(),
        )
        .unwrap();
        let file = File::open(&path).unwrap();
        assert!(matches!(
            spectrum_support(&file, "/plain/data", 100),
            SpectrumSupport::Unavailable(reason) if reason.contains("wavelength")
        ));
    }

    #[test]
    fn spectrum_geographic_selection_resolves_native_centers_and_exact_area_counts() {
        let (_workspace, file) = fixture();
        let shape = file.dataset_info("/scene/data").unwrap().shape;
        let geo = file.geolocation("/scene/data").unwrap().unwrap();
        let points = load_map_data(
            &file,
            &MapLoadRequest::new("/scene/data", &shape, &geo, 6).time(Some(0)),
        )
        .unwrap();
        let center = &points.points[0];
        let projection = SpectrumProjection::Map {
            origin: [0., 0.],
            size: [1024., 512.],
            view: MapViewport {
                center: [center.longitude, center.latitude],
                zoom: 10000.,
            },
        };
        let p = projection
            .project(center.longitude, center.latitude)
            .unwrap();
        let mut req = request([0, 1, 0, 1]);
        req.pick = SpectrumPick::Geographic {
            geolocation: geo.clone(),
            projection: projection.clone(),
            screen: [p[0], p[1], p[0], p[1]],
            pixel: true,
            radius: 1.,
        };
        let data = load_spectrum(&file, &req, &|| false).unwrap();
        assert_eq!(data.bounds, [0, 1, 0, 1]);
        assert_eq!(data.curves[0].values[0], Some(-999.));
        req.pick = SpectrumPick::Geographic {
            geolocation: geo.clone(),
            projection: projection.clone(),
            screen: [p[0], p[1], p[0], p[1]],
            pixel: false,
            radius: 1.,
        };
        let data = load_spectrum(&file, &req, &|| false).unwrap();
        assert_eq!(data.bounds, [0, 1, 0, 1]);
        assert_eq!(data.curves[0].counts, [1, 1, 0, 1]);
        assert_eq!(
            data.curves[0].values,
            [Some(-999.), Some(2.), None, Some(20.)]
        );
        assert_eq!(data.markers, vec![[center.longitude, center.latitude]]);
        req.pick = SpectrumPick::Geographic {
            geolocation: geo.clone(),
            projection: projection.clone(),
            screen: [0., 0., 1024., 512.],
            pixel: false,
            radius: 1.,
        };
        let data = load_spectrum(&file, &req, &|| false).unwrap();
        assert_eq!(data.curves[0].counts, [5, 5, 0, 4]);
        assert_eq!(data.markers.len(), 6);
        let rgb = DerivedRecipe::rgb("/scene/data", [0, 1, 2]).path();
        let rgb_geo = file.geolocation(&rgb).unwrap().unwrap();
        let mut rgb_req = request([0, 1, 0, 1]);
        rgb_req.path = rgb;
        rgb_req.pick = SpectrumPick::Geographic {
            geolocation: rgb_geo,
            projection: projection.clone(),
            screen: [p[0], p[1], p[0], p[1]],
            pixel: true,
            radius: 1.,
        };
        let data = load_spectrum(&file, &rgb_req, &|| false).unwrap();
        assert_eq!(data.bounds, [0, 1, 0, 1]);
        assert_eq!(data.curves[0].values[0], Some(-999.));
        req.pick = SpectrumPick::Geographic {
            geolocation: geo,
            projection,
            screen: [-1000., -1000., -1000., -1000.],
            pixel: true,
            radius: 1.,
        };
        assert!(load_spectrum(&file, &req, &|| false)
            .unwrap_err()
            .contains("No native pixel centers"));
        let calls = Cell::new(0);
        assert!(load_spectrum(&file, &req, &|| {
            calls.set(calls.get() + 1);
            calls.get() > 4
        })
        .unwrap_err()
        .contains("cancelled"));
    }

    #[test]
    fn spectrum_rgb_projected_geolocation_maps_derived_axes_back_to_source_cube() {
        use hdf5_metno::types::VarLenAscii;
        let workspace = TempWorkspace::new("spectrum-projected-rgb").unwrap();
        let path = workspace.path().join("projected.h5");
        {
            let f = hdf5_metno::File::create(&path).unwrap();
            let text = |dataset: &hdf5_metno::Dataset, name: &str, value: &str| {
                dataset
                    .new_attr::<VarLenAscii>()
                    .create(name)
                    .unwrap()
                    .write_scalar(&VarLenAscii::from_ascii(value).unwrap())
                    .unwrap();
            };
            let wave = f
                .new_dataset_builder()
                .with_data(&[450., 550., 650.])
                .create("wavelength")
                .unwrap();
            text(&wave, "units", "nm");
            f.new_dataset_builder()
                .with_data(&[0., 1.])
                .create("row")
                .unwrap();
            f.new_dataset_builder()
                .with_data(&[0., 1., 2., 3.])
                .create("column")
                .unwrap();
            let easting = f
                .new_dataset_builder()
                .with_data(&[500_000., 500_100., 500_200., 500_300.])
                .create("easting")
                .unwrap();
            text(&easting, "standard_name", "projection_x_coordinate");
            text(&easting, "units", "m");
            let northing = f
                .new_dataset_builder()
                .with_data(&[1_000., 900.])
                .create("northing")
                .unwrap();
            text(&northing, "standard_name", "projection_y_coordinate");
            text(&northing, "units", "m");
            let crs = f.new_dataset::<u8>().create("crs").unwrap();
            text(&crs, "grid_mapping_name", "transverse_mercator");
            for (name, value) in [
                ("longitude_of_central_meridian", 3.0),
                ("false_easting", 500_000.0),
                ("scale_factor_at_central_meridian", 0.9996),
            ] {
                crs.new_attr::<f64>()
                    .create(name)
                    .unwrap()
                    .write_scalar(&value)
                    .unwrap();
            }
            let data = f
                .new_dataset::<f64>()
                .shape([3, 2, 4])
                .create("data")
                .unwrap();
            let values = [1., 2., 3., 4., 5., 6., 7., 8.]
                .into_iter()
                .chain([11., 12., 13., 14., 15., 16., 17., 18.])
                .chain([21., 22., 23., 24., 25., 26., 27., 28.])
                .collect::<Vec<_>>();
            data.write_raw(&values).unwrap();
            text(&data, "dimensions", "wavelength row column");
            text(&data, "coordinates", "northing easting");
            text(&data, "grid_mapping", "crs");
        }
        let mut file = File::open(&path).unwrap();
        let rgb = file
            .add_derived_view(DerivedRecipe::rgb("/data", [0, 1, 2]))
            .unwrap();
        let rgb_shape = file.dataset_info(&rgb).unwrap().shape;
        let mut canvas_geo = file.geolocation(&rgb).unwrap().unwrap();
        let projected = canvas_geo.projected.as_mut().unwrap();
        assert_eq!((projected.x_axis, projected.y_axis), (2, 1));
        projected.x_axis -= 1;
        projected.y_axis -= 1;
        assert_eq!((projected.x_axis, projected.y_axis), (1, 0));
        let map_shape = [rgb_shape[1], rgb_shape[2]];
        let map = load_map_data(
            &file,
            &MapLoadRequest::new(&rgb, &map_shape, &canvas_geo, 8),
        )
        .unwrap();
        let cells = map.source_cells.as_ref().unwrap();
        let index = cells
            .iter()
            .position(|cell| cell.row_start == 1 && cell.column_start == 2)
            .unwrap();
        let center = &map.points[index];
        let projection = SpectrumProjection::Map {
            origin: [0., 0.],
            size: [1024., 512.],
            view: MapViewport {
                center: [center.longitude, center.latitude],
                zoom: 10_000.,
            },
        };
        let p = projection
            .project(center.longitude, center.latitude)
            .unwrap();
        let mut req = request([1, 2, 2, 3]);
        req.path = rgb;
        req.pick = SpectrumPick::Geographic {
            geolocation: canvas_geo,
            projection,
            screen: [p[0], p[1], p[0], p[1]],
            pixel: true,
            radius: 1.,
        };
        let data = load_spectrum(&file, &req, &|| false).unwrap();
        assert_eq!(data.bounds, [1, 2, 2, 3]);
        assert_eq!(data.curves[0].values, [Some(7.), Some(17.), Some(27.)]);
    }

    #[test]
    fn spectrum_geographic_guards_reject_approximate_and_band_varying_coordinates() {
        use hdf5_metno::types::VarLenUnicode;
        let workspace = TempWorkspace::new("spectrum-geo-guards").unwrap();
        let path = workspace.path().join("guards.h5");
        {
            let f = hdf5_metno::File::create(&path).unwrap();
            let attr = |d: &hdf5_metno::Dataset, name: &str, value: &str| {
                d.new_attr::<VarLenUnicode>()
                    .create(name)
                    .unwrap()
                    .write_scalar(&value.parse::<VarLenUnicode>().unwrap())
                    .unwrap();
            };
            let wave = f
                .new_dataset_builder()
                .with_data(&[450., 550.])
                .create("wavelength")
                .unwrap();
            attr(&wave, "units", "nm");
            f.new_dataset_builder()
                .with_data(&[0.])
                .create("row")
                .unwrap();
            f.new_dataset_builder()
                .with_data(&[0., 1.])
                .create("column")
                .unwrap();
            for (name, approximate) in [("approx", true), ("clean", false)] {
                let d = f
                    .new_dataset::<f64>()
                    .shape([2, 1, 2])
                    .create(name)
                    .unwrap();
                d.write_raw(&[1., 2., 3., 4.]).unwrap();
                attr(&d, "dimensions", "wavelength row column");
                if approximate {
                    attr(&d, "geolocation_method", "Approximate product corners");
                }
            }
            let lat = f
                .new_dataset::<f64>()
                .shape([2, 1, 2])
                .create("lat")
                .unwrap();
            lat.write_raw(&[45., 45., 46., 46.]).unwrap();
            let lon = f
                .new_dataset::<f64>()
                .shape([2, 1, 2])
                .create("lon")
                .unwrap();
            lon.write_raw(&[10., 11., 10., 11.]).unwrap();
        }
        let file = File::open(&path).unwrap();
        let geo = Geolocation {
            latitude: "/lat".into(),
            longitude: "/lon".into(),
            latitude_bounds: None,
            longitude_bounds: None,
            projected: None,
            scan_direction: None,
            satellite: None,
            deduce_bounds: false,
            default_time: 0,
        };
        let projection = SpectrumProjection::Map {
            origin: [0., 0.],
            size: [1024., 512.],
            view: MapViewport::default(),
        };
        let mut req = request([0, 1, 0, 1]);
        req.max_cells = 10;
        req.pick = SpectrumPick::Geographic {
            geolocation: geo,
            projection,
            screen: [0., 0., 1024., 512.],
            pixel: true,
            radius: 10.,
        };
        req.path = "/approx".into();
        assert!(load_spectrum(&file, &req, &|| false)
            .unwrap_err()
            .contains("Approximate"));
        req.path = "/clean".into();
        assert!(load_spectrum(&file, &req, &|| false)
            .unwrap_err()
            .contains("Band-varying"));
    }

    #[test]
    fn spectrum_globe_picking_excludes_the_back_hemisphere() {
        let p = SpectrumProjection::Globe(GlobeProjection {
            center: [200., 200.],
            radius: 100.,
            yaw: 0.,
            pitch: 0.,
        });
        assert!(p.project(0., 0.).is_some());
        assert!(p.project(180., 0.).is_none());
    }

    #[test]
    fn spectrum_chunk_boundaries_preserve_native_values_and_counts() {
        let workspace = TempWorkspace::new("spectrum-chunks").unwrap();
        let width = READ_VALUES + 3;
        let path = workspace.path().join("wide.bsq");
        std::fs::write(workspace.path().join("wide.hdr"),format!("ENVI\nsamples = {width}\nlines = 1\nbands = 2\ndata type = 5\nwavelength = {{500, 700}}\nwavelength units = nm\n")).unwrap();
        let values = (0..width * 2)
            .map(|i| if i < width { i as f64 } else { 10. })
            .flat_map(f64::to_le_bytes)
            .collect::<Vec<_>>();
        std::fs::write(&path, values).unwrap();
        let file = File::open(&path).unwrap();
        let mut req = request([0, 1, 0, width]);
        req.path = "/wide/data".into();
        req.max_cells = width;
        let data = load_spectrum(&file, &req, &|| false).unwrap();
        assert_eq!(data.curves[0].counts, [width, width]);
        assert!((data.curves[0].values[0].unwrap() - (width - 1) as f64 / 2.).abs() < 1e-8);
        assert!((data.curves[0].values[1].unwrap() - 10.).abs() < 1e-10);
    }

    #[test]
    fn spectrum_cross_cube_curves_preserve_source_metadata_and_separate_bands() {
        use hdf5_metno::types::VarLenUnicode;
        let workspace = TempWorkspace::new("spectrum-cross-cube").unwrap();
        let path = workspace.path().join("cubes.h5");
        {
            let f = hdf5_metno::File::create(&path).unwrap();
            let attr = |d: &hdf5_metno::Dataset, name: &str, value: &str| {
                d.new_attr::<VarLenUnicode>()
                    .create(name)
                    .unwrap()
                    .write_scalar(&value.parse::<VarLenUnicode>().unwrap())
                    .unwrap();
            };
            let wave = f
                .new_dataset_builder()
                .with_data(&[450., 550., 850.])
                .create("wavelength")
                .unwrap();
            attr(&wave, "units", "nm");
            f.new_dataset_builder()
                .with_data(&[0.])
                .create("row")
                .unwrap();
            f.new_dataset_builder()
                .with_data(&[0., 1.])
                .create("column")
                .unwrap();
            for (name, offset) in [("a", 0.), ("b", 10.)] {
                let d = f
                    .new_dataset::<f64>()
                    .shape([3, 1, 2])
                    .create(name)
                    .unwrap();
                d.write_raw(&(1..=6).map(|v| v as f64 + offset).collect::<Vec<_>>())
                    .unwrap();
                attr(&d, "dimensions", "wavelength row column");
                attr(&d, "long_name", "Detector");
                attr(&d, "units", "1");
            }
        }
        let file = File::open(&path).unwrap();
        let recipe =
            DerivedRecipe::rgb_product("Cross cube", [("/a", 0), ("/b", 1), ("/a", 2)]).unwrap();
        let mut req = request([0, 1, 0, 2]);
        req.path = recipe.path();
        let data = load_spectrum(&file, &req, &|| false).unwrap();
        assert_eq!(file.spectrum_sources(&req.path).unwrap(), ["/a", "/b"]);
        assert_eq!(data.curves.len(), 2);
        assert_eq!(data.curves[0].label, "Detector [/a]");
        assert_eq!(data.curves[1].label, "Detector [/b]");
        assert_eq!(data.curves[0].values, [Some(1.5), Some(3.5), Some(5.5)]);
        assert_eq!(data.curves[1].values, [Some(11.5), Some(13.5), Some(15.5)]);
        assert!(data.curves.iter().all(|c| c.units.is_none()));
        assert_eq!(data.csv_rows().len(), 6);
        drop(file);
        {
            let f = hdf5_metno::File::open_rw(&path).unwrap();
            f.dataset("b")
                .unwrap()
                .attr("units")
                .unwrap()
                .write_scalar(&"W/m^2/sr/nm".parse::<VarLenUnicode>().unwrap())
                .unwrap();
        }
        let file = File::open(&path).unwrap();
        assert!(load_spectrum(&file, &req, &|| false)
            .unwrap_err()
            .contains("different units"));
        req.path = "/b".into();
        let data = load_spectrum(&file, &req, &|| false).unwrap();
        assert_eq!(data.curves[0].units.as_deref(), Some("W/m^2/sr/nm"));
        assert_eq!(data.curves[0].label, "Detector");
    }

    #[test]
    fn spectrum_marker_reservoir_is_bounded_and_representative() {
        let mut markers = Vec::new();
        for index in 0..2_000 {
            push_marker_sample(&mut markers, [index as f32, 0.0], index);
        }
        assert_eq!(markers.len(), MARKER_LIMIT);
        assert!(markers.iter().any(|marker| marker[0] > 1_500.0));
        assert!(markers.iter().any(|marker| marker[0] < 500.0));
    }
}
