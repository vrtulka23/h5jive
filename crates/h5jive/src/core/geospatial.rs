//! Reading swaths as geolocated map points and optional pixel footprints.
use super::*;
use h5jive_data::ScanDirection;
use std::collections::HashMap;

/// Geographic center of the selected observations, including date-line crossings.
pub(crate) fn geospatial_center(
    points: &[MapPoint],
    scan_filter: h5jive_data::ScanFilter,
) -> Option<[f32; 2]> {
    let mut sum = [0.0_f64; 3];
    let mut count = 0;
    for point in points {
        if !scan_filter.allows(point.scan_direction)
            || !point.longitude.is_finite()
            || !point.latitude.is_finite()
            || !(-90.0..=90.0).contains(&point.latitude)
        {
            continue;
        }
        let lon = f64::from(point.longitude).to_radians();
        let lat = f64::from(point.latitude).to_radians();
        sum[0] += lat.cos() * lon.sin();
        sum[1] += lat.sin();
        sum[2] += lat.cos() * lon.cos();
        count += 1;
    }
    let length = sum[0].hypot(sum[1]).hypot(sum[2]);
    if count == 0 || length / f64::from(count) < 0.1 {
        return None;
    }
    Some([
        sum[0].atan2(sum[2]).to_degrees() as f32,
        sum[1].atan2(sum[0].hypot(sum[2])).to_degrees() as f32,
    ])
}

pub(crate) struct GeospatialExtent {
    pub(crate) center: [f32; 2],
    pub(crate) longitude_span: f32,
    pub(crate) latitude_span: f32,
}

pub(crate) fn geospatial_extent(
    points: &[MapPoint],
    scan_filter: h5jive_data::ScanFilter,
) -> Option<GeospatialExtent> {
    // Symmetric global/antipodal data have no preferred spherical mean, but
    // still have a valid extent. A fixed geographic seam is a conservative
    // anchor in that case; it does not invent a centroid for the observations.
    let anchor = geospatial_center(points, scan_filter).unwrap_or([0.0, 0.0]);
    let mut min_lon = f64::INFINITY;
    let mut max_lon = f64::NEG_INFINITY;
    let mut min_lat = f64::INFINITY;
    let mut max_lat = f64::NEG_INFINITY;
    let mut include = |longitude: f32, latitude: f32| {
        if !longitude.is_finite() || !latitude.is_finite() || !(-90.0..=90.0).contains(&latitude) {
            return;
        }
        let delta_lon = longitude_delta(f64::from(longitude), f64::from(anchor[0]));
        let delta_lat = f64::from(latitude) - f64::from(anchor[1]);
        min_lon = min_lon.min(delta_lon);
        max_lon = max_lon.max(delta_lon);
        min_lat = min_lat.min(delta_lat);
        max_lat = max_lat.max(delta_lat);
    };
    for point in points {
        if !scan_filter.allows(point.scan_direction) {
            continue;
        }
        include(point.longitude, point.latitude);
        if let Some(corners) = point.footprint {
            for corner in corners {
                include(corner[0], corner[1]);
            }
        }
    }
    if !min_lon.is_finite() || !min_lat.is_finite() {
        return None;
    }
    let center_lon = f64::from(anchor[0]) + (min_lon + max_lon) * 0.5;
    let center_lat = (f64::from(anchor[1]) + (min_lat + max_lat) * 0.5).clamp(-90.0, 90.0);
    let center_lon = (center_lon + 180.0).rem_euclid(360.0) - 180.0;
    Some(GeospatialExtent {
        center: [center_lon as f32, center_lat as f32],
        longitude_span: (max_lon - min_lon).max(0.0) as f32,
        latitude_span: (max_lat - min_lat).max(0.0) as f32,
    })
}

pub(crate) fn map_spatial_shape(shape: &[usize]) -> Option<(usize, usize)> {
    match shape {
        [rows, columns] => Some((*rows, *columns)),
        [_, rows, columns] | [_, rows, columns, _] => Some((*rows, *columns)),
        _ => None,
    }
}

fn longitude_span(west: f64, east: f64) -> f64 {
    if east >= west {
        east - west
    } else {
        east + 360.0 - west
    }
}

fn longitude_in_bounds(longitude: f64, west: f64, east: f64) -> bool {
    let span = longitude_span(west, east);
    span >= 360.0 - 1e-9 || (longitude - west).rem_euclid(360.0) <= span + 1e-9
}

/// Translate a visible geographic rectangle into a conservative source window.
///
/// The overview carries the source cell represented by every overview point,
/// so this works uniformly for projected grids, regular latitude/longitude
/// grids, and curvilinear swaths. Sampled centers or native-pixel footprints
/// cannot bound omitted cells; keep the full plane when block coverage is
/// unavailable rather than infer a footprint or omit potentially visible data.
pub(crate) fn map_visible_source_window(
    overview: &MapData,
    shape: &[usize],
    bounds: [f64; 4],
    padding: usize,
) -> Option<MapSourceWindow> {
    let (rows, columns) = map_spatial_shape(shape)?;
    let full = MapSourceWindow::full(rows, columns);
    let cells = overview.source_cells.as_ref()?;
    if cells.len() != overview.points.len() {
        return None;
    }
    let [west, south, east, north] = bounds;
    if !west.is_finite()
        || !south.is_finite()
        || !east.is_finite()
        || !north.is_finite()
        || north <= south
    {
        return None;
    }
    let south = south.clamp(-90.0, 90.0);
    let north = north.clamp(-90.0, 90.0);
    let raw_span = longitude_span(west, east);
    let full_longitude = raw_span >= 360.0 - 1e-9;
    let (west, span) = if full_longitude {
        (-180.0, 360.0)
    } else {
        let west = ((west + 180.0).rem_euclid(360.0)) - 180.0;
        let east = ((east + 180.0).rem_euclid(360.0)) - 180.0;
        (west, longitude_span(west, east))
    };
    if north <= south || span <= 1e-9 {
        return None;
    }
    if full_longitude && south <= -90.0 + 1e-9 && north >= 90.0 - 1e-9 {
        return Some(full);
    }
    if overview.sampled_times
        || (overview.sampled
            && (!overview.aggregated
                || overview
                    .points
                    .iter()
                    .any(|point| point.footprint.is_none())))
    {
        return Some(full);
    }
    let reference_longitude = (west + span * 0.5 + 180.0).rem_euclid(360.0) - 180.0;
    let half_span = span * 0.5;
    let point_intersects = |point: &MapPoint| -> bool {
        let latitude = f64::from(point.latitude);
        let longitude = f64::from(point.longitude);
        let center_valid =
            latitude.is_finite() && longitude.is_finite() && (-90.0..=90.0).contains(&latitude);
        if center_valid
            && latitude >= south - 1e-9
            && latitude <= north + 1e-9
            && (full_longitude || longitude_in_bounds(longitude, west, east))
        {
            return true;
        }
        let Some(footprint) = point.footprint else {
            return false;
        };
        let mut min_longitude = f64::INFINITY;
        let mut max_longitude = f64::NEG_INFINITY;
        let mut min_latitude = f64::INFINITY;
        let mut max_latitude = f64::NEG_INFINITY;
        for corner in footprint {
            let longitude = longitude_delta(f64::from(corner[0]), reference_longitude);
            let latitude = f64::from(corner[1]);
            if !longitude.is_finite() || !latitude.is_finite() {
                return false;
            }
            min_longitude = min_longitude.min(longitude);
            max_longitude = max_longitude.max(longitude);
            min_latitude = min_latitude.min(latitude);
            max_latitude = max_latitude.max(latitude);
        }
        (full_longitude
            || (max_longitude >= -half_span - 1e-9 && min_longitude <= half_span + 1e-9))
            && max_latitude >= south - 1e-9
            && min_latitude <= north + 1e-9
    };
    let mut row_start = usize::MAX;
    let mut row_end = 0;
    let mut column_start = usize::MAX;
    let mut column_end = 0;
    let mut include = |cell: MapSourceWindow| {
        let cell = cell.clamped(rows, columns);
        if cell.is_empty() {
            return;
        }
        row_start = row_start.min(cell.row_start);
        row_end = row_end.max(cell.row_end);
        column_start = column_start.min(cell.column_start);
        column_end = column_end.max(cell.column_end);
    };
    let mut matched = false;
    for (point, &cell) in overview.points.iter().zip(cells) {
        if point_intersects(point) {
            include(cell);
            matched = true;
        }
    }
    if !matched {
        let center_latitude = (south + north) * 0.5;
        let mut nearest = overview
            .points
            .iter()
            .enumerate()
            .filter_map(|(index, point)| {
                if !point.longitude.is_finite()
                    || !point.latitude.is_finite()
                    || !(-90.0..=90.0).contains(&point.latitude)
                {
                    return None;
                }
                let dx = longitude_delta(f64::from(point.longitude), reference_longitude);
                let dy = f64::from(point.latitude) - center_latitude;
                Some((dx * dx + dy * dy, index))
            })
            .collect::<Vec<_>>();
        nearest.sort_by(|left, right| left.0.total_cmp(&right.0));
        for &(_, index) in nearest.iter().take(4) {
            include(cells[index]);
            matched = true;
        }
    }
    matched.then(|| {
        MapSourceWindow {
            row_start,
            row_end,
            column_start,
            column_end,
        }
        .expanded(padding, rows, columns)
    })
}

pub(crate) fn sampled_indexes(length: usize, wanted: usize) -> Vec<usize> {
    let count = length.min(wanted.max(1));
    if count == 1 {
        return vec![0];
    }
    (0..count)
        .map(|index| index * (length - 1) / (count - 1))
        .collect()
}

fn map_sample_indexes(
    rows: usize,
    columns: usize,
    budget: usize,
    full_swath_width: bool,
) -> (Vec<usize>, Vec<usize>) {
    let budget = budget.max(1);
    // Retain every cross-track pixel when one scanline fits. Otherwise group
    // columns as well as rows; renderer stride would leave footprint holes.
    let full_swath_width = full_swath_width && columns <= budget;
    let row_target = if full_swath_width {
        (budget / columns).max(1).min(rows)
    } else {
        rows.min((budget as f64 * rows as f64 / columns as f64).sqrt().ceil() as usize)
            .max(1)
    }
    .min(budget);
    let column_target = if full_swath_width {
        columns
    } else {
        columns.min((budget / row_target).max(1))
    };
    (
        sampled_indexes(rows, row_target),
        sampled_indexes(columns, column_target),
    )
}

fn map_sample_times(count: usize, time: Option<usize>, budget: usize) -> Vec<usize> {
    time.map_or_else(
        || sampled_indexes(count, budget.max(1)),
        |index| vec![index],
    )
}

fn sample_cell_edges(indexes: &[usize], length: usize) -> Vec<(usize, usize)> {
    indexes
        .iter()
        .enumerate()
        .map(|(index, &position)| {
            let first = if index == 0 {
                0
            } else {
                (indexes[index - 1] + position) / 2 + 1
            };
            let last = if index + 1 == indexes.len() {
                length - 1
            } else {
                (position + indexes[index + 1]) / 2
            };
            (first, last)
        })
        .collect()
}

#[derive(Debug, Clone)]
struct RegularGridBounds {
    latitude_edges: Vec<f64>,
    longitude_edges: Vec<f64>,
}

impl RegularGridBounds {
    fn from_axes(latitudes: &[f64], longitudes: &[f64]) -> Option<Self> {
        Some(Self {
            latitude_edges: axis_edges(latitudes, true)?,
            longitude_edges: axis_edges(longitudes, false)?,
        })
    }

    fn footprint(&self, rows: (usize, usize), columns: (usize, usize)) -> Option<[[f32; 2]; 4]> {
        let latitude_a = *self.latitude_edges.get(rows.0)?;
        let latitude_b = *self.latitude_edges.get(rows.1 + 1)?;
        let longitude_a = *self.longitude_edges.get(columns.0)?;
        let longitude_b = *self.longitude_edges.get(columns.1 + 1)?;
        if ![latitude_a, latitude_b, longitude_a, longitude_b]
            .into_iter()
            .all(f64::is_finite)
        {
            return None;
        }
        let normalize = |longitude: f64| ((longitude + 180.0).rem_euclid(360.0) - 180.0) as f32;
        Some([
            [normalize(longitude_a), latitude_a as f32],
            [normalize(longitude_b), latitude_a as f32],
            [normalize(longitude_b), latitude_b as f32],
            [normalize(longitude_a), latitude_b as f32],
        ])
    }
}

fn axis_edges(values: &[f64], latitude: bool) -> Option<Vec<f64>> {
    if values.len() < 2 || values.iter().any(|value| !value.is_finite()) {
        return None;
    }
    let mut values = values.to_vec();
    if !latitude {
        for index in 1..values.len() {
            while values[index] - values[index - 1] > 180.0 {
                values[index] -= 360.0;
            }
            while values[index] - values[index - 1] < -180.0 {
                values[index] += 360.0;
            }
        }
    }
    let mut direction = 0.0_f64;
    for pair in values.windows(2) {
        let delta = pair[1] - pair[0];
        if delta == 0.0 {
            return None;
        }
        if direction == 0.0 {
            direction = delta.signum();
        } else if delta.signum() != direction {
            return None;
        }
    }
    let mut edges = Vec::with_capacity(values.len() + 1);
    for index in 0..=values.len() {
        let edge = if index == 0 {
            values[0] - (values[1] - values[0]) * 0.5
        } else if index == values.len() {
            values[values.len() - 1] + (values[values.len() - 1] - values[values.len() - 2]) * 0.5
        } else {
            (values[index - 1] + values[index]) * 0.5
        };
        edges.push(edge);
    }
    if latitude && edges.iter().any(|value| !(-90.0..=90.0).contains(value)) {
        return None;
    }
    Some(edges)
}

fn regular_grid_bounds(
    file: &File,
    geolocation: &Geolocation,
    latitude_shape: &[usize],
    longitude_shape: &[usize],
    rows: usize,
    columns: usize,
    encoding: h5jive_data::ValueEncoding,
) -> Option<RegularGridBounds> {
    if geolocation.latitude_bounds.is_some()
        || geolocation.longitude_bounds.is_some()
        || latitude_shape != [rows]
        || longitude_shape != [columns]
    {
        return None;
    }
    let latitude = file
        .masked_region_with_encoding(&geolocation.latitude, &[0], &[rows], encoding)
        .ok()?;
    let longitude = file
        .masked_region_with_encoding(&geolocation.longitude, &[0], &[columns], encoding)
        .ok()?;
    let values = |region: Region| -> Option<Vec<f64>> {
        (0..region.data.len())
            .map(|index| region.finite_at(index))
            .collect()
    };
    RegularGridBounds::from_axes(&values(latitude)?, &values(longitude)?)
}

fn projected_axis_values(
    file: &File,
    path: &str,
    shape: &[usize],
    expected: usize,
    encoding: h5jive_data::ValueEncoding,
) -> Result<Vec<f64>, String> {
    let (start, count) = match shape {
        [length] if *length == expected => (vec![0], vec![expected]),
        [1, length] if *length == expected => (vec![0, 0], vec![1, expected]),
        _ => {
            return Err(format!(
                "Projected coordinate {path} shape {shape:?} does not match spatial axis length {expected}"
            ))
        }
    };
    let region = file
        .masked_region_with_encoding(path, &start, &count, encoding)
        .map_err(|error| error.to_string())?;
    (0..expected)
        .map(|index| region.finite_at(index))
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| format!("Projected coordinate {path} contains missing or non-finite values"))
}

fn projected_axis_edges(values: &[f64]) -> Option<Vec<f64>> {
    if values.len() < 2 || values.iter().any(|value| !value.is_finite()) {
        return None;
    }
    let mut direction = 0.0_f64;
    for pair in values.windows(2) {
        let delta = pair[1] - pair[0];
        if delta == 0.0 {
            return None;
        }
        if direction == 0.0 {
            direction = delta.signum();
        } else if delta.signum() != direction {
            return None;
        }
    }
    let mut edges = Vec::with_capacity(values.len() + 1);
    for index in 0..=values.len() {
        let edge = if index == 0 {
            values[0] - (values[1] - values[0]) * 0.5
        } else if index == values.len() {
            values[values.len() - 1] + (values[values.len() - 1] - values[values.len() - 2]) * 0.5
        } else {
            (values[index - 1] + values[index]) * 0.5
        };
        edges.push(edge);
    }
    Some(edges)
}

struct ProjectedAxisCells {
    intervals: Vec<[f64; 2]>,
    contiguous: bool,
}

fn projected_axis_cells(
    file: &File,
    path: Option<&str>,
    values: &[f64],
    deduce: bool,
) -> Result<Option<ProjectedAxisCells>, String> {
    let intervals = if let Some(path) = path {
        let shape = file
            .dataset_info(path)
            .map_err(|error| error.to_string())?
            .shape;
        if shape.iter().product::<usize>() != values.len().saturating_mul(2)
            || shape.last() != Some(&2)
        {
            return Err(format!(
                "Projected bounds {path} do not match their coordinate"
            ));
        }
        let region = file
            .masked_region_with_encoding(
                path,
                &vec![0; shape.len()],
                &shape,
                h5jive_data::ValueEncoding::Physical,
            )
            .map_err(|error| error.to_string())?;
        values.iter().enumerate().map(|(index, &center)| {
            let first = region.finite_at(index * 2);
            let last = region.finite_at(index * 2 + 1);
            match (first, last) {
                (Some(first), Some(last)) if center >= first.min(last) && center <= first.max(last) => Ok([first, last]),
                _ => Err(format!("Projected bounds {path} contain missing/invalid endpoints or exclude their coordinate at index {index}")),
            }
        }).collect::<Result<Vec<_>, _>>()?
    } else if deduce {
        let Some(edges) = projected_axis_edges(values) else {
            return Ok(None);
        };
        edges.windows(2).map(|pair| [pair[0], pair[1]]).collect()
    } else {
        return Ok(None);
    };
    let contiguous = intervals.windows(2).all(|pair| {
        let scale = pair[0][1].abs().max(pair[1][0].abs()).max(1.0);
        (pair[0][1] - pair[1][0]).abs() <= 32.0 * f64::EPSILON * scale
            && (pair[0][1] - pair[0][0]).signum() == (pair[1][1] - pair[1][0]).signum()
    });
    Ok(Some(ProjectedAxisCells {
        intervals,
        contiguous,
    }))
}

fn projected_geographic(projected: &ProjectedGeolocation, x: f64, y: f64) -> Option<(f64, f64)> {
    let (longitude, latitude) = projected.inverse(x, y)?;
    (longitude.is_finite() && latitude.is_finite() && (-90.0..=90.0).contains(&latitude))
        .then_some((longitude, latitude))
}

#[cfg(test)]
mod cell_tests {
    use super::*;

    fn overview_data(points: Vec<MapPoint>, cells: Vec<MapSourceWindow>) -> MapData {
        let has_footprints = points.iter().any(|point| point.footprint.is_some());
        MapData {
            rgb_samples: None,
            points,
            ranges: ColorRanges::default(),
            aggregated: false,
            sampled: false,
            sampled_times: false,
            preview: false,
            has_footprints,
            source_cells: Some(cells),
        }
    }

    fn overview_point(longitude: f32, latitude: f32, footprint: Option<[[f32; 2]; 4]>) -> MapPoint {
        MapPoint {
            rgb: None,
            latitude,
            longitude,
            value: 1.0,
            special: None,
            scan_direction: None,
            footprint,
        }
    }

    #[test]
    fn source_window_helpers_clamp_expand_and_measure() {
        let full = MapSourceWindow::full(10, 20);
        assert_eq!(
            full,
            MapSourceWindow {
                row_start: 0,
                row_end: 10,
                column_start: 0,
                column_end: 20,
            }
        );
        assert_eq!((full.rows(), full.columns(), full.cells()), (10, 20, 200));
        assert!(!full.is_empty());

        let clamped = MapSourceWindow {
            row_start: 20,
            row_end: 30,
            column_start: 25,
            column_end: 30,
        }
        .clamped(10, 20);
        assert!(clamped.is_empty());
        assert_eq!(clamped.row_start, 10);
        assert_eq!(clamped.column_start, 20);

        let expanded = MapSourceWindow {
            row_start: 2,
            row_end: 8,
            column_start: 3,
            column_end: 9,
        }
        .expanded(5, 10, 20);
        assert_eq!(
            expanded,
            MapSourceWindow {
                row_start: 0,
                row_end: 10,
                column_start: 0,
                column_end: 14,
            }
        );
    }

    #[test]
    fn visible_source_window_tracks_wrapped_dateline_bounds() {
        let overview = overview_data(
            vec![
                overview_point(179.5, 5.0, None),
                overview_point(-179.5, 5.0, None),
                overview_point(0.0, 5.0, None),
            ],
            vec![
                MapSourceWindow::full(2, 2),
                MapSourceWindow {
                    row_start: 3,
                    row_end: 5,
                    column_start: 8,
                    column_end: 10,
                },
                MapSourceWindow {
                    row_start: 6,
                    row_end: 8,
                    column_start: 15,
                    column_end: 18,
                },
            ],
        );
        let window =
            map_visible_source_window(&overview, &[10, 20], [179.0, 0.0, -179.0, 10.0], 0).unwrap();
        assert_eq!(
            window,
            MapSourceWindow {
                row_start: 0,
                row_end: 5,
                column_start: 0,
                column_end: 10,
            }
        );
        let padded =
            map_visible_source_window(&overview, &[10, 20], [179.0, 0.0, -179.0, 10.0], 1).unwrap();
        assert_eq!(
            padded,
            MapSourceWindow {
                row_start: 0,
                row_end: 6,
                column_start: 0,
                column_end: 11,
            }
        );
        let outside_range =
            map_visible_source_window(&overview, &[10, 20], [-180.5, 0.0, -178.0, 10.0], 0)
                .unwrap();
        assert_eq!(outside_range, window);
    }

    #[test]
    fn visible_source_window_keeps_footprints_whose_center_is_outside() {
        let overview = overview_data(
            vec![
                overview_point(
                    0.0,
                    0.0,
                    Some([[4.0, -1.0], [6.0, -1.0], [6.0, 1.0], [4.0, 1.0]]),
                ),
                overview_point(5.0, 0.0, None),
            ],
            vec![
                MapSourceWindow {
                    row_start: 1,
                    row_end: 3,
                    column_start: 1,
                    column_end: 3,
                },
                MapSourceWindow {
                    row_start: 8,
                    row_end: 10,
                    column_start: 8,
                    column_end: 10,
                },
            ],
        );
        let window =
            map_visible_source_window(&overview, &[10, 10], [4.8, -0.5, 5.2, 0.5], 0).unwrap();
        assert_eq!(
            window,
            MapSourceWindow {
                row_start: 1,
                row_end: 10,
                column_start: 1,
                column_end: 10,
            }
        );
    }

    #[test]
    fn visible_source_window_uses_nearest_cells_when_nothing_intersects() {
        let overview = overview_data(
            vec![overview_point(10.0, 10.0, None)],
            vec![MapSourceWindow {
                row_start: 4,
                row_end: 6,
                column_start: 7,
                column_end: 9,
            }],
        );
        let window =
            map_visible_source_window(&overview, &[10, 10], [0.0, 0.0, 1.0, 1.0], 0).unwrap();
        assert_eq!(
            window,
            MapSourceWindow {
                row_start: 4,
                row_end: 6,
                column_start: 7,
                column_end: 9,
            }
        );
    }

    #[test]
    fn visible_source_window_keeps_unsampled_points_between_overview_centers() {
        let columns = 1_000_000;
        let indexes = sampled_indexes(columns, 1000);
        let mut overview = overview_data(
            indexes
                .iter()
                .map(|&column| overview_point(-50.0 + column as f32 * 0.0001, 0.0, None))
                .collect(),
            sample_cell_edges(&indexes, columns)
                .into_iter()
                .map(|(start, end)| MapSourceWindow {
                    row_start: 0,
                    row_end: 1,
                    column_start: start,
                    column_end: end + 1,
                })
                .collect(),
        );
        overview.sampled = true;
        let window =
            map_visible_source_window(&overview, &[1, columns], [-49.98, -1.0, -49.83, 1.0], 2)
                .unwrap();
        assert_eq!(window, MapSourceWindow::full(1, columns));
        assert!(window.contains(MapSourceWindow {
            row_start: 0,
            row_end: 1,
            column_start: 200,
            column_end: 1700,
        }));

        // A sampled native footprint bounds only that pixel, not the entire
        // block of omitted source cells represented by its overview entry.
        for point in &mut overview.points {
            let x = point.longitude;
            point.footprint = Some([
                [x - 0.00005, -0.5],
                [x + 0.00005, -0.5],
                [x + 0.00005, 0.5],
                [x - 0.00005, 0.5],
            ]);
        }
        overview.has_footprints = true;
        assert_eq!(
            map_visible_source_window(&overview, &[1, columns], [-49.98, -1.0, -49.83, 1.0], 2,),
            Some(window)
        );
    }

    #[test]
    fn visible_source_window_refines_complete_aggregated_footprints() {
        let first = MapSourceWindow::full(500, 500);
        let second = MapSourceWindow {
            row_start: 500,
            row_end: 1000,
            column_start: 500,
            column_end: 1000,
        };
        let mut overview = overview_data(
            vec![
                overview_point(
                    0.0,
                    0.0,
                    Some([[-2.0, -2.0], [2.0, -2.0], [2.0, 2.0], [-2.0, 2.0]]),
                ),
                overview_point(
                    50.0,
                    50.0,
                    Some([[48.0, 48.0], [52.0, 48.0], [52.0, 52.0], [48.0, 52.0]]),
                ),
            ],
            vec![first, second],
        );
        overview.sampled = true;
        overview.aggregated = true;
        let bounds = [0.0, -0.5, 1.0, 0.5];
        assert_eq!(
            map_visible_source_window(&overview, &[1000, 1000], bounds, 2),
            Some(first.expanded(2, 1000, 1000))
        );
        overview.points[1].footprint = None;
        assert_eq!(
            map_visible_source_window(&overview, &[1000, 1000], bounds, 2),
            Some(MapSourceWindow::full(1000, 1000)),
            "a block without coverage may contain visible omitted points"
        );
    }

    #[test]
    fn global_and_antipodal_extents_remain_fittable() {
        let global = (0..36)
            .flat_map(|index| {
                [-60.0, 0.0, 60.0].map(move |latitude| MapPoint {
                    rgb: None,
                    longitude: -175.0 + index as f32 * 10.0,
                    latitude,
                    value: 1.0,
                    special: None,
                    scan_direction: None,
                    footprint: None,
                })
            })
            .collect::<Vec<_>>();
        assert!(geospatial_center(&global, h5jive_data::ScanFilter::Both).is_none());
        let extent = geospatial_extent(&global, h5jive_data::ScanFilter::Both).unwrap();
        let view = MapViewport::fit(
            extent.center,
            extent.longitude_span,
            extent.latitude_span,
            4096.0,
        );
        assert_eq!(view.zoom, 1.0);
        for point in &global {
            let p = view.project([0., 0.], [720., 360.], point.longitude, point.latitude);
            assert!((0.0..=720.0).contains(&p[0]) && (0.0..=360.0).contains(&p[1]));
        }
        let opposite = [-90.0, 90.0].map(|longitude| MapPoint {
            rgb: None,
            longitude,
            latitude: 0.0,
            value: 1.0,
            special: None,
            scan_direction: None,
            footprint: None,
        });
        assert!(geospatial_extent(&opposite, h5jive_data::ScanFilter::Both).is_some());
        assert!(geospatial_extent(&[], h5jive_data::ScanFilter::Both).is_none());
    }

    #[test]
    fn flat_map_fit_keeps_dateline_samples_and_footprints_visible() {
        let points = [-179.9, 179.9].map(|longitude| MapPoint {
            rgb: None,
            longitude,
            latitude: 0.0,
            value: 1.0,
            special: None,
            scan_direction: None,
            footprint: Some([
                [longitude - 0.01, -0.01],
                [longitude + 0.01, -0.01],
                [longitude + 0.01, 0.01],
                [longitude - 0.01, 0.01],
            ]),
        });
        let extent = geospatial_extent(&points, h5jive_data::ScanFilter::Both).unwrap();
        let view = MapViewport::fit(
            extent.center,
            extent.longitude_span,
            extent.latitude_span,
            4096.0,
        );
        for point in points {
            for [longitude, latitude] in
                std::iter::once([point.longitude, point.latitude]).chain(point.footprint.unwrap())
            {
                let [x, y] = view.project([0.0, 0.0], [720.0, 360.0], longitude, latitude);
                assert!((0.0..=720.0).contains(&x), "{longitude} projects to {x}");
                assert!((0.0..=360.0).contains(&y));
            }
        }
    }

    #[test]
    fn extent_wraps_across_the_antimeridian_and_includes_footprints() {
        let point = |longitude: f32, latitude: f32, footprint: Option<[[f32; 2]; 4]>| MapPoint {
            rgb: None,
            latitude,
            longitude,
            value: 1.0,
            special: None,
            scan_direction: None,
            footprint,
        };
        let extent = geospatial_extent(
            &[
                point(179.95, 0.1, None),
                point(
                    -179.95,
                    0.2,
                    Some([
                        [-179.98, 0.05],
                        [-179.92, 0.05],
                        [-179.92, 0.25],
                        [-179.98, 0.25],
                    ]),
                ),
            ],
            h5jive_data::ScanFilter::Both,
        )
        .unwrap();
        assert!((extent.center[0].abs() - 180.0).abs() < 0.02);
        assert!((extent.longitude_span - 0.13).abs() < 0.01);
        assert!((extent.latitude_span - 0.2).abs() < 0.01);
    }

    #[test]
    fn sampled_cells_cover_every_source_pixel_without_gaps() {
        for length in 1..100 {
            for wanted in 1..=length {
                let indexes = sampled_indexes(length, wanted);
                let cells = sample_cell_edges(&indexes, length);
                assert_eq!(cells.first().unwrap().0, 0);
                assert_eq!(cells.last().unwrap().1, length - 1);
                for pair in cells.windows(2) {
                    assert_eq!(pair[0].1 + 1, pair[1].0);
                }
            }
        }
    }

    #[test]
    fn swath_sampling_keeps_every_across_track_pixel() {
        let (rows, columns) = map_sample_indexes(1250, 32, 500, true);
        assert_eq!(rows.len(), 15);
        assert_eq!(columns, (0..32).collect::<Vec<_>>());
        let (_, grid_columns) = map_sample_indexes(1250, 32, 500, false);
        assert!(grid_columns.len() < 32);
    }

    #[test]
    fn swath_sampling_respects_budgets_smaller_than_one_scanline() {
        for (height, width) in [(100, 1000), (1, 1000), (1000, 1)] {
            for budget in [1, 2, 64, 999, 1000] {
                for swath in [false, true] {
                    let (rows, columns) = map_sample_indexes(height, width, budget, swath);
                    assert!(!rows.is_empty() && !columns.is_empty());
                    assert!(rows.len() * columns.len() <= budget);
                    let row_cells = sample_cell_edges(&rows, height);
                    let column_cells = sample_cell_edges(&columns, width);
                    assert_eq!(row_cells.first().unwrap().0, 0);
                    assert_eq!(row_cells.last().unwrap().1, height - 1);
                    assert_eq!(column_cells.first().unwrap().0, 0);
                    assert_eq!(column_cells.last().unwrap().1, width - 1);
                    assert!(row_cells.windows(2).all(|pair| pair[0].1 + 1 == pair[1].0));
                    assert!(column_cells
                        .windows(2)
                        .all(|pair| pair[0].1 + 1 == pair[1].0));
                }
            }
        }
    }

    #[test]
    fn map_budget_is_shared_across_selected_times() {
        assert_eq!(map_sample_times(10, None, 3), [0, 4, 9]);
        assert_eq!(map_sample_times(10, Some(7), 3), [7]);
        for budget in [1, 2, 3, 10, 64] {
            let times = map_sample_times(10, None, budget);
            let (rows, columns) = map_sample_indexes(100, 1000, budget / times.len(), true);
            assert!(times.len() * rows.len() * columns.len() <= budget);
        }
        let mut overview = overview_data(
            vec![overview_point(
                0.0,
                0.0,
                Some([[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]]),
            )],
            vec![MapSourceWindow::full(2, 2)],
        );
        overview.sampled = true;
        overview.aggregated = true;
        overview.sampled_times = true;
        assert_eq!(
            map_visible_source_window(&overview, &[10, 100, 1000], [-0.5, -0.5, 0.5, 0.5], 2),
            Some(MapSourceWindow::full(100, 1000)),
            "omitted slices may have different geolocation"
        );
    }

    #[test]
    fn cell_average_excludes_fill_and_nonfinite_values() {
        let values = Region {
            missing: None,
            data: vec![1.0, 2.0, f64::NAN, 3.0, -999.0, 5.0],
            shape: vec![2, 3],
            fill_value: Some(-999.0),
        };
        assert_eq!(cell_average(&values, 3, (0, 1), (0, 2)), Some(2.75));
        assert_eq!(cell_average(&values, 3, (0, 0), (2, 2)), None);
    }

    #[test]
    fn padded_scanline_uses_only_valid_columns_for_tile_edges() {
        let latitudes = Region {
            missing: None,
            data: vec![-999.0, 4.0, 4.0, 4.0, -999.0],
            shape: vec![1, 5],
            fill_value: Some(-999.0),
        };
        let longitudes = Region {
            missing: None,
            data: vec![-999.0, 10.0, 11.0, 12.0, -999.0],
            shape: vec![1, 5],
            fill_value: Some(-999.0),
        };
        assert_eq!(
            valid_column_in_cell(&latitudes, &longitudes, 0, 5, (0, 2), 0),
            Some(1)
        );
        assert_eq!(
            valid_column_in_cell(&latitudes, &longitudes, 0, 5, (2, 4), 4),
            Some(3)
        );
        assert_eq!(
            valid_column_in_cell(&latitudes, &longitudes, 0, 5, (0, 0), 0),
            None
        );
    }

    #[test]
    fn padded_edge_row_uses_the_next_valid_scanline() {
        let latitudes = Region {
            missing: None,
            data: vec![-999.0, -999.0, 3.0, 3.0],
            shape: vec![2, 2],
            fill_value: Some(-999.0),
        };
        let longitudes = Region {
            missing: None,
            data: vec![-999.0, -999.0, 10.0, 11.0],
            shape: vec![2, 2],
            fill_value: Some(-999.0),
        };
        assert_eq!(
            valid_edge_pixel(&latitudes, &longitudes, 2, (0, 1), (0, 1), false, false),
            Some((1, 0))
        );
        assert_eq!(
            valid_edge_pixel(&latitudes, &longitudes, 2, (0, 1), (0, 1), false, true),
            Some((1, 1))
        );
        assert_eq!(
            valid_center_pixel(&latitudes, &longitudes, 2, (0, 1), (0, 1), 0, 0),
            Some((1, 0))
        );
    }

    #[test]
    fn regular_grid_bounds_follow_axis_midpoints_and_sampled_cells() {
        let grid = RegularGridBounds::from_axes(
            &[49.4, 49.3583333333333, 49.3166666666667],
            &[-124.766666633333, -124.724999966667, -124.6833333],
        )
        .unwrap();
        let one = grid.footprint((0, 0), (0, 0)).unwrap();
        let close = |actual: f32, expected: f64| (f64::from(actual) - expected).abs() < 1e-4;
        assert!(close(one[0][0], -124.7875));
        assert!(close(one[0][1], 49.4208333333333));
        assert!(close(one[2][0], -124.7458333));
        assert!(close(one[2][1], 49.3791666666667));

        let sampled = grid.footprint((0, 1), (0, 1)).unwrap();
        assert!(close(sampled[0][0], -124.7875));
        assert!(close(sampled[2][0], -124.704166666667));
        assert!(close(sampled[0][1], 49.4208333333333));
        assert!(close(sampled[2][1], 49.3375));
    }

    #[test]
    fn regular_grid_bounds_reject_nonmonotonic_axes() {
        assert!(RegularGridBounds::from_axes(&[0.0, 1.0, 0.5], &[10.0, 11.0]).is_none());
        assert!(RegularGridBounds::from_axes(&[0.0], &[10.0, 11.0]).is_none());
    }

    #[test]
    fn outer_corner_uses_coordinate_direction_instead_of_corner_order() {
        let latitudes = Region {
            missing: None,
            data: vec![0.5, 0.5, 1.5, 1.5],
            shape: vec![2, 2],
            fill_value: None,
        };
        let longitudes = Region {
            missing: None,
            data: vec![0.5, 1.5, 0.5, 1.5],
            shape: vec![2, 2],
            fill_value: None,
        };
        // Corners are ordered northeast, southwest, northwest, southeast.
        let latitude_bounds = Region {
            missing: None,
            data: vec![1.0, 0.0, 1.0, 0.0, 1.0, 0.0, 1.0, 0.0],
            shape: vec![2, 4],
            fill_value: None,
        };
        let longitude_bounds = Region {
            missing: None,
            data: vec![1.0, 0.0, 0.0, 1.0, 2.0, 1.0, 1.0, 2.0],
            shape: vec![2, 4],
            fill_value: None,
        };
        assert_eq!(
            outer_pixel_corner(
                &latitude_bounds,
                &longitude_bounds,
                &latitudes,
                &longitudes,
                0,
                0,
                2,
                -1.0,
                -1.0,
            ),
            Some([0.0, 0.0])
        );
        assert_eq!(
            outer_pixel_corner(
                &latitude_bounds,
                &longitude_bounds,
                &latitudes,
                &longitudes,
                0,
                1,
                2,
                1.0,
                -1.0,
            ),
            Some([2.0, 0.0])
        );
    }

    #[test]
    fn mixed_scan_cells_are_not_labeled_as_one_direction() {
        let scan = ScanDirection {
            path: "scan_direction".into(),
            constant: None,
            forward_values: vec![1],
            backward_values: vec![2],
            default_filter: h5jive_data::ScanFilter::Forward,
        };
        let values = Region {
            missing: None,
            data: vec![1.0, 1.0, 1.0, 2.0],
            shape: vec![2, 2],
            fill_value: None,
        };
        assert_eq!(
            cell_scan_class(&scan, &values, 2, (0, 0), (0, 1)),
            ScanDirectionClass::Forward
        );
        assert_eq!(
            cell_scan_class(&scan, &values, 2, (0, 1), (0, 1)),
            ScanDirectionClass::Other
        );
    }
}

fn sample_bounds_line_region(
    file: &File,
    path: &str,
    shape: &[usize],
    time: usize,
    source_row: usize,
    first_column: usize,
    width: usize,
    encoding: h5jive_data::ValueEncoding,
) -> Result<Region, String> {
    let (start, count) = if shape.len() == 4 {
        (
            vec![time, source_row, first_column, 0],
            vec![1, 1, width, 4],
        )
    } else {
        (vec![source_row, first_column, 0], vec![1, width, 4])
    };
    file.masked_region_with_encoding(path, &start, &count, encoding)
        .map_err(|error| error.to_string())
}

#[allow(clippy::too_many_arguments)]
fn sample_bounds_line_pair_region(
    file: &File,
    latitude_path: &str,
    longitude_path: &str,
    latitude_shape: &[usize],
    longitude_shape: &[usize],
    time: usize,
    source_row: usize,
    first_column: usize,
    width: usize,
    encoding: h5jive_data::ValueEncoding,
) -> Result<(Region, Region), String> {
    if latitude_shape != longitude_shape || !matches!(latitude_shape.len(), 3 | 4) {
        return Ok((
            sample_bounds_line_region(
                file,
                latitude_path,
                latitude_shape,
                time,
                source_row,
                first_column,
                width,
                encoding,
            )?,
            sample_bounds_line_region(
                file,
                longitude_path,
                longitude_shape,
                time,
                source_row,
                first_column,
                width,
                encoding,
            )?,
        ));
    }
    let (start, count) = if latitude_shape.len() == 4 {
        (
            vec![time, source_row, first_column, 0],
            vec![1, 1, width, 4],
        )
    } else {
        (vec![source_row, first_column, 0], vec![1, width, 4])
    };
    file.geographic_coordinate_pair(latitude_path, longitude_path, &start, &count, encoding)
        .map_err(|error| error.to_string())
}

#[allow(clippy::too_many_arguments)]
fn sample_bounds_pair_region(
    file: &File,
    latitude_path: &str,
    longitude_path: &str,
    latitude_shape: &[usize],
    longitude_shape: &[usize],
    time: usize,
    time_count: usize,
    first_row: usize,
    first_column: usize,
    rows: usize,
    width: usize,
    encoding: h5jive_data::ValueEncoding,
) -> Result<(Region, Region), String> {
    let region_bounds = |shape: &[usize]| {
        if shape.len() == 4 && shape[0] == time_count {
            (
                vec![time, first_row, first_column, 0],
                vec![1, rows, width, 4],
            )
        } else {
            (vec![first_row, first_column, 0], vec![rows, width, 4])
        }
    };
    if latitude_shape == longitude_shape {
        let (start, count) = region_bounds(latitude_shape);
        return file
            .geographic_coordinate_pair(latitude_path, longitude_path, &start, &count, encoding)
            .map_err(|error| error.to_string());
    }
    let (latitude_start, latitude_count) = region_bounds(latitude_shape);
    let (longitude_start, longitude_count) = region_bounds(longitude_shape);
    Ok((
        file.masked_region_with_encoding(latitude_path, &latitude_start, &latitude_count, encoding)
            .map_err(|error| error.to_string())?,
        file.masked_region_with_encoding(
            longitude_path,
            &longitude_start,
            &longitude_count,
            encoding,
        )
        .map_err(|error| error.to_string())?,
    ))
}

#[cfg(test)]
fn cell_average(
    values: &Region,
    width: usize,
    rows: (usize, usize),
    columns: (usize, usize),
) -> Option<f64> {
    let mut sum = 0.0;
    let mut count = 0usize;
    for row in rows.0..=rows.1 {
        for column in columns.0..=columns.1 {
            if let Some(value) = values.finite_at(row * width + column) {
                sum += value;
                count += 1;
            }
        }
    }
    (count > 0).then_some(sum / count as f64)
}

fn cell_scan_class(
    scan: &ScanDirection,
    values: &Region,
    width: usize,
    rows: (usize, usize),
    columns: (usize, usize),
) -> ScanDirectionClass {
    let mut class = None;
    for row in rows.0..=rows.1 {
        for column in columns.0..=columns.1 {
            let next = scan.classify(
                values.data[row * width + column],
                values.fill_at(row * width + column),
            );
            if class.is_some_and(|previous| previous != next) {
                return ScanDirectionClass::Other;
            }
            class = Some(next);
        }
    }
    class.unwrap_or(ScanDirectionClass::Other)
}

fn longitude_delta(value: f64, reference: f64) -> f64 {
    (value - reference + 180.0).rem_euclid(360.0) - 180.0
}

fn valid_geo(latitudes: &Region, longitudes: &Region, index: usize) -> Option<(f64, f64)> {
    let latitude = latitudes.finite_at(index)?;
    let longitude = longitudes.finite_at(index)?;
    (-90.0..=90.0)
        .contains(&latitude)
        .then_some((latitude, longitude))
}

fn valid_column_in_cell(
    latitudes: &Region,
    longitudes: &Region,
    row: usize,
    width: usize,
    columns: (usize, usize),
    preferred: usize,
) -> Option<usize> {
    (columns.0..=columns.1)
        .filter(|&column| valid_geo(latitudes, longitudes, row * width + column).is_some())
        .min_by_key(|&column| column.abs_diff(preferred))
}

fn valid_edge_pixel(
    latitudes: &Region,
    longitudes: &Region,
    width: usize,
    rows: (usize, usize),
    columns: (usize, usize),
    from_bottom: bool,
    from_right: bool,
) -> Option<(usize, usize)> {
    let preferred = if from_right { columns.1 } else { columns.0 };
    let mut search = rows.0..=rows.1;
    if from_bottom {
        search.rev().find_map(|row| {
            valid_column_in_cell(latitudes, longitudes, row, width, columns, preferred)
                .map(|column| (row, column))
        })
    } else {
        search.find_map(|row| {
            valid_column_in_cell(latitudes, longitudes, row, width, columns, preferred)
                .map(|column| (row, column))
        })
    }
}

fn valid_center_pixel(
    latitudes: &Region,
    longitudes: &Region,
    width: usize,
    rows: (usize, usize),
    columns: (usize, usize),
    preferred_row: usize,
    preferred_column: usize,
) -> Option<(usize, usize)> {
    (rows.0..=rows.1)
        .filter_map(|row| {
            valid_column_in_cell(latitudes, longitudes, row, width, columns, preferred_column)
                .map(|column| (row, column))
        })
        .min_by_key(|&(row, column)| {
            (
                row.abs_diff(preferred_row),
                column.abs_diff(preferred_column),
            )
        })
}

#[allow(clippy::too_many_arguments)]
fn cached_outer_corner(
    file: &File,
    latitude_path: &str,
    longitude_path: &str,
    latitude_shape: &[usize],
    longitude_shape: &[usize],
    time: usize,
    first_row: usize,
    first_column: usize,
    width: usize,
    cache: &mut HashMap<usize, (Region, Region)>,
    latitudes: &Region,
    longitudes: &Region,
    row: usize,
    column: usize,
    x_sign: f64,
    y_sign: f64,
    encoding: h5jive_data::ValueEncoding,
) -> Result<Option<[f32; 2]>, String> {
    if let std::collections::hash_map::Entry::Vacant(entry) = cache.entry(row) {
        entry.insert(sample_bounds_line_pair_region(
            file,
            latitude_path,
            longitude_path,
            latitude_shape,
            longitude_shape,
            time,
            first_row + row,
            first_column,
            width,
            encoding,
        )?);
    }
    let (latitude_bounds, longitude_bounds) = &cache[&row];
    Ok(outer_pixel_corner(
        latitude_bounds,
        longitude_bounds,
        latitudes,
        longitudes,
        row,
        column,
        width,
        x_sign,
        y_sign,
    ))
}

fn outer_pixel_corner(
    latitude_bounds: &Region,
    longitude_bounds: &Region,
    latitudes: &Region,
    longitudes: &Region,
    row: usize,
    column: usize,
    width: usize,
    x_sign: f64,
    y_sign: f64,
) -> Option<[f32; 2]> {
    let index = row * width + column;
    let (latitude, longitude) = valid_geo(latitudes, longitudes, index)?;
    let height = latitudes.data.len() / width;
    let neighbor_x = (1..width).find_map(|distance| {
        [
            column.checked_add(distance).filter(|&x| x < width),
            column.checked_sub(distance),
        ]
        .into_iter()
        .flatten()
        .find_map(|candidate| {
            valid_geo(latitudes, longitudes, row * width + candidate)
                .map(|coords| (candidate, coords))
        })
    })?;
    let neighbor_y = (1..height).find_map(|distance| {
        [
            row.checked_add(distance).filter(|&y| y < height),
            row.checked_sub(distance),
        ]
        .into_iter()
        .flatten()
        .find_map(|candidate| {
            valid_geo(latitudes, longitudes, candidate * width + column)
                .map(|coords| (candidate, coords))
        })
    })?;
    let (x_latitude, x_longitude) = neighbor_x.1;
    let (y_latitude, y_longitude) = neighbor_y.1;
    let x_step = neighbor_x.0 as f64 - column as f64;
    let y_step = neighbor_y.0 as f64 - row as f64;
    let lon_scale = latitude.to_radians().cos().abs().max(0.05);
    let expected_x = 0.5
        * (x_sign * longitude_delta(x_longitude, longitude) / x_step
            + y_sign * longitude_delta(y_longitude, longitude) / y_step)
        * lon_scale;
    let expected_y = 0.5
        * (x_sign * (x_latitude - latitude) / x_step + y_sign * (y_latitude - latitude) / y_step);
    (0..4)
        .filter_map(|corner| {
            let bound_latitude = latitude_bounds.finite_at(column * 4 + corner)?;
            let bound_longitude = longitude_bounds.finite_at(column * 4 + corner)?;
            if !(-90.0..=90.0).contains(&bound_latitude) || !bound_longitude.is_finite() {
                return None;
            }
            let dx = longitude_delta(bound_longitude, longitude) * lon_scale - expected_x;
            let dy = bound_latitude - latitude - expected_y;
            Some((
                dx * dx + dy * dy,
                [bound_longitude as f32, bound_latitude as f32],
            ))
        })
        .min_by(|left, right| left.0.total_cmp(&right.0))
        .map(|(_, [longitude, latitude])| {
            [((longitude + 180.0).rem_euclid(360.0) - 180.0), latitude]
        })
}

fn sample_line_region(
    file: &File,
    path: &str,
    shape: &[usize],
    time: usize,
    source_row: usize,
    first_column: usize,
    width: usize,
    spectral: usize,
    encoding: h5jive_data::ValueEncoding,
    mode: MapValueMode,
) -> Result<Region, String> {
    let (start, count) = if shape.len() == 4 {
        (
            vec![time, source_row, first_column, spectral],
            vec![1, 1, width, 1],
        )
    } else if shape.len() == 3 {
        (vec![time, source_row, first_column], vec![1, 1, width])
    } else {
        (vec![source_row, first_column], vec![1, width])
    };
    read_map_region(file, path, mode, &start, &count, encoding)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MapValueMode {
    Scalar,
    Rgb,
}

impl MapValueMode {
    fn channels(self) -> usize {
        match self {
            Self::Scalar => 1,
            Self::Rgb => 3,
        }
    }
}

fn read_map_region(
    file: &File,
    path: &str,
    mode: MapValueMode,
    start: &[usize],
    count: &[usize],
    encoding: h5jive_data::ValueEncoding,
) -> Result<Region, String> {
    match mode {
        MapValueMode::Scalar => file
            .masked_region_with_encoding(path, start, count, encoding)
            .map_err(|error| error.to_string()),
        MapValueMode::Rgb => {
            let mut rgb_start = Vec::with_capacity(start.len() + 1);
            rgb_start.push(0);
            rgb_start.extend_from_slice(start);
            let mut rgb_count = Vec::with_capacity(count.len() + 1);
            rgb_count.push(3);
            rgb_count.extend_from_slice(count);
            file.masked_region_with_encoding(path, &rgb_start, &rgb_count, encoding)
                .map_err(|error| error.to_string())
        }
    }
}

fn sample_coordinate_line_region(
    file: &File,
    path: &str,
    shape: &[usize],
    time: usize,
    source_row: usize,
    first_column: usize,
    width: usize,
    latitude: bool,
    encoding: h5jive_data::ValueEncoding,
) -> Result<Region, String> {
    if shape.len() != 1 {
        return sample_line_region(
            file,
            path,
            shape,
            time,
            source_row,
            first_column,
            width,
            0,
            encoding,
            MapValueMode::Scalar,
        );
    }
    let (start, count) = if latitude {
        (vec![source_row], vec![1])
    } else {
        (vec![first_column], vec![width])
    };
    let region = file
        .masked_region_with_encoding(path, &start, &count, encoding)
        .map_err(|error| error.to_string())?;
    Ok(Region {
        missing: Some(if latitude {
            vec![region.is_missing(0); width]
        } else {
            (0..region.data.len())
                .map(|i| region.is_missing(i))
                .collect()
        }),
        data: if latitude {
            vec![region.data[0]; width]
        } else {
            region.data
        },
        shape: vec![width],
        fill_value: region.fill_value,
    })
}

fn sample_coordinate_rows_region(
    file: &File,
    path: &str,
    shape: &[usize],
    time: usize,
    first_row: usize,
    first_column: usize,
    rows: usize,
    width: usize,
    latitude: bool,
    encoding: h5jive_data::ValueEncoding,
) -> Result<Region, String> {
    if shape.len() != 1 {
        return sample_all_rows_region(
            file,
            path,
            shape,
            time,
            first_row,
            first_column,
            rows,
            width,
            0,
            encoding,
            MapValueMode::Scalar,
        );
    }
    let (start, count) = if latitude {
        (vec![first_row], vec![rows])
    } else {
        (vec![first_column], vec![width])
    };
    let region = file
        .masked_region_with_encoding(path, &start, &count, encoding)
        .map_err(|error| error.to_string())?;
    let mut data = Vec::with_capacity(rows * width);
    let mut missing = Vec::with_capacity(rows * width);
    for row in 0..rows {
        for column in 0..width {
            let index = if latitude { row } else { column };
            data.push(region.data[index]);
            missing.push(region.is_missing(index));
        }
    }
    Ok(Region {
        data,
        shape: vec![rows, width],
        fill_value: region.fill_value,
        missing: Some(missing),
    })
}

fn sample_coordinate_plane_region(
    file: &File,
    path: &str,
    shape: &[usize],
    time: usize,
    first_row: usize,
    first_column: usize,
    rows: usize,
    width: usize,
    latitude: bool,
    encoding: h5jive_data::ValueEncoding,
) -> Result<Region, String> {
    if shape.len() == 1 {
        sample_coordinate_rows_region(
            file,
            path,
            shape,
            time,
            first_row,
            first_column,
            rows,
            width,
            latitude,
            encoding,
        )
    } else {
        sample_spatial_plane_region(
            file,
            path,
            shape,
            time,
            first_row,
            first_column,
            rows,
            width,
            0,
            encoding,
            MapValueMode::Scalar,
        )
    }
}

fn coordinate_plane_region_bounds(
    shape: &[usize],
    time: usize,
    first_row: usize,
    first_column: usize,
    rows: usize,
    width: usize,
) -> (Vec<usize>, Vec<usize>) {
    if shape.len() == 4 {
        (
            vec![time, first_row, first_column, 0],
            vec![1, rows, width, 1],
        )
    } else if shape.len() == 3 {
        (vec![time, first_row, first_column], vec![1, rows, width])
    } else {
        (vec![first_row, first_column], vec![rows, width])
    }
}

#[allow(clippy::too_many_arguments)]
fn sample_coordinate_pair_chunks(
    file: &File,
    latitude_path: &str,
    longitude_path: &str,
    latitude_shape: &[usize],
    latitude_time: usize,
    first_row: usize,
    first_column: usize,
    row_count: usize,
    width: usize,
    encoding: h5jive_data::ValueEncoding,
) -> Result<(Region, Region), String> {
    let rows_per_read = (1_000_000 / width.max(1)).clamp(1, 512);
    let total = row_count.saturating_mul(width);
    let mut latitude_data = Vec::with_capacity(total);
    let mut longitude_data = Vec::with_capacity(total);
    let mut latitude_missing = Vec::with_capacity(total);
    let mut longitude_missing = Vec::with_capacity(total);
    let mut latitude_fill = None;
    let mut longitude_fill = None;
    for offset in (0..row_count).step_by(rows_per_read) {
        let count_rows = (row_count - offset).min(rows_per_read);
        let (start, count) = coordinate_plane_region_bounds(
            latitude_shape,
            latitude_time,
            first_row + offset,
            first_column,
            count_rows,
            width,
        );
        let (mut latitude, mut longitude) = file
            .geographic_coordinate_pair(latitude_path, longitude_path, &start, &count, encoding)
            .map_err(|error| error.to_string())?;
        latitude_fill = latitude.fill_value;
        longitude_fill = longitude.fill_value;
        latitude_missing.extend((0..latitude.data.len()).map(|index| latitude.is_missing(index)));
        longitude_missing
            .extend((0..longitude.data.len()).map(|index| longitude.is_missing(index)));
        latitude_data.append(&mut latitude.data);
        longitude_data.append(&mut longitude.data);
    }
    Ok((
        Region {
            data: latitude_data,
            shape: vec![row_count, width],
            fill_value: latitude_fill,
            missing: Some(latitude_missing),
        },
        Region {
            data: longitude_data,
            shape: vec![row_count, width],
            fill_value: longitude_fill,
            missing: Some(longitude_missing),
        },
    ))
}

#[allow(clippy::too_many_arguments)]
fn sample_coordinate_plane_pair_region(
    file: &File,
    latitude_path: &str,
    longitude_path: &str,
    latitude_shape: &[usize],
    longitude_shape: &[usize],
    latitude_time: usize,
    longitude_time: usize,
    first_row: usize,
    first_column: usize,
    rows: usize,
    width: usize,
    encoding: h5jive_data::ValueEncoding,
) -> Result<(Region, Region), String> {
    if latitude_shape.len() < 2
        || latitude_shape != longitude_shape
        || latitude_time != longitude_time
    {
        return Ok((
            sample_coordinate_plane_region(
                file,
                latitude_path,
                latitude_shape,
                latitude_time,
                first_row,
                first_column,
                rows,
                width,
                true,
                encoding,
            )?,
            sample_coordinate_plane_region(
                file,
                longitude_path,
                longitude_shape,
                longitude_time,
                first_row,
                first_column,
                rows,
                width,
                false,
                encoding,
            )?,
        ));
    }
    sample_coordinate_pair_chunks(
        file,
        latitude_path,
        longitude_path,
        latitude_shape,
        latitude_time,
        first_row,
        first_column,
        rows,
        width,
        encoding,
    )
}

#[allow(clippy::too_many_arguments)]
fn sample_coordinate_rows_pair_region(
    file: &File,
    latitude_path: &str,
    longitude_path: &str,
    latitude_shape: &[usize],
    longitude_shape: &[usize],
    latitude_time: usize,
    longitude_time: usize,
    first_row: usize,
    first_column: usize,
    rows: usize,
    width: usize,
    encoding: h5jive_data::ValueEncoding,
) -> Result<(Region, Region), String> {
    if latitude_shape.len() < 2
        || latitude_shape != longitude_shape
        || latitude_time != longitude_time
    {
        return Ok((
            sample_coordinate_rows_region(
                file,
                latitude_path,
                latitude_shape,
                latitude_time,
                first_row,
                first_column,
                rows,
                width,
                true,
                encoding,
            )?,
            sample_coordinate_rows_region(
                file,
                longitude_path,
                longitude_shape,
                longitude_time,
                first_row,
                first_column,
                rows,
                width,
                false,
                encoding,
            )?,
        ));
    }
    sample_coordinate_pair_chunks(
        file,
        latitude_path,
        longitude_path,
        latitude_shape,
        latitude_time,
        first_row,
        first_column,
        rows,
        width,
        encoding,
    )
}

#[allow(clippy::too_many_arguments)]
fn sample_coordinate_line_pair_region(
    file: &File,
    latitude_path: &str,
    longitude_path: &str,
    latitude_shape: &[usize],
    longitude_shape: &[usize],
    latitude_time: usize,
    longitude_time: usize,
    source_row: usize,
    first_column: usize,
    width: usize,
    encoding: h5jive_data::ValueEncoding,
) -> Result<(Region, Region), String> {
    if latitude_shape.len() < 2
        || latitude_shape != longitude_shape
        || latitude_time != longitude_time
    {
        return Ok((
            sample_coordinate_line_region(
                file,
                latitude_path,
                latitude_shape,
                latitude_time,
                source_row,
                first_column,
                width,
                true,
                encoding,
            )?,
            sample_coordinate_line_region(
                file,
                longitude_path,
                longitude_shape,
                longitude_time,
                source_row,
                first_column,
                width,
                false,
                encoding,
            )?,
        ));
    }
    sample_coordinate_pair_chunks(
        file,
        latitude_path,
        longitude_path,
        latitude_shape,
        latitude_time,
        source_row,
        first_column,
        1,
        width,
        encoding,
    )
}

fn sample_all_rows_region(
    file: &File,
    path: &str,
    shape: &[usize],
    time: usize,
    first_row: usize,
    first_column: usize,
    rows: usize,
    width: usize,
    spectral: usize,
    encoding: h5jive_data::ValueEncoding,
    mode: MapValueMode,
) -> Result<Region, String> {
    let (start, count) = if shape.len() == 4 {
        (
            vec![time, first_row, first_column, spectral],
            vec![1, rows, width, 1],
        )
    } else if shape.len() == 3 {
        (vec![time, first_row, first_column], vec![1, rows, width])
    } else {
        (vec![first_row, first_column], vec![rows, width])
    };
    read_map_region(file, path, mode, &start, &count, encoding)
}

fn sample_spatial_plane_region(
    file: &File,
    path: &str,
    shape: &[usize],
    time: usize,
    first_row: usize,
    first_column: usize,
    rows: usize,
    width: usize,
    spectral: usize,
    encoding: h5jive_data::ValueEncoding,
    mode: MapValueMode,
) -> Result<Region, String> {
    sample_spatial_plane_region_with_cancel(
        file,
        path,
        shape,
        time,
        first_row,
        first_column,
        rows,
        width,
        spectral,
        encoding,
        mode,
        &|| false,
    )
}

fn sample_spatial_plane_region_with_cancel(
    file: &File,
    path: &str,
    shape: &[usize],
    time: usize,
    first_row: usize,
    first_column: usize,
    rows: usize,
    width: usize,
    spectral: usize,
    encoding: h5jive_data::ValueEncoding,
    mode: MapValueMode,
    cancelled: &dyn Fn() -> bool,
) -> Result<Region, String> {
    let channels = mode.channels();
    let spatial_total = rows * width;
    let rows_per_read = ((1_000_000 / channels) / width.max(1)).clamp(1, 512);
    let mut data = if channels == 1 {
        Vec::with_capacity(spatial_total)
    } else {
        vec![0.0; channels * spatial_total]
    };
    let mut fill_value = None;
    let mut missing = if channels == 1 {
        Vec::with_capacity(spatial_total)
    } else {
        vec![false; channels * spatial_total]
    };
    for first in (0..rows).step_by(rows_per_read) {
        if cancelled() {
            return Err("Map loading cancelled".into());
        }
        let count_rows = (rows - first).min(rows_per_read);
        let (start, count) = if shape.len() == 4 {
            (
                vec![time, first_row + first, first_column, spectral],
                vec![1, count_rows, width, 1],
            )
        } else if shape.len() == 3 {
            (
                vec![time, first_row + first, first_column],
                vec![1, count_rows, width],
            )
        } else {
            (
                vec![first_row + first, first_column],
                vec![count_rows, width],
            )
        };
        let region = read_map_region(file, path, mode, &start, &count, encoding)?;
        fill_value = region.fill_value;
        if channels == 1 {
            missing.extend((0..region.data.len()).map(|index| region.is_missing(index)));
            data.extend(region.data);
        } else {
            let chunk_spatial = region.data.len() / channels;
            let destination = first * width;
            for channel in 0..channels {
                let source = channel * chunk_spatial;
                let target = channel * spatial_total + destination;
                data[target..target + chunk_spatial]
                    .copy_from_slice(&region.data[source..source + chunk_spatial]);
                for index in 0..chunk_spatial {
                    missing[target + index] = region.is_missing(source + index);
                }
            }
        }
    }
    Ok(Region {
        data,
        shape: if channels == 1 {
            vec![rows, width]
        } else {
            vec![channels, rows, width]
        },
        fill_value,
        missing: Some(missing),
    })
}

fn batch_row(batch: &Region, row: usize, width: usize) -> Region {
    let start = row * width;
    Region {
        missing: Some(
            (start..start + width)
                .map(|index| batch.is_missing(index))
                .collect(),
        ),
        data: batch.data[start..start + width].to_vec(),
        shape: vec![width],
        fill_value: batch.fill_value,
    }
}

#[derive(Clone, Copy)]
struct MapValueView<'a> {
    region: &'a Region,
    channels: usize,
    spatial_len: usize,
    row_stride: usize,
    offset: usize,
}

impl<'a> MapValueView<'a> {
    fn full(region: &'a Region, channels: usize, row_width: usize) -> Self {
        let spatial_len = region.data.len() / channels;
        Self {
            region,
            channels,
            spatial_len,
            row_stride: row_width,
            offset: 0,
        }
    }

    fn windowed(
        region: &'a Region,
        channels: usize,
        row_start: usize,
        column_start: usize,
        full_width: usize,
    ) -> Self {
        let mut view = Self::full(region, channels, full_width);
        view.offset = row_start.saturating_mul(full_width) + column_start;
        view
    }

    fn row(self, row: usize) -> Self {
        Self {
            offset: self.offset + row * self.row_stride,
            ..self
        }
    }

    fn region_index(self, channel: usize, index: usize) -> usize {
        channel * self.spatial_len + self.offset + index
    }

    fn value(self, channel: usize, index: usize) -> f64 {
        self.region.data[self.region_index(channel, index)]
    }

    fn special(self, channel: usize, index: usize) -> Option<SpecialValue> {
        let region_index = self.region_index(channel, index);
        SpecialValue::from_value(self.region.data[region_index], None).or_else(|| {
            self.region
                .is_missing(region_index)
                .then_some(SpecialValue::Fill)
        })
    }

    fn cell_average(
        self,
        channel: usize,
        rows: (usize, usize),
        columns: (usize, usize),
    ) -> Option<f64> {
        let base = channel * self.spatial_len + self.offset;
        let mut sum = 0.0;
        let mut count = 0usize;
        for row in rows.0..=rows.1 {
            let row_start = base + row * self.row_stride;
            for column in columns.0..=columns.1 {
                if let Some(value) = self.region.finite_at(row_start + column) {
                    sum += value;
                    count += 1;
                }
            }
        }
        (count > 0).then_some(sum / count as f64)
    }
}

#[allow(clippy::too_many_arguments)]
fn map_point_value(
    sampled: MapValueView<'_>,
    all_values: Option<MapValueView<'_>>,
    aggregate_values: bool,
    rows: (usize, usize),
    columns: (usize, usize),
    sample_index: usize,
) -> Result<([f64; 3], Option<SpecialValue>), String> {
    let mut values = [0.0; 3];
    let mut specials = [None; 3];
    for channel in 0..sampled.channels {
        let averaged = aggregate_values
            .then(|| all_values.and_then(|all| all.cell_average(channel, rows, columns)))
            .flatten();
        let (value, special) = averaged.map(|value| (value, None)).unwrap_or_else(|| {
            (
                sampled.value(channel, sample_index),
                sampled.special(channel, sample_index),
            )
        });
        values[channel] = value;
        specials[channel] = special;
    }
    if sampled.channels == 3 && (specials[1] != specials[0] || specials[2] != specials[0]) {
        return Err("RGB channels are not collocated".into());
    }
    Ok((values, specials[0]))
}

const DEFAULT_MAP_BATCH_LIMIT: usize = 250_000;

/// Inputs and options for loading a geospatial map slice.
#[derive(Clone, Copy, Debug)]
pub(crate) struct MapLoadRequest<'a> {
    path: &'a str,
    shape: &'a [usize],
    geolocation: &'a Geolocation,
    mode: MapValueMode,
    time: Option<usize>,
    spectral: usize,
    max_points: usize,
    batch_limit: usize,
    radiance: Option<&'a Region>,
    preview: bool,
    encoding: h5jive_data::ValueEncoding,
    window: MapSourceWindow,
}

impl<'a> MapLoadRequest<'a> {
    pub(crate) fn new(
        path: &'a str,
        shape: &'a [usize],
        geolocation: &'a Geolocation,
        max_points: usize,
    ) -> Self {
        let window = map_spatial_shape(shape)
            .map(|(rows, columns)| MapSourceWindow::full(rows, columns))
            .unwrap_or(MapSourceWindow::full(0, 0));
        Self {
            path,
            shape,
            geolocation,
            mode: MapValueMode::Scalar,
            time: None,
            spectral: 0,
            max_points,
            batch_limit: DEFAULT_MAP_BATCH_LIMIT,
            radiance: None,
            preview: false,
            encoding: h5jive_data::ValueEncoding::Stored,
            window,
        }
    }

    pub(crate) fn time(mut self, time: Option<usize>) -> Self {
        self.time = time;
        self
    }

    pub(crate) fn spectral(mut self, spectral: usize) -> Self {
        self.spectral = spectral;
        self
    }

    #[cfg(test)]
    pub(crate) fn batch_limit(mut self, batch_limit: usize) -> Self {
        self.batch_limit = batch_limit;
        self
    }

    pub(crate) fn radiance(mut self, radiance: &'a Region) -> Self {
        self.radiance = Some(radiance);
        self
    }

    pub(crate) fn preview(mut self, preview: bool) -> Self {
        self.preview = preview;
        self
    }

    pub(crate) fn encoding(mut self, encoding: h5jive_data::ValueEncoding) -> Self {
        self.encoding = encoding;
        self
    }

    pub(crate) fn window(mut self, window: MapSourceWindow) -> Self {
        self.window = window;
        self
    }
}

/// Inputs for reading a full radiance plane used as a map value source.
#[derive(Clone, Copy, Debug)]
pub(crate) struct MapRadianceRequest<'a> {
    path: &'a str,
    shape: &'a [usize],
    time: Option<usize>,
    spectral: usize,
    encoding: h5jive_data::ValueEncoding,
}

impl<'a> MapRadianceRequest<'a> {
    pub(crate) fn new(
        path: &'a str,
        shape: &'a [usize],
        time: Option<usize>,
        spectral: usize,
    ) -> Self {
        Self {
            path,
            shape,
            time,
            spectral,
            encoding: h5jive_data::ValueEncoding::Stored,
        }
    }

    pub(crate) fn encoding(mut self, encoding: h5jive_data::ValueEncoding) -> Self {
        self.encoding = encoding;
        self
    }
}

/// Read the selected spectral plane with a point budget shared across times.
#[cfg(test)]
pub(crate) fn load_map_data(file: &File, request: &MapLoadRequest<'_>) -> Result<MapData, String> {
    load_map_data_with_cancel(file, request, &|| false)
}

pub(crate) fn load_map_data_with_cancel(
    file: &File,
    request: &MapLoadRequest<'_>,
    cancelled: &dyn Fn() -> bool,
) -> Result<MapData, String> {
    if cancelled() {
        return Err("Map request cancelled".into());
    }
    if request.max_points == 0 {
        return Err("Map point budget must be positive".into());
    }
    if request.mode == MapValueMode::Scalar {
        if let Some(recipe) = file.derived_recipe(request.path) {
            if recipe.semantics() == Some(h5jive_data::DerivedSemantics::Rgb) {
                let native = file
                    .dataset_info(recipe.source())
                    .map_err(|error| error.to_string())?
                    .shape;
                let shape = [native[1], native[2]];
                let mut geolocation = request.geolocation.clone();
                if request.shape.len() == 3 {
                    if let Some(projected) = geolocation.projected.as_mut() {
                        projected.x_axis = projected
                            .x_axis
                            .checked_sub(1)
                            .ok_or("Invalid RGB projected axis")?;
                        projected.y_axis = projected
                            .y_axis
                            .checked_sub(1)
                            .ok_or("Invalid RGB projected axis")?;
                    }
                }
                let channel_count = file
                    .derived_component_count(request.path)
                    .map_err(|error| error.to_string())?;
                if channel_count != 3 {
                    return Err("RGB derived datasets require three channels".into());
                }
                let rgb = MapLoadRequest {
                    path: request.path,
                    shape: &shape,
                    geolocation: &geolocation,
                    mode: MapValueMode::Rgb,
                    time: None,
                    spectral: 0,
                    max_points: request.max_points,
                    batch_limit: request.batch_limit,
                    radiance: None,
                    preview: request.preview,
                    encoding: h5jive_data::ValueEncoding::Physical,
                    window: request.window,
                };
                if let Some(projected) = rgb.geolocation.projected.as_ref() {
                    return load_projected_map_data_inner(file, &rgb, projected);
                }
                return load_map_data_inner(file, &rgb);
            }
        }
    }
    if let Some(projected) = request.geolocation.projected.as_ref() {
        return load_projected_map_data_inner(file, request, projected);
    }
    load_map_data_inner(file, request)
}

pub(crate) fn read_map_radiance_plane(
    file: &File,
    request: &MapRadianceRequest<'_>,
    cancelled: &dyn Fn() -> bool,
) -> Result<Region, String> {
    let MapRadianceRequest {
        path,
        shape,
        time,
        spectral,
        encoding,
    } = *request;
    let (rows, width) = if shape.len() >= 3 {
        (shape[1], shape[2])
    } else {
        (shape[0], shape[1])
    };
    sample_spatial_plane_region_with_cancel(
        file,
        path,
        shape,
        time.unwrap_or(0),
        0,
        0,
        rows,
        width,
        spectral,
        encoding,
        MapValueMode::Scalar,
        cancelled,
    )
}

fn load_projected_map_data_inner(
    file: &File,
    request: &MapLoadRequest<'_>,
    projected: &ProjectedGeolocation,
) -> Result<MapData, String> {
    let MapLoadRequest {
        path,
        shape,
        geolocation,
        mode,
        time,
        spectral,
        max_points,
        batch_limit,
        radiance,
        preview,
        encoding,
        window,
    } = *request;
    let channels = mode.channels();
    if shape.iter().any(|&size| size == 0) {
        return Err("Empty dataset".into());
    }
    let (nt, ny, nx) = if shape.len() >= 3 {
        (shape[0], shape[1], shape[2])
    } else {
        (1, shape[0], shape[1])
    };
    let window = window.clamped(ny, nx);
    if window.is_empty() {
        return Err("Map window is empty".into());
    }
    let window_rows = window.rows();
    let window_columns = window.columns();
    let x_shape = file
        .dataset_info(&projected.x)
        .map_err(|error| error.to_string())?
        .shape;
    let y_shape = file
        .dataset_info(&projected.y)
        .map_err(|error| error.to_string())?
        .shape;
    let row_axis = usize::from(shape.len() >= 3);
    let row_is_x = projected.x_axis == row_axis;
    if ![row_axis, row_axis + 1].contains(&projected.x_axis)
        || ![row_axis, row_axis + 1].contains(&projected.y_axis)
        || projected.x_axis == projected.y_axis
    {
        return Err("Projected axes do not match the supported spatial plane".into());
    }
    // Geolocation is always physical, independently of the data-value selector.
    let physical = h5jive_data::ValueEncoding::Physical;
    let x_values = projected_axis_values(
        file,
        &projected.x,
        &x_shape,
        shape[projected.x_axis],
        physical,
    )?;
    let y_values = projected_axis_values(
        file,
        &projected.y,
        &y_shape,
        shape[projected.y_axis],
        physical,
    )?;
    let x_cells = projected_axis_cells(
        file,
        projected.x_bounds.as_deref(),
        &x_values,
        geolocation.deduce_bounds,
    )?;
    let y_cells = projected_axis_cells(
        file,
        projected.y_bounds.as_deref(),
        &y_values,
        geolocation.deduce_bounds,
    )?;
    let scan_shape = geolocation
        .scan_direction
        .as_ref()
        .filter(|scan| scan.constant.is_none())
        .map(|scan| file.dataset_info(&scan.path).map(|info| info.shape))
        .transpose()
        .map_err(|error| error.to_string())?;
    let times = map_sample_times(nt, time, max_points);
    let sampled_times = time.is_none() && times.len() < nt;
    let budget_per_time = (max_points / times.len()).max(1);
    let (rows, columns) = map_sample_indexes(window_rows, window_columns, budget_per_time, false);
    let sampled = rows.len() < window_rows || columns.len() < window_columns;
    let grouped = sampled
        && window_columns > 1
        && window_rows > 1
        && x_cells.as_ref().is_some_and(|cells| cells.contiguous)
        && y_cells.as_ref().is_some_and(|cells| cells.contiguous);
    let aggregate_values = grouped && !preview;
    let row_cells = sample_cell_edges(&rows, window_rows);
    let column_cells = sample_cell_edges(&columns, window_columns);
    let batch_rows =
        rows.len() == window_rows && window_rows.saturating_mul(window_columns) <= batch_limit;
    let mut points = Vec::with_capacity(times.len() * rows.len() * columns.len());
    let mut source_cells = Vec::with_capacity(points.capacity());
    let mut rgb_values = (mode == MapValueMode::Rgb).then(|| Vec::with_capacity(points.capacity()));
    let mut ranges = ColorRanges::default();
    for t in times {
        let spectral = spectral.min(shape[shape.len() - 1] - 1);
        let all_values_owned = (aggregate_values && radiance.is_none())
            .then(|| {
                sample_spatial_plane_region(
                    file,
                    path,
                    shape,
                    t,
                    window.row_start,
                    window.column_start,
                    window_rows,
                    window_columns,
                    spectral,
                    encoding,
                    mode,
                )
            })
            .transpose()?;
        let all_values = radiance
            .map(|region| {
                MapValueView::windowed(region, 1, window.row_start, window.column_start, nx)
            })
            .or_else(|| {
                all_values_owned
                    .as_ref()
                    .map(|region| MapValueView::full(region, channels, window_columns))
            });
        let all_scan_values = if grouped {
            geolocation
                .scan_direction
                .as_ref()
                .zip(scan_shape.as_ref())
                .map(|(scan, shape)| {
                    sample_spatial_plane_region(
                        file,
                        &scan.path,
                        shape,
                        if shape.len() >= 3 { t } else { 0 },
                        window.row_start,
                        window.column_start,
                        window_rows,
                        window_columns,
                        0,
                        encoding,
                        MapValueMode::Scalar,
                    )
                })
                .transpose()?
        } else {
            None
        };
        let values_batch = (batch_rows && all_values.is_none())
            .then(|| {
                sample_all_rows_region(
                    file,
                    path,
                    shape,
                    t,
                    window.row_start,
                    window.column_start,
                    window_rows,
                    window_columns,
                    spectral,
                    encoding,
                    mode,
                )
            })
            .transpose()?;
        let scan_batch = if batch_rows {
            geolocation
                .scan_direction
                .as_ref()
                .zip(scan_shape.as_ref())
                .map(|(scan, scan_shape)| {
                    sample_all_rows_region(
                        file,
                        &scan.path,
                        scan_shape,
                        if scan_shape.len() >= 3 { t } else { 0 },
                        window.row_start,
                        window.column_start,
                        window_rows,
                        window_columns,
                        0,
                        encoding,
                        MapValueMode::Scalar,
                    )
                })
                .transpose()?
        } else {
            None
        };
        for (row_index, &y) in rows.iter().enumerate() {
            let row_values = if all_values.is_none() && values_batch.is_none() {
                Some(sample_line_region(
                    file,
                    path,
                    shape,
                    t,
                    window.row_start + y,
                    window.column_start,
                    window_columns,
                    spectral,
                    encoding,
                    mode,
                )?)
            } else {
                None
            };
            let values = if let Some(all) = all_values {
                all.row(y)
            } else if let Some(batch) = values_batch.as_ref() {
                MapValueView::full(batch, channels, window_columns).row(y)
            } else {
                MapValueView::full(
                    row_values.as_ref().expect("row values"),
                    channels,
                    window_columns,
                )
            };
            let scan_values = if let Some(batch) = all_scan_values.as_ref().or(scan_batch.as_ref())
            {
                Some(batch_row(batch, y, window_columns))
            } else {
                geolocation
                    .scan_direction
                    .as_ref()
                    .zip(scan_shape.as_ref())
                    .map(|(scan, scan_shape)| {
                        sample_line_region(
                            file,
                            &scan.path,
                            scan_shape,
                            if scan_shape.len() >= 3 { t } else { 0 },
                            window.row_start + y,
                            window.column_start,
                            window_columns,
                            0,
                            encoding,
                            MapValueMode::Scalar,
                        )
                    })
                    .transpose()?
            };
            let rows_cell = if grouped {
                row_cells[row_index]
            } else {
                (y, y)
            };
            for (column_index, &x) in columns.iter().enumerate() {
                let columns_cell = if grouped {
                    column_cells[column_index]
                } else {
                    (x, x)
                };
                let (x_cell, y_cell) = if row_is_x {
                    (
                        (
                            rows_cell.0 + window.row_start,
                            rows_cell.1 + window.row_start,
                        ),
                        (
                            columns_cell.0 + window.column_start,
                            columns_cell.1 + window.column_start,
                        ),
                    )
                } else {
                    (
                        (
                            columns_cell.0 + window.column_start,
                            columns_cell.1 + window.column_start,
                        ),
                        (
                            rows_cell.0 + window.row_start,
                            rows_cell.1 + window.row_start,
                        ),
                    )
                };
                let corners = x_cells
                    .as_ref()
                    .zip(y_cells.as_ref())
                    .map(|(x_cells, y_cells)| {
                        (
                            x_cells.intervals[x_cell.0][0],
                            x_cells.intervals[x_cell.1][1],
                            y_cells.intervals[y_cell.0][0],
                            y_cells.intervals[y_cell.1][1],
                        )
                    });
                let center = grouped
                    .then(|| {
                        corners.and_then(|(x0, x1, y0, y1)| {
                            projected_geographic(projected, (x0 + x1) * 0.5, (y0 + y1) * 0.5)
                        })
                    })
                    .flatten()
                    .or_else(|| {
                        projected_geographic(
                            projected,
                            x_values[if row_is_x {
                                window.row_start + y
                            } else {
                                window.column_start + x
                            }],
                            y_values[if row_is_x {
                                window.column_start + x
                            } else {
                                window.row_start + y
                            }],
                        )
                    });
                let Some((longitude, latitude)) = center else {
                    return Err("Projected coordinate lies outside the supported Transverse Mercator domain".into());
                };
                let (sampled, sample_index) = (values, x);
                let (pixel_values, special) = map_point_value(
                    sampled,
                    all_values,
                    aggregate_values,
                    rows_cell,
                    columns_cell,
                    sample_index,
                )?;
                let value = pixel_values[0];
                if special.is_none() {
                    ranges.add_finite(value);
                }
                if let Some(values) = rgb_values.as_mut() {
                    values.push(pixel_values);
                }
                let footprint = corners.and_then(|(x0, x1, y0, y1)| {
                    let mut polygon = [[0.0; 2]; 4];
                    for (index, (corner_x, corner_y)) in [(x0, y0), (x1, y0), (x1, y1), (x0, y1)]
                        .into_iter()
                        .enumerate()
                    {
                        let (longitude, latitude) =
                            projected_geographic(projected, corner_x, corner_y)?;
                        polygon[index] = [
                            ((longitude + 180.0).rem_euclid(360.0) - 180.0) as f32,
                            latitude as f32,
                        ];
                    }
                    Some(polygon)
                });
                points.push(MapPoint {
                    rgb: None,
                    latitude: latitude as f32,
                    longitude: ((longitude + 180.0).rem_euclid(360.0) - 180.0) as f32,
                    value,
                    special,
                    scan_direction: geolocation.scan_direction.as_ref().and_then(|scan| {
                        if let Some(direction) = scan.constant {
                            Some(direction)
                        } else if let Some(all) = &all_scan_values {
                            Some(cell_scan_class(
                                scan,
                                all,
                                window_columns,
                                row_cells[row_index],
                                column_cells[column_index],
                            ))
                        } else {
                            scan_values
                                .as_ref()
                                .map(|values| scan.classify(values.data[x], values.fill_at(x)))
                        }
                    }),
                    footprint,
                });
                source_cells.push(MapSourceWindow {
                    row_start: window.row_start + row_cells[row_index].0,
                    row_end: window.row_start + row_cells[row_index].1 + 1,
                    column_start: window.column_start + column_cells[column_index].0,
                    column_end: window.column_start + column_cells[column_index].1 + 1,
                });
            }
        }
    }
    let rgb_samples = rgb_values.map(|values| {
        let count = values.len();
        let missing = points.iter().map(|point| point.special.is_some()).collect();
        RgbSamples {
            bounds: [0, 1, 0, count],
            grid: [1, count],
            values,
            missing,
        }
    });
    let has_footprints = points.iter().any(|point| point.footprint.is_some());
    Ok(MapData {
        rgb_samples,
        points,
        ranges,
        aggregated: grouped,
        sampled: sampled || sampled_times,
        sampled_times,
        preview,
        has_footprints,
        source_cells: Some(source_cells),
    })
}

fn load_map_data_inner(file: &File, request: &MapLoadRequest<'_>) -> Result<MapData, String> {
    let MapLoadRequest {
        path,
        shape,
        geolocation,
        mode,
        time,
        spectral,
        max_points,
        batch_limit,
        radiance,
        preview,
        encoding,
        window,
    } = *request;
    let channels = mode.channels();
    if shape.iter().any(|&size| size == 0) {
        return Err("Empty dataset".into());
    }
    let geo_lat = file
        .dataset_info(&geolocation.latitude)
        .map_err(|error| error.to_string())?
        .shape;
    let geo_lon = file
        .dataset_info(&geolocation.longitude)
        .map_err(|error| error.to_string())?
        .shape;
    let scan_shape = geolocation
        .scan_direction
        .as_ref()
        .filter(|scan| scan.constant.is_none())
        .map(|scan| file.dataset_info(&scan.path).map(|info| info.shape))
        .transpose()
        .map_err(|error| error.to_string())?;
    let bounds_lat = geolocation
        .latitude_bounds
        .as_ref()
        .map(|path| file.dataset_info(path).map(|info| info.shape))
        .transpose()
        .map_err(|e| e.to_string())?;
    let bounds_lon = geolocation
        .longitude_bounds
        .as_ref()
        .map(|path| file.dataset_info(path).map(|info| info.shape))
        .transpose()
        .map_err(|e| e.to_string())?;
    let (nt, ny, nx) = if shape.len() >= 3 {
        (shape[0], shape[1], shape[2])
    } else {
        (1, shape[0], shape[1])
    };
    let window = window.clamped(ny, nx);
    if window.is_empty() {
        return Err("Map window is empty".into());
    }
    let window_rows = window.rows();
    let window_columns = window.columns();
    let regular_bounds = geolocation
        .deduce_bounds
        .then(|| regular_grid_bounds(file, geolocation, &geo_lat, &geo_lon, ny, nx, encoding))
        .flatten();
    let times = map_sample_times(nt, time, max_points);
    let sampled_times = time.is_none() && times.len() < nt;
    let budget_per_time = (max_points / times.len()).max(1);
    let full_swath_width = geo_lat.len() > 1 && geo_lon.len() > 1;
    let (rows, columns) = map_sample_indexes(
        window_rows,
        window_columns,
        budget_per_time,
        full_swath_width,
    );
    let aggregate_footprints = (!preview
        || window_rows.saturating_mul(window_columns) <= MAX_PLANE_CELLS)
        && (rows.len() < window_rows || columns.len() < window_columns)
        && window_columns > 1
        && window_rows > 1
        && bounds_lat.is_some()
        && bounds_lon.is_some();
    let aggregate_values = aggregate_footprints && !preview;
    let row_cells = sample_cell_edges(&rows, window_rows);
    let column_cells = sample_cell_edges(&columns, window_columns);
    // Dense, modest swaths are much faster as a few hyperslabs than thousands of tiny reads.
    let batch_rows =
        rows.len() == window_rows && window_rows.saturating_mul(window_columns) <= batch_limit;
    let mut points = Vec::with_capacity(times.len() * rows.len() * columns.len());
    let mut source_cells = Vec::with_capacity(points.capacity());
    let mut rgb_values = (mode == MapValueMode::Rgb).then(|| Vec::with_capacity(points.capacity()));
    let mut ranges = ColorRanges::default();
    for t in times {
        let spectral = spectral.min(shape[shape.len() - 1] - 1);
        let all_values_owned = (aggregate_values && radiance.is_none())
            .then(|| {
                sample_spatial_plane_region(
                    file,
                    path,
                    shape,
                    t,
                    window.row_start,
                    window.column_start,
                    window_rows,
                    window_columns,
                    spectral,
                    encoding,
                    mode,
                )
            })
            .transpose()?;
        let all_values = radiance
            .map(|region| {
                MapValueView::windowed(region, 1, window.row_start, window.column_start, nx)
            })
            .or_else(|| {
                all_values_owned
                    .as_ref()
                    .map(|region| MapValueView::full(region, channels, window_columns))
            });
        let (all_latitudes, all_longitudes) = if aggregate_footprints {
            let (latitudes, longitudes) = sample_coordinate_plane_pair_region(
                file,
                &geolocation.latitude,
                &geolocation.longitude,
                &geo_lat,
                &geo_lon,
                if geo_lat.len() == 3 { t } else { 0 },
                if geo_lon.len() == 3 { t } else { 0 },
                window.row_start,
                window.column_start,
                window_rows,
                window_columns,
                encoding,
            )?;
            (Some(latitudes), Some(longitudes))
        } else {
            (None, None)
        };
        let all_scan_values = if aggregate_footprints {
            geolocation
                .scan_direction
                .as_ref()
                .zip(scan_shape.as_ref())
                .map(|(scan, shape)| {
                    sample_spatial_plane_region(
                        file,
                        &scan.path,
                        shape,
                        if shape.len() >= 3 { t } else { 0 },
                        window.row_start,
                        window.column_start,
                        window_rows,
                        window_columns,
                        0,
                        encoding,
                        MapValueMode::Scalar,
                    )
                })
                .transpose()?
        } else {
            None
        };
        let values_batch = (batch_rows && all_values.is_none())
            .then(|| {
                sample_all_rows_region(
                    file,
                    path,
                    shape,
                    t,
                    window.row_start,
                    window.column_start,
                    window_rows,
                    window_columns,
                    spectral,
                    encoding,
                    mode,
                )
            })
            .transpose()?;
        let (latitudes_batch, longitudes_batch) = if batch_rows {
            let (latitudes, longitudes) = sample_coordinate_rows_pair_region(
                file,
                &geolocation.latitude,
                &geolocation.longitude,
                &geo_lat,
                &geo_lon,
                if geo_lat.len() == 3 { t } else { 0 },
                if geo_lon.len() == 3 { t } else { 0 },
                window.row_start,
                window.column_start,
                window_rows,
                window_columns,
                encoding,
            )?;
            (Some(latitudes), Some(longitudes))
        } else {
            (None, None)
        };
        let scan_batch = if batch_rows {
            geolocation
                .scan_direction
                .as_ref()
                .zip(scan_shape.as_ref())
                .map(|(scan, scan_shape)| {
                    sample_all_rows_region(
                        file,
                        &scan.path,
                        scan_shape,
                        if scan_shape.len() >= 3 { t } else { 0 },
                        window.row_start,
                        window.column_start,
                        window_rows,
                        window_columns,
                        0,
                        encoding,
                        MapValueMode::Scalar,
                    )
                })
                .transpose()?
        } else {
            None
        };
        let bounds_batch = if batch_rows {
            if let (Some(lat_path), Some(lon_path), Some(lat_shape), Some(lon_shape)) = (
                &geolocation.latitude_bounds,
                &geolocation.longitude_bounds,
                &bounds_lat,
                &bounds_lon,
            ) {
                Some(sample_bounds_pair_region(
                    file,
                    lat_path,
                    lon_path,
                    lat_shape,
                    lon_shape,
                    t,
                    nt,
                    window.row_start,
                    window.column_start,
                    window_rows,
                    window_columns,
                    encoding,
                )?)
            } else {
                None
            }
        } else {
            None
        };
        let mut bounds_cache = HashMap::new();
        let mut value_row_cache = HashMap::new();
        for (row_index, &y) in rows.iter().enumerate() {
            // One contiguous row read per variable keeps both HDF5 and NetCDF access bounded.
            let row_values = if all_values.is_none() && values_batch.is_none() {
                Some(sample_line_region(
                    file,
                    path,
                    shape,
                    t,
                    window.row_start + y,
                    window.column_start,
                    window_columns,
                    spectral,
                    encoding,
                    mode,
                )?)
            } else {
                None
            };
            let values = if let Some(all) = all_values {
                all.row(y)
            } else if let Some(batch) = values_batch.as_ref() {
                MapValueView::full(batch, channels, window_columns).row(y)
            } else {
                MapValueView::full(
                    row_values.as_ref().expect("row values"),
                    channels,
                    window_columns,
                )
            };
            let (latitudes, longitudes) = if let (Some(latitudes), Some(longitudes)) = (
                all_latitudes.as_ref().or(latitudes_batch.as_ref()),
                all_longitudes.as_ref().or(longitudes_batch.as_ref()),
            ) {
                (
                    batch_row(latitudes, y, window_columns),
                    batch_row(longitudes, y, window_columns),
                )
            } else {
                sample_coordinate_line_pair_region(
                    file,
                    &geolocation.latitude,
                    &geolocation.longitude,
                    &geo_lat,
                    &geo_lon,
                    if geo_lat.len() == 3 { t } else { 0 },
                    if geo_lon.len() == 3 { t } else { 0 },
                    window.row_start + y,
                    window.column_start,
                    window_columns,
                    encoding,
                )?
            };
            let scan_values = if let Some(batch) = all_scan_values.as_ref().or(scan_batch.as_ref())
            {
                Some(batch_row(batch, y, window_columns))
            } else {
                geolocation
                    .scan_direction
                    .as_ref()
                    .zip(scan_shape.as_ref())
                    .map(|(scan, scan_shape)| {
                        sample_line_region(
                            file,
                            &scan.path,
                            scan_shape,
                            if scan_shape.len() >= 3 { t } else { 0 },
                            window.row_start + y,
                            window.column_start,
                            window_columns,
                            0,
                            encoding,
                            MapValueMode::Scalar,
                        )
                    })
                    .transpose()?
            };
            let corners = if aggregate_footprints {
                None
            } else if let Some((lat, lon)) = &bounds_batch {
                Some((
                    batch_row(lat, y, window_columns * 4),
                    batch_row(lon, y, window_columns * 4),
                ))
            } else if let (Some(lat_path), Some(lon_path), Some(lat_shape), Some(lon_shape)) = (
                &geolocation.latitude_bounds,
                &geolocation.longitude_bounds,
                &bounds_lat,
                &bounds_lon,
            ) {
                Some(sample_bounds_line_pair_region(
                    file,
                    lat_path,
                    lon_path,
                    lat_shape,
                    lon_shape,
                    t,
                    window.row_start + y,
                    window.column_start,
                    window_columns,
                    encoding,
                )?)
            } else {
                None
            };
            for (column_index, &sampled_x) in columns.iter().enumerate() {
                let (center_row, x) = if aggregate_footprints {
                    let latitudes = all_latitudes.as_ref().expect("aggregated latitude plane");
                    let longitudes = all_longitudes.as_ref().expect("aggregated longitude plane");
                    let Some(pixel) = valid_center_pixel(
                        latitudes,
                        longitudes,
                        window_columns,
                        row_cells[row_index],
                        column_cells[column_index],
                        y,
                        sampled_x,
                    ) else {
                        continue;
                    };
                    pixel
                } else {
                    (y, sampled_x)
                };
                let latitude = if center_row == y {
                    latitudes.finite_at(x).unwrap_or(f64::NAN)
                } else {
                    all_latitudes
                        .as_ref()
                        .expect("aggregated latitude plane")
                        .finite_at(center_row * window_columns + x)
                        .unwrap_or(f64::NAN)
                };
                let longitude = if center_row == y {
                    longitudes.finite_at(x).unwrap_or(f64::NAN)
                } else {
                    all_longitudes
                        .as_ref()
                        .expect("aggregated longitude plane")
                        .finite_at(center_row * window_columns + x)
                        .unwrap_or(f64::NAN)
                };
                if !latitude.is_finite()
                    || !longitude.is_finite()
                    || !(-90.0..=90.0).contains(&latitude)
                {
                    continue;
                }
                let (sampled, sample_index) = if center_row == y {
                    (values, x)
                } else if let Some(all) = all_values {
                    (all.row(center_row), x)
                } else {
                    if let std::collections::hash_map::Entry::Vacant(entry) =
                        value_row_cache.entry(center_row)
                    {
                        entry.insert(sample_line_region(
                            file,
                            path,
                            shape,
                            t,
                            window.row_start + center_row,
                            window.column_start,
                            window_columns,
                            spectral,
                            encoding,
                            mode,
                        )?);
                    }
                    (
                        MapValueView::full(&value_row_cache[&center_row], channels, window_columns),
                        x,
                    )
                };
                let (pixel_values, special) = map_point_value(
                    sampled,
                    all_values,
                    aggregate_values,
                    row_cells[row_index],
                    column_cells[column_index],
                    sample_index,
                )?;
                let value = pixel_values[0];
                if special.is_none() {
                    ranges.add_finite(value);
                }
                if let Some(values) = rgb_values.as_mut() {
                    values.push(pixel_values);
                }
                let footprint = if let Some(grid) = &regular_bounds {
                    grid.footprint(
                        (
                            window.row_start + row_cells[row_index].0,
                            window.row_start + row_cells[row_index].1,
                        ),
                        (
                            window.column_start + column_cells[column_index].0,
                            window.column_start + column_cells[column_index].1,
                        ),
                    )
                } else if aggregate_footprints {
                    let latitudes = all_latitudes.as_ref().expect("aggregated latitude plane");
                    let longitudes = all_longitudes.as_ref().expect("aggregated longitude plane");
                    let (Some(lat_path), Some(lon_path), Some(lat_shape), Some(lon_shape)) = (
                        &geolocation.latitude_bounds,
                        &geolocation.longitude_bounds,
                        &bounds_lat,
                        &bounds_lon,
                    ) else {
                        unreachable!("aggregated footprints require bounds");
                    };
                    let rows = row_cells[row_index];
                    let columns = column_cells[column_index];
                    let corners = [
                        valid_edge_pixel(
                            latitudes,
                            longitudes,
                            window_columns,
                            rows,
                            columns,
                            false,
                            false,
                        ),
                        valid_edge_pixel(
                            latitudes,
                            longitudes,
                            window_columns,
                            rows,
                            columns,
                            false,
                            true,
                        ),
                        valid_edge_pixel(
                            latitudes,
                            longitudes,
                            window_columns,
                            rows,
                            columns,
                            true,
                            true,
                        ),
                        valid_edge_pixel(
                            latitudes,
                            longitudes,
                            window_columns,
                            rows,
                            columns,
                            true,
                            false,
                        ),
                    ];
                    if let [Some(top_left), Some(top_right), Some(bottom_right), Some(bottom_left)] =
                        corners
                    {
                        let mut polygon = [[0.0; 2]; 4];
                        let pixels = [top_left, top_right, bottom_right, bottom_left];
                        let signs = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)];
                        let mut complete = true;
                        for (index, ((row, column), (x_sign, y_sign))) in
                            pixels.into_iter().zip(signs).enumerate()
                        {
                            if let Some(corner) = cached_outer_corner(
                                file,
                                lat_path,
                                lon_path,
                                lat_shape,
                                lon_shape,
                                t,
                                window.row_start,
                                window.column_start,
                                window_columns,
                                &mut bounds_cache,
                                latitudes,
                                longitudes,
                                row,
                                column,
                                x_sign,
                                y_sign,
                                encoding,
                            )? {
                                polygon[index] = corner;
                            } else {
                                complete = false;
                                break;
                            }
                        }
                        complete.then_some(polygon)
                    } else {
                        None
                    }
                } else {
                    corners.as_ref().and_then(|(lat, lon)| {
                        let mut polygon = [[0.0; 2]; 4];
                        for corner in 0..4 {
                            let index = x * 4 + corner;
                            let latitude = lat.finite_at(index)? as f32;
                            let longitude = lon.finite_at(index)? as f32;
                            if !(-90.0..=90.0).contains(&latitude) || !longitude.is_finite() {
                                return None;
                            }
                            polygon[corner] =
                                [((longitude + 180.0).rem_euclid(360.0) - 180.0), latitude];
                        }
                        Some(polygon)
                    })
                };
                points.push(MapPoint {
                    rgb: None,
                    latitude: latitude as f32,
                    longitude: ((longitude + 180.0).rem_euclid(360.0) - 180.0) as f32,
                    value,
                    special,
                    scan_direction: geolocation.scan_direction.as_ref().and_then(|scan| {
                        if let Some(direction) = scan.constant {
                            Some(direction)
                        } else if let Some(all) = &all_scan_values {
                            Some(cell_scan_class(
                                scan,
                                all,
                                window_columns,
                                row_cells[row_index],
                                column_cells[column_index],
                            ))
                        } else {
                            scan_values
                                .as_ref()
                                .map(|values| scan.classify(values.data[x], values.fill_at(x)))
                        }
                    }),
                    footprint,
                });
                source_cells.push(MapSourceWindow {
                    row_start: window.row_start + row_cells[row_index].0,
                    row_end: window.row_start + row_cells[row_index].1 + 1,
                    column_start: window.column_start + column_cells[column_index].0,
                    column_end: window.column_start + column_cells[column_index].1 + 1,
                });
            }
        }
    }
    let rgb_samples = rgb_values.map(|values| {
        let count = values.len();
        let missing = points.iter().map(|point| point.special.is_some()).collect();
        RgbSamples {
            bounds: [0, 1, 0, count],
            grid: [1, count],
            values,
            missing,
        }
    });
    let has_footprints = points.iter().any(|point| point.footprint.is_some());
    Ok(MapData {
        rgb_samples,
        points,
        ranges,
        aggregated: aggregate_footprints,
        sampled: sampled_times || rows.len() < window_rows || columns.len() < window_columns,
        sampled_times,
        preview,
        has_footprints,
        source_cells: Some(source_cells),
    })
}
