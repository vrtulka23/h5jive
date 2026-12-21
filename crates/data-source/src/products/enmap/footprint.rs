//! Approximate product-corner previews; these do not establish detector registration.
use super::metadata::xml_tag;

#[derive(Clone, Copy)]
pub(super) struct BoundingPolygon {
    upper_left: [f64; 2],
    upper_right: [f64; 2],
    lower_left: [f64; 2],
    lower_right: [f64; 2],
}

pub(super) fn parse_bounding_polygon(text: &str) -> Option<BoundingPolygon> {
    let start = text.find("<boundingPolygon>")?;
    let end = text[start..].find("</boundingPolygon>")? + start;
    let block = &text[start..end];
    let mut upper_left = None;
    let mut upper_right = None;
    let mut lower_left = None;
    let mut lower_right = None;
    let mut rest = block;
    while let Some(point_start) = rest.find("<point>") {
        let point_end = rest[point_start..].find("</point>")? + point_start + 8;
        let point = &rest[point_start..point_end];
        let frame = xml_tag(point, "frame")?;
        let latitude = xml_tag(point, "latitude")?.parse::<f64>().ok()?;
        let longitude = xml_tag(point, "longitude")?.parse::<f64>().ok()?;
        match frame {
            "upper_left" if upper_left.is_none() => upper_left = Some([latitude, longitude]),
            "upper_right" if upper_right.is_none() => upper_right = Some([latitude, longitude]),
            "lower_left" if lower_left.is_none() => lower_left = Some([latitude, longitude]),
            "lower_right" if lower_right.is_none() => lower_right = Some([latitude, longitude]),
            _ => {}
        }
        rest = &rest[point_end..];
    }
    Some(BoundingPolygon {
        upper_left: upper_left?,
        upper_right: upper_right?,
        lower_left: lower_left?,
        lower_right: lower_right?,
    })
}

impl BoundingPolygon {
    pub(super) fn pixel_center(
        self,
        lines: usize,
        samples: usize,
        line: usize,
        sample: usize,
    ) -> (f64, f64) {
        let x = (sample as f64 + 0.5) / samples as f64;
        let y = (line as f64 + 0.5) / lines as f64;
        interpolate_polygon(self, x, y)
    }

    pub(super) fn pixel_corner(
        self,
        lines: usize,
        samples: usize,
        line: usize,
        sample: usize,
        corner: usize,
    ) -> (f64, f64) {
        let x = (sample as f64 + usize::from(corner == 1 || corner == 2) as f64) / samples as f64;
        let y = (line as f64 + usize::from(corner == 2 || corner == 3) as f64) / lines as f64;
        interpolate_polygon(self, x, y)
    }
}

fn interpolate_polygon(polygon: BoundingPolygon, x: f64, y: f64) -> (f64, f64) {
    let latitude_top = lerp(polygon.upper_left[0], polygon.upper_right[0], x);
    let latitude_bottom = lerp(polygon.lower_left[0], polygon.lower_right[0], x);
    let latitude = lerp(latitude_top, latitude_bottom, y);
    let longitude_top = lerp_longitude(polygon.upper_left[1], polygon.upper_right[1], x);
    let longitude_bottom = lerp_longitude(polygon.lower_left[1], polygon.lower_right[1], x);
    let longitude = lerp_longitude(longitude_top, longitude_bottom, y);
    (latitude, longitude)
}

fn lerp(start: f64, end: f64, amount: f64) -> f64 {
    start + (end - start) * amount
}

fn lerp_longitude(start: f64, end: f64, amount: f64) -> f64 {
    let delta = (end - start + 180.0).rem_euclid(360.0) - 180.0;
    (start + delta * amount + 180.0).rem_euclid(360.0) - 180.0
}
