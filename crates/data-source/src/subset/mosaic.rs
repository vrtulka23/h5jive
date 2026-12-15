//! Gridded mosaic subset writer.
use super::*;

enum FootprintSource {
    Bounds {
        latitude: String,
        longitude: String,
    },
    Deduced {
        latitude_edges: Vec<f64>,
        longitude_edges: Vec<f64>,
    },
}

impl FootprintSource {
    fn from_variable(file: &netcdf::File, choice: &SubsetVariable) -> Result<Option<Self>, String> {
        if let (Some(latitude), Some(longitude)) =
            (&choice.latitude_bounds, &choice.longitude_bounds)
        {
            if file.variable(latitude.trim_start_matches('/')).is_some()
                && file.variable(longitude.trim_start_matches('/')).is_some()
            {
                return Ok(Some(Self::Bounds {
                    latitude: latitude.clone(),
                    longitude: longitude.clone(),
                }));
            }
        }
        if choice.regular_grid && choice.deduce_bounds {
            if let Some((latitude_edges, longitude_edges)) = deduced_edges(file, choice) {
                return Ok(Some(Self::Deduced {
                    latitude_edges,
                    longitude_edges,
                }));
            }
        }
        Ok(None)
    }

    fn corners(
        &self,
        file: &netcdf::File,
        time: usize,
        row: usize,
        column: usize,
    ) -> Result<Option<Vec<[f64; 2]>>, String> {
        match self {
            Self::Bounds {
                latitude,
                longitude,
            } => {
                let latitude = file
                    .variable(latitude.trim_start_matches('/'))
                    .ok_or("Latitude bounds missing")?;
                let longitude = file
                    .variable(longitude.trim_start_matches('/'))
                    .ok_or("Longitude bounds missing")?;
                let Some((latitude_start, latitude_count)) =
                    corner_slice(&latitude, time, row, column)
                else {
                    return Ok(None);
                };
                let Some((longitude_start, longitude_count)) =
                    corner_slice(&longitude, time, row, column)
                else {
                    return Ok(None);
                };
                let latitudes = latitude
                    .get_values::<f64, _>((latitude_start, latitude_count))
                    .map_err(err)?;
                let longitudes = longitude
                    .get_values::<f64, _>((longitude_start, longitude_count))
                    .map_err(err)?;
                if latitudes.len() != 4 || longitudes.len() != 4 {
                    return Ok(None);
                }
                let mut corners = Vec::with_capacity(4);
                for (latitude, longitude) in latitudes.into_iter().zip(longitudes) {
                    if !latitude.is_finite()
                        || !longitude.is_finite()
                        || !(-90.0..=90.0).contains(&latitude)
                    {
                        return Ok(None);
                    }
                    corners.push([longitude, latitude]);
                }
                Ok(Some(corners))
            }
            Self::Deduced {
                latitude_edges,
                longitude_edges,
            } => {
                let latitude_a = *latitude_edges.get(row).ok_or("Latitude edge missing")?;
                let latitude_b = *latitude_edges.get(row + 1).ok_or("Latitude edge missing")?;
                let longitude_a = *longitude_edges
                    .get(column)
                    .ok_or("Longitude edge missing")?;
                let longitude_b = *longitude_edges
                    .get(column + 1)
                    .ok_or("Longitude edge missing")?;
                if ![latitude_a, latitude_b, longitude_a, longitude_b]
                    .into_iter()
                    .all(f64::is_finite)
                {
                    return Ok(None);
                }
                let south = latitude_a.min(latitude_b);
                let north = latitude_a.max(latitude_b);
                let west = longitude_a.min(longitude_b);
                let east = longitude_a.max(longitude_b);
                Ok(Some(vec![
                    [west, south],
                    [east, south],
                    [east, north],
                    [west, north],
                ]))
            }
        }
    }

    fn polygon(
        &self,
        file: &netcdf::File,
        bounds: SubsetBounds,
        time: usize,
        row: usize,
        column: usize,
    ) -> Result<Option<Vec<[f64; 2]>>, String> {
        let Some(corners) = self.corners(file, time, row, column)? else {
            return Ok(None);
        };
        let mut points = corners
            .into_iter()
            .map(|[longitude, latitude]| [bounds.offset(longitude), latitude])
            .collect::<Vec<_>>();
        let reference = points[0][0];
        for point in &mut points {
            point[0] = reference + ((point[0] - reference + 180.0).rem_euclid(360.0) - 180.0);
        }
        let Some(mut polygon) = ordered_polygon(points) else {
            return Ok(None);
        };
        if bounds.width() < 360.0 {
            let center = polygon.iter().map(|point| point[0]).sum::<f64>() / polygon.len() as f64;
            let shift = 360.0 * ((center - bounds.width() * 0.5) / 360.0).round();
            for point in &mut polygon {
                point[0] -= shift;
            }
        }
        Ok(Some(polygon))
    }
}

fn corner_slice(
    variable: &Variable<'_>,
    time: usize,
    row: usize,
    column: usize,
) -> Option<(Vec<usize>, Vec<usize>)> {
    match variable.dimensions().len() {
        4 => {
            let time = if variable.dimensions()[0].len() == 1 {
                0
            } else {
                time
            };
            Some((vec![time, row, column, 0], vec![1, 1, 1, 4]))
        }
        3 => Some((vec![row, column, 0], vec![1, 1, 4])),
        _ => None,
    }
}

fn deduced_edges(file: &netcdf::File, choice: &SubsetVariable) -> Option<(Vec<f64>, Vec<f64>)> {
    let (rows, columns) = spatial_shape(choice);
    let latitude = file
        .variable(choice.latitude.trim_start_matches('/'))?
        .get_values::<f64, _>(..)
        .ok()?;
    let longitude = file
        .variable(choice.longitude.trim_start_matches('/'))?
        .get_values::<f64, _>(..)
        .ok()?;
    if latitude.len() != rows || longitude.len() != columns {
        return None;
    }
    Some((axis_edges(&latitude, true)?, axis_edges(&longitude, false)?))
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
    let mut direction = 0.0;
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

fn ordered_polygon(points: Vec<[f64; 2]>) -> Option<Vec<[f64; 2]>> {
    let mut unique = Vec::with_capacity(points.len());
    for point in points {
        if !unique.iter().any(|other: &[f64; 2]| {
            (point[0] - other[0]).abs() < 1e-9 && (point[1] - other[1]).abs() < 1e-9
        }) {
            unique.push(point);
        }
    }
    if unique.len() < 3 {
        return None;
    }
    let center_longitude = unique.iter().map(|point| point[0]).sum::<f64>() / unique.len() as f64;
    let center_latitude = unique.iter().map(|point| point[1]).sum::<f64>() / unique.len() as f64;
    unique.sort_by(|left, right| {
        let left = (left[1] - center_latitude).atan2(left[0] - center_longitude);
        let right = (right[1] - center_latitude).atan2(right[0] - center_longitude);
        left.total_cmp(&right)
    });
    (polygon_area(&unique) > 1e-12).then_some(unique)
}

fn polygon_area(polygon: &[[f64; 2]]) -> f64 {
    let mut area = 0.0;
    for index in 0..polygon.len() {
        let left = polygon[index];
        let right = polygon[(index + 1) % polygon.len()];
        area += left[0] * right[1] - right[0] * left[1];
    }
    area.abs() * 0.5
}

fn clip_polygon(
    polygon: &[[f64; 2]],
    inside: impl Fn([f64; 2]) -> bool,
    intersect: impl Fn([f64; 2], [f64; 2]) -> [f64; 2],
) -> Vec<[f64; 2]> {
    let Some(previous) = polygon.last() else {
        return Vec::new();
    };
    let mut previous = *previous;
    let mut previous_inside = inside(previous);
    let mut clipped = Vec::new();
    for current in polygon {
        let current_inside = inside(*current);
        if current_inside {
            if !previous_inside {
                clipped.push(intersect(previous, *current));
            }
            clipped.push(*current);
        } else if previous_inside {
            clipped.push(intersect(previous, *current));
        }
        previous = *current;
        previous_inside = current_inside;
    }
    clipped
}

fn vertical_intersection(left: [f64; 2], right: [f64; 2], longitude: f64) -> [f64; 2] {
    let delta = right[0] - left[0];
    let t = if delta.abs() < f64::EPSILON {
        0.0
    } else {
        (longitude - left[0]) / delta
    };
    [longitude, left[1] + t * (right[1] - left[1])]
}

fn horizontal_intersection(left: [f64; 2], right: [f64; 2], latitude: f64) -> [f64; 2] {
    let delta = right[1] - left[1];
    let t = if delta.abs() < f64::EPSILON {
        0.0
    } else {
        (latitude - left[1]) / delta
    };
    [left[0] + t * (right[0] - left[0]), latitude]
}

fn clipped_cell_area(polygon: &[[f64; 2]], west: f64, east: f64, south: f64, north: f64) -> f64 {
    let clipped = clip_polygon(
        polygon,
        |point| point[0] >= west,
        |left, right| vertical_intersection(left, right, west),
    );
    let clipped = clip_polygon(
        &clipped,
        |point| point[0] <= east,
        |left, right| vertical_intersection(left, right, east),
    );
    let clipped = clip_polygon(
        &clipped,
        |point| point[1] >= south,
        |left, right| horizontal_intersection(left, right, south),
    );
    let clipped = clip_polygon(
        &clipped,
        |point| point[1] <= north,
        |left, right| horizontal_intersection(left, right, north),
    );
    polygon_area(&clipped)
}

fn footprint_cells(
    polygon: &[[f64; 2]],
    bounds: SubsetBounds,
    resolution: f64,
    width: usize,
    height: usize,
) -> Vec<(usize, f64)> {
    const MAX_FOOTPRINT_CELLS: usize = 16_384;
    let minimum_longitude = polygon
        .iter()
        .map(|point| point[0])
        .fold(f64::INFINITY, f64::min);
    let maximum_longitude = polygon
        .iter()
        .map(|point| point[0])
        .fold(f64::NEG_INFINITY, f64::max);
    let minimum_latitude = polygon
        .iter()
        .map(|point| point[1])
        .fold(f64::INFINITY, f64::min);
    let maximum_latitude = polygon
        .iter()
        .map(|point| point[1])
        .fold(f64::NEG_INFINITY, f64::max);
    if ![
        minimum_longitude,
        maximum_longitude,
        minimum_latitude,
        maximum_latitude,
    ]
    .into_iter()
    .all(f64::is_finite)
    {
        return Vec::new();
    }
    let full_world = bounds.west == -180.0 && bounds.east == 180.0;
    let x_start = (minimum_longitude / resolution).floor() as isize;
    let x_end = (maximum_longitude / resolution).floor() as isize;
    let y_start = ((minimum_latitude - bounds.south) / resolution).floor() as isize;
    let y_end = ((maximum_latitude - bounds.south) / resolution).floor() as isize;
    let x_count = (x_end - x_start + 1).max(0) as usize;
    let y_count = (y_end - y_start + 1).max(0) as usize;
    if x_count.saturating_mul(y_count) > MAX_FOOTPRINT_CELLS {
        return Vec::new();
    }
    let mut cells = Vec::new();
    for y in y_start..=y_end {
        if y < 0 || y >= height as isize {
            continue;
        }
        let south = bounds.south + y as f64 * resolution;
        let north = (south + resolution).min(bounds.north);
        if north <= south {
            continue;
        }
        for x in x_start..=x_end {
            let output_x = if full_world {
                x.rem_euclid(width as isize) as usize
            } else if (0..width as isize).contains(&x) {
                x as usize
            } else {
                continue;
            };
            let west = x as f64 * resolution;
            let east = if full_world {
                west + resolution
            } else {
                (west + resolution).min(bounds.width())
            };
            if east <= west {
                continue;
            }
            let area = clipped_cell_area(polygon, west, east, south, north);
            if area <= 1e-12 {
                continue;
            }
            let latitude_scale = ((south + north) * 0.5).to_radians().cos().abs().max(0.05);
            cells.push((y as usize * width + output_x, area * latitude_scale));
        }
    }
    cells
}

fn accumulate_sample(
    accumulated: &mut [f64],
    weights: &mut [f64],
    counts: &mut [u32],
    cell: usize,
    value: f64,
    weight: f64,
    method: MosaicMethod,
) {
    match method {
        MosaicMethod::Mean => {
            accumulated[cell] += value * weight;
            weights[cell] += weight;
        }
        MosaicMethod::Newest => accumulated[cell] = value,
        MosaicMethod::Oldest if counts[cell] == 0 => accumulated[cell] = value,
        MosaicMethod::Minimum if counts[cell] == 0 || value < accumulated[cell] => {
            accumulated[cell] = value
        }
        MosaicMethod::Maximum if counts[cell] == 0 || value > accumulated[cell] => {
            accumulated[cell] = value
        }
        _ => {}
    }
    counts[cell] = counts[cell].saturating_add(1);
}

fn mosaic_time_range(
    products: &[PathBuf],
    contributing: &std::collections::HashSet<PathBuf>,
    choices: &[SubsetVariable],
    from: &str,
    through: &str,
) -> Result<Option<(f64, f64, &'static str)>, String> {
    let mut minimum = f64::INFINITY;
    let mut maximum = f64::NEG_INFINITY;
    let mut calendar: Option<&'static str> = None;
    let mut found = false;
    for choice in choices.iter().filter(|choice| choice.shape.len() == 4) {
        let Some(time_path) = &choice.time else {
            continue;
        };
        for product in products
            .iter()
            .filter(|product| contributing.contains(*product))
        {
            let file = netcdf::open(product).map_err(err)?;
            let choice = same_choice(&file, choice)?;
            let variable = file.variable(time_path).ok_or("Time coordinate missing")?;
            let axis = match crate::cf::time::CfTimeAxis::parse(
                &attr_string(&variable, "units"),
                &attr_string(&variable, "calendar"),
            ) {
                Ok(axis) => axis,
                Err(_) => return Ok(None),
            };
            if let Some(existing) = calendar {
                if existing != axis.calendar() {
                    return Ok(None);
                }
            } else {
                calendar = Some(axis.calendar());
            }
            let numeric = crate::numeric::NumericMetadata::from_netcdf(&variable)?;
            let (start, end) = time_window(&file, &choice, from, through)?;
            let values = variable
                .get_values::<f64, _>((vec![start], vec![end - start]))
                .map_err(err)?;
            for value in values {
                if numeric.is_missing(value) {
                    continue;
                }
                let Ok(epoch) =
                    axis.epoch_seconds(numeric.decode(value, crate::ValueEncoding::Physical))
                else {
                    return Ok(None);
                };
                if !epoch.is_finite() {
                    continue;
                }
                minimum = minimum.min(epoch);
                maximum = maximum.max(epoch);
                found = true;
            }
        }
    }
    Ok(found.then(|| (minimum, maximum, calendar.unwrap_or("standard"))))
}

pub(super) fn write_mosaic(
    out: &mut netcdf::FileMut,
    products: &[PathBuf],
    choices: &[SubsetVariable],
    bounds: SubsetBounds,
    from: &str,
    through: &str,
    resolution: f64,
    method: MosaicMethod,
    sampling: MosaicSampling,
    limits: MosaicLimits,
    channel_range: Option<MosaicChannelRange>,
    scan_filter: ScanFilter,
) -> Result<usize, String> {
    if !resolution.is_finite() || !(0.05..=10.0).contains(&resolution) {
        return Err("Grid resolution must be between 0.05 and 10 degrees".into());
    }
    let width = (bounds.width() / resolution).ceil() as usize;
    let height = ((bounds.north - bounds.south) / resolution).ceil() as usize;
    let cells = width.checked_mul(height).ok_or("Grid size overflow")?;
    if cells == 0 {
        return Err("Grid has no cells; check the bounds and resolution".into());
    }
    if cells > limits.max_cells {
        return Err(format!(
            "Grid has {cells} cells, but the limit is {}. Use a coarser resolution (larger degree value) or narrow the bounds. The limit is plugins.spatiotemporal_subset.mosaic_max_cells.",
            limits.max_cells
        ));
    }
    out.add_attribute("mosaic_method", method.label())
        .map_err(err)?;
    out.add_attribute("mosaic_order", "Products are processed in the supplied order; within each product, CF time samples are processed from oldest to newest when available.").map_err(err)?;
    out.add_dimension("latitude", height).map_err(err)?;
    out.add_dimension("longitude", width).map_err(err)?;
    let has_4d = choices.iter().any(|choice| choice.shape.len() == 4);
    if has_4d {
        out.add_dimension("time", 1).map_err(err)?;
    }
    let lat_edges = (0..=height)
        .map(|i| (bounds.south + i as f64 * resolution).min(bounds.north))
        .collect::<Vec<_>>();
    let longitude = |offset: f64| {
        let x = bounds.west + offset;
        if bounds.west == -180.0 && bounds.east == 180.0 && x == 180.0 {
            180.0
        } else {
            (x + 180.0).rem_euclid(360.0) - 180.0
        }
    };
    let lon_edges = (0..=width)
        .map(|i| longitude((i as f64 * resolution).min(bounds.width())))
        .collect::<Vec<_>>();
    let lat = lat_edges
        .windows(2)
        .map(|edge| (edge[0] + edge[1]) * 0.5)
        .collect::<Vec<_>>();
    let lon = (0..width)
        .map(|i| {
            let west = i as f64 * resolution;
            let east = ((i + 1) as f64 * resolution).min(bounds.width());
            longitude((west + east) * 0.5)
        })
        .collect::<Vec<_>>();
    {
        let mut variable = out
            .add_variable::<f64>("latitude", &["latitude"])
            .map_err(err)?;
        variable.put_values(&lat, ..).map_err(err)?;
        ensure_coordinate_metadata(&mut variable, crate::CoordinateRole::Latitude)?;
    }
    {
        let mut variable = out
            .add_variable::<f64>("longitude", &["longitude"])
            .map_err(err)?;
        variable.put_values(&lon, ..).map_err(err)?;
        ensure_coordinate_metadata(&mut variable, crate::CoordinateRole::Longitude)?;
    }
    out.add_dimension("nv4", 4).map_err(err)?;
    {
        let mut variable = out
            .add_variable::<f64>("grid_latitude", &["latitude", "longitude"])
            .map_err(err)?;
        variable
            .put_attribute("standard_name", "latitude")
            .map_err(err)?;
        variable
            .put_attribute("units", "degrees_north")
            .map_err(err)?;
        variable
            .put_attribute("bounds", "grid_latitude_bounds")
            .map_err(err)?;
        for (row, &center) in lat.iter().enumerate() {
            variable
                .put_values(&vec![center; width], ([row, 0], [1, width]))
                .map_err(err)?;
        }
    }
    {
        let mut variable = out
            .add_variable::<f64>("grid_longitude", &["latitude", "longitude"])
            .map_err(err)?;
        variable
            .put_attribute("standard_name", "longitude")
            .map_err(err)?;
        variable
            .put_attribute("units", "degrees_east")
            .map_err(err)?;
        variable
            .put_attribute("bounds", "grid_longitude_bounds")
            .map_err(err)?;
        for row in 0..height {
            variable
                .put_values(&lon, ([row, 0], [1, width]))
                .map_err(err)?;
        }
    }
    {
        let mut variable = out
            .add_variable::<f64>("grid_latitude_bounds", &["latitude", "longitude", "nv4"])
            .map_err(err)?;
        for row in 0..height {
            let south = lat_edges[row];
            let north = lat_edges[row + 1];
            let corners = (0..width)
                .flat_map(|_| [south, south, north, north])
                .collect::<Vec<_>>();
            variable
                .put_values(&corners, ([row, 0, 0], [1, width, 4]))
                .map_err(err)?;
        }
    }
    {
        let mut variable = out
            .add_variable::<f64>("grid_longitude_bounds", &["latitude", "longitude", "nv4"])
            .map_err(err)?;
        let corners = (0..width)
            .flat_map(|column| {
                let west = lon_edges[column];
                let east = lon_edges[column + 1];
                [west, east, east, west]
            })
            .collect::<Vec<_>>();
        for row in 0..height {
            variable
                .put_values(&corners, ([row, 0, 0], [1, width, 4]))
                .map_err(err)?;
        }
    }
    let mut used = std::collections::HashSet::new();
    let mut contributing_4d = std::collections::HashSet::new();
    for (variable_index, choice) in choices.iter().enumerate() {
        let total_channels = if choice.shape.len() == 4 {
            choice.shape[3]
        } else {
            1
        };
        let channel_window = if choice.shape.len() == 4 {
            let window = channel_range.unwrap_or(MosaicChannelRange {
                start: 0,
                count: total_channels,
            });
            let end = window
                .start
                .checked_add(window.count)
                .ok_or("Channel range overflow")?;
            if window.count == 0 || end > total_channels {
                return Err(format!(
                    "{} has {total_channels} channels; select a range from 1 to {total_channels}",
                    choice.path
                ));
            }
            window
        } else {
            MosaicChannelRange { start: 0, count: 1 }
        };
        let selected_channels = channel_window.count;
        let value_cells = cells
            .checked_mul(selected_channels)
            .ok_or("Grid size overflow")?;
        if value_cells > limits.max_values {
            return Err(format!(
                "Grid needs {value_cells} cell values ({cells} cells x {selected_channels} channels), but the limit is {}. Use a coarser resolution or narrow the bounds. The limit is plugins.spatiotemporal_subset.mosaic_max_values.",
                limits.max_values
            ));
        }
        let mut accumulated = vec![0.0; value_cells];
        let mut weights = vec![0.0; value_cells];
        let mut counts = vec![0_u32; value_cells];
        for path in products {
            let source = netcdf::open(path).map_err(err)?;
            let choice = same_choice(&source, choice)?;
            if choice.shape.len() == 4 && choice.shape[3] != total_channels {
                return Err("Products have different channel counts".into());
            }
            let (t0, t1) = time_window(&source, &choice, from, through)?;
            let mut time_indices = (t0..t1).collect::<Vec<_>>();
            if matches!(method, MosaicMethod::Newest | MosaicMethod::Oldest)
                && time_indices.len() > 1
            {
                let time_path = choice.time.as_ref().ok_or(
                    "Newest/oldest mosaic needs a CF time coordinate for multi-time products",
                )?;
                let time = source
                    .variable(time_path)
                    .ok_or("Time coordinate missing")?;
                if !attr_string(&time, "units")
                    .to_ascii_lowercase()
                    .contains(" since ")
                {
                    return Err("Newest/oldest mosaic needs CF time units".into());
                }
                let values = time
                    .get_values::<f64, _>((vec![t0], vec![t1 - t0]))
                    .map_err(err)?;
                if values.iter().any(|value| !value.is_finite()) {
                    return Err("Newest/oldest mosaic needs finite time coordinates".into());
                }
                time_indices.sort_by(|&left, &right| {
                    values[left - t0]
                        .total_cmp(&values[right - t0])
                        .then_with(|| left.cmp(&right))
                });
            }
            let src = source.variable(&choice.path).ok_or("Variable missing")?;
            let (rows, cols) = spatial_shape(&choice);
            let mut hit = false;
            let footprints = if sampling == MosaicSampling::FootprintOverlap {
                FootprintSource::from_variable(&source, &choice)?
            } else {
                None
            };
            for &t in &time_indices {
                for r in 0..rows {
                    let chunk_columns = (4096 / selected_channels).max(1);
                    for c in (0..cols).step_by(chunk_columns) {
                        let len = (cols - c).min(chunk_columns);
                        let (lats, lons) = row_coords(&source, &choice, r, c, len)?;
                        let values = data_row_channels(
                            &src,
                            &choice,
                            t,
                            r,
                            c,
                            len,
                            channel_window.start,
                            selected_channels,
                        )?;
                        let allowed = scan_row_allowed(
                            &source,
                            choice.scan.as_ref(),
                            scan_filter,
                            t,
                            r,
                            c,
                            len,
                        )?;
                        for i in 0..len {
                            if allowed.as_ref().is_some_and(|allowed| !allowed[i]) {
                                continue;
                            }
                            let la = lats[i];
                            let lo = lons[i];
                            let mut contributions = footprints
                                .as_ref()
                                .map(|footprints| {
                                    footprints.polygon(&source, bounds, t, r, c + i).map(
                                        |polygon| {
                                            polygon.map_or_else(Vec::new, |polygon| {
                                                footprint_cells(
                                                    &polygon, bounds, resolution, width, height,
                                                )
                                            })
                                        },
                                    )
                                })
                                .transpose()?
                                .unwrap_or_default();
                            if contributions.is_empty() {
                                if !bounds.contains(la, lo) {
                                    continue;
                                }
                                let y = ((la - bounds.south) / resolution)
                                    .floor()
                                    .clamp(0.0, (height - 1) as f64)
                                    as usize;
                                let x = (bounds.offset(lo) / resolution)
                                    .floor()
                                    .clamp(0.0, (width - 1) as f64)
                                    as usize;
                                contributions.push((y * width + x, 1.0));
                            }
                            for channel in 0..selected_channels {
                                let raw = values[i * selected_channels + channel];
                                if raw.is_finite() {
                                    let v = raw;
                                    for &(base, weight) in &contributions {
                                        let cell = base * selected_channels + channel;
                                        accumulate_sample(
                                            &mut accumulated,
                                            &mut weights,
                                            &mut counts,
                                            cell,
                                            v,
                                            weight,
                                            method,
                                        );
                                        hit = true;
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if hit {
                used.insert(path);
                if choice.shape.len() == 4 {
                    contributing_4d.insert(path.clone());
                }
            }
        }
        let name = choice.path.rsplit('/').next().unwrap_or(&choice.path);
        let values = accumulated
            .into_iter()
            .zip(weights)
            .zip(&counts)
            .map(|((value, weight), &n)| {
                if n == 0 {
                    f64::NAN
                } else if method == MosaicMethod::Mean {
                    if weight > 0.0 {
                        value / weight
                    } else {
                        f64::NAN
                    }
                } else {
                    value
                }
            })
            .collect::<Vec<_>>();
        let channel_name = format!("channel_{variable_index}");
        let dims = if choice.shape.len() == 4 {
            out.add_dimension(&channel_name, selected_channels)
                .map_err(err)?;
            let indexes = (channel_window.start..channel_window.start + selected_channels)
                .map(|i| i as i64)
                .collect::<Vec<_>>();
            let mut channel_variable = out
                .add_variable::<i64>(&channel_name, &[&channel_name])
                .map_err(err)?;
            ensure_long_name(&mut channel_variable, "spectral channel index")?;
            ensure_units(&mut channel_variable, "1")?;
            channel_variable.put_values(&indexes, ..).map_err(err)?;
            vec!["time", "latitude", "longitude", channel_name.as_str()]
        } else {
            vec!["latitude", "longitude"]
        };
        let mut dst = out.add_variable::<f64>(name, &dims).map_err(err)?;
        dst.set_fill_value(f64::NAN).map_err(err)?;
        dst.put_values(&values, ..).map_err(err)?;
        if let Some(source) = products.first().and_then(|p| netcdf::open(p).ok()) {
            if let Some(src) = source.variable(&choice.path) {
                copy_attrs(
                    &src,
                    &mut dst,
                    &[
                        "_FillValue",
                        "missing_value",
                        "scale_factor",
                        "add_offset",
                        "coordinates",
                        "grid_mapping",
                        "ancillary_variables",
                        "cell_measures",
                        "formula_terms",
                        "bounds",
                        "climatology",
                        "mesh",
                        "geometry",
                    ],
                )?;
            }
        }
        dst.put_attribute(
            "coordinates",
            if choice.shape.len() == 4 {
                format!("grid_latitude grid_longitude {channel_name}")
            } else {
                "grid_latitude grid_longitude".to_owned()
            },
        )
        .map_err(err)?;
        dst.put_attribute("ancillary_variables", format!("{name}_count"))
            .map_err(err)?;
        drop(dst);
        let mut count_variable = out
            .add_variable::<u32>(&format!("{name}_count"), &dims)
            .map_err(err)?;
        count_variable
            .put_attribute("long_name", "number of contributing source samples")
            .map_err(err)?;
        count_variable.put_attribute("units", "1").map_err(err)?;
        count_variable
            .put_attribute(
                "coordinates",
                if choice.shape.len() == 4 {
                    format!("grid_latitude grid_longitude {channel_name}")
                } else {
                    "grid_latitude grid_longitude".to_owned()
                },
            )
            .map_err(err)?;
        count_variable.put_values(&counts, ..).map_err(err)?;
    }
    if has_4d {
        match mosaic_time_range(products, &contributing_4d, choices, from, through)? {
            Some((minimum, maximum, calendar)) => {
                out.add_dimension("nv2", 2).map_err(err)?;
                let midpoint = (minimum + maximum) * 0.5;
                {
                    let mut variable = out.add_variable::<f64>("time", &["time"]).map_err(err)?;
                    variable
                        .put_attribute("standard_name", "time")
                        .map_err(err)?;
                    variable
                        .put_attribute("long_name", "mosaic aggregation time")
                        .map_err(err)?;
                    variable
                        .put_attribute("units", "seconds since 1970-01-01 00:00:00")
                        .map_err(err)?;
                    variable.put_attribute("calendar", calendar).map_err(err)?;
                    variable
                        .put_attribute("bounds", "time_bounds")
                        .map_err(err)?;
                    variable
                        .put_attribute(
                            "comment",
                            "Midpoint of the contributing source time range in the declared calendar; the mosaic aggregates samples across this interval.",
                        )
                        .map_err(err)?;
                    ensure_time_coordinate_metadata(&mut variable)?;
                    variable.put_values(&[midpoint], ..).map_err(err)?;
                }
                {
                    let mut bounds = out
                        .add_variable::<f64>("time_bounds", &["time", "nv2"])
                        .map_err(err)?;
                    bounds.put_values(&[minimum, maximum], ..).map_err(err)?;
                }
            }
            None => {
                let mut variable = out.add_variable::<f64>("time", &["time"]).map_err(err)?;
                variable
                    .put_attribute("long_name", "collapsed mosaic time layer")
                    .map_err(err)?;
                variable.put_attribute("units", "1").map_err(err)?;
                variable
                    .put_attribute(
                        "comment",
                        "No common CF time coordinate was available for the collapsed mosaic time dimension.",
                    )
                    .map_err(err)?;
                variable.put_values(&[0.0], ..).map_err(err)?;
            }
        }
    }
    Ok(used.len())
}
