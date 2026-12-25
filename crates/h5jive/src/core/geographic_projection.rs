//! Shared geographic projections for map and globe layers.

#[derive(Clone, Copy, Debug)]
pub(crate) struct GlobePoint {
    pub(crate) point: [f32; 2],
    pub(crate) depth: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct GlobeProjection {
    pub(crate) center: [f32; 2],
    pub(crate) radius: f32,
    pub(crate) yaw: f32,
    pub(crate) pitch: f32,
}

impl GlobeProjection {
    pub(crate) fn project(self, longitude: f32, latitude: f32) -> GlobePoint {
        self.project_f64(f64::from(longitude), f64::from(latitude))
    }

    pub(crate) fn project_cartesian(self, point: [f64; 3]) -> GlobePoint {
        let (sy, cy) = f64::from(self.yaw).sin_cos();
        let (sx, cx) = f64::from(self.pitch).sin_cos();
        let x = cy * point[0] + sy * point[2];
        let z = -sy * point[0] + cy * point[2];
        let y = cx * point[1] - sx * z;
        GlobePoint {
            point: [
                (f64::from(self.center[0]) + x * f64::from(self.radius)) as f32,
                (f64::from(self.center[1]) - y * f64::from(self.radius)) as f32,
            ],
            depth: (sx * point[1] + cx * z) as f32,
        }
    }

    pub(crate) fn project_f64(self, longitude: f64, latitude: f64) -> GlobePoint {
        let lon = longitude.to_radians();
        let lat = latitude.to_radians();
        let (sl, cl) = lon.sin_cos();
        let (sp, cp) = lat.sin_cos();
        let (sy, cy) = f64::from(self.yaw).sin_cos();
        let (sx, cx) = f64::from(self.pitch).sin_cos();
        let x = cy * cp * sl + sy * cp * cl;
        let z = -sy * cp * sl + cy * cp * cl;
        let y = cx * sp - sx * z;
        GlobePoint {
            point: [
                (f64::from(self.center[0]) + x * f64::from(self.radius)) as f32,
                (f64::from(self.center[1]) - y * f64::from(self.radius)) as f32,
            ],
            depth: (sx * sp + cx * z) as f32,
        }
    }
}

/// A uniform longitude/latitude triangle grid has interpolation error bounded
/// by R * (d_lon + d_lat)^2 / 8. Rotation cannot increase the Euclidean bound.
/// Keeping both steps below sqrt(2*error/R) therefore bounds screen error.
/// Radius and error must use the same (logical or physical) pixel units.
pub(crate) fn globe_texture_step_degrees(radius: f32, max_error: f32) -> f64 {
    (2.0 * f64::from(max_error.max(0.01)) / f64::from(radius.max(1.0)))
        .sqrt()
        .to_degrees()
        .min(5.0)
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct CoverageCell {
    pub(crate) longitude: f32,
    pub(crate) latitude: f32,
    pub(crate) count: u16,
}

/// Coverage rasters use geographic cell centers in an equirectangular grid.
pub(crate) fn coverage_cells<'a>(
    width: usize,
    height: usize,
    counts: &'a [u16],
) -> impl Iterator<Item = CoverageCell> + 'a {
    counts
        .iter()
        .enumerate()
        .filter_map(move |(index, &count)| {
            if count == 0 || width == 0 || index >= width.saturating_mul(height) {
                return None;
            }
            Some(CoverageCell {
                longitude: -180.0 + 360.0 * ((index % width) as f32 + 0.5) / width as f32,
                latitude: 90.0 - 180.0 * ((index / width) as f32 + 0.5) / height as f32,
                count,
            })
        })
}
