//! Product-configured satellite geometry and swath-animation samples.
use super::*;

/// Optional format mapping for satellite geometry and per-pixel time.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SatelliteRule {
    pub group: String,
    pub time_group: String,
    pub delta_time: String,
    pub subsatellite_latitude: String,
    pub subsatellite_longitude: String,
    pub altitude: String,
    pub scanner_angle: String,
    pub solar_zenith_angle: String,
    pub solar_azimuth_angle: String,
    pub satellite_zenith_angle: String,
    pub satellite_azimuth_angle: String,
    pub angle_sample_index: usize,
    pub time_reference_attribute: String,
    pub coverage_start_attribute: String,
    pub coverage_end_attribute: String,
}

impl SatelliteRule {
    pub fn is_configured(&self) -> bool {
        !self.delta_time.trim().is_empty()
            && !self.subsatellite_latitude.trim().is_empty()
            && !self.subsatellite_longitude.trim().is_empty()
            && !self.altitude.trim().is_empty()
    }
}

/// Resolved dataset paths used by the globe's satellite animation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SatelliteGeometry {
    pub pixel_latitude: String,
    pub pixel_longitude: String,
    pub delta_time: String,
    pub subsatellite_latitude: String,
    pub subsatellite_longitude: String,
    pub altitude: String,
    pub scanner_angle: Option<String>,
    pub solar_zenith_angle: Option<String>,
    pub solar_azimuth_angle: Option<String>,
    pub satellite_zenith_angle: Option<String>,
    pub satellite_azimuth_angle: Option<String>,
    pub angle_sample_index: usize,
    pub time_reference_attribute: Option<String>,
    pub coverage_start_attribute: Option<String>,
    pub coverage_end_attribute: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SatelliteSample {
    pub scanline: usize,
    pub pixel: usize,
    pub time_seconds: f64,
    pub source_time: f64,
    pub pixel_latitude: f32,
    pub pixel_longitude: f32,
    pub subsatellite_latitude: f32,
    pub subsatellite_longitude: f32,
    pub altitude: f64,
    pub scanner_angle: Option<f32>,
    pub solar_zenith_angle: Option<f32>,
    pub solar_azimuth_angle: Option<f32>,
    pub satellite_zenith_angle: Option<f32>,
    pub satellite_azimuth_angle: Option<f32>,
}

/// Presentation sampling; every retained observation still comes from the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SatelliteSampling {
    #[default]
    UniformTime,
    ScanSweep {
        steps: usize,
        scanlines: usize,
    },
}

struct SweepSampler {
    rows: usize,
    columns: usize,
    steps: usize,
    sweeps: usize,
    slots: Vec<Option<(u128, SatelliteSample)>>,
}

impl SweepSampler {
    fn new(
        rows: usize,
        columns: usize,
        budget: usize,
        steps: usize,
        scanlines: usize,
    ) -> Result<Self> {
        if steps == 0 || scanlines == 0 {
            return Err(error(
                "Satellite sweep steps and scanlines must be positive",
            ));
        }
        let steps = steps.min(columns).min(budget);
        let sweeps = rows.div_ceil(scanlines).min(budget / steps).max(1);
        Ok(Self {
            rows,
            columns,
            steps,
            sweeps,
            slots: vec![None; steps * sweeps],
        })
    }

    fn push(&mut self, sample: SatelliteSample) {
        let sweep = (sample.scanline as u128 * self.sweeps as u128 / self.rows as u128) as usize;
        let phase = (sample.pixel as u128 * self.steps as u128 / self.columns as u128) as usize;
        let start = (sweep as u128 * self.rows as u128).div_ceil(self.sweeps as u128) as usize;
        let end = ((sweep + 1) as u128 * self.rows as u128).div_ceil(self.sweeps as u128) as usize;
        let (row, column) = if self.steps == 1 {
            ((start + end - 1) / 2, self.columns / 2)
        } else {
            (
                start
                    + (phase as u128 * (end - start - 1) as u128 / (self.steps - 1) as u128)
                        as usize,
                (phase as u128 * (self.columns - 1) as u128 / (self.steps - 1) as u128) as usize,
            )
        };
        let score = sample.scanline.abs_diff(row) as u128 * self.columns as u128
            + sample.pixel.abs_diff(column) as u128;
        let slot = &mut self.slots[sweep * self.steps + phase];
        if slot.as_ref().is_none_or(|(current, _)| score < *current) {
            *slot = Some((score, sample));
        }
    }

    fn finish(self) -> Vec<SatelliteSample> {
        self.slots
            .into_iter()
            .flatten()
            .map(|(_, sample)| sample)
            .collect()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct SatelliteTrack {
    pub sampling: SatelliteSampling,
    pub solar_zenith_units: Option<String>,
    pub solar_azimuth_units: Option<String>,
    pub satellite_zenith_units: Option<String>,
    pub satellite_azimuth_units: Option<String>,
    pub samples: Vec<SatelliteSample>,
    pub valid_sample_count: usize,
    pub sampled: bool,
    pub time_reference: Option<String>,
    pub coverage_start: Option<String>,
    pub coverage_end: Option<String>,
    pub altitude_units: Option<String>,
    pub time_units: Option<String>,
    pub angle_units: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SpatialCoverage {
    PerPixel,
    PerScanline,
    PerColumn,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct VariableLayout {
    prefix_len: usize,
    angle_tail: bool,
    coverage: SpatialCoverage,
}

pub fn satellite_spatial_dimensions(observation_shape: &[usize]) -> Option<(usize, usize)> {
    match observation_shape {
        [rows, columns] => Some((*rows, *columns)),
        [_, rows, columns] | [_, rows, columns, _] => Some((*rows, *columns)),
        _ => None,
    }
}

fn variable_layout(
    shape: &[usize],
    observation_shape: &[usize],
    angle: bool,
    sample_index: usize,
) -> Option<VariableLayout> {
    let (rows, columns) = satellite_spatial_dimensions(observation_shape)?;
    let spatial = [rows, columns];
    if shape.len() >= spatial.len() && shape.ends_with(&spatial) {
        return Some(VariableLayout {
            prefix_len: shape.len() - spatial.len(),
            angle_tail: false,
            coverage: SpatialCoverage::PerPixel,
        });
    }
    if angle && shape.len() > spatial.len() {
        let sample_count = *shape.last()?;
        if sample_count > sample_index && shape[..shape.len() - 1].ends_with(&spatial) {
            return Some(VariableLayout {
                prefix_len: shape.len() - 1 - spatial.len(),
                angle_tail: true,
                coverage: SpatialCoverage::PerPixel,
            });
        }
    }
    let scanline = [rows];
    if angle && shape.len() > scanline.len() {
        let sample_count = *shape.last()?;
        if sample_count > sample_index && shape[..shape.len() - 1].ends_with(&scanline) {
            return Some(VariableLayout {
                prefix_len: shape.len() - 1 - scanline.len(),
                angle_tail: true,
                coverage: SpatialCoverage::PerScanline,
            });
        }
    }
    if shape.ends_with(&scanline) {
        return Some(VariableLayout {
            prefix_len: shape.len() - scanline.len(),
            angle_tail: false,
            coverage: SpatialCoverage::PerScanline,
        });
    }
    let column = [columns];
    if angle && shape.len() > column.len() {
        let sample_count = *shape.last()?;
        if sample_count > sample_index && shape[..shape.len() - 1].ends_with(&column) {
            return Some(VariableLayout {
                prefix_len: shape.len() - 1 - column.len(),
                angle_tail: true,
                coverage: SpatialCoverage::PerColumn,
            });
        }
    }
    if shape.ends_with(&column) {
        return Some(VariableLayout {
            prefix_len: shape.len() - column.len(),
            angle_tail: false,
            coverage: SpatialCoverage::PerColumn,
        });
    }
    None
}

/// True when a satellite geometry variable has a supported spatial layout.
pub(crate) fn satellite_variable_shape_supported(
    shape: &[usize],
    observation_shape: &[usize],
    angle: bool,
    sample_index: usize,
) -> bool {
    variable_layout(shape, observation_shape, angle, sample_index).is_some()
}

fn read_layout(
    file: &File,
    path: &str,
    observation_shape: &[usize],
    angle: bool,
    sample_index: usize,
) -> Result<VariableLayout> {
    let shape = file.dataset_info(path)?.shape;
    variable_layout(&shape, observation_shape, angle, sample_index).ok_or_else(|| {
        error(format!(
            "satellite variable {path} shape {shape:?} is incompatible with observation shape {observation_shape:?}"
        ))
    })
}

fn read_tile(
    file: &File,
    path: &str,
    layout: VariableLayout,
    row_start: usize,
    rows: usize,
    column_start: usize,
    columns: usize,
    sample_index: usize,
) -> Result<Region> {
    let mut start = vec![0usize; layout.prefix_len];
    let mut count = vec![1usize; layout.prefix_len];
    match layout.coverage {
        SpatialCoverage::PerPixel => {
            start.extend([row_start, column_start]);
            count.extend([rows, columns]);
        }
        SpatialCoverage::PerScanline => {
            start.push(row_start);
            count.push(rows);
        }
        SpatialCoverage::PerColumn => {
            start.push(column_start);
            count.push(columns);
        }
    }
    if layout.angle_tail {
        start.push(sample_index);
        count.push(1);
    }
    let region = file.region(path, &start, &count)?;
    expand_tile(region, rows, columns, layout.coverage)
}

fn expand_tile(
    region: Region,
    rows: usize,
    columns: usize,
    coverage: SpatialCoverage,
) -> Result<Region> {
    let expected = match coverage {
        SpatialCoverage::PerPixel => rows.saturating_mul(columns),
        SpatialCoverage::PerScanline => rows,
        SpatialCoverage::PerColumn => columns,
    };
    if region.data.len() != expected {
        return Err(error(format!(
            "satellite tile has {} values, expected {expected} for {coverage:?}",
            region.data.len()
        )));
    }
    if coverage == SpatialCoverage::PerPixel {
        return Ok(Region {
            data: region.data,
            shape: vec![rows, columns],
            fill_value: region.fill_value,
            missing: region.missing,
        });
    }
    let mut data = Vec::with_capacity(rows.saturating_mul(columns));
    let mut missing = region
        .missing
        .as_ref()
        .map(|_| Vec::with_capacity(rows.saturating_mul(columns)));
    match coverage {
        SpatialCoverage::PerScanline => {
            for (index, &value) in region.data.iter().enumerate() {
                data.extend(std::iter::repeat(value).take(columns));
                if let (Some(expanded), Some(source)) = (&mut missing, &region.missing) {
                    expanded.extend(std::iter::repeat(source[index]).take(columns));
                }
            }
        }
        SpatialCoverage::PerColumn => {
            for _ in 0..rows {
                data.extend_from_slice(&region.data);
                if let (Some(expanded), Some(source)) = (&mut missing, &region.missing) {
                    expanded.extend_from_slice(source);
                }
            }
        }
        SpatialCoverage::PerPixel => unreachable!(),
    }
    Ok(Region {
        data,
        shape: vec![rows, columns],
        fill_value: region.fill_value,
        missing,
    })
}

fn read_text_attribute(file: &File, path: &str, name: &str) -> Option<String> {
    file.attributes(path)
        .ok()?
        .into_iter()
        .find(|attribute| attribute.name == name)
        .map(|attribute| {
            attribute
                .value
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
        })
        .filter(|value| !value.is_empty())
}

fn root_text_attribute(attributes: &[AttributeValue], name: Option<&str>) -> Option<String> {
    let name = name?.trim();
    if name.is_empty() {
        return None;
    }
    attributes
        .iter()
        .find(|attribute| attribute.name == name)
        .map(|attribute| {
            attribute
                .value
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
        })
        .filter(|value| !value.is_empty())
}

fn time_unit_seconds(units: Option<&str>) -> f64 {
    let units = units.unwrap_or("s").trim().to_ascii_lowercase();
    let unit = units.split_whitespace().next().unwrap_or("s");
    match unit {
        "ns" | "nsec" | "nsecs" | "nanosecond" | "nanoseconds" => 1e-9,
        "us" | "usec" | "usecs" | "microsecond" | "microseconds" | "µs" | "μs" => 1e-6,
        "ms" | "msec" | "msecs" | "millisecond" | "milliseconds" => 1e-3,
        "s" | "sec" | "secs" | "second" | "seconds" => 1.0,
        "min" | "mins" | "minute" | "minutes" => 60.0,
        "h" | "hr" | "hrs" | "hour" | "hours" => 3600.0,
        "d" | "day" | "days" => 86_400.0,
        _ => 1.0,
    }
}

fn reservoir_hash(sequence: usize) -> u64 {
    let mut value = (sequence as u64).wrapping_add(0x9e37_79b9_7f4a_7c15);
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    value ^ (value >> 31)
}

fn push_bounded(
    samples: &mut Vec<SatelliteSample>,
    sample: SatelliteSample,
    max_samples: usize,
    sequence: usize,
) {
    if samples.len() < max_samples {
        samples.push(sample);
        return;
    }
    if sequence == 0 {
        return;
    }
    let slot = (reservoir_hash(sequence) % sequence as u64) as usize;
    if slot < samples.len() {
        samples[slot] = sample;
    }
}

/// Read valid satellite-animation samples using bounded spatial tiles.
///
/// Fill values, incomplete positions, and non-positive satellite altitudes are
/// excluded. Real time, altitude, position, and angle values are retained;
/// when the sample budget is exceeded, deterministic reservoir sampling keeps a
/// uniform subset across the whole track. Playback only chooses the nearest
/// stored sample and never interpolates.
pub fn read_satellite_track(
    file: &File,
    observation_shape: &[usize],
    geometry: &SatelliteGeometry,
    max_samples: usize,
    cancelled: &dyn Fn() -> bool,
) -> Result<SatelliteTrack> {
    read_satellite_track_with_sampling(
        file,
        observation_shape,
        geometry,
        max_samples,
        SatelliteSampling::UniformTime,
        cancelled,
    )
}

pub fn read_satellite_track_with_sampling(
    file: &File,
    observation_shape: &[usize],
    geometry: &SatelliteGeometry,
    max_samples: usize,
    sampling: SatelliteSampling,
    cancelled: &dyn Fn() -> bool,
) -> Result<SatelliteTrack> {
    read_track(
        file,
        observation_shape,
        geometry,
        max_samples,
        sampling,
        None,
        cancelled,
    )
}

/// Fetch exactly one source observation, independently of animation sampling.
/// Invalid required geometry returns an error; no nearby pixel is substituted.
pub fn read_satellite_observation(
    file: &File,
    observation_shape: &[usize],
    geometry: &SatelliteGeometry,
    scanline: usize,
    pixel: usize,
    cancelled: &dyn Fn() -> bool,
) -> Result<SatelliteTrack> {
    let (rows, columns) = satellite_spatial_dimensions(observation_shape)
        .ok_or_else(|| error("Satellite observation requires spatial dimensions"))?;
    if scanline >= rows || pixel >= columns {
        return Err(error(format!(
            "Satellite indices out of bounds: scanline must be below {rows}, pixel below {columns}"
        )));
    }
    read_track(
        file,
        observation_shape,
        geometry,
        1,
        SatelliteSampling::UniformTime,
        Some((scanline, pixel)),
        cancelled,
    )
}

fn read_track(
    file: &File,
    observation_shape: &[usize],
    geometry: &SatelliteGeometry,
    max_samples: usize,
    sampling: SatelliteSampling,
    exact: Option<(usize, usize)>,
    cancelled: &dyn Fn() -> bool,
) -> Result<SatelliteTrack> {
    if observation_shape.iter().any(|&size| size == 0) {
        return Err(error(
            "satellite animation requires a non-empty spatial observation",
        ));
    }
    let (rows, full_columns) = satellite_spatial_dimensions(observation_shape)
        .ok_or_else(|| error("satellite animation requires a 2D-4D observation shape"))?;
    let columns = if exact.is_some() { 1 } else { full_columns };
    let column_start = exact.map_or(0, |(_, pixel)| pixel);
    if columns > REGION_VALUE_LIMIT {
        return Err(error(format!(
            "satellite spatial width {columns} exceeds the single-read limit of {REGION_VALUE_LIMIT} values"
        )));
    }
    let max_samples = max_samples.max(1);
    let sample_index = geometry.angle_sample_index;

    let pixel_latitude = read_layout(
        file,
        &geometry.pixel_latitude,
        observation_shape,
        false,
        sample_index,
    )?;
    let pixel_longitude = read_layout(
        file,
        &geometry.pixel_longitude,
        observation_shape,
        false,
        sample_index,
    )?;
    let delta_time = read_layout(
        file,
        &geometry.delta_time,
        observation_shape,
        false,
        sample_index,
    )?;
    let subsatellite_latitude = read_layout(
        file,
        &geometry.subsatellite_latitude,
        observation_shape,
        false,
        sample_index,
    )?;
    let subsatellite_longitude = read_layout(
        file,
        &geometry.subsatellite_longitude,
        observation_shape,
        false,
        sample_index,
    )?;
    let altitude = read_layout(
        file,
        &geometry.altitude,
        observation_shape,
        false,
        sample_index,
    )?;
    let optional_layout = |path: &Option<String>| -> Result<Option<(String, VariableLayout)>> {
        path.as_deref()
            .filter(|path| !path.is_empty())
            .map(|path| {
                Ok((
                    path.to_owned(),
                    read_layout(file, path, observation_shape, true, sample_index)?,
                ))
            })
            .transpose()
    };
    let scanner_angle = optional_layout(&geometry.scanner_angle)?;
    let solar_zenith_angle = optional_layout(&geometry.solar_zenith_angle)?;
    let solar_azimuth_angle = optional_layout(&geometry.solar_azimuth_angle)?;
    let satellite_zenith_angle = optional_layout(&geometry.satellite_zenith_angle)?;
    let satellite_azimuth_angle = optional_layout(&geometry.satellite_azimuth_angle)?;

    let time_units = read_text_attribute(file, &geometry.delta_time, "units");
    let altitude_units = read_text_attribute(file, &geometry.altitude, "units");
    let angle_units = [
        geometry.scanner_angle.as_deref(),
        geometry.solar_zenith_angle.as_deref(),
        geometry.solar_azimuth_angle.as_deref(),
        geometry.satellite_zenith_angle.as_deref(),
        geometry.satellite_azimuth_angle.as_deref(),
    ]
    .into_iter()
    .flatten()
    .find_map(|path| read_text_attribute(file, path, "units"));
    let root_attributes = file.attributes("/").unwrap_or_default();
    let time_reference = root_text_attribute(
        &root_attributes,
        geometry.time_reference_attribute.as_deref(),
    );
    let coverage_start = root_text_attribute(
        &root_attributes,
        geometry.coverage_start_attribute.as_deref(),
    );
    let coverage_end =
        root_text_attribute(&root_attributes, geometry.coverage_end_attribute.as_deref());

    let rows_per_tile = (REGION_VALUE_LIMIT / columns.max(1)).max(1).min(rows);
    let time_scale = time_unit_seconds(time_units.as_deref());
    let mut samples = Vec::new();
    let mut sweep = match sampling {
        SatelliteSampling::UniformTime => None,
        SatelliteSampling::ScanSweep { steps, scanlines } => Some(SweepSampler::new(
            rows,
            columns,
            max_samples,
            steps,
            scanlines,
        )?),
    };
    let mut valid_sample_count = 0usize;
    let first_row = exact.map_or(0, |(row, _)| row);
    let end_row = exact.map_or(rows, |(row, _)| row + 1);
    for row_start in (first_row..end_row).step_by(rows_per_tile) {
        if cancelled() {
            return Err(error("Satellite animation request cancelled"));
        }
        let tile_rows = (end_row - row_start).min(rows_per_tile);
        let pixel_latitude_tile = read_tile(
            file,
            &geometry.pixel_latitude,
            pixel_latitude,
            row_start,
            tile_rows,
            column_start,
            columns,
            sample_index,
        )?;
        let pixel_longitude_tile = read_tile(
            file,
            &geometry.pixel_longitude,
            pixel_longitude,
            row_start,
            tile_rows,
            column_start,
            columns,
            sample_index,
        )?;
        let delta_time_tile = read_tile(
            file,
            &geometry.delta_time,
            delta_time,
            row_start,
            tile_rows,
            column_start,
            columns,
            sample_index,
        )?;
        let subsatellite_latitude_tile = read_tile(
            file,
            &geometry.subsatellite_latitude,
            subsatellite_latitude,
            row_start,
            tile_rows,
            column_start,
            columns,
            sample_index,
        )?;
        let subsatellite_longitude_tile = read_tile(
            file,
            &geometry.subsatellite_longitude,
            subsatellite_longitude,
            row_start,
            tile_rows,
            column_start,
            columns,
            sample_index,
        )?;
        let altitude_tile = read_tile(
            file,
            &geometry.altitude,
            altitude,
            row_start,
            tile_rows,
            column_start,
            columns,
            sample_index,
        )?;
        let scanner_tile = scanner_angle.as_ref().map(|(path, layout)| {
            read_tile(
                file,
                path,
                *layout,
                row_start,
                tile_rows,
                column_start,
                columns,
                sample_index,
            )
        });
        let solar_zenith_tile = solar_zenith_angle.as_ref().map(|(path, layout)| {
            read_tile(
                file,
                path,
                *layout,
                row_start,
                tile_rows,
                column_start,
                columns,
                sample_index,
            )
        });
        let solar_azimuth_tile = solar_azimuth_angle.as_ref().map(|(path, layout)| {
            read_tile(
                file,
                path,
                *layout,
                row_start,
                tile_rows,
                column_start,
                columns,
                sample_index,
            )
        });
        let satellite_zenith_tile = satellite_zenith_angle.as_ref().map(|(path, layout)| {
            read_tile(
                file,
                path,
                *layout,
                row_start,
                tile_rows,
                column_start,
                columns,
                sample_index,
            )
        });
        let satellite_azimuth_tile = satellite_azimuth_angle.as_ref().map(|(path, layout)| {
            read_tile(
                file,
                path,
                *layout,
                row_start,
                tile_rows,
                column_start,
                columns,
                sample_index,
            )
        });
        let scanner_tile = scanner_tile.transpose()?;
        let solar_zenith_tile = solar_zenith_tile.transpose()?;
        let solar_azimuth_tile = solar_azimuth_tile.transpose()?;
        let satellite_zenith_tile = satellite_zenith_tile.transpose()?;
        let satellite_azimuth_tile = satellite_azimuth_tile.transpose()?;

        let values = tile_rows.saturating_mul(columns);
        for local in 0..values {
            if local % 4096 == 0 && cancelled() {
                return Err(error("Satellite animation request cancelled"));
            }
            let Some(source_time) = delta_time_tile.finite_at(local) else {
                continue;
            };
            let Some(altitude_value) = altitude_tile
                .finite_at(local)
                .filter(|value| value.is_finite() && *value > 0.0)
            else {
                continue;
            };
            let Some(subsatellite_lat) = subsatellite_latitude_tile
                .finite_at(local)
                .filter(|value| (-90.0..=90.0).contains(value))
            else {
                continue;
            };
            let Some(subsatellite_lon) = subsatellite_longitude_tile
                .finite_at(local)
                .filter(|value| value.is_finite())
            else {
                continue;
            };
            let Some(pixel_lat) = pixel_latitude_tile
                .finite_at(local)
                .filter(|value| (-90.0..=90.0).contains(value))
            else {
                continue;
            };
            let Some(pixel_lon) = pixel_longitude_tile
                .finite_at(local)
                .filter(|value| value.is_finite())
            else {
                continue;
            };
            let angle = |region: &Option<Region>| {
                region
                    .as_ref()
                    .and_then(|region| region.finite_at(local))
                    .map(|value| value as f32)
            };
            let time_seconds = source_time * time_scale;
            if !time_seconds.is_finite() {
                continue;
            }
            valid_sample_count = valid_sample_count.saturating_add(1);
            let sample = SatelliteSample {
                scanline: row_start + local / columns,
                pixel: column_start + local % columns,
                time_seconds,
                source_time,
                pixel_latitude: pixel_lat as f32,
                pixel_longitude: pixel_lon as f32,
                subsatellite_latitude: subsatellite_lat as f32,
                subsatellite_longitude: subsatellite_lon as f32,
                altitude: altitude_value,
                scanner_angle: angle(&scanner_tile),
                solar_zenith_angle: angle(&solar_zenith_tile),
                solar_azimuth_angle: angle(&solar_azimuth_tile),
                satellite_zenith_angle: angle(&satellite_zenith_tile),
                satellite_azimuth_angle: angle(&satellite_azimuth_tile),
            };
            if let Some(sweep) = &mut sweep {
                sweep.push(sample);
            } else {
                push_bounded(&mut samples, sample, max_samples, valid_sample_count);
            }
        }
    }
    if let Some(sweep) = sweep {
        samples = sweep.finish();
    }
    if samples.is_empty() {
        return Err(error(
            "No valid satellite samples contain finite time, position, and positive altitude",
        ));
    }
    if sampling == SatelliteSampling::UniformTime {
        samples.sort_by(|left, right| {
            left.time_seconds
                .total_cmp(&right.time_seconds)
                .then_with(|| left.scanline.cmp(&right.scanline))
                .then_with(|| left.pixel.cmp(&right.pixel))
        });
    }
    Ok(SatelliteTrack {
        sampling,
        solar_zenith_units: geometry
            .solar_zenith_angle
            .as_deref()
            .and_then(|path| read_text_attribute(file, path, "units")),
        solar_azimuth_units: geometry
            .solar_azimuth_angle
            .as_deref()
            .and_then(|path| read_text_attribute(file, path, "units")),
        satellite_zenith_units: geometry
            .satellite_zenith_angle
            .as_deref()
            .and_then(|path| read_text_attribute(file, path, "units")),
        satellite_azimuth_units: geometry
            .satellite_azimuth_angle
            .as_deref()
            .and_then(|path| read_text_attribute(file, path, "units")),
        sampled: valid_sample_count > samples.len(),
        samples,
        valid_sample_count,
        time_reference,
        coverage_start,
        coverage_end,
        altitude_units,
        time_units,
        angle_units,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

    fn gome2_geometry() -> SatelliteGeometry {
        let band = "/MODE_NADIR/BAND_3";
        SatelliteGeometry {
            pixel_latitude: format!("{band}/GEODATA/latitude"),
            pixel_longitude: format!("{band}/GEODATA/longitude"),
            delta_time: format!("{band}/OBSERVATIONS/delta_time"),
            subsatellite_latitude: format!("{band}/GEODATA/latitude_subsatellite"),
            subsatellite_longitude: format!("{band}/GEODATA/longitude_subsatellite"),
            altitude: format!("{band}/GEODATA/satellite_altitude"),
            scanner_angle: Some(format!("{band}/GEODATA/scanner_angle")),
            solar_zenith_angle: Some(format!("{band}/GEODATA/solar_zenith_angle")),
            solar_azimuth_angle: Some(format!("{band}/GEODATA/solar_azimuth_angle")),
            satellite_zenith_angle: Some(format!("{band}/GEODATA/satellite_zenith_angle")),
            satellite_azimuth_angle: Some(format!("{band}/GEODATA/satellite_azimuth_angle")),
            angle_sample_index: 1,
            time_reference_attribute: Some("time_reference".into()),
            coverage_start_attribute: Some("time_coverage_start".into()),
            coverage_end_attribute: Some("time_coverage_end".into()),
        }
    }

    fn synthetic_satellite_sample(scanline: usize) -> SatelliteSample {
        SatelliteSample {
            scanline,
            pixel: 0,
            time_seconds: scanline as f64,
            source_time: scanline as f64,
            pixel_latitude: 0.0,
            pixel_longitude: 0.0,
            subsatellite_latitude: 0.0,
            subsatellite_longitude: 0.0,
            altitude: 800_000.0,
            scanner_angle: None,
            solar_zenith_angle: None,
            solar_azimuth_angle: None,
            satellite_zenith_angle: None,
            satellite_azimuth_angle: None,
        }
    }

    #[test]
    fn gome2_satellite_track_keeps_real_values_and_filters_invalid_altitudes() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/satellite/gome2_band3_20130106_gome.nc");
        let file = File::open(&path).unwrap();
        let shape = file
            .dataset_info("/MODE_NADIR/BAND_3/OBSERVATIONS/radiance")
            .unwrap()
            .shape;
        let track =
            read_satellite_track(&file, &shape, &gome2_geometry(), 50_000, &|| false).unwrap();
        assert_eq!(track.altitude_units.as_deref(), Some("m"));
        assert_eq!(track.time_units.as_deref(), Some("s"));
        assert_eq!(track.angle_units.as_deref(), Some("degree"));
        assert_eq!(
            track.time_reference.as_deref(),
            Some("2013-01-06T00:00:00.000Z")
        );
        assert!(track.samples.len() > 10_000);
        assert!(!track.sampled);
        assert!(track.samples.iter().all(|sample| sample.altitude > 0.0));
        assert!(track
            .samples
            .windows(2)
            .all(|pair| pair[0].time_seconds <= pair[1].time_seconds));
        let middle = track
            .samples
            .iter()
            .find(|sample| sample.scanline == 312 && sample.pixel == 30)
            .unwrap();
        assert!((middle.altitude - 829_422.0).abs() < 1_000.0);
        assert!((middle.source_time - 38_000.0).abs() < 1_000.0);
        assert!(middle.scanner_angle.is_some());
        assert!(middle.solar_zenith_angle.is_some());
        assert!(middle.satellite_zenith_angle.is_some());
    }

    #[test]
    fn satellite_layouts_accept_per_pixel_scanline_and_column_shapes() {
        let observation = [1, 4, 3, 2];
        assert_eq!(
            variable_layout(&[1, 4, 3], &observation, false, 0),
            Some(VariableLayout {
                prefix_len: 1,
                angle_tail: false,
                coverage: SpatialCoverage::PerPixel,
            })
        );
        assert_eq!(
            variable_layout(&[1, 4], &observation, false, 0),
            Some(VariableLayout {
                prefix_len: 1,
                angle_tail: false,
                coverage: SpatialCoverage::PerScanline,
            })
        );
        assert_eq!(
            variable_layout(&[1, 3], &observation, false, 0),
            Some(VariableLayout {
                prefix_len: 1,
                angle_tail: false,
                coverage: SpatialCoverage::PerColumn,
            })
        );
        assert_eq!(
            variable_layout(&[1, 4, 2], &observation, true, 1),
            Some(VariableLayout {
                prefix_len: 1,
                angle_tail: true,
                coverage: SpatialCoverage::PerScanline,
            })
        );
        assert_eq!(
            variable_layout(&[1, 4, 3, 2], &observation, true, 1),
            Some(VariableLayout {
                prefix_len: 1,
                angle_tail: true,
                coverage: SpatialCoverage::PerPixel,
            })
        );
        assert_eq!(variable_layout(&[1, 2], &observation, false, 0), None);
    }

    #[test]
    fn satellite_tiles_broadcast_scanline_and_column_values() {
        let expanded = expand_tile(
            Region {
                data: vec![10.0, 20.0],
                shape: vec![1, 2],
                fill_value: Some(20.0),
                missing: Some(vec![false, true]),
            },
            2,
            3,
            SpatialCoverage::PerScanline,
        )
        .unwrap();
        assert_eq!(expanded.shape, [2, 3]);
        assert_eq!(expanded.data, [10.0, 10.0, 10.0, 20.0, 20.0, 20.0]);
        assert_eq!(
            expanded.missing,
            Some(vec![false, false, false, true, true, true])
        );

        let expanded = expand_tile(
            Region {
                data: vec![1.0, 2.0, 3.0],
                shape: vec![1, 3],
                fill_value: None,
                missing: None,
            },
            2,
            3,
            SpatialCoverage::PerColumn,
        )
        .unwrap();
        assert_eq!(expanded.shape, [2, 3]);
        assert_eq!(expanded.data, [1.0, 2.0, 3.0, 1.0, 2.0, 3.0]);
    }

    #[test]
    fn satellite_time_units_parse_cf_style_units() {
        assert_eq!(
            time_unit_seconds(Some("milliseconds since 2026-01-30 00:00:00")),
            0.001
        );
        assert_eq!(
            time_unit_seconds(Some("microseconds since 2026-01-30 00:00:00")),
            1e-6
        );
        assert_eq!(
            time_unit_seconds(Some("seconds since 1970-01-01 00:00:00Z")),
            1.0
        );
        assert_eq!(time_unit_seconds(Some("minutes since 2024-01-01")), 60.0);
        assert_eq!(time_unit_seconds(Some("hours since 2024-01-01")), 3600.0);
        assert_eq!(time_unit_seconds(Some("days since 2024-01-01")), 86_400.0);
        assert_eq!(time_unit_seconds(None), 1.0);
    }

    #[test]
    fn satellite_reservoir_sampling_spans_the_whole_track() {
        let max_samples = 1_000;
        let total = 100_000;
        let mut samples = Vec::new();
        for index in 0..total {
            push_bounded(
                &mut samples,
                synthetic_satellite_sample(index),
                max_samples,
                index + 1,
            );
        }
        assert_eq!(samples.len(), max_samples);
        let mut scanlines: Vec<_> = samples.iter().map(|sample| sample.scanline).collect();
        scanlines.sort_unstable();
        let mut bins = [0usize; 10];
        for &scanline in &scanlines {
            bins[scanline * 10 / total] += 1;
        }
        assert!(
            bins.iter().all(|&count| (50..=150).contains(&count)),
            "reservoir bins should span the whole stream: {bins:?}"
        );

        let mut repeated = Vec::new();
        for index in 0..total {
            push_bounded(
                &mut repeated,
                synthetic_satellite_sample(index),
                max_samples,
                index + 1,
            );
        }
        let mut repeated_scanlines: Vec<_> =
            repeated.iter().map(|sample| sample.scanline).collect();
        repeated_scanlines.sort_unstable();
        assert_eq!(scanlines, repeated_scanlines);
    }

    #[test]
    fn scanline_broadcast_satellite_track_resolves_rule_and_milliseconds() {
        let path = std::env::temp_dir().join(format!(
            "S5P_TEST_L1B_RA_BD3_{}_{}.nc",
            std::process::id(),
            NEXT_TEMP.fetch_add(1, Ordering::Relaxed)
        ));
        {
            let mut output = netcdf::create(&path).unwrap();
            for (name, length) in [
                ("time", 1),
                ("scanline", 3),
                ("ground_pixel", 2),
                ("spectral_channel", 2),
            ] {
                output.add_dimension(name, length).unwrap();
            }
            output
                .add_attribute("time_reference", "2026-01-30T00:00:00Z")
                .unwrap();
            output
                .add_attribute("time_coverage_start", "2026-01-30T10:46:35Z")
                .unwrap();
            output
                .add_attribute("time_coverage_end", "2026-01-30T11:38:52Z")
                .unwrap();
            output.add_group("OBSERVATIONS").unwrap();
            output.add_group("GEODATA").unwrap();
            output
                .add_variable::<f32>(
                    "OBSERVATIONS/radiance",
                    &["time", "scanline", "ground_pixel", "spectral_channel"],
                )
                .unwrap()
                .put_values(&[1.0; 12], ..)
                .unwrap();
            for (name, values) in [
                ("latitude", [10.0, 11.0, 12.0, 13.0, 14.0, 15.0]),
                ("longitude", [20.0, 21.0, 22.0, 23.0, 24.0, 25.0]),
                ("solar_zenith_angle", [30.0; 6]),
                ("solar_azimuth_angle", [40.0; 6]),
                ("viewing_zenith_angle", [50.0; 6]),
                ("viewing_azimuth_angle", [60.0; 6]),
            ] {
                let mut variable = output
                    .add_variable::<f32>(
                        &format!("GEODATA/{name}"),
                        &["time", "scanline", "ground_pixel"],
                    )
                    .unwrap();
                variable
                    .put_attribute(
                        "units",
                        if name.contains("latitude") {
                            "degrees_north"
                        } else if name.contains("longitude") {
                            "degrees_east"
                        } else {
                            "degree"
                        },
                    )
                    .unwrap();
                variable.put_values(&values, ..).unwrap();
            }
            for (name, units, values) in [
                (
                    "GEODATA/satellite_altitude",
                    "m",
                    [800000.0, 800100.0, 800200.0],
                ),
                (
                    "GEODATA/satellite_latitude",
                    "degrees_north",
                    [45.0, 46.0, 47.0],
                ),
                (
                    "GEODATA/satellite_longitude",
                    "degrees_east",
                    [8.0, 9.0, 10.0],
                ),
            ] {
                let mut variable = output
                    .add_variable::<f64>(name, &["time", "scanline"])
                    .unwrap();
                variable.put_attribute("units", units).unwrap();
                variable.put_values(&values, ..).unwrap();
            }
            let mut delta_time = output
                .add_variable::<i32>("OBSERVATIONS/delta_time", &["time", "scanline"])
                .unwrap();
            delta_time
                .put_attribute("units", "milliseconds since 2026-01-30 00:00:00")
                .unwrap();
            delta_time.put_values(&[1000, 2000, 3000], ..).unwrap();
            output.close().unwrap();
        }

        let rule = GeolocationRule {
            file_glob: "S5P_*_L1B_RA_BD?_*.nc".into(),
            observation_group: "OBSERVATIONS".into(),
            coordinate_group: "GEODATA".into(),
            latitude: "latitude".into(),
            longitude: "longitude".into(),
            satellite: Some(SatelliteRule {
                group: "coordinate".into(),
                time_group: "observation".into(),
                delta_time: "delta_time".into(),
                subsatellite_latitude: "satellite_latitude".into(),
                subsatellite_longitude: "satellite_longitude".into(),
                altitude: "satellite_altitude".into(),
                solar_zenith_angle: "solar_zenith_angle".into(),
                solar_azimuth_angle: "solar_azimuth_angle".into(),
                satellite_zenith_angle: "viewing_zenith_angle".into(),
                satellite_azimuth_angle: "viewing_azimuth_angle".into(),
                time_reference_attribute: "time_reference".into(),
                coverage_start_attribute: "time_coverage_start".into(),
                coverage_end_attribute: "time_coverage_end".into(),
                ..Default::default()
            }),
            deduce_bounds: true,
            ..Default::default()
        };
        let selection = "/OBSERVATIONS/radiance";
        let file = File::open(&path).unwrap();
        let shape = file.dataset_info(selection).unwrap().shape;
        let geolocation = file
            .geolocation_with_rules(selection, &[rule])
            .unwrap()
            .expect("S5P-like geolocation");
        let geometry = geolocation.satellite.expect("scanline-broadcast geometry");
        let track = read_satellite_track(&file, &shape, &geometry, 100, &|| false).unwrap();
        assert_eq!(
            track.time_units.as_deref(),
            Some("milliseconds since 2026-01-30 00:00:00")
        );
        assert_eq!(
            track.time_reference.as_deref(),
            Some("2026-01-30T00:00:00Z")
        );
        assert_eq!(track.altitude_units.as_deref(), Some("m"));
        assert_eq!(track.angle_units.as_deref(), Some("degree"));
        assert_eq!(track.samples.len(), 6);
        assert_eq!(track.valid_sample_count, 6);
        let sample = track
            .samples
            .iter()
            .find(|sample| sample.scanline == 1 && sample.pixel == 1)
            .unwrap();
        assert!((sample.time_seconds - 2.0).abs() < 1e-9);
        assert!((sample.source_time - 2000.0).abs() < 1e-9);
        assert!((sample.altitude - 800100.0).abs() < 1e-6);
        assert!((sample.subsatellite_latitude - 46.0).abs() < 1e-6);
        assert!((sample.subsatellite_longitude - 9.0).abs() < 1e-6);
        assert!((sample.pixel_latitude - 13.0).abs() < 1e-6);
        assert!((sample.pixel_longitude - 23.0).abs() < 1e-6);
        assert_eq!(sample.solar_zenith_angle, Some(30.0));
        assert_eq!(sample.satellite_azimuth_angle, Some(60.0));
        assert!(sample.scanner_angle.is_none());
        drop(file);
        std::fs::remove_file(path).unwrap();
    }
    fn sweep_fixture() -> (crate::TempWorkspace, std::path::PathBuf, SatelliteGeometry) {
        use hdf5_metno::types::VarLenUnicode;
        use std::str::FromStr;
        let work = crate::TempWorkspace::new("satellite-sweep-tests").unwrap();
        let path = work.path().join("swath.h5");
        let file = hdf5_metno::File::create(&path).unwrap();
        for (name, units, shape, values) in [
            (
                "latitude",
                "degrees_north",
                vec![12, 8],
                (0..96)
                    .map(|i| 10. + (i / 8) as f64 * 0.1)
                    .collect::<Vec<_>>(),
            ),
            (
                "longitude",
                "degrees_east",
                vec![12, 8],
                (0..96).map(|i| 20. + (i % 8) as f64 * 0.1).collect(),
            ),
            ("time", "s", vec![12], (0..12).map(|i| i as f64).collect()),
            ("sub_lat", "degrees_north", vec![12], vec![12.; 12]),
            ("sub_lon", "degrees_east", vec![12], vec![21.; 12]),
            ("altitude", "m", vec![12], vec![800000.; 12]),
            ("sza", "degree", vec![12, 8], vec![30.; 96]),
            ("saa", "degree", vec![12, 8], vec![120.; 96]),
            ("vza", "degree", vec![12, 8], vec![20.; 96]),
            ("vaa", "degree", vec![12, 8], vec![45.; 96]),
        ] {
            let dataset = file.new_dataset::<f64>().shape(shape).create(name).unwrap();
            dataset.write_raw(&values).unwrap();
            dataset
                .new_attr::<VarLenUnicode>()
                .create("units")
                .unwrap()
                .write_scalar(&VarLenUnicode::from_str(units).unwrap())
                .unwrap();
        }
        drop(file);
        let geometry = SatelliteGeometry {
            pixel_latitude: "/latitude".into(),
            pixel_longitude: "/longitude".into(),
            delta_time: "/time".into(),
            subsatellite_latitude: "/sub_lat".into(),
            subsatellite_longitude: "/sub_lon".into(),
            altitude: "/altitude".into(),
            scanner_angle: None,
            solar_zenith_angle: Some("/sza".into()),
            solar_azimuth_angle: Some("/saa".into()),
            satellite_zenith_angle: Some("/vza".into()),
            satellite_azimuth_angle: Some("/vaa".into()),
            angle_sample_index: 0,
            time_reference_attribute: None,
            coverage_start_attribute: None,
            coverage_end_attribute: None,
        };
        (work, path, geometry)
    }

    #[test]
    fn satellite_sweep_selects_repeated_left_to_right_paths_across_scanlines() {
        let (_work, path, geometry) = sweep_fixture();
        let file = File::open(&path).unwrap();
        let sampling = SatelliteSampling::ScanSweep {
            steps: 4,
            scanlines: 4,
        };
        let track =
            read_satellite_track_with_sampling(&file, &[12, 8], &geometry, 100, sampling, &|| {
                false
            })
            .unwrap();
        let expected = (0..3)
            .flat_map(|group| {
                [
                    (group * 4, 0),
                    (group * 4 + 1, 2),
                    (group * 4 + 2, 4),
                    (group * 4 + 3, 7),
                ]
            })
            .collect::<Vec<_>>();
        assert_eq!(
            track
                .samples
                .iter()
                .map(|s| (s.scanline, s.pixel))
                .collect::<Vec<_>>(),
            expected
        );
        assert_eq!(track.valid_sample_count, 96);
        assert!(track.sampled);
        assert_eq!(track.sampling, sampling);
        assert_eq!(
            track,
            read_satellite_track_with_sampling(&file, &[12, 8], &geometry, 100, sampling, &|| {
                false
            })
            .unwrap()
        );
        let sparse =
            read_satellite_track_with_sampling(&file, &[12, 8], &geometry, 5, sampling, &|| false)
                .unwrap();
        assert!(sparse.samples.len() <= 5);
        assert_eq!(
            (sparse.samples[0].scanline, sparse.samples[0].pixel),
            (0, 0)
        );
        assert_eq!(
            (
                sparse.samples.last().unwrap().scanline,
                sparse.samples.last().unwrap().pixel
            ),
            (11, 7)
        );
        let singleton =
            read_satellite_track_with_sampling(&file, &[12, 8], &geometry, 1, sampling, &|| false)
                .unwrap();
        assert_eq!(singleton.samples.len(), 1);
        assert!(read_satellite_track_with_sampling(
            &file,
            &[12, 8],
            &geometry,
            100,
            sampling,
            &|| true
        )
        .is_err());
    }

    #[test]
    fn satellite_exact_reader_reaches_unsampled_pixels_and_never_substitutes_missing_geometry() {
        let (_work, path, geometry) = sweep_fixture();
        let file = File::open(&path).unwrap();
        let track = read_satellite_track_with_sampling(
            &file,
            &[12, 8],
            &geometry,
            100,
            SatelliteSampling::ScanSweep {
                steps: 4,
                scanlines: 4,
            },
            &|| false,
        )
        .unwrap();
        assert!(!track
            .samples
            .iter()
            .any(|s| s.scanline == 0 && s.pixel == 7));
        let exact =
            read_satellite_observation(&file, &[12, 8], &geometry, 0, 7, &|| false).unwrap();
        assert_eq!(exact.samples.len(), 1);
        let sample = &exact.samples[0];
        assert_eq!((sample.scanline, sample.pixel), (0, 7));
        assert_eq!(sample.source_time, 0.);
        assert_eq!(sample.altitude, 800000.);
        assert!((sample.pixel_longitude - 20.7).abs() < 1e-5);
        assert_eq!(sample.solar_zenith_angle, Some(30.));
        assert_eq!(sample.satellite_azimuth_angle, Some(45.));
        assert_eq!(exact.solar_azimuth_units.as_deref(), Some("degree"));
        assert!(read_satellite_observation(&file, &[12, 8], &geometry, 12, 0, &|| false).is_err());
        assert!(read_satellite_observation(&file, &[12, 8], &geometry, 0, 8, &|| false).is_err());
        assert!(read_satellite_observation(&file, &[12, 8], &geometry, 0, 0, &|| true).is_err());
        drop(file);
        let file = hdf5_metno::File::open_rw(&path).unwrap();
        let dataset = file.dataset("latitude").unwrap();
        let mut values = dataset.read_raw::<f64>().unwrap();
        values[7] = f64::NAN;
        dataset.write_raw(&values).unwrap();
        drop(dataset);
        drop(file);
        let file = File::open(&path).unwrap();
        assert!(read_satellite_observation(&file, &[12, 8], &geometry, 0, 7, &|| false).is_err());
    }
}
