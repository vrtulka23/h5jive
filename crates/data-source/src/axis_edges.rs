//! Cell-edge inference shared by geographic footprints and projected grids.

/// Coordinate interpretation applied while inferring cell edges from centers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AxisEdgeKind {
    /// Latitude centers; edges must stay within `[-90, 90]`.
    Latitude,
    /// Longitude centers; consecutive samples unwrap into `[-180, 180]`.
    Longitude,
    /// Planar or projected coordinate centers with no wrap or range clamp.
    Planar,
}

/// Infer cell edges from strictly monotonic one-dimensional coordinate centers.
///
/// Each interior edge is the midpoint of adjacent centers. The first and last
/// edges extrapolate half of the first and last center spacing. Returns `None`
/// unless at least two finite values are present and the axis is strictly
/// monotonic (with longitude differences unwrapped into `[-180, 180]` first).
pub fn axis_cell_edges(values: &[f64], kind: AxisEdgeKind) -> Option<Vec<f64>> {
    if values.len() < 2 || values.iter().any(|value| !value.is_finite()) {
        return None;
    }
    let mut values = values.to_vec();
    if kind == AxisEdgeKind::Longitude {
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
    if kind == AxisEdgeKind::Latitude && edges.iter().any(|value| !(-90.0..=90.0).contains(value)) {
        return None;
    }
    Some(edges)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn longitude_edges_unwrap_the_dateline_before_extrapolating() {
        let edges =
            axis_cell_edges(&[179.0, 179.5, -180.0, -179.5], AxisEdgeKind::Longitude).unwrap();
        assert_eq!(edges.len(), 5);
        for (actual, expected) in edges.iter().zip([178.75, 179.25, 179.75, 180.25, 180.75]) {
            assert!((actual - expected).abs() < 1e-12, "{actual} != {expected}");
        }
    }

    #[test]
    fn descending_axes_keep_monotonic_direction_and_edges() {
        let edges = axis_cell_edges(&[2.0, 1.0, 0.0], AxisEdgeKind::Planar).unwrap();
        assert_eq!(edges, [2.5, 1.5, 0.5, -0.5]);
    }

    #[test]
    fn axis_edges_reject_duplicates_nonmonotonic_and_nonfinite_centers() {
        assert!(axis_cell_edges(&[], AxisEdgeKind::Planar).is_none());
        assert!(axis_cell_edges(&[1.0], AxisEdgeKind::Planar).is_none());
        assert!(axis_cell_edges(&[1.0, 1.0], AxisEdgeKind::Planar).is_none());
        assert!(axis_cell_edges(&[0.0, 1.0, 0.5], AxisEdgeKind::Planar).is_none());
        assert!(axis_cell_edges(&[0.0, f64::NAN], AxisEdgeKind::Planar).is_none());
        assert!(axis_cell_edges(&[0.0, f64::INFINITY], AxisEdgeKind::Planar).is_none());
    }

    #[test]
    fn latitude_edges_must_stay_within_the_polar_bounds() {
        let valid = axis_cell_edges(&[89.0, 89.5], AxisEdgeKind::Latitude).unwrap();
        assert!((valid[0] - 88.75).abs() < 1e-12);
        assert!((valid[2] - 89.75).abs() < 1e-12);
        assert!(axis_cell_edges(&[89.5, 90.0], AxisEdgeKind::Latitude).is_none());
        assert!(axis_cell_edges(&[-90.0, -89.5], AxisEdgeKind::Latitude).is_none());
        assert!(axis_cell_edges(&[90.5, 89.5], AxisEdgeKind::Latitude).is_none());
        // Planar axes are not subject to geographic latitude bounds.
        assert!(axis_cell_edges(&[89.5, 90.0], AxisEdgeKind::Planar).is_some());
    }

    #[test]
    fn axis_edge_endpoints_preserve_half_spacing_precision() {
        let edges = axis_cell_edges(&[1.0 / 3.0, 2.0 / 3.0, 1.0], AxisEdgeKind::Planar).unwrap();
        assert_eq!(edges.len(), 4);
        for (actual, expected) in edges
            .iter()
            .zip([1.0 / 6.0, 0.5, 5.0 / 6.0, 1.0 + 1.0 / 6.0])
        {
            assert!((actual - expected).abs() < 1e-12, "{actual} != {expected}");
        }
    }
}
