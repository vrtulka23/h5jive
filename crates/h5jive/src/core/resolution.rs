//! Resolution modes and fixed sample budgeting for graphical views.
use super::model::{MapSourceWindow, VolumeResolution, PROFILE_OVERVIEW_SAMPLE_BUDGET};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum ResolutionMode {
    #[default]
    Adaptive,
    Fixed,
}

impl ResolutionMode {
    pub(crate) fn from_key(key: &str) -> Option<Self> {
        match key {
            "adaptive" => Some(Self::Adaptive),
            "fixed" => Some(Self::Fixed),
            _ => None,
        }
    }

    #[cfg(test)]
    pub(crate) fn key(self) -> &'static str {
        match self {
            Self::Adaptive => "adaptive",
            Self::Fixed => "fixed",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ResolutionCapScope {
    None,
    CompiledCeiling,
    CurrentView,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ResolutionLimit {
    /// Highest preferred percentage the slider may commit.
    pub(crate) max_percent: usize,
    /// Highest percentage the current view can actually honor.
    pub(crate) effective_max_percent: usize,
    pub(crate) cap: usize,
    native: u128,
    pub(crate) unit: &'static str,
    pub(crate) ceiling: &'static str,
    pub(crate) scope: ResolutionCapScope,
}

impl ResolutionLimit {
    pub(crate) fn unlimited() -> Self {
        Self {
            max_percent: 100,
            effective_max_percent: 100,
            cap: 0,
            native: 0,
            unit: "",
            ceiling: "",
            scope: ResolutionCapScope::None,
        }
    }

    pub(crate) fn fixed(
        native: u128,
        limit: usize,
        unit: &'static str,
        ceiling: &'static str,
    ) -> Self {
        let max_percent = fixed_percent_limit(native, limit);
        Self {
            max_percent,
            effective_max_percent: max_percent,
            cap: limit,
            native,
            unit,
            ceiling,
            scope: if max_percent < 100 {
                ResolutionCapScope::CompiledCeiling
            } else {
                ResolutionCapScope::None
            },
        }
    }

    /// A limit whose preferred percentage is retained across temporary view caps.
    pub(crate) fn viewport(
        visible_native: u128,
        render_limit: usize,
        screen_limit: usize,
        unit: &'static str,
        ceiling: &'static str,
    ) -> Self {
        let limit = render_limit.min(screen_limit);
        let effective_max_percent = fixed_percent_limit(visible_native, limit);
        Self {
            max_percent: 100,
            effective_max_percent,
            cap: limit,
            native: visible_native,
            unit,
            ceiling,
            scope: if effective_max_percent < 100 {
                ResolutionCapScope::CurrentView
            } else {
                ResolutionCapScope::None
            },
        }
    }

    pub(crate) fn cap(self) -> usize {
        self.cap
    }

    pub(crate) fn effective_percent(self, preferred: usize) -> usize {
        if preferred == 0 || self.effective_max_percent == 0 {
            return 0;
        }
        preferred.min(self.effective_max_percent).min(100)
    }

    /// Fixed-mode sample budget for this limit's visible native population.
    pub(crate) fn fixed_budget(self, preferred_percent: usize) -> usize {
        fixed_sample_budget_u128(
            self.native,
            self.effective_percent(preferred_percent),
            self.cap,
        )
    }
}

/// Resolve the resolution limit and sample budget for the visible 2D window.
///
/// Fixed mode is relative to the native cells in the visible row/column
/// window, matching map and globe behavior: the preferred percentage is kept,
/// while the compiled ceiling can temporarily cap the effective percentage
/// for a large visible window.
pub(crate) fn heatmap_view_resolution(
    mode: ResolutionMode,
    visible_cells: usize,
    adaptive_max_cells: usize,
    preferred_percent: usize,
    limit: usize,
) -> (ResolutionLimit, usize) {
    let resolution_limit =
        ResolutionLimit::viewport(visible_cells as u128, limit, limit, "cells", "2D slice");
    let budget = match mode {
        ResolutionMode::Adaptive => adaptive_max_cells.min(limit),
        ResolutionMode::Fixed => resolution_limit.fixed_budget(preferred_percent),
    };
    (resolution_limit, budget)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ProfileResolution {
    mode: ResolutionMode,
    budget: usize,
}

impl ProfileResolution {
    pub(crate) fn adaptive(max_bins: usize) -> Self {
        Self {
            mode: ResolutionMode::Adaptive,
            budget: max_bins.max(1),
        }
    }

    pub(crate) fn fixed(budget: usize) -> Self {
        Self {
            mode: ResolutionMode::Fixed,
            budget: budget.max(1),
        }
    }

    pub(crate) fn for_view(
        mode: ResolutionMode,
        native: usize,
        preferred_percent: usize,
        max_bins: usize,
        limit: usize,
    ) -> Self {
        match mode {
            ResolutionMode::Adaptive => Self::adaptive(max_bins),
            ResolutionMode::Fixed => {
                Self::fixed(fixed_sample_budget(native, preferred_percent, limit))
            }
        }
    }

    pub(crate) fn budget(self) -> usize {
        self.budget
    }

    pub(crate) fn preview_total(self) -> usize {
        match self.mode {
            ResolutionMode::Adaptive => PROFILE_OVERVIEW_SAMPLE_BUDGET,
            ResolutionMode::Fixed => self.budget.min(PROFILE_OVERVIEW_SAMPLE_BUDGET),
        }
    }
}

pub(crate) fn volume_view_resolution(
    mode: ResolutionMode,
    native_total: u128,
    preferred_percent: usize,
    preview_limit: usize,
    limit: usize,
) -> VolumeResolution {
    match mode {
        ResolutionMode::Adaptive => VolumeResolution::adaptive(preview_limit),
        ResolutionMode::Fixed => VolumeResolution::Fixed {
            budget: fixed_sample_budget_u128(native_total, preferred_percent, limit),
            native_total,
        },
    }
}

pub(crate) fn geospatial_point_budget(
    base: usize,
    zoom_factor: f32,
    zoom: f32,
    total: usize,
    limit: usize,
) -> usize {
    let level = zoom.log2().floor().max(0.0) as i32;
    ((base as f64 * (zoom_factor as f64).powi(level)) as usize)
        .min(total)
        .min(limit)
}

pub(crate) fn geospatial_fixed_point_budget(
    native_points: usize,
    preferred_percent: usize,
    limit: ResolutionLimit,
) -> usize {
    if preferred_percent == 0 || native_points == 0 || limit.cap() == 0 {
        return 0;
    }
    let budget = fixed_sample_budget(
        native_points,
        limit.effective_percent(preferred_percent),
        limit.cap(),
    );
    if budget == 0 {
        limit.cap().min(native_points).max(1)
    } else {
        budget
    }
}

pub(crate) fn geospatial_source_points(shape: &[usize], time: Option<usize>) -> usize {
    let plane = match shape {
        [rows, columns] => rows.saturating_mul(*columns),
        [_, rows, columns] | [_, rows, columns, _] => rows.saturating_mul(*columns),
        _ => return 0,
    };
    let slices = if shape.len() >= 3 && time.is_none() {
        shape[0]
    } else {
        1
    };
    plane.saturating_mul(slices)
}

pub(crate) fn geospatial_window_points(
    shape: &[usize],
    time: Option<usize>,
    window: MapSourceWindow,
) -> usize {
    let slices = if shape.len() >= 3 && time.is_none() {
        shape[0]
    } else {
        1
    };
    window.cells().saturating_mul(slices)
}

pub(crate) fn screen_sample_budget(
    screen_pixels: f64,
    samples_per_pixel: usize,
    render_limit: usize,
) -> usize {
    if !screen_pixels.is_finite() || screen_pixels <= 0.0 || render_limit == 0 {
        return render_limit;
    }
    let samples = (screen_pixels * samples_per_pixel.max(1) as f64).ceil();
    if samples >= render_limit as f64 {
        render_limit
    } else {
        (samples.max(1.0) as usize)
            .next_power_of_two()
            .min(render_limit)
    }
}

/// Convert a fixed percentage of native resolution into a sample budget.
///
/// The percentage is interpreted as a request for at least
/// `ceil(native * percent / 100)` samples, bounded by the native sample count
/// and the compiled safety ceiling. A positive request never rounds down to
/// zero when native samples and ceiling space are available.
pub(crate) fn fixed_sample_budget(native: usize, percent: usize, limit: usize) -> usize {
    fixed_sample_budget_u128(native as u128, percent, limit)
}

/// Convert a fixed percentage of a potentially large native sample count into
/// a bounded sample budget without overflowing intermediate products.
pub(crate) fn fixed_sample_budget_u128(native: u128, percent: usize, limit: usize) -> usize {
    if native == 0 || limit == 0 {
        return 0;
    }
    let percent = percent.clamp(1, 100) as u128;
    let requested = native.saturating_mul(percent).div_ceil(100);
    requested.min(native).min(limit as u128) as usize
}

/// Highest whole percentage of native resolution that fits within `limit`.
///
/// Returns `100` when the full native sample count fits. When the ceiling is
/// below native resolution, returns the largest percentage whose rounded-up
/// fixed sample budget stays within the ceiling; `0` means even 1% is capped.
pub(crate) fn fixed_percent_limit(native: u128, limit: usize) -> usize {
    if native == 0 {
        return 100;
    }
    if limit == 0 || native > limit as u128 {
        return ((limit as u128 * 100) / native).min(100) as usize;
    }
    100
}

/// Distribute a sample budget across a two-dimensional grid.
///
/// Returns `[rows, columns]`. The result preserves the native aspect ratio as
/// closely as the integer grid allows, never exceeds the native shape or
/// `limit`, and keeps at least one sample on each non-empty axis.
pub(crate) fn fixed_sample_grid(rows: usize, columns: usize, limit: usize) -> [usize; 2] {
    if rows == 0 || columns == 0 || limit == 0 {
        return [0, 0];
    }
    let native = (rows as u128).saturating_mul(columns as u128);
    if native <= limit as u128 {
        return [rows, columns];
    }
    let scale = (limit as f64 / native as f64).sqrt();
    let ideal_rows = rows as f64 * scale;
    let ideal_columns = columns as f64 * scale;
    if ideal_rows < 1.0 {
        let grid_rows = rows.min(limit);
        let grid_columns = (limit / grid_rows).clamp(1, columns);
        return [grid_rows, grid_columns];
    }
    if ideal_columns < 1.0 {
        let grid_columns = columns.min(limit);
        let grid_rows = (limit / grid_columns).clamp(1, rows);
        return [grid_rows, grid_columns];
    }
    let mut grid_rows = (ideal_rows.floor() as usize).clamp(1, rows).min(limit);
    let grid_columns = (limit / grid_rows).clamp(1, columns);
    grid_rows = grid_rows.max((limit / grid_columns).clamp(1, rows));
    [grid_rows, grid_columns]
}

#[cfg(test)]
mod tests {
    use super::{
        fixed_percent_limit, fixed_sample_budget, fixed_sample_budget_u128, fixed_sample_grid,
        ResolutionMode,
    };

    #[test]
    fn resolution_modes_round_trip_dipl_keys() {
        assert_eq!(
            ResolutionMode::from_key("adaptive"),
            Some(ResolutionMode::Adaptive)
        );
        assert_eq!(
            ResolutionMode::from_key("fixed"),
            Some(ResolutionMode::Fixed)
        );
        assert_eq!(ResolutionMode::from_key("other"), None);
        assert_eq!(ResolutionMode::Adaptive.key(), "adaptive");
        assert_eq!(ResolutionMode::Fixed.key(), "fixed");
    }

    #[test]
    fn fixed_budget_handles_empty_native_resolution_and_limits() {
        assert_eq!(fixed_sample_budget(0, 100, 1_000), 0);
        assert_eq!(fixed_sample_budget(100, 100, 0), 0);
        assert_eq!(fixed_sample_budget(1, 1, 1_000), 1);
        assert_eq!(fixed_sample_budget(1, 100, 1_000), 1);
    }

    #[test]
    fn fixed_budget_rounds_up_and_caps_at_native_resolution() {
        assert_eq!(fixed_sample_budget(1_000, 1, 1_000_000), 10);
        assert_eq!(fixed_sample_budget(1_001, 1, 1_000_000), 11);
        assert_eq!(fixed_sample_budget(1_000, 50, 1_000_000), 500);
        assert_eq!(fixed_sample_budget(1_000, 100, 1_000_000), 1_000);
        assert_eq!(fixed_sample_budget(1_000, 250, 1_000_000), 1_000);
    }

    #[test]
    fn fixed_budget_respects_compiled_ceiling_and_large_inputs() {
        assert_eq!(fixed_sample_budget(10_000, 100, 1_000), 1_000);
        assert_eq!(fixed_sample_budget(usize::MAX, 100, 10), 10);
        assert_eq!(fixed_sample_budget(usize::MAX, 50, 10), 10);
        assert_eq!(fixed_sample_budget(usize::MAX, 100, usize::MAX), usize::MAX);
    }

    #[test]
    fn fixed_percent_limit_never_exceeds_the_compiled_ceiling() {
        assert_eq!(fixed_percent_limit(0, 2_000_000), 100);
        assert_eq!(fixed_percent_limit(100, 0), 0);
        assert_eq!(fixed_percent_limit(2_000_000, 2_000_000), 100);
        assert_eq!(fixed_percent_limit(2_000_001, 2_000_000), 99);
        assert_eq!(fixed_percent_limit(3_000_000, 2_000_000), 66);
        assert_eq!(fixed_percent_limit(200_000_000, 2_000_000), 1);
        assert_eq!(fixed_percent_limit(200_000_001, 2_000_000), 0);
        for percent in [1, 10, 50, 66, 99, 100] {
            let budget = fixed_sample_budget_u128(3_000_000, percent, usize::MAX);
            assert_eq!(budget <= 2_000_000, percent <= 66);
        }
    }

    #[test]
    fn wide_budgets_handle_volumes_larger_than_usize_samples() {
        assert_eq!(fixed_sample_budget_u128(u128::MAX, 1, 2_000_000), 2_000_000);
        assert_eq!(
            fixed_sample_budget_u128(200_000_000, 1, 2_000_000),
            2_000_000
        );
        assert_eq!(fixed_sample_budget_u128(100, 50, 2_000_000), 50);
    }

    #[test]
    fn fixed_sample_grid_scales_with_the_budget_and_preserves_aspect() {
        assert_eq!(fixed_sample_grid(0, 10, 10), [0, 0]);
        assert_eq!(fixed_sample_grid(1_000, 1_000, 1_000_000), [1_000, 1_000]);
        assert_eq!(fixed_sample_grid(1_000, 1_000, 250_000), [500, 500]);
        assert_eq!(fixed_sample_grid(1_000_000, 3, 100_000), [33_333, 3]);
        assert_eq!(fixed_sample_grid(3, 1_000_000, 100_000), [3, 33_333]);

        let budgets = [200_000, 400_000, 800_000, 1_000_000];
        let mut previous = 0;
        for budget in budgets {
            let [rows, columns] = fixed_sample_grid(2_000, 1_000, budget);
            let cells = rows * columns;
            assert!(cells <= budget);
            assert!(cells > previous);
            previous = cells;
        }
    }
}
