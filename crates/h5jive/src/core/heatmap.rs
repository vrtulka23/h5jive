//! Bounded reads and sampling for the two-dimensional plot.
use super::*;

/// Immutable source plane selected for 2D preparation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Slice2dRequest {
    pub(crate) selection: Selection,
    pub(crate) shape: Vec<usize>,
    pub(crate) slice: TableSlice,
    pub(crate) encoding: h5jive_data::ValueEncoding,
}

impl Slice2dRequest {
    pub(crate) fn new(
        selection: Selection,
        shape: &[usize],
        slice: &TableSlice,
        encoding: h5jive_data::ValueEncoding,
    ) -> Self {
        Self {
            selection,
            shape: shape.to_vec(),
            slice: slice.clone(),
            encoding,
        }
    }

    pub(crate) fn rows(&self) -> usize {
        self.slice.rows(&self.shape)
    }

    pub(crate) fn columns(&self) -> usize {
        self.slice.columns(&self.shape)
    }

    pub(crate) fn full_bounds(&self) -> [usize; 4] {
        [0, self.rows(), 0, self.columns()]
    }

    pub(crate) fn load_tile(
        &self,
        file: &File,
        bounds: [usize; 4],
        replacement: f64,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<HeatmapImage, String> {
        load_heatmap_tile_with_cancel(
            file,
            &self.selection.path,
            &self.shape,
            &self.slice,
            bounds,
            replacement,
            self.encoding,
            cancelled,
        )
    }

    pub(crate) fn load_overview(
        &self,
        file: &File,
        bounds: [usize; 4],
        grid: [usize; 2],
        cancelled: &dyn Fn() -> bool,
    ) -> Result<HeatmapImage, String> {
        load_heatmap_overview_with_cancel(
            file,
            &self.selection.path,
            &self.shape,
            &self.slice,
            bounds,
            grid,
            self.encoding,
            cancelled,
        )
    }

    pub(crate) fn scan_ranges(
        &self,
        file: &File,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<ColorRanges, String> {
        scan_heatmap_ranges_with_cancel(
            file,
            &self.selection.path,
            &self.shape,
            &self.slice,
            self.encoding,
            cancelled,
        )
    }
}

pub(crate) fn heatmap_visible_bounds(rows: usize, columns: usize, limits: [f64; 4]) -> [usize; 4] {
    let clamp = |v: f64, length: usize| -> usize { v.floor().clamp(0.0, length as f64) as usize };
    [
        clamp(limits[2], rows),
        limits[3]
            .is_finite()
            .then(|| limits[3].ceil().clamp(0.0, rows as f64) as usize)
            .unwrap_or(0),
        clamp(limits[0], columns),
        limits[1]
            .is_finite()
            .then(|| limits[1].ceil().clamp(0.0, columns as f64) as usize)
            .unwrap_or(0),
    ]
}

fn flip_heatmap_plot_rows(plotted: &mut [f64], columns: usize) {
    // ImPlot maps its first input row to the top. Reverse only the color
    // buffer so native row 0 is drawn at y = 0 while values keep source order.
    let rows = plotted.len() / columns;
    for row in 0..rows / 2 {
        for column in 0..columns {
            plotted.swap(row * columns + column, (rows - 1 - row) * columns + column);
        }
    }
}
pub(crate) fn heatmap_tile_bounds(
    rows: usize,
    columns: usize,
    visible: [usize; 4],
    max_cells: usize,
) -> [usize; 4] {
    let [r0, r1, c0, c1] = visible;
    let width = c1 - c0;
    let height = r1 - r0;
    let margin = ((max_cells.saturating_sub(width.saturating_mul(height))
        / width.saturating_add(height).saturating_add(2))
        / 2)
    .min(32);
    let snap_down = |v: usize| v / 32 * 32;
    let mut out = [
        snap_down(r0.saturating_sub(margin)),
        (r1 + margin).min(rows),
        snap_down(c0.saturating_sub(margin)),
        (c1 + margin).min(columns),
    ];
    out[1] = out[1].div_ceil(32).saturating_mul(32).min(rows);
    out[3] = out[3].div_ceil(32).saturating_mul(32).min(columns);
    if (out[1] - out[0]).saturating_mul(out[3] - out[2]) > max_cells {
        visible
    } else {
        out
    }
}

/// Read only the visible cells; plotting replacements do not alter stored values.
#[cfg(test)]
pub(crate) fn load_heatmap_tile(
    file: &File,
    path: &str,
    shape: &[usize],
    slice: &TableSlice,
    bounds: [usize; 4],
    replacement: f64,
) -> Result<HeatmapImage, String> {
    load_heatmap_tile_with_cancel(
        file,
        path,
        shape,
        slice,
        bounds,
        replacement,
        h5jive_data::ValueEncoding::Stored,
        &|| false,
    )
}

pub(crate) fn load_heatmap_tile_with_cancel(
    file: &File,
    path: &str,
    shape: &[usize],
    slice: &TableSlice,
    bounds: [usize; 4],
    replacement: f64,
    encoding: h5jive_data::ValueEncoding,
    cancelled: &dyn Fn() -> bool,
) -> Result<HeatmapImage, String> {
    if cancelled() {
        return Err("2D loading cancelled".into());
    }
    let [r0, r1, c0, c1] = bounds;
    let (start, count) = slice.region(shape, r0, r1, c0, c1);
    let region = file
        .masked_region_with_encoding(path, &start, &count, encoding)
        .map_err(|e| e.to_string())?;
    let mut values = Vec::with_capacity((r1 - r0) * (c1 - c0));
    let mut plotted = Vec::with_capacity(values.capacity());
    let mut specials = Vec::with_capacity(values.capacity());
    for row in r0..r1 {
        if cancelled() {
            return Err("2D loading cancelled".into());
        }
        for column in c0..c1 {
            let index = slice.region_offset(&count, row, column, &start);
            let value = region.data[index];
            let special = SpecialValue::from_region(&region, index);
            specials.push(special);
            if special.is_some() {
                plotted.push(replacement);
            } else {
                plotted.push(value);
            }
            values.push(value);
        }
    }
    flip_heatmap_plot_rows(&mut plotted, c1 - c0);
    let mut ranges = ColorRanges::default();
    for (&value, special) in values.iter().zip(&specials) {
        if special.is_none() {
            ranges.add_finite(value);
        }
    }
    Ok(HeatmapImage {
        bounds,
        grid: [r1 - r0, c1 - c0],
        values,
        plotted,
        specials,
        fill_value: region.fill_value,
        ranges,
    })
}

pub(crate) fn overview_sample_index(bin: usize, source_len: usize, bins: usize) -> usize {
    (((bin as u128 * 2 + 1) * source_len as u128) / (bins as u128 * 2))
        .min((source_len - 1) as u128) as usize
}

#[cfg(test)]
pub(crate) fn load_heatmap_overview(
    file: &File,
    path: &str,
    shape: &[usize],
    slice: &TableSlice,
    grid: [usize; 2],
) -> Result<HeatmapImage, String> {
    let bounds = [0, slice.rows(shape), 0, slice.columns(shape)];
    load_heatmap_overview_with_cancel(
        file,
        path,
        shape,
        slice,
        bounds,
        grid,
        h5jive_data::ValueEncoding::Stored,
        &|| false,
    )
}

pub(crate) fn load_heatmap_overview_with_cancel(
    file: &File,
    path: &str,
    shape: &[usize],
    slice: &TableSlice,
    bounds: [usize; 4],
    grid: [usize; 2],
    encoding: h5jive_data::ValueEncoding,
    cancelled: &dyn Fn() -> bool,
) -> Result<HeatmapImage, String> {
    let rows = slice.rows(shape);
    let columns = slice.columns(shape);
    let [r0, r1, c0, c1] = bounds;
    if r0 >= r1 || c0 >= c1 || r1 > rows || c1 > columns || grid.contains(&0) {
        return Err("Invalid 2D overview bounds".into());
    }
    let sample_rows = (0..grid[0])
        .map(|bin| r0 + overview_sample_index(bin, r1 - r0, grid[0]))
        .collect::<Vec<_>>();
    let sample_columns = (0..grid[1])
        .map(|bin| c0 + overview_sample_index(bin, c1 - c0, grid[1]))
        .collect::<Vec<_>>();
    let mut values = vec![0.0; grid[0] * grid[1]];
    let mut plotted = vec![0.0; values.len()];
    let mut specials = vec![None; values.len()];
    let mut fill_value = None;
    // Read only the rows represented in the overview. Large compressed datasets
    // may store one whole scanline per chunk, so reading skipped rows still
    // decompresses their chunks even when none of their values are used.
    let tile_columns = (c1 - c0).min(65_536);
    let max_tile_rows = (65_536 / tile_columns).max(1);
    let mut first_row = 0;
    while first_row < sample_rows.len() {
        if cancelled() {
            return Err("2D loading cancelled".into());
        }
        let mut last_row = first_row + 1;
        while last_row < sample_rows.len()
            && last_row - first_row < max_tile_rows
            && sample_rows[last_row] == sample_rows[last_row - 1] + 1
        {
            last_row += 1;
        }
        for column_start in (c0..c1).step_by(tile_columns) {
            if cancelled() {
                return Err("2D loading cancelled".into());
            }
            let column_end = (column_start + tile_columns).min(c1);
            let first_column = sample_columns.partition_point(|&column| column < column_start);
            let last_column = sample_columns.partition_point(|&column| column < column_end);
            if first_column == last_column {
                continue;
            }
            let (start, count) = slice.region(
                shape,
                sample_rows[first_row],
                sample_rows[last_row - 1] + 1,
                sample_columns[first_column],
                sample_columns[last_column - 1] + 1,
            );
            let region = file
                .masked_region_with_encoding(path, &start, &count, encoding)
                .map_err(|err| err.to_string())?;
            fill_value = region.fill_value;
            for row_bin in first_row..last_row {
                for column_bin in first_column..last_column {
                    let offset = slice.region_offset(
                        &count,
                        sample_rows[row_bin],
                        sample_columns[column_bin],
                        &start,
                    );
                    let value = region.data[offset];
                    let index = row_bin * grid[1] + column_bin;
                    values[index] = value;
                    specials[index] = SpecialValue::from_region(&region, offset);
                    if specials[index].is_none() {
                        plotted[index] = value;
                    }
                }
            }
        }
        first_row = last_row;
    }
    flip_heatmap_plot_rows(&mut plotted, grid[1]);
    let mut ranges = ColorRanges::default();
    for (&value, special) in values.iter().zip(&specials) {
        if special.is_none() {
            ranges.add_finite(value);
        }
    }
    Ok(HeatmapImage {
        bounds,
        grid,
        values,
        plotted,
        specials,
        fill_value,
        ranges,
    })
}

#[cfg(test)]
pub(crate) fn scan_heatmap_range(
    file: &File,
    path: &str,
    shape: &[usize],
    slice: &TableSlice,
) -> Result<Option<(f64, f64)>, String> {
    scan_heatmap_range_with_cancel(
        file,
        path,
        shape,
        slice,
        h5jive_data::ValueEncoding::Stored,
        &|| false,
    )
}

#[cfg(test)]
pub(crate) fn scan_heatmap_ranges(
    file: &File,
    path: &str,
    shape: &[usize],
    slice: &TableSlice,
) -> Result<ColorRanges, String> {
    scan_heatmap_ranges_with_cancel(
        file,
        path,
        shape,
        slice,
        h5jive_data::ValueEncoding::Stored,
        &|| false,
    )
}

#[cfg(test)]
pub(crate) fn scan_heatmap_range_with_cancel(
    file: &File,
    path: &str,
    shape: &[usize],
    slice: &TableSlice,
    encoding: h5jive_data::ValueEncoding,
    cancelled: &dyn Fn() -> bool,
) -> Result<Option<(f64, f64)>, String> {
    Ok(scan_heatmap_ranges_with_cancel(file, path, shape, slice, encoding, cancelled)?.linear)
}

pub(crate) fn scan_heatmap_ranges_with_cancel(
    file: &File,
    path: &str,
    shape: &[usize],
    slice: &TableSlice,
    encoding: h5jive_data::ValueEncoding,
    cancelled: &dyn Fn() -> bool,
) -> Result<ColorRanges, String> {
    let rows = slice.rows(shape);
    let columns = slice.columns(shape);
    if rows == 0 || columns == 0 {
        return Ok(ColorRanges::default());
    }
    let tile_columns = columns.min(256);
    let tile_rows = rows.min((65_536 / tile_columns).max(1));
    let mut ranges = ColorRanges::default();
    for row in (0..rows).step_by(tile_rows) {
        if cancelled() {
            return Err("2D loading cancelled".into());
        }
        for column in (0..columns).step_by(tile_columns) {
            if cancelled() {
                return Err("2D loading cancelled".into());
            }
            let (start, count) = slice.region(
                shape,
                row,
                (row + tile_rows).min(rows),
                column,
                (column + tile_columns).min(columns),
            );
            let region = file
                .masked_region_with_encoding(path, &start, &count, encoding)
                .map_err(|err| err.to_string())?;
            for index in 0..region.data.len() {
                if let Some(value) = region.finite_at(index) {
                    ranges.add_finite(value);
                }
            }
        }
    }
    Ok(ranges)
}
