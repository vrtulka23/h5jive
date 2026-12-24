//! Data shapes, slices, cache keys, and loaded values shared by the views.
use super::*;

/// The contents and numeric interpretation of a loaded file.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) struct DatasetVersion {
    pub(crate) revision: u64,
    pub(crate) encoding: h5jive_data::ValueEncoding,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RgbStretch {
    SharedPercentile,
    PerChannelPercentile,
    Fixed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RgbStretchPreference {
    Auto,
    SharedPercentile,
    PerChannelPercentile,
    Fixed,
}

impl RgbStretchPreference {
    pub(crate) fn from_key(value: &str) -> Option<Self> {
        match value {
            "auto" => Some(Self::Auto),
            "shared_percentile" => Some(Self::SharedPercentile),
            "per_channel_percentile" => Some(Self::PerChannelPercentile),
            "fixed" => Some(Self::Fixed),
            _ => None,
        }
    }

    pub(crate) fn key(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::SharedPercentile => "shared_percentile",
            Self::PerChannelPercentile => "per_channel_percentile",
            Self::Fixed => "fixed",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RgbTransfer {
    Srgb,
    Linear,
    Gamma,
}

impl RgbTransfer {
    pub(crate) fn from_key(value: &str) -> Option<Self> {
        match value {
            "srgb" => Some(Self::Srgb),
            "linear" => Some(Self::Linear),
            "gamma" => Some(Self::Gamma),
            _ => None,
        }
    }

    pub(crate) fn key(self) -> &'static str {
        match self {
            Self::Srgb => "srgb",
            Self::Linear => "linear",
            Self::Gamma => "gamma",
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct RgbDisplayPreference {
    pub(crate) stretch: RgbStretchPreference,
    pub(crate) lower_percentile: f64,
    pub(crate) upper_percentile: f64,
    pub(crate) fixed_lower: f64,
    pub(crate) fixed_upper: f64,
    pub(crate) transfer: RgbTransfer,
    pub(crate) gamma: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RgbDisplayValidationError {
    Percentiles,
    FixedRange,
    Gamma,
}

fn validate_rgb_values(
    lower_percentile: f64,
    upper_percentile: f64,
    fixed_lower: f64,
    fixed_upper: f64,
    gamma: f64,
) -> Result<(), RgbDisplayValidationError> {
    if !lower_percentile.is_finite()
        || !upper_percentile.is_finite()
        || lower_percentile < 0.0
        || upper_percentile > 100.0
        || lower_percentile >= upper_percentile
    {
        return Err(RgbDisplayValidationError::Percentiles);
    }
    if !fixed_lower.is_finite() || !fixed_upper.is_finite() || fixed_lower >= fixed_upper {
        return Err(RgbDisplayValidationError::FixedRange);
    }
    if !gamma.is_finite() || !(0.1..=5.0).contains(&gamma) {
        return Err(RgbDisplayValidationError::Gamma);
    }
    Ok(())
}

impl Default for RgbDisplayPreference {
    fn default() -> Self {
        Self {
            stretch: RgbStretchPreference::Auto,
            lower_percentile: 2.0,
            upper_percentile: 98.0,
            fixed_lower: 0.0,
            fixed_upper: 1.0,
            transfer: RgbTransfer::Srgb,
            gamma: 2.2,
        }
    }
}

impl RgbDisplayPreference {
    pub(crate) fn validate(self) -> Result<(), RgbDisplayValidationError> {
        validate_rgb_values(
            self.lower_percentile,
            self.upper_percentile,
            self.fixed_lower,
            self.fixed_upper,
            self.gamma,
        )
    }

    pub(crate) fn resolve(self, reflectance: bool) -> RgbDisplay {
        let stretch = match self.stretch {
            RgbStretchPreference::Auto if reflectance => RgbStretch::Fixed,
            RgbStretchPreference::Auto => RgbStretch::PerChannelPercentile,
            RgbStretchPreference::SharedPercentile => RgbStretch::SharedPercentile,
            RgbStretchPreference::PerChannelPercentile => RgbStretch::PerChannelPercentile,
            RgbStretchPreference::Fixed => RgbStretch::Fixed,
        };
        RgbDisplay {
            stretch,
            lower_percentile: self.lower_percentile,
            upper_percentile: self.upper_percentile,
            fixed_lower: self.fixed_lower,
            fixed_upper: self.fixed_upper,
            transfer: self.transfer,
            gamma: self.gamma,
        }
    }
}

impl PartialEq for RgbDisplayPreference {
    fn eq(&self, other: &Self) -> bool {
        self.stretch == other.stretch
            && self.transfer == other.transfer
            && self.lower_percentile.to_bits() == other.lower_percentile.to_bits()
            && self.upper_percentile.to_bits() == other.upper_percentile.to_bits()
            && self.fixed_lower.to_bits() == other.fixed_lower.to_bits()
            && self.fixed_upper.to_bits() == other.fixed_upper.to_bits()
            && self.gamma.to_bits() == other.gamma.to_bits()
    }
}

impl Eq for RgbDisplayPreference {}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct RgbDisplay {
    pub(crate) stretch: RgbStretch,
    pub(crate) lower_percentile: f64,
    pub(crate) upper_percentile: f64,
    pub(crate) fixed_lower: f64,
    pub(crate) fixed_upper: f64,
    pub(crate) transfer: RgbTransfer,
    pub(crate) gamma: f64,
}

impl RgbDisplay {
    pub(crate) fn validate(self) -> Result<(), RgbDisplayValidationError> {
        validate_rgb_values(
            self.lower_percentile,
            self.upper_percentile,
            self.fixed_lower,
            self.fixed_upper,
            self.gamma,
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct MapKey {
    pub(crate) version: DatasetVersion,
    pub(crate) file: usize,
    pub(crate) path: String,
    pub(crate) time: Option<usize>,
    pub(crate) spectral: usize,
    pub(crate) max_points: usize,
    pub(crate) rgb_display: Option<RgbDisplayPreference>,
    pub(crate) window: MapSourceWindow,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct MapSourceWindow {
    pub(crate) row_start: usize,
    pub(crate) row_end: usize,
    pub(crate) column_start: usize,
    pub(crate) column_end: usize,
}

impl MapSourceWindow {
    pub(crate) fn full(rows: usize, columns: usize) -> Self {
        Self {
            row_start: 0,
            row_end: rows,
            column_start: 0,
            column_end: columns,
        }
    }

    pub(crate) fn clamped(self, rows: usize, columns: usize) -> Self {
        let row_start = self.row_start.min(rows);
        let row_end = self.row_end.clamp(row_start, rows);
        let column_start = self.column_start.min(columns);
        let column_end = self.column_end.clamp(column_start, columns);
        Self {
            row_start,
            row_end,
            column_start,
            column_end,
        }
    }

    pub(crate) fn expanded(self, padding: usize, rows: usize, columns: usize) -> Self {
        Self {
            row_start: self.row_start.saturating_sub(padding),
            row_end: self.row_end.saturating_add(padding).min(rows),
            column_start: self.column_start.saturating_sub(padding),
            column_end: self.column_end.saturating_add(padding).min(columns),
        }
    }

    pub(crate) fn rows(self) -> usize {
        self.row_end.saturating_sub(self.row_start)
    }

    pub(crate) fn columns(self) -> usize {
        self.column_end.saturating_sub(self.column_start)
    }

    pub(crate) fn cells(self) -> usize {
        self.rows().saturating_mul(self.columns())
    }

    pub(crate) fn contains(self, other: Self) -> bool {
        self.row_start <= other.row_start
            && self.row_end >= other.row_end
            && self.column_start <= other.column_start
            && self.column_end >= other.column_end
    }

    pub(crate) fn intersects(self, other: Self) -> bool {
        self.row_start < other.row_end
            && other.row_start < self.row_end
            && self.column_start < other.column_end
            && other.column_start < self.column_end
    }

    pub(crate) fn is_empty(self) -> bool {
        self.rows() == 0 || self.columns() == 0
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct MapPlaneKey {
    pub(crate) version: DatasetVersion,
    pub(crate) file: usize,
    pub(crate) path: String,
    pub(crate) time: usize,
    pub(crate) spectral: usize,
}

pub(crate) struct MapPoint {
    pub(crate) rgb: Option<[u8; 3]>,
    pub(crate) latitude: f32,
    pub(crate) longitude: f32,
    pub(crate) value: f64,
    pub(crate) special: Option<SpecialValue>,
    pub(crate) scan_direction: Option<ScanDirectionClass>,
    pub(crate) footprint: Option<[[f32; 2]; 4]>, // longitude, latitude corners
}
pub(crate) struct MapData {
    pub(crate) rgb_samples: Option<RgbSamples>,
    pub(crate) points: Vec<MapPoint>,
    pub(crate) ranges: ColorRanges,
    pub(crate) aggregated: bool,
    pub(crate) sampled: bool,
    /// Omitted leading-axis slices make overview geometry incomplete.
    pub(crate) sampled_times: bool,
    pub(crate) preview: bool,
    pub(crate) has_footprints: bool,
    pub(crate) source_cells: Option<Vec<MapSourceWindow>>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct MapViewport {
    pub(crate) center: [f32; 2], // longitude, latitude
    pub(crate) zoom: f32,
}
impl Default for MapViewport {
    fn default() -> Self {
        Self {
            center: [0.0, 0.0],
            zoom: 1.0,
        }
    }
}
impl MapViewport {
    pub(crate) fn fit(
        mut center: [f32; 2],
        longitude_span: f32,
        latitude_span: f32,
        max_zoom: f32,
    ) -> Self {
        const FIT_MARGIN: f32 = 0.8;
        const MIN_FIT_SPAN: f32 = 1e-4;
        let mut longitude_span = longitude_span.abs().max(MIN_FIT_SPAN);
        // The flat map has a fixed seam at +/-180 degrees. A compact wrapped
        // extent cannot be shown there without clipping one side; fit the full
        // longitude range instead. The globe keeps the compact wrapped fit.
        if center[0] - longitude_span * 0.5 < -180.0 || center[0] + longitude_span * 0.5 > 180.0 {
            center[0] = 0.0;
            longitude_span = 360.0;
        }
        let latitude_span = latitude_span.abs().max(MIN_FIT_SPAN);
        let zoom = (FIT_MARGIN * 360.0 / longitude_span)
            .min(FIT_MARGIN * 180.0 / latitude_span)
            .clamp(1.0, max_zoom.max(1.0));
        let mut viewport = Self { center, zoom };
        viewport.clamp();
        viewport
    }

    pub(crate) fn project(self, origin: [f32; 2], size: [f32; 2], lon: f32, lat: f32) -> [f32; 2] {
        [
            origin[0] + size[0] * (0.5 + (lon - self.center[0]) * self.zoom / 360.0),
            origin[1] + size[1] * (0.5 - (lat - self.center[1]) * self.zoom / 180.0),
        ]
    }
    pub(crate) fn unproject(self, origin: [f32; 2], size: [f32; 2], point: [f32; 2]) -> [f32; 2] {
        [
            self.center[0] + ((point[0] - origin[0]) / size[0] - 0.5) * 360.0 / self.zoom,
            self.center[1] - ((point[1] - origin[1]) / size[1] - 0.5) * 180.0 / self.zoom,
        ]
    }
    pub(crate) fn clamp(&mut self) {
        let half_lon = 180.0 / self.zoom;
        let half_lat = 90.0 / self.zoom;
        self.center[0] = self.center[0].clamp(-180.0 + half_lon, 180.0 - half_lon);
        self.center[1] = self.center[1].clamp(-90.0 + half_lat, 90.0 - half_lat);
    }
    pub(crate) fn zoom_at(
        &mut self,
        origin: [f32; 2],
        size: [f32; 2],
        mouse: [f32; 2],
        factor: f32,
        max_zoom: f32,
    ) {
        let anchor = self.unproject(origin, size, mouse);
        self.zoom = (self.zoom * factor).clamp(1.0, max_zoom);
        self.center[0] = anchor[0] - ((mouse[0] - origin[0]) / size[0] - 0.5) * 360.0 / self.zoom;
        self.center[1] = anchor[1] + ((mouse[1] - origin[1]) / size[1] - 0.5) * 180.0 / self.zoom;
        self.clamp();
    }
    pub(crate) fn pan(&mut self, size: [f32; 2], delta: [f32; 2]) {
        self.center[0] -= delta[0] * 360.0 / (size[0] * self.zoom);
        self.center[1] += delta[1] * 180.0 / (size[1] * self.zoom);
        self.clamp();
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Selection {
    pub(crate) file: usize,
    pub(crate) path: String,
}
#[derive(Clone, Debug, PartialEq, Eq)]
/// A table or heatmap plane chosen from an arbitrary-rank dataset.
pub(crate) struct TableSlice {
    pub(crate) row_axis: Option<usize>,
    pub(crate) column_axis: usize,
    pub(crate) pinned: Vec<usize>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ProfileSlice {
    pub(crate) x_axis: usize,
    pub(crate) y_axis: Option<usize>,
    pub(crate) pinned: Vec<usize>,
    pub(crate) y_indexes: String,
}
impl ProfileSlice {
    pub(crate) fn new(shape: &[usize], first_is_time: bool, default: PinnedDefault) -> Self {
        let pinned = pinned_indices(shape, default);
        Self {
            x_axis: usize::from(first_is_time && shape.len() >= 2),
            y_axis: None,
            pinned,
            y_indexes: String::new(),
        }
    }
}
pub(crate) fn parse_profile_indexes(text: &str, length: usize) -> Result<Vec<usize>, String> {
    if text.trim().is_empty() {
        return Err("Enter one or more Y indexes, separated by commas.".into());
    }
    let mut indexes = Vec::new();
    for part in text.split(',') {
        let index: usize = part
            .trim()
            .parse()
            .map_err(|_| format!("Invalid Y index: {}", part.trim()))?;
        if index >= length {
            return Err(format!(
                "Y index {index} exceeds the last index {}",
                length.saturating_sub(1)
            ));
        }
        if !indexes.contains(&index) {
            indexes.push(index);
        }
        if indexes.len() > 16 {
            return Err("Select at most 16 Y indexes.".into());
        }
    }
    indexes.sort_unstable();
    Ok(indexes)
}
#[derive(Clone)]
pub(crate) struct ProfileBin {
    pub(crate) first: f64,
    pub(crate) last: f64,
    pub(crate) min: f64,
    pub(crate) max: f64,
    pub(crate) count: usize,
}
impl Default for ProfileBin {
    fn default() -> Self {
        Self {
            first: 0.0,
            last: 0.0,
            min: f64::INFINITY,
            max: f64::NEG_INFINITY,
            count: 0,
        }
    }
}
pub(crate) struct ProfileLine {
    pub(crate) index: usize,
    pub(crate) bins: Vec<ProfileBin>,
}
pub(crate) struct ProfileData {
    pub(crate) source_range: [usize; 2],
    pub(crate) x_len: usize,
    pub(crate) sample_positions: Option<Vec<usize>>,
    pub(crate) min: f64,
    pub(crate) max: f64,
    pub(crate) log_range: Option<(f64, f64)>,
    pub(crate) lines: Vec<ProfileLine>,
}

pub(crate) const PROFILE_OVERVIEW_SAMPLE_BUDGET: usize = 256;
pub(crate) const PROFILE_MAX_BINS_LIMIT: usize = 65_536;

pub(crate) fn profile_needs_preview(shape: &[usize], slice: &ProfileSlice) -> bool {
    shape[slice.x_axis] > 2048
}

fn record_profile_value(
    bin: &mut ProfileBin,
    value: f64,
    fill_value: Option<f64>,
    visibility: &ValueVisibility,
    minimum: &mut f64,
    maximum: &mut f64,
    log_range: &mut Option<(f64, f64)>,
) {
    if finite_value(value, fill_value).is_none() || !visibility.allows(value, fill_value) {
        return;
    }
    if bin.count == 0 {
        bin.first = value;
    }
    bin.last = value;
    bin.min = bin.min.min(value);
    bin.max = bin.max.max(value);
    bin.count += 1;
    *minimum = minimum.min(value);
    *maximum = maximum.max(value);
    if value > 0.0 {
        *log_range = Some(match *log_range {
            Some((low, high)) => (low.min(value), high.max(value)),
            None => (value, value),
        });
    }
}

pub(crate) fn load_profile_preview_with_cancel(
    file: &File,
    path: &str,
    shape: &[usize],
    slice: &ProfileSlice,
    visibility: &ValueVisibility,
    max_total_samples: usize,
    cancelled: &dyn Fn() -> bool,
) -> Result<ProfileData, String> {
    if cancelled() {
        return Err("Profile loading cancelled".into());
    }
    if shape.iter().any(|&length| length == 0) {
        return Err("Empty dataset".into());
    }
    let x_len = shape[slice.x_axis];
    let indexes = slice.y_axis.map_or_else(
        || Ok(vec![0]),
        |axis| parse_profile_indexes(&slice.y_indexes, shape[axis]),
    )?;
    let sample_positions = axis_ticks(x_len, (max_total_samples / indexes.len()).max(2));
    let mut lines = Vec::with_capacity(indexes.len());
    let mut minimum = f64::INFINITY;
    let mut maximum = f64::NEG_INFINITY;
    let mut log_range = None;
    for index in indexes {
        let mut bins = vec![ProfileBin::default(); sample_positions.len()];
        for (bin_index, &x) in sample_positions.iter().enumerate() {
            if cancelled() {
                return Err("Profile loading cancelled".into());
            }
            let mut varying = vec![(slice.x_axis, x, 1)];
            if let Some(axis) = slice.y_axis {
                varying.push((axis, index, 1));
            }
            let (start, count) = region_from_pins(&slice.pinned, &varying);
            let region = file
                .masked_region_with_encoding(path, &start, &count, visibility.encoding)
                .map_err(|err| err.to_string())?;
            record_profile_value(
                &mut bins[bin_index],
                region.data[0],
                region.fill_at(0),
                visibility,
                &mut minimum,
                &mut maximum,
                &mut log_range,
            );
        }
        lines.push(ProfileLine { index, bins });
    }
    Ok(ProfileData {
        source_range: [0, x_len],
        x_len,
        sample_positions: Some(sample_positions),
        min: minimum,
        max: maximum,
        log_range,
        lines,
    })
}

/// Aggregate a profile into bins while preserving first, last, and extrema.
#[cfg(test)]
pub(crate) fn load_profile(
    file: &File,
    path: &str,
    shape: &[usize],
    slice: &ProfileSlice,
    visibility: &ValueVisibility,
) -> Result<ProfileData, String> {
    load_profile_with_cancel(file, path, shape, slice, visibility, &|| false)
}

#[cfg(test)]
pub(crate) fn load_profile_with_cancel(
    file: &File,
    path: &str,
    shape: &[usize],
    slice: &ProfileSlice,
    visibility: &ValueVisibility,
    cancelled: &dyn Fn() -> bool,
) -> Result<ProfileData, String> {
    load_profile_range_with_cancel(
        file,
        path,
        shape,
        slice,
        visibility,
        [0, shape[slice.x_axis]],
        4096,
        cancelled,
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn load_profile_range_with_cancel(
    file: &File,
    path: &str,
    shape: &[usize],
    slice: &ProfileSlice,
    visibility: &ValueVisibility,
    source_range: [usize; 2],
    max_bins: usize,
    cancelled: &dyn Fn() -> bool,
) -> Result<ProfileData, String> {
    if cancelled() {
        return Err("Profile loading cancelled".into());
    }
    if shape.iter().any(|&length| length == 0) {
        return Err("Empty dataset".into());
    }
    let x_len = shape[slice.x_axis];
    let [range_start, range_end] = source_range;
    if range_start >= range_end || range_end > x_len {
        return Err("Invalid profile source window".into());
    }
    let range_len = range_end - range_start;
    let bin_count = range_len.min(max_bins.clamp(1, PROFILE_MAX_BINS_LIMIT));
    let indexes = slice.y_axis.map_or_else(
        || Ok(vec![0]),
        |axis| parse_profile_indexes(&slice.y_indexes, shape[axis]),
    )?;
    let mut lines = Vec::new();
    let mut minimum = f64::INFINITY;
    let mut maximum = f64::NEG_INFINITY;
    let mut log_range = None;
    for index in indexes {
        let mut bins = vec![ProfileBin::default(); bin_count];
        for first_x in (range_start..range_end).step_by(256) {
            if cancelled() {
                return Err("Profile loading cancelled".into());
            }
            let length = (range_end - first_x).min(256);
            let mut varying = vec![(slice.x_axis, first_x, length)];
            if let Some(axis) = slice.y_axis {
                varying.push((axis, index, 1));
            }
            let (start, count) = region_from_pins(&slice.pinned, &varying);
            let region = file
                .masked_region_with_encoding(path, &start, &count, visibility.encoding)
                .map_err(|err| err.to_string())?;
            for (offset, &value) in region.data.iter().enumerate() {
                let x = first_x + offset;
                let bin_index =
                    ((x - range_start) as u128 * bin_count as u128 / range_len as u128) as usize;
                record_profile_value(
                    &mut bins[bin_index],
                    value,
                    region.fill_at(offset),
                    visibility,
                    &mut minimum,
                    &mut maximum,
                    &mut log_range,
                );
            }
        }
        lines.push(ProfileLine { index, bins });
    }
    Ok(ProfileData {
        source_range,
        x_len,
        sample_positions: None,
        min: minimum,
        max: maximum,
        log_range,
        lines,
    })
}
impl TableSlice {
    pub(crate) fn new(shape: &[usize], pinned_default: PinnedDefault) -> Self {
        Self {
            row_axis: (shape.len() > 1).then_some(0),
            column_axis: usize::from(shape.len() > 1),
            pinned: pinned_indices(shape, pinned_default),
        }
    }
    pub(crate) fn with_default_axes(
        shape: &[usize],
        first_is_time: bool,
        spatial_axes: Option<h5jive_data::SpatialAxes>,
        pinned_default: PinnedDefault,
    ) -> Self {
        let mut slice = Self::new(shape, pinned_default);
        if let Some(spatial) = spatial_axes.filter(|spatial| {
            spatial.row_axis < shape.len()
                && spatial.column_axis < shape.len()
                && spatial.row_axis != spatial.column_axis
        }) {
            slice.row_axis = Some(spatial.row_axis);
            slice.column_axis = spatial.column_axis;
            return slice;
        }
        if first_is_time && shape.len() >= 2 {
            slice.row_axis = (shape.len() >= 3).then_some(1);
            slice.column_axis = if shape.len() >= 3 { 2 } else { 1 };
        }
        slice
    }
    #[cfg(test)]
    pub(crate) fn with_leading_time(
        shape: &[usize],
        first_is_time: bool,
        pinned_default: PinnedDefault,
    ) -> Self {
        Self::with_default_axes(shape, first_is_time, None, pinned_default)
    }
    pub(crate) fn for_heatmap_with_axes(
        shape: &[usize],
        first_is_time: bool,
        spatial_axes: Option<h5jive_data::SpatialAxes>,
        pinned_default: PinnedDefault,
    ) -> Self {
        let mut slice = Self::with_default_axes(shape, first_is_time, spatial_axes, pinned_default);
        if shape.len() >= 2 && slice.row_axis.is_none() {
            slice.row_axis = Some(0);
            slice.column_axis = 1;
        }
        slice
    }
    #[cfg(test)]
    pub(crate) fn for_heatmap(
        shape: &[usize],
        first_is_time: bool,
        pinned_default: PinnedDefault,
    ) -> Self {
        Self::for_heatmap_with_axes(shape, first_is_time, None, pinned_default)
    }
    pub(crate) fn rows(&self, shape: &[usize]) -> usize {
        self.row_axis
            .map_or(shape[self.column_axis], |axis| shape[axis])
    }
    pub(crate) fn columns(&self, shape: &[usize]) -> usize {
        self.row_axis.map_or(1, |_| shape[self.column_axis])
    }
    pub(crate) fn region(
        &self,
        shape: &[usize],
        row_start: usize,
        row_end: usize,
        col_start: usize,
        col_end: usize,
    ) -> (Vec<usize>, Vec<usize>) {
        debug_assert_eq!(shape.len(), self.pinned.len());
        if let Some(axis) = self.row_axis {
            region_from_pins(
                &self.pinned,
                &[
                    (axis, row_start, row_end - row_start),
                    (self.column_axis, col_start, col_end - col_start),
                ],
            )
        } else {
            region_from_pins(
                &self.pinned,
                &[(self.column_axis, row_start, row_end - row_start)],
            )
        }
    }
    pub(crate) fn region_offset(
        &self,
        count: &[usize],
        row: usize,
        column: usize,
        start: &[usize],
    ) -> usize {
        let coords = self.cell_coordinates(row, column);
        coords
            .iter()
            .zip(start)
            .zip(count)
            .fold(0, |offset, ((&index, &first), &length)| {
                offset * length + index - first
            })
    }

    pub(crate) fn cell_coordinates(&self, row: usize, column: usize) -> Vec<usize> {
        let mut coordinates = self.pinned.clone();
        if let Some(axis) = self.row_axis {
            coordinates[axis] = row;
            coordinates[self.column_axis] = column;
        } else {
            coordinates[self.column_axis] = row;
        }
        coordinates
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RegionKey {
    pub(crate) version: DatasetVersion,
    pub(crate) file: usize,
    pub(crate) path: String,
    pub(crate) start: Vec<usize>,
    pub(crate) count: Vec<usize>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct HeatmapKey {
    pub(crate) version: DatasetVersion,
    pub(crate) file: usize,
    pub(crate) path: String,
    pub(crate) slice: TableSlice,
    pub(crate) bounds: [usize; 4],
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct HeatmapRangeKey {
    pub(crate) version: DatasetVersion,
    pub(crate) file: usize,
    pub(crate) path: String,
    pub(crate) slice: TableSlice,
}
pub(crate) struct HeatmapImage {
    pub(crate) bounds: [usize; 4],
    pub(crate) grid: [usize; 2],
    pub(crate) values: Vec<f64>,
    pub(crate) plotted: Vec<f64>,
    pub(crate) specials: Vec<Option<SpecialValue>>,
    pub(crate) fill_value: Option<f64>,
    pub(crate) ranges: ColorRanges,
}
impl HeatmapImage {
    pub(crate) fn special_at(&self, index: usize) -> Option<SpecialValue> {
        self.specials
            .get(index)
            .copied()
            .unwrap_or_else(|| SpecialValue::from_value(self.values[index], self.fill_value))
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct HeatmapOverviewKey {
    pub(crate) version: DatasetVersion,
    pub(crate) file: usize,
    pub(crate) path: String,
    pub(crate) slice: TableSlice,
    pub(crate) bounds: [usize; 4],
    pub(crate) grid: [usize; 2],
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct VolumeSlice {
    pub(crate) axes: [Option<usize>; 3],
    pub(crate) hidden: Option<usize>,
    pub(crate) pinned: usize,
    pub(crate) ranges: Vec<[usize; 2]>,
}
impl VolumeSlice {
    pub(crate) fn new(shape: &[usize], first_is_time: bool, default: PinnedDefault) -> Self {
        let hidden = if shape.len() == 4 {
            Some(if first_is_time { 0 } else { 3 })
        } else {
            None
        };
        let mut visible = (0..shape.len()).filter(|axis| Some(*axis) != hidden);
        Self {
            axes: [visible.next(), visible.next(), visible.next()],
            hidden,
            pinned: hidden.map_or(0, |axis| default.index(shape[axis])),
            ranges: shape
                .iter()
                .map(|&length| [0, length.saturating_sub(1)])
                .collect(),
        }
    }

    pub(crate) fn for_rgb(shape: &[usize]) -> Self {
        Self {
            axes: [shape.get(1).map(|_| 1), shape.get(2).map(|_| 2), None],
            hidden: shape.first().map(|_| 0),
            pinned: 0,
            ranges: shape
                .iter()
                .map(|&length| [0, length.saturating_sub(1)])
                .collect(),
        }
    }

    pub(crate) fn visible_count(&self) -> usize {
        self.axes.iter().flatten().count()
    }
    pub(crate) fn set_hidden(&mut self, enabled: bool, default: PinnedDefault, shape: &[usize]) {
        if enabled && self.hidden.is_none() && self.visible_count() > 1 {
            let slot = self.visible_count() - 1;
            let axis = self.axes[slot].take().unwrap();
            self.hidden = Some(axis);
            self.pinned = default.index(shape[axis]);
        } else if !enabled {
            if let Some(axis) = self.hidden.take() {
                self.axes[self.visible_count()] = Some(axis);
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct VolumeRgbKey {
    pub(crate) display: RgbDisplayPreference,
    pub(crate) fill: [u32; 4],
}

impl VolumeRgbKey {
    pub(crate) fn new(display: RgbDisplayPreference, fill: [f32; 4]) -> Self {
        Self {
            display,
            fill: fill.map(f32::to_bits),
        }
    }

    pub(crate) fn display(&self) -> RgbDisplayPreference {
        self.display
    }

    pub(crate) fn fill(&self) -> [f32; 4] {
        self.fill.map(f32::from_bits)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum VolumeResolution {
    Adaptive { preview_limit: usize },
    Fixed { budget: usize, native_total: u128 },
}

impl VolumeResolution {
    pub(crate) fn adaptive(preview_limit: usize) -> Self {
        Self::Adaptive { preview_limit }
    }

    pub(crate) fn sample_limit(self) -> usize {
        match self {
            Self::Adaptive { preview_limit } => preview_limit,
            Self::Fixed { budget, .. } => budget,
        }
    }

    /// Fixed percentages below native resolution always sample, even when the
    /// requested region would otherwise fit an exact load.
    pub(crate) fn forces_sampling(self) -> bool {
        match self {
            Self::Adaptive { .. } => false,
            Self::Fixed {
                budget,
                native_total,
            } => (budget as u128) < native_total,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct VolumeKey {
    pub(crate) version: DatasetVersion,
    pub(crate) file: usize,
    pub(crate) path: String,
    pub(crate) slice: VolumeSlice,
    pub(crate) resolution: VolumeResolution,
    pub(crate) rgb: Option<VolumeRgbKey>,
}
pub(crate) struct ExactVolumeData {
    pub(crate) values: Vec<f32>,
    pub(crate) specials: Vec<u8>,
    pub(crate) direct_colors: Option<Vec<[u8; 4]>>,
    pub(crate) dimensions: [usize; 3],
    pub(crate) strides: [usize; 3],
    pub(crate) bounds: [[f32; 2]; 3],
    pub(crate) color_range: Option<(f64, f64)>,
    pub(crate) log_color_range: Option<(f64, f64)>,
    pub(crate) sampled: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn map_source_window_contains_and_intersects() {
        let outer = MapSourceWindow {
            row_start: 2,
            row_end: 8,
            column_start: 2,
            column_end: 8,
        };
        let inner = MapSourceWindow {
            row_start: 3,
            row_end: 7,
            column_start: 3,
            column_end: 7,
        };
        let overlapping = MapSourceWindow {
            row_start: 6,
            row_end: 10,
            column_start: 6,
            column_end: 10,
        };
        let disjoint = MapSourceWindow {
            row_start: 8,
            row_end: 10,
            column_start: 8,
            column_end: 10,
        };
        assert!(outer.contains(inner));
        assert!(!inner.contains(outer));
        assert!(!outer.contains(overlapping));
        assert!(outer.intersects(inner));
        assert!(outer.intersects(overlapping));
        assert!(!outer.intersects(disjoint));
    }

    #[test]
    fn rgb_volume_slice_keeps_the_channel_axis_hidden_and_rows_columns_visible() {
        let slice = VolumeSlice::for_rgb(&[3, 4, 5]);
        assert_eq!(slice.axes, [Some(1), Some(2), None]);
        assert_eq!(slice.hidden, Some(0));
        assert_eq!(slice.pinned, 0);
        assert_eq!(slice.visible_count(), 2);
        assert_eq!(slice.ranges, vec![[0, 2], [0, 3], [0, 4]]);
    }

    #[test]
    fn rgb_volume_key_round_trips_stretch_and_fill_settings() {
        let display = |lower, gamma| RgbDisplayPreference {
            stretch: RgbStretchPreference::PerChannelPercentile,
            lower_percentile: lower,
            upper_percentile: 98.0,
            fixed_lower: 0.0,
            fixed_upper: 1.0,
            transfer: RgbTransfer::Gamma,
            gamma,
        };
        let key = VolumeRgbKey::new(display(2.0, 1.5), [0.1, 0.2, 0.3, 0.4]);
        assert_eq!(key.display().lower_percentile, 2.0);
        assert_eq!(key.display().upper_percentile, 98.0);
        assert_eq!(key.display().gamma, 1.5);
        assert_eq!(key.fill(), [0.1, 0.2, 0.3, 0.4]);
        assert_ne!(
            key,
            VolumeRgbKey::new(display(5.0, 1.5), [0.1, 0.2, 0.3, 0.4])
        );
    }
}
