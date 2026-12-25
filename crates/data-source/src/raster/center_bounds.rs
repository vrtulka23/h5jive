//! Estimated quadrilateral cells from a two-dimensional grid of geographic centers.
//! Geometry only: no source-value interpolation, detector model or terrain correction.
use crate::{
    error, File, Region, Result, ValueEncoding, REGION_VALUE_LIMIT, WGS84_SEMI_MAJOR_AXIS,
};
use std::sync::{Arc, Mutex};

// I/O/cache partition only; changing this must never change a vertex value.
const TILE_SIDE: usize = 64;
const CACHE_TILE_CEILING: usize = 256;
type Point = [f64; 2]; // latitude, longitude

#[derive(PartialEq, Eq)]
struct TileKey {
    latitude: String,
    longitude: String,
    row: usize,
    column: usize,
}

struct Tile {
    rows: usize,
    columns: usize,
    vertices: Vec<Point>,
    // Integral image of invalid cells. A 64 x 64 tile has at most 4096.
    invalid: Vec<u16>,
}

pub(crate) struct CenterGridBounds {
    max_spacing: f64,
    capacity: usize,
    tiles: Mutex<Vec<(TileKey, Arc<Tile>)>>,
    #[cfg(test)]
    preparations: std::sync::atomic::AtomicUsize,
}

impl CenterGridBounds {
    pub(crate) fn new(max_spacing: f64, capacity: usize) -> Result<Self> {
        if !max_spacing.is_finite() || max_spacing <= 0.0 || capacity == 0 {
            return Err(error(
                "Footprint spacing and tile-cache capacity must be positive",
            ));
        }
        Ok(Self {
            max_spacing,
            capacity: capacity.min(CACHE_TILE_CEILING),
            tiles: Mutex::new(Vec::new()),
            #[cfg(test)]
            preparations: std::sync::atomic::AtomicUsize::new(0),
        })
    }

    #[cfg(test)]
    pub(crate) fn preparation_count(&self) -> usize {
        self.preparations.load(std::sync::atomic::Ordering::Relaxed)
    }

    pub(crate) fn read_pair(
        &self,
        file: &File,
        latitude: &str,
        longitude: &str,
        shape: [usize; 2],
        start: &[usize],
        count: &[usize],
    ) -> Result<(Region, Region)> {
        let [rows, columns] = shape;
        if rows < 2
            || columns < 2
            || start.len() != 3
            || count.len() != 3
            || count.contains(&0)
            || start
                .iter()
                .zip(count)
                .zip([rows, columns, 4])
                .any(|((&first, &length), size)| first >= size || length > size - first)
        {
            return Err(error("Invalid center-grid footprint region"));
        }
        let total = count
            .iter()
            .try_fold(1_usize, |n, &length| n.checked_mul(length))
            .filter(|&n| n <= REGION_VALUE_LIMIT)
            .ok_or_else(|| error("Footprint region exceeds the compiled region limit"))?;
        let mut latitudes = vec![f64::NAN; total];
        let mut longitudes = vec![f64::NAN; total];
        let mut missing = vec![true; total];
        let row_end = start[0] + count[0];
        let column_end = start[1] + count[1];
        for tile_row in (start[0] / TILE_SIDE * TILE_SIDE..row_end).step_by(TILE_SIDE) {
            for tile_column in (start[1] / TILE_SIDE * TILE_SIDE..column_end).step_by(TILE_SIDE) {
                let tile = self.tile(file, latitude, longitude, shape, tile_row, tile_column)?;
                for row in start[0].max(tile_row)..row_end.min(tile_row + tile.rows) {
                    for column in
                        start[1].max(tile_column)..column_end.min(tile_column + tile.columns)
                    {
                        let cell = tile.cell(row - tile_row, column - tile_column);
                        let offset = ((row - start[0]) * count[1] + column - start[1]) * count[2];
                        for (index, point) in cell[start[2]..start[2] + count[2]].iter().enumerate()
                        {
                            latitudes[offset + index] = point[0];
                            longitudes[offset + index] = point[1];
                            missing[offset + index] =
                                !point[0].is_finite() || !point[1].is_finite();
                        }
                    }
                }
            }
        }
        let region = |data, missing| Region {
            data,
            shape: count.to_vec(),
            fill_value: Some(f64::NAN),
            missing: Some(missing),
        };
        Ok((
            region(latitudes, missing.clone()),
            region(longitudes, missing),
        ))
    }

    pub(crate) fn block_is_valid(
        &self,
        file: &File,
        latitude: &str,
        longitude: &str,
        shape: [usize; 2],
        start: &[usize],
        count: &[usize],
    ) -> Result<bool> {
        if start.len() != 2
            || count.len() != 2
            || count.contains(&0)
            || start
                .iter()
                .zip(count)
                .zip(shape)
                .any(|((&first, &length), size)| first >= size || length > size - first)
        {
            return Err(error("Invalid footprint validation block"));
        }
        let end = [start[0] + count[0], start[1] + count[1]];
        for r in (start[0] / TILE_SIDE * TILE_SIDE..end[0]).step_by(TILE_SIDE) {
            for c in (start[1] / TILE_SIDE * TILE_SIDE..end[1]).step_by(TILE_SIDE) {
                let tile = self.tile(file, latitude, longitude, shape, r, c)?;
                if !tile.block_is_valid(
                    [start[0].max(r) - r, start[1].max(c) - c],
                    [
                        end[0].min(r + tile.rows) - r,
                        end[1].min(c + tile.columns) - c,
                    ],
                ) {
                    return Ok(false);
                }
            }
        }
        Ok(true)
    }

    fn tile(
        &self,
        file: &File,
        latitude: &str,
        longitude: &str,
        shape: [usize; 2],
        row: usize,
        column: usize,
    ) -> Result<Arc<Tile>> {
        // A shared miss is prepared once. Native handles belong to the calling
        // reader; only immutable geometry is retained behind this lock.
        let mut tiles = self
            .tiles
            .lock()
            .map_err(|_| error("Footprint cache lock poisoned"))?;
        if let Some(index) = tiles.iter().rposition(|(key, _)| {
            key.row == row
                && key.column == column
                && key.latitude == latitude
                && key.longitude == longitude
        }) {
            let entry = tiles.remove(index);
            let result = entry.1.clone();
            tiles.push(entry);
            return Ok(result);
        }
        let key = TileKey {
            latitude: latitude.into(),
            longitude: longitude.into(),
            row,
            column,
        };
        let rows = TILE_SIDE.min(shape[0] - row);
        let columns = TILE_SIDE.min(shape[1] - column);
        let first = [
            row.saturating_sub(1).min(shape[0] - 2),
            column.saturating_sub(1).min(shape[1] - 2),
        ];
        let extent = [
            (row + rows).min(shape[0] - 1) - first[0] + 1,
            (column + columns).min(shape[1] - 1) - first[1] + 1,
        ];
        let (latitudes, longitudes) = file.geographic_coordinate_pair(
            latitude,
            longitude,
            &first,
            &extent,
            ValueEncoding::Physical,
        )?;
        let center = |r: usize, c: usize| -> Option<Point> {
            let index = (r - first[0]) * extent[1] + c - first[1];
            let point = [latitudes.finite_at(index)?, longitudes.finite_at(index)?];
            valid_point(point).then_some(point)
        };
        let mut vertices = Vec::with_capacity((rows + 1) * (columns + 1));
        for r in row..=row + rows {
            for c in column..=column + columns {
                vertices
                    .push(vertex(shape, r, c, self.max_spacing, &center).unwrap_or([f64::NAN; 2]));
            }
        }
        let mut invalid = vec![0_u16; (rows + 1) * (columns + 1)];
        for r in 0..rows {
            for c in 0..columns {
                let indices = [
                    r * (columns + 1) + c,
                    r * (columns + 1) + c + 1,
                    (r + 1) * (columns + 1) + c + 1,
                    (r + 1) * (columns + 1) + c,
                ];
                let corners = indices.map(|index| vertices[index]);
                let valid = center(row + r, column + c)
                    .is_some_and(|point| convex_contains(corners, point));
                let i = (r + 1) * (columns + 1) + c + 1;
                invalid[i] = invalid[i - 1] + invalid[i - columns - 1] + u16::from(!valid)
                    - invalid[i - columns - 2];
            }
        }
        let tile = Arc::new(Tile {
            rows,
            columns,
            vertices,
            invalid,
        });
        #[cfg(test)]
        self.preparations
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        if tiles.len() == self.capacity {
            tiles.remove(0);
        }
        tiles.push((key, tile.clone()));
        Ok(tile)
    }
}

impl Tile {
    fn block_is_valid(&self, start: [usize; 2], end: [usize; 2]) -> bool {
        let at = |r: usize, c: usize| self.invalid[r * (self.columns + 1) + c];
        at(end[0], end[1]) + at(start[0], start[1]) - at(start[0], end[1]) - at(end[0], start[1])
            == 0
    }

    fn cell(&self, row: usize, column: usize) -> [Point; 4] {
        if !self.block_is_valid([row, column], [row + 1, column + 1]) {
            return [[f64::NAN; 2]; 4];
        }
        let i = row * (self.columns + 1) + column;
        [i, i + 1, i + self.columns + 2, i + self.columns + 1].map(|index| self.vertices[index])
    }
}

fn valid_point([latitude, longitude]: Point) -> bool {
    latitude.is_finite()
        && longitude.is_finite()
        && (-90.0..=90.0).contains(&latitude)
        && (-180.0..=360.0).contains(&longitude)
}

fn wrap(longitude: f64) -> f64 {
    (longitude + 180.0).rem_euclid(360.0) - 180.0
}

fn localize(points: [Point; 4]) -> Option<[Point; 4]> {
    if !points.iter().all(|&point| valid_point(point)) {
        return None;
    }
    let anchor = points[0][1];
    let local = points.map(|[lat, lon]| [lat, anchor + wrap(lon - anchor)]);
    let low = local.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min);
    let high = local.iter().map(|p| p[1]).fold(f64::NEG_INFINITY, f64::max);
    (high - low < 180.0).then_some(local)
}

fn convex_contains(points: [Point; 4], center: Point) -> bool {
    let Some(points) = localize(points) else {
        return false;
    };
    if !valid_point(center) {
        return false;
    }
    let center = [center[0], points[0][1] + wrap(center[1] - points[0][1])];
    let scale = points
        .iter()
        .flat_map(|p| [(p[0] - points[0][0]).abs(), (p[1] - points[0][1]).abs()])
        .fold(0.0, f64::max);
    let tolerance = 32.0 * f64::EPSILON * scale * scale;
    let cross = |a: Point, b: Point, c: Point| {
        (b[1] - a[1]) * (c[0] - a[0]) - (b[0] - a[0]) * (c[1] - a[1])
    };
    let direction = cross(points[0], points[1], points[2]).signum();
    if direction == 0.0 {
        return false;
    }
    (0..4).all(|i| {
        direction * cross(points[i], points[(i + 1) % 4], points[(i + 2) % 4]) > tolerance
            && direction * cross(points[i], points[(i + 1) % 4], center) >= -tolerance
    })
}

fn separation(a: Point, b: Point) -> f64 {
    let lat_a = a[0].to_radians();
    let lat_b = b[0].to_radians();
    let haversine = ((lat_b - lat_a) * 0.5).sin().powi(2)
        + lat_a.cos() * lat_b.cos() * (wrap(b[1] - a[1]).to_radians() * 0.5).sin().powi(2);
    2.0 * WGS84_SEMI_MAJOR_AXIS * haversine.clamp(0.0, 1.0).sqrt().asin()
}

fn vertex(
    shape: [usize; 2],
    row: usize,
    column: usize,
    max_spacing: f64,
    center: &impl Fn(usize, usize) -> Option<Point>,
) -> Option<Point> {
    let r = row.saturating_sub(1).min(shape[0] - 2);
    let c = column.saturating_sub(1).min(shape[1] - 2);
    let points = localize([
        center(r, c)?,
        center(r, c + 1)?,
        center(r + 1, c + 1)?,
        center(r + 1, c)?,
    ])?;
    let middle = [
        points.iter().map(|p| p[0]).sum::<f64>() * 0.25,
        wrap(points.iter().map(|p| p[1]).sum::<f64>() * 0.25),
    ];
    if !convex_contains(points.map(|[lat, lon]| [lat, wrap(lon)]), middle)
        || (0..4).any(|i| separation(points[i], points[(i + 1) % 4]) > max_spacing)
    {
        return None;
    }
    let y = row as f64 - 0.5 - r as f64;
    let x = column as f64 - 0.5 - c as f64;
    let interpolate = |axis| {
        // Difference form preserves small grid steps at large geographic offsets.
        let top = points[0][axis] + x * (points[1][axis] - points[0][axis]);
        let bottom = points[3][axis] + x * (points[2][axis] - points[3][axis]);
        top + y * (bottom - top)
    };
    let point = [interpolate(0), wrap(interpolate(1))];
    valid_point(point).then_some(point)
}
