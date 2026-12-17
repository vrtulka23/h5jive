//! Resolution modes and fixed sample budgeting for graphical views.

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

/// The fraction of native resolution represented by a capped sample budget.
pub(crate) fn effective_fixed_percent(budget: usize, native: usize) -> usize {
    effective_fixed_percent_u128(budget, native as u128)
}

/// The fraction of a potentially large native sample count represented by a
/// capped sample budget.
pub(crate) fn effective_fixed_percent_u128(budget: usize, native: u128) -> usize {
    if native == 0 || budget == 0 {
        return 0;
    }
    ((budget as u128 * 100) / native).min(100) as usize
}

#[cfg(test)]
mod tests {
    use super::{
        effective_fixed_percent, effective_fixed_percent_u128, fixed_sample_budget,
        fixed_sample_budget_u128, ResolutionMode,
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
    fn effective_percentage_reports_compiled_ceiling_caps() {
        assert_eq!(effective_fixed_percent(0, 0), 0);
        assert_eq!(effective_fixed_percent(0, 100), 0);
        assert_eq!(effective_fixed_percent(50, 100), 50);
        assert_eq!(effective_fixed_percent(100, 100), 100);
        assert_eq!(effective_fixed_percent(65_536, 100_000), 65);
        assert_eq!(effective_fixed_percent(200, 100), 100);
    }

    #[test]
    fn wide_budgets_handle_volumes_larger_than_usize_samples() {
        assert_eq!(fixed_sample_budget_u128(u128::MAX, 1, 2_000_000), 2_000_000);
        assert_eq!(
            fixed_sample_budget_u128(200_000_000, 1, 2_000_000),
            2_000_000
        );
        assert_eq!(fixed_sample_budget_u128(100, 50, 2_000_000), 50);
        assert_eq!(effective_fixed_percent_u128(2_000_000, 200_000_000), 1);
        assert_eq!(effective_fixed_percent_u128(2_000_000, u128::MAX), 0);
    }
}
