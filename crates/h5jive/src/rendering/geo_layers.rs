//! Exclusive source-grid ownership for retained geographic detail and its fallback.
//! Split display geometry only; values, opacity and source sampling stay unchanged.
use crate::core::MapSourceWindow;
pub(crate) type Quad = [[f32; 2]; 4];

#[derive(Clone, Copy, Default)]
pub(crate) struct GeoLayerClip {
    pub(crate) include: Option<MapSourceWindow>,
    pub(crate) exclude: Option<MapSourceWindow>,
}

#[derive(Clone, Copy)]
pub(crate) struct GeoFragment {
    pub(crate) polygon: Quad,
    /// Original outline edges only; clipping must not add an outline around the hole.
    pub(crate) edges: u8,
}

pub(crate) struct GeoFragments {
    pieces: [GeoFragment; 4],
    length: usize,
}
impl GeoFragments {
    pub(crate) fn iter(&self) -> impl Iterator<Item = &GeoFragment> {
        self.pieces[..self.length].iter()
    }
    pub(crate) fn is_empty(&self) -> bool {
        self.length == 0
    }
}

pub(crate) fn intersection(a: MapSourceWindow, b: MapSourceWindow) -> Option<MapSourceWindow> {
    let result = MapSourceWindow {
        row_start: a.row_start.max(b.row_start),
        row_end: a.row_end.min(b.row_end),
        column_start: a.column_start.max(b.column_start),
        column_end: a.column_end.min(b.column_end),
    };
    (!result.is_empty()).then_some(result)
}

impl GeoLayerClip {
    pub(crate) fn for_layer(
        retained: Option<MapSourceWindow>,
        current: Option<MapSourceWindow>,
        overlay: bool,
    ) -> Self {
        if overlay {
            Self {
                include: current,
                exclude: None,
            }
        } else {
            Self {
                include: None,
                exclude: retained.and_then(|retained| {
                    current.map_or(Some(retained), |current| intersection(retained, current))
                }),
            }
        }
    }

    pub(crate) fn allows_marker(self, cell: Option<MapSourceWindow>) -> bool {
        let Some(cell) = cell else {
            return true;
        };
        self.include.is_none_or(|include| include.intersects(cell))
            && self.exclude.is_none_or(|exclude| !exclude.intersects(cell))
    }

    pub(crate) fn fragments(self, polygon: Quad, cell: Option<MapSourceWindow>) -> GeoFragments {
        let empty = GeoFragment {
            polygon: [[0.; 2]; 4],
            edges: 0,
        };
        let mut result = GeoFragments {
            pieces: [empty; 4],
            length: 0,
        };
        let Some(cell) = cell else {
            result.pieces[0] = GeoFragment { polygon, edges: 15 };
            result.length = 1;
            return result;
        };
        if cell.is_empty() {
            return result;
        }
        let Some(included) = self
            .include
            .map_or(Some(cell), |window| intersection(cell, window))
        else {
            return result;
        };
        let mut pieces = [cell; 4];
        let count = if let Some(hole) = self
            .exclude
            .and_then(|window| intersection(included, window))
        {
            let candidates = [
                MapSourceWindow {
                    row_start: included.row_start,
                    row_end: hole.row_start,
                    ..included
                },
                MapSourceWindow {
                    row_start: hole.row_end,
                    row_end: included.row_end,
                    ..included
                },
                MapSourceWindow {
                    row_start: hole.row_start,
                    row_end: hole.row_end,
                    column_start: included.column_start,
                    column_end: hole.column_start,
                },
                MapSourceWindow {
                    row_start: hole.row_start,
                    row_end: hole.row_end,
                    column_start: hole.column_end,
                    column_end: included.column_end,
                },
            ];
            let mut count = 0;
            for piece in candidates {
                if !piece.is_empty() {
                    pieces[count] = piece;
                    count += 1;
                }
            }
            count
        } else {
            pieces[0] = included;
            1
        };
        for piece in pieces[..count].iter().copied() {
            let edges = u8::from(piece.row_start == cell.row_start)
                | u8::from(piece.column_end == cell.column_end) << 1
                | u8::from(piece.row_end == cell.row_end) << 2
                | u8::from(piece.column_start == cell.column_start) << 3;
            let geometry = if piece == cell {
                polygon
            } else {
                let x0 = (piece.column_start - cell.column_start) as f64 / cell.columns() as f64;
                let x1 = (piece.column_end - cell.column_start) as f64 / cell.columns() as f64;
                let y0 = (piece.row_start - cell.row_start) as f64 / cell.rows() as f64;
                let y1 = (piece.row_end - cell.row_start) as f64 / cell.rows() as f64;
                // Aggregated loader footprints use native top-left/right/bottom
                // order. Single native cells cannot be fractionally cut by these
                // integer windows and retain their original corner ordering.
                [[x0, y0], [x1, y0], [x1, y1], [x0, y1]].map(|[x, y]| bilinear(polygon, x, y))
            };
            result.pieces[result.length] = GeoFragment {
                polygon: geometry,
                edges,
            };
            result.length += 1;
        }
        result
    }
}

fn bilinear(polygon: Quad, x: f64, y: f64) -> [f32; 2] {
    let anchor = f64::from(polygon[0][0]);
    let unwrapped = polygon.map(|p| {
        [
            anchor + (f64::from(p[0]) - anchor + 180.).rem_euclid(360.) - 180.,
            f64::from(p[1]),
        ]
    });
    let value = |axis| {
        let top = unwrapped[0][axis] + x * (unwrapped[1][axis] - unwrapped[0][axis]);
        let bottom = unwrapped[3][axis] + x * (unwrapped[2][axis] - unwrapped[3][axis]);
        top + y * (bottom - top)
    };
    [
        ((value(0) + 180.).rem_euclid(360.) - 180.) as f32,
        value(1) as f32,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    fn window(a: usize, b: usize, c: usize, d: usize) -> MapSourceWindow {
        MapSourceWindow {
            row_start: a,
            row_end: b,
            column_start: c,
            column_end: d,
        }
    }
    fn contains(quad: Quad, x: f32, y: f32) -> bool {
        x > quad[0][0] && x < quad[1][0] && y > quad[0][1] && y < quad[3][1]
    }

    #[test]
    fn retained_geo_layers_partition_partial_cells_without_alpha_overlap() {
        let cell = window(0, 10, 0, 10);
        let retained = window(2, 8, 3, 7);
        let polygon = [[0., 0.], [10., 0.], [10., 10.], [0., 10.]];
        for current in [
            cell,
            window(5, 10, 5, 10),
            window(3, 7, 4, 6),
            window(8, 10, 8, 10),
        ] {
            let base = GeoLayerClip::for_layer(Some(retained), Some(current), false)
                .fragments(polygon, Some(cell));
            let fine = GeoLayerClip::for_layer(Some(retained), Some(current), true)
                .fragments([[3., 2.], [7., 2.], [7., 8.], [3., 8.]], Some(retained));
            for row in 0..10 {
                for column in 0..10 {
                    let x = column as f32 + 0.5;
                    let y = row as f32 + 0.5;
                    let owners = base
                        .iter()
                        .chain(fine.iter())
                        .filter(|p| contains(p.polygon, x, y))
                        .count();
                    assert_eq!(owners, 1, "row {row}, column {column}, current {current:?}");
                }
            }
        }
    }

    #[test]
    fn retained_geo_layer_clipping_preserves_native_cells_and_dateline_geometry() {
        let clip = GeoLayerClip {
            include: None,
            exclude: Some(window(2, 8, 3, 7)),
        };
        let native = [[1., 1.], [0., 0.], [1., 0.], [0., 1.]];
        let outside = clip.fragments(native, Some(window(0, 1, 0, 1)));
        assert_eq!(outside.iter().next().unwrap().polygon, native);
        assert!(clip.fragments(native, Some(window(3, 4, 4, 5))).is_empty());
        assert!(!clip.allows_marker(Some(window(3, 4, 4, 5))));
        let split = clip.fragments(
            [[179., 10.], [-179., 10.], [-179., 0.], [179., 0.]],
            Some(window(0, 10, 0, 10)),
        );
        assert_eq!(split.iter().count(), 4);
        for fragment in split.iter() {
            let anchor = fragment.polygon[0][0];
            assert!(fragment
                .polygon
                .iter()
                .all(|p| ((p[0] - anchor + 180.).rem_euclid(360.) - 180.).abs() < 3.));
            assert_ne!(
                fragment.edges, 15,
                "the clipped hole must not acquire an outline"
            );
        }
    }
}
