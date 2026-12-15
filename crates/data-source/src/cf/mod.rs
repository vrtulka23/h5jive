//! CF interpretation belongs to the data-source boundary, independently of GUI
//! state. The target is CF 1.13; support and validation coverage are documented
//! in conformance/ and docs/src/conformance.md, independently of a Conventions label.
pub(crate) mod dimensions;
pub mod time;

/// CF boundary shape: intervals for a 1D coordinate, polygons for a surface.
pub fn bounds_shape_valid(coordinate: &[usize], bounds: &[usize]) -> bool {
    bounds.len() == coordinate.len() + 1
        && bounds[..coordinate.len()] == *coordinate
        && bounds.last().is_some_and(|&n| match coordinate.len() {
            0 => n > 0,
            1 => n == 2,
            _ => n > 2,
        })
}

/// The released CF specification targeted by this implementation.
pub const TARGET_VERSION: &str = "CF-1.13";

/// Values and missingness are independent: a valid physical value may equal a
/// packed fill marker. A true entry in `missing` refers to the stored sample.
#[derive(Debug, Clone)]
pub struct CfRegion {
    pub values: Vec<f64>,
    pub shape: Vec<usize>,
    pub missing: Vec<bool>,
}

/// Resolve an absolute, relative, or bare CF variable reference. Bare names
/// search the referring group and its ancestors. Lateral coordinate discovery
/// is separate because it also requires dimension identity, not just a name.
pub fn resolve_reference(
    source: &str,
    reference: &str,
    mut exists: impl FnMut(&str) -> bool,
) -> Result<String, String> {
    let reference = reference.trim();
    if reference.is_empty() || reference.split_whitespace().count() != 1 {
        return Err("CF variable reference must contain one path".into());
    }
    let parent = source.rsplit_once('/').map_or("", |(parent, _)| parent);
    if reference.starts_with('/') || reference.contains('/') {
        let mut parts = if reference.starts_with('/') {
            Vec::new()
        } else {
            parent
                .split('/')
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
        };
        for part in reference.split('/') {
            match part {
                "" | "." => {}
                ".." => {
                    if parts.pop().is_none() {
                        return Err("CF reference escapes the root group".into());
                    }
                }
                _ => parts.push(part),
            }
        }
        let path = format!("/{}", parts.join("/"));
        if exists(&path) {
            return Ok(path);
        }
    } else {
        let mut group = parent;
        loop {
            let path = format!("{group}/{reference}");
            if exists(&path) {
                return Ok(path);
            }
            if group.is_empty() {
                break;
            }
            group = group.rsplit_once('/').map_or("", |(parent, _)| parent);
        }
    }
    Err(format!(
        "CF reference {reference} from {source} does not resolve"
    ))
}

/// CF horizontal geographic units, including every spelling in sections 4.1
/// and 4.2. Projected and rotated axes use other units and are not lat/lon.
pub fn geographic_units(units: &str) -> Option<crate::CoordinateRole> {
    match units.trim().to_ascii_lowercase().as_str() {
        "degrees_north" | "degree_north" | "degree_n" | "degrees_n" | "degreen" | "degreesn" => {
            Some(crate::CoordinateRole::Latitude)
        }
        "degrees_east" | "degree_east" | "degree_e" | "degrees_e" | "degreee" | "degreese" => {
            Some(crate::CoordinateRole::Longitude)
        }
        _ => None,
    }
}
