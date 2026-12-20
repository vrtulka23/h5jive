//! Projected coordinate reference system parsing and Transverse Mercator conversion.
//!
//! The supported projection family is Transverse Mercator (including UTM), which
//! covers CF `grid_mapping` WKT/PROJ definitions built from a single standard
//! parallel-free projected coordinate system. Datum shifts and a general PROJ
//! database are intentionally outside this module.

pub const WGS84_SEMI_MAJOR_AXIS: f64 = 6_378_137.0;
pub const WGS84_INVERSE_FLATTENING: f64 = 298.257_223_563;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ellipsoid {
    pub semi_major_axis: f64,
    pub inverse_flattening: f64,
}

impl Ellipsoid {
    pub const WGS84: Self = Self {
        semi_major_axis: WGS84_SEMI_MAJOR_AXIS,
        inverse_flattening: WGS84_INVERSE_FLATTENING,
    };

    pub(crate) fn is_wgs84(self) -> bool {
        (self.semi_major_axis - WGS84_SEMI_MAJOR_AXIS).abs() <= 1e-6
            && (self.inverse_flattening - WGS84_INVERSE_FLATTENING).abs() <= 1e-9
    }

    fn flattening(self) -> Option<f64> {
        if !self.semi_major_axis.is_finite() || self.semi_major_axis <= 0.0 {
            return None;
        }
        if !self.inverse_flattening.is_finite() || self.inverse_flattening < 0.0 {
            return None;
        }
        Some(if self.inverse_flattening == 0.0 {
            0.0
        } else {
            1.0 / self.inverse_flattening
        })
    }

    fn eccentricity_squared(self) -> Option<f64> {
        let flattening = self.flattening()?;
        let eccentricity_squared = flattening * (2.0 - flattening);
        (0.0..1.0)
            .contains(&eccentricity_squared)
            .then_some(eccentricity_squared)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TransverseMercator {
    pub latitude_of_origin: f64,
    pub central_meridian: f64,
    pub scale_factor: f64,
    pub false_easting: f64,
    pub false_northing: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ProjectionMethod {
    TransverseMercator(TransverseMercator),
}

#[derive(Debug, Clone, PartialEq)]
pub struct ProjectedCrs {
    pub name: String,
    pub epsg: Option<u32>,
    pub ellipsoid: Ellipsoid,
    pub method: ProjectionMethod,
}

impl ProjectedCrs {
    pub fn transverse_mercator(
        name: impl Into<String>,
        epsg: Option<u32>,
        ellipsoid: Ellipsoid,
        parameters: TransverseMercator,
    ) -> Self {
        Self {
            name: name.into(),
            epsg,
            ellipsoid,
            method: ProjectionMethod::TransverseMercator(parameters),
        }
    }

    pub fn wgs84_utm(zone: u8, north: bool) -> Option<Self> {
        if !(1..=60).contains(&zone) {
            return None;
        }
        let epsg = u32::from(zone) + if north { 32_600 } else { 32_700 };
        Some(Self::transverse_mercator(
            format!("WGS 84 / UTM zone {zone}{}", if north { "N" } else { "S" }),
            Some(epsg),
            Ellipsoid::WGS84,
            TransverseMercator {
                latitude_of_origin: 0.0,
                central_meridian: -183.0 + 6.0 * f64::from(zone),
                scale_factor: 0.9996,
                false_easting: 500_000.0,
                false_northing: if north { 0.0 } else { 10_000_000.0 },
            },
        ))
    }

    /// Convert projected easting/northing coordinates into (longitude, latitude) degrees.
    pub fn inverse(&self, easting: f64, northing: f64) -> Option<(f64, f64)> {
        if !easting.is_finite() || !northing.is_finite() {
            return None;
        }
        match &self.method {
            ProjectionMethod::TransverseMercator(parameters) => {
                parameters.inverse(&self.ellipsoid, easting, northing)
            }
        }
    }

    /// Convert (longitude, latitude) degrees into projected easting/northing coordinates.
    pub fn forward(&self, longitude: f64, latitude: f64) -> Option<(f64, f64)> {
        if !longitude.is_finite() || !latitude.is_finite() || !(-90.0..=90.0).contains(&latitude) {
            return None;
        }
        match &self.method {
            ProjectionMethod::TransverseMercator(parameters) => {
                parameters.forward(&self.ellipsoid, longitude, latitude)
            }
        }
    }

    pub fn from_wkt(wkt: &str) -> Option<Self> {
        let root = WktParser::new(wkt).parse_node()?;
        let root_name = normalize_identifier(&root.name);
        if !matches!(root_name.as_str(), "projcs" | "projcrs" | "projected_crs") {
            return None;
        }
        let name = root
            .args
            .first()
            .and_then(WktValue::text)
            .unwrap_or("Projected CRS")
            .to_owned();
        let epsg = root_epsg(&root);
        let (method_name, method_code) = projection_method(&root)?;
        let transverse = method_code == Some(9807)
            || normalize_identifier(&method_name) == "transverse_mercator";
        if !transverse {
            return None;
        }
        let mut parameters = Vec::new();
        collect_parameters(&root, &mut parameters);
        let parameter = |aliases: &[&str]| -> Option<f64> {
            parameters.iter().find_map(|(name, value)| {
                aliases
                    .contains(&normalize_identifier(name).as_str())
                    .then_some(*value)
            })
        };
        let ellipsoid = ellipsoid_from_wkt(&root)?;
        if !supported_wgs84_wkt(&root) {
            return None;
        }
        let utm_defaults = epsg
            .and_then(epsg_utm)
            .map(|(zone, north)| (zone, north, utm_parameters(zone, north)));
        let defaults = utm_defaults.as_ref().map(|(_, _, parameters)| *parameters);
        let central_meridian = parameter(&[
            "central_meridian",
            "longitude_of_central_meridian",
            "longitude_of_natural_origin",
            "longitude_of_origin",
            "longitude_of_false_origin",
            "longitude_of_center",
            "lon_0",
        ])
        .or_else(|| defaults.map(|parameters| parameters.central_meridian))?;
        let latitude_of_origin = parameter(&[
            "latitude_of_origin",
            "latitude_of_natural_origin",
            "latitude_of_projection_origin",
            "latitude_of_false_origin",
            "latitude_of_center",
            "lat_0",
        ])
        .or_else(|| defaults.map(|parameters| parameters.latitude_of_origin))
        .unwrap_or(0.0);
        let scale_factor = parameter(&[
            "scale_factor",
            "scale_factor_at_natural_origin",
            "scale_factor_at_central_meridian",
            "scale_factor_on_initial_line",
            "scale_factor_at_projection_origin",
            "k_0",
            "k0",
        ])
        .or_else(|| defaults.map(|parameters| parameters.scale_factor))
        .unwrap_or(1.0);
        let false_easting = parameter(&["false_easting", "easting_at_false_origin"])
            .or_else(|| defaults.map(|parameters| parameters.false_easting))
            .unwrap_or(0.0);
        let false_northing = parameter(&["false_northing", "northing_at_false_origin"])
            .or_else(|| defaults.map(|parameters| parameters.false_northing))
            .unwrap_or(0.0);
        if ![
            central_meridian,
            latitude_of_origin,
            scale_factor,
            false_easting,
            false_northing,
        ]
        .into_iter()
        .all(f64::is_finite)
            || scale_factor <= 0.0
            || latitude_of_origin.abs() > 90.0
        {
            return None;
        }
        Some(Self::transverse_mercator(
            name,
            epsg,
            ellipsoid,
            TransverseMercator {
                latitude_of_origin,
                central_meridian,
                scale_factor,
                false_easting,
                false_northing,
            },
        ))
    }
}

pub(crate) fn is_wgs84_name(value: &str) -> bool {
    matches!(
        normalize_identifier(value).as_str(),
        "wgs84" | "wgs_84" | "wgs_1984" | "world_geodetic_system_1984"
    )
}

pub(crate) fn is_wgs84_datum(value: &str) -> bool {
    is_wgs84_name(value)
        || matches!(
            normalize_identifier(value).as_str(),
            "d_wgs_1984" | "world_geodetic_system_1984_ensemble"
        )
}

pub(crate) fn is_wgs84_geographic_wkt(wkt: &str) -> bool {
    let Some(root) = WktParser::new(wkt).parse_node() else {
        return false;
    };
    matches!(
        normalize_identifier(&root.name).as_str(),
        "geogcs" | "geogcrs"
    ) && supported_wgs84_wkt(&root)
}

fn supported_wgs84_wkt(root: &WktNode) -> bool {
    ellipsoid_from_wkt(root).is_some_and(Ellipsoid::is_wgs84)
        && find_node(root, &["datum", "ensemble"])
            .and_then(|datum| datum.args.first()?.text())
            .is_some_and(is_wgs84_datum)
        && supported_wkt_units(root)
        && !find_node(root, &["primem"])
            .is_some_and(|node| node.args.get(1).and_then(WktValue::number) != Some(0.0))
        && !find_node(root, &["towgs84"])
            .is_some_and(|node| node.args.iter().any(|value| value.number() != Some(0.0)))
}

// This bounded parser accepts metre/degree WKT only. In particular, never
// interpret feet or radians as metres or degrees. Source coordinate units are
// handled independently by ProjectedGeolocation.
fn supported_wkt_units(node: &WktNode) -> bool {
    let name = normalize_identifier(&node.name);
    let expected = match name.as_str() {
        "lengthunit" | "scaleunit" => Some(1.0),
        "angleunit" => Some(std::f64::consts::PI / 180.0),
        _ => None,
    };
    if let Some(expected) = expected {
        if !node
            .args
            .get(1)
            .and_then(WktValue::number)
            .is_some_and(|value| value.is_finite() && (value - expected).abs() < 1e-14)
        {
            return false;
        }
    }
    for arg in &node.args {
        if let WktValue::Node(child) = arg {
            if normalize_identifier(&child.name) == "unit" {
                let expected = if name == "geogcs" {
                    std::f64::consts::PI / 180.0
                } else {
                    1.0
                };
                if !child
                    .args
                    .get(1)
                    .and_then(WktValue::number)
                    .is_some_and(|value| value.is_finite() && (value - expected).abs() < 1e-14)
                {
                    return false;
                }
            }
            if !supported_wkt_units(child) {
                return false;
            }
        }
    }
    true
}

pub(crate) fn normalize_identifier(value: &str) -> String {
    let mut normalized = String::new();
    let mut separator = false;
    for character in value.chars() {
        if character.is_ascii_alphanumeric() {
            if separator && !normalized.is_empty() {
                normalized.push('_');
            }
            normalized.push(character.to_ascii_lowercase());
            separator = false;
        } else {
            separator = true;
        }
    }
    normalized
}

pub(crate) fn epsg_utm(epsg: u32) -> Option<(u8, bool)> {
    match epsg {
        32_601..=32_660 => Some(((epsg - 32_600) as u8, true)),
        32_701..=32_760 => Some(((epsg - 32_700) as u8, false)),
        _ => None,
    }
}

pub(crate) fn utm_parameters(zone: u8, north: bool) -> TransverseMercator {
    TransverseMercator {
        latitude_of_origin: 0.0,
        central_meridian: -183.0 + 6.0 * f64::from(zone),
        scale_factor: 0.9996,
        false_easting: 500_000.0,
        false_northing: if north { 0.0 } else { 10_000_000.0 },
    }
}

// A worker usually transforms millions of coordinates through one CRS. Cache
// only its latest compiled projection per thread, never a global mutable CRS.
// This also keeps source parameters (and PartialEq) authoritative.
struct ProjectionEngine {
    key: [u64; 7],
    projected: proj4rs::Proj,
    geographic: proj4rs::Proj,
}

thread_local! {
    static PROJECTION_ENGINE: std::cell::RefCell<Option<ProjectionEngine>> = const { std::cell::RefCell::new(None) };
}

impl TransverseMercator {
    fn transform(
        self,
        ellipsoid: &Ellipsoid,
        mut point: (f64, f64, f64),
        inverse: bool,
    ) -> Option<(f64, f64)> {
        ellipsoid.eccentricity_squared()?;
        let values = [
            ellipsoid.semi_major_axis,
            ellipsoid.inverse_flattening,
            self.latitude_of_origin,
            self.central_meridian,
            self.scale_factor,
            self.false_easting,
            self.false_northing,
        ];
        if !values.iter().all(|value| value.is_finite())
            || self.scale_factor <= 0.0
            || self.latitude_of_origin.abs() > 90.0
        {
            return None;
        }
        let key = values.map(f64::to_bits);
        PROJECTION_ENGINE.with(|cache| {
            let mut cache = cache.borrow_mut();
            if cache.as_ref().is_none_or(|engine| engine.key != key) {
                let earth = if ellipsoid.inverse_flattening == 0.0 {
                    format!("+R={}", ellipsoid.semi_major_axis)
                } else {
                    format!("+a={} +rf={}", ellipsoid.semi_major_axis, ellipsoid.inverse_flattening)
                };
                // Explicitly choose Poder/Engsager (sixth-order Krueger), not
                // the legacy Evenden/Snyder approximation. No datum conversion.
                let definition = format!("+proj=tmerc +algo=poder_engsager {earth} +lat_0={} +lon_0={} +k_0={} +x_0={} +y_0={} +units=m",
                    self.latitude_of_origin, self.central_meridian, self.scale_factor,
                    self.false_easting, self.false_northing);
                *cache = Some(ProjectionEngine {
                    key,
                    projected: proj4rs::Proj::from_proj_string(&definition).ok()?,
                    geographic: proj4rs::Proj::from_proj_string(&format!("+proj=longlat {earth}")).ok()?,
                });
            }
            let engine = cache.as_ref()?;
            let (source, destination) = if inverse {
                (&engine.projected, &engine.geographic)
            } else {
                (&engine.geographic, &engine.projected)
            };
            proj4rs::transform::transform(source, destination, &mut point).ok()?;
            if inverse {
                point.0 = normalize_longitude(point.0.to_degrees());
                point.1 = point.1.to_degrees();
            }
            (point.0.is_finite() && point.1.is_finite()
                && (!inverse || (-90.0..=90.0).contains(&point.1))).then_some((point.0, point.1))
        })
    }

    fn inverse(self, ellipsoid: &Ellipsoid, easting: f64, northing: f64) -> Option<(f64, f64)> {
        self.transform(ellipsoid, (easting, northing, 0.0), true)
    }

    fn forward(self, ellipsoid: &Ellipsoid, longitude: f64, latitude: f64) -> Option<(f64, f64)> {
        self.transform(
            ellipsoid,
            (longitude.to_radians(), latitude.to_radians(), 0.0),
            false,
        )
    }
}

pub(crate) fn normalize_longitude(longitude: f64) -> f64 {
    ((longitude + 180.0).rem_euclid(360.0) - 180.0).clamp(-180.0, 180.0)
}

#[derive(Debug, Clone, PartialEq)]
enum WktValue {
    Text(String),
    Number(f64),
    Node(WktNode),
}

impl WktValue {
    fn text(&self) -> Option<&str> {
        match self {
            Self::Text(value) => Some(value),
            _ => None,
        }
    }

    fn number(&self) -> Option<f64> {
        match self {
            Self::Number(value) => Some(*value),
            Self::Text(value) => value.parse().ok(),
            Self::Node(_) => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
struct WktNode {
    name: String,
    args: Vec<WktValue>,
}

struct WktParser<'a> {
    input: &'a [u8],
    position: usize,
}

impl<'a> WktParser<'a> {
    fn new(input: &'a str) -> Self {
        Self {
            input: input.as_bytes(),
            position: 0,
        }
    }

    fn parse_node(&mut self) -> Option<WktNode> {
        self.skip_whitespace();
        let name = self.read_bare()?;
        self.skip_whitespace();
        let mut args = Vec::new();
        if matches!(self.peek(), Some(b'[') | Some(b'(')) {
            let close = if self.peek() == Some(b'[') {
                b']'
            } else {
                b')'
            };
            self.position += 1;
            loop {
                self.skip_whitespace();
                if self.peek() == Some(close) {
                    self.position += 1;
                    break;
                }
                if self.peek() == Some(b'"') {
                    args.push(WktValue::Text(self.read_quoted()?));
                } else {
                    let start = self.position;
                    let token = self.read_bare()?;
                    let token = token.trim();
                    if token.is_empty() {
                        return None;
                    }
                    if let Ok(number) = token.parse::<f64>() {
                        args.push(WktValue::Number(number));
                    } else {
                        let save = self.position;
                        self.skip_whitespace();
                        if matches!(self.peek(), Some(b'[') | Some(b'(')) {
                            self.position = start;
                            args.push(WktValue::Node(self.parse_node()?));
                        } else {
                            args.push(WktValue::Text(token.to_owned()));
                            self.position = save;
                        }
                    }
                }
                self.skip_whitespace();
                match self.peek() {
                    Some(b',') => self.position += 1,
                    Some(byte) if byte == close => {
                        self.position += 1;
                        break;
                    }
                    _ => return None,
                }
            }
        }
        Some(WktNode { name, args })
    }

    fn peek(&self) -> Option<u8> {
        self.input.get(self.position).copied()
    }

    fn skip_whitespace(&mut self) {
        while self.peek().is_some_and(|byte| byte.is_ascii_whitespace()) {
            self.position += 1;
        }
    }

    fn read_bare(&mut self) -> Option<String> {
        let start = self.position;
        while self.peek().is_some_and(|byte| {
            !byte.is_ascii_whitespace() && !matches!(byte, b'[' | b']' | b'(' | b')' | b',')
        }) {
            self.position += 1;
        }
        (self.position > start)
            .then(|| String::from_utf8_lossy(&self.input[start..self.position]).into_owned())
    }

    fn read_quoted(&mut self) -> Option<String> {
        if self.peek() != Some(b'"') {
            return None;
        }
        self.position += 1;
        let mut value = String::new();
        loop {
            match self.peek()? {
                b'"' => {
                    self.position += 1;
                    if self.peek() == Some(b'"') {
                        self.position += 1;
                        value.push('"');
                    } else {
                        return Some(value);
                    }
                }
                byte => {
                    self.position += 1;
                    value.push(char::from(byte));
                }
            }
        }
    }
}

fn root_epsg(node: &WktNode) -> Option<u32> {
    node.args.iter().find_map(|arg| {
        let WktValue::Node(child) = arg else {
            return None;
        };
        if !matches!(
            normalize_identifier(&child.name).as_str(),
            "authority" | "id"
        ) {
            return None;
        }
        let authority = child.args.first()?.text()?;
        if !authority.eq_ignore_ascii_case("EPSG") {
            return None;
        }
        let code = child.args.get(1)?.number()?;
        (code.is_finite() && code >= 0.0 && code.fract() == 0.0).then_some(code as u32)
    })
}

fn projection_method(node: &WktNode) -> Option<(String, Option<u32>)> {
    if let Some(projection) = direct_child(node, "projection") {
        return projection
            .args
            .first()
            .and_then(WktValue::text)
            .map(|name| (name.to_owned(), None));
    }
    let conversion = direct_child(node, "conversion")?;
    let method = direct_child(conversion, "method")?;
    let name = method.args.first().and_then(WktValue::text)?.to_owned();
    let code = direct_child(method, "id").and_then(|id| {
        let authority = id.args.first()?.text()?;
        if !authority.eq_ignore_ascii_case("EPSG") {
            return None;
        }
        let code = id.args.get(1)?.number()?;
        (code.is_finite() && code >= 0.0).then_some(code as u32)
    });
    Some((name, code))
}

fn direct_child<'a>(node: &'a WktNode, name: &str) -> Option<&'a WktNode> {
    let wanted = normalize_identifier(name);
    node.args.iter().find_map(|arg| match arg {
        WktValue::Node(child) if normalize_identifier(&child.name) == wanted => Some(child),
        _ => None,
    })
}

fn collect_parameters<'a>(node: &'a WktNode, out: &mut Vec<(&'a str, f64)>) {
    for arg in &node.args {
        let WktValue::Node(child) = arg else {
            continue;
        };
        if normalize_identifier(&child.name) == "parameter" {
            if let (Some(name), Some(value)) = (
                child.args.first().and_then(WktValue::text),
                child.args.get(1).and_then(WktValue::number),
            ) {
                out.push((name, value));
            }
        } else {
            collect_parameters(child, out);
        }
    }
}

fn ellipsoid_from_wkt(node: &WktNode) -> Option<Ellipsoid> {
    let ellipsoid = find_node(node, &["spheroid", "ellipsoid"])?;
    let semi_major_axis = ellipsoid.args.get(1)?.number()?;
    let inverse_flattening = ellipsoid.args.get(2)?.number()?;
    let ellipsoid = Ellipsoid {
        semi_major_axis,
        inverse_flattening,
    };
    ellipsoid.eccentricity_squared()?;
    Some(ellipsoid)
}

fn find_node<'a>(node: &'a WktNode, names: &[&str]) -> Option<&'a WktNode> {
    for arg in &node.args {
        let WktValue::Node(child) = arg else {
            continue;
        };
        if names
            .iter()
            .any(|name| normalize_identifier(&child.name) == normalize_identifier(name))
        {
            return Some(child);
        }
        if let Some(found) = find_node(child, names) {
            return Some(found);
        }
    }
    None
}

#[cfg(test)]
const AVUELO_CRS_WKT: &str = "PROJCS[\"WGS 84 / UTM zone 16N\",GEOGCS[\"WGS 84\",DATUM[\"WGS_1984\",SPHEROID[\"WGS 84\",6378137,298.257223563,AUTHORITY[\"EPSG\",\"7030\"]],AUTHORITY[\"EPSG\",\"6326\"]],PRIMEM[\"Greenwich\",0,AUTHORITY[\"EPSG\",\"8901\"]],UNIT[\"degree\",0.0174532925199433,AUTHORITY[\"EPSG\",\"9122\"]],AUTHORITY[\"EPSG\",\"4326\"]],PROJECTION[\"Transverse_Mercator\"],PARAMETER[\"latitude_of_origin\",0],PARAMETER[\"central_meridian\",-87],PARAMETER[\"scale_factor\",0.9996],PARAMETER[\"false_easting\",500000],PARAMETER[\"false_northing\",0],UNIT[\"metre\",1,AUTHORITY[\"EPSG\",\"9001\"]],AXIS[\"Easting\",EAST],AXIS[\"Northing\",NORTH],AUTHORITY[\"EPSG\",\"32616\"]]";

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_close(actual: f64, expected: f64, tolerance: f64) {
        assert!(
            (actual - expected).abs() <= tolerance,
            "expected {expected}, got {actual}"
        );
    }

    #[test]
    fn parses_avuelo_wkt_and_matches_expected_geographic_corners() {
        let crs = ProjectedCrs::from_wkt(AVUELO_CRS_WKT).unwrap();
        assert_eq!(crs.epsg, Some(32_616));
        assert_eq!(crs.name, "WGS 84 / UTM zone 16N");
        let ProjectionMethod::TransverseMercator(parameters) = &crs.method;
        assert_eq!(parameters.central_meridian, -87.0);
        assert_eq!(parameters.scale_factor, 0.9996);
        assert_eq!(parameters.false_easting, 500_000.0);

        let (longitude, latitude) = crs
            .inverse(876_664.710_270_299, 997_312.603_863_199)
            .unwrap();
        assert_close(longitude, -83.574_990_955_694_8, 1.0e-10);
        assert_close(latitude, 9.006_299_716_764_705, 1.0e-10);

        let (longitude, latitude) = crs.inverse(882_761.71, 997_312.6).unwrap();
        assert_close(longitude, -83.519_620_727_790_37, 1.0e-10);
        assert_close(latitude, 9.005_779_772_004_265, 1.0e-10);

        let (longitude, latitude) = crs.inverse(876_664.71, 991_845.6).unwrap();
        assert_close(longitude, -83.575_454_813_415_04, 1.0e-10);
        assert_close(latitude, 8.956_939_002_263_011, 1.0e-10);
    }

    #[test]
    fn transverse_mercator_forward_inverse_round_trip() {
        let crs = ProjectedCrs::from_wkt(AVUELO_CRS_WKT).unwrap();
        for (longitude, latitude) in [
            (-87.0, 0.0),
            (-83.574_990_955_694_8, 9.006_299_716_764_705),
            (-85.0, 45.0),
            (-89.25, 70.0),
        ] {
            let (easting, northing) = crs.forward(longitude, latitude).unwrap();
            let (round_longitude, round_latitude) = crs.inverse(easting, northing).unwrap();
            assert_close(round_longitude, longitude, 1.0e-8);
            assert_close(round_latitude, latitude, 1.0e-8);
        }
    }

    #[test]
    fn parses_wkt2_transverse_mercator_conversion() {
        let wkt = "PROJCRS[\"WGS 84 / UTM zone 16N\",BASEGEOGCRS[\"WGS 84\",DATUM[\"World Geodetic System 1984\",ELLIPSOID[\"WGS 84\",6378137,298.257223563,LENGTHUNIT[\"metre\",1]]],ID[\"EPSG\",4326]],CONVERSION[\"UTM zone 16N\",METHOD[\"Transverse Mercator\",ID[\"EPSG\",9807]],PARAMETER[\"Latitude of natural origin\",0,ANGLEUNIT[\"degree\",0.0174532925199433]],PARAMETER[\"Longitude of natural origin\",-87,ANGLEUNIT[\"degree\",0.0174532925199433]],PARAMETER[\"Scale factor at natural origin\",0.9996,SCALEUNIT[\"unity\",1]],PARAMETER[\"False easting\",500000,LENGTHUNIT[\"metre\",1]],PARAMETER[\"False northing\",0,LENGTHUNIT[\"metre\",1]]],CS[Cartesian,2],ID[\"EPSG\",32616]]";
        let crs = ProjectedCrs::from_wkt(wkt).unwrap();
        assert_eq!(crs.epsg, Some(32_616));
        let (longitude, latitude) = crs
            .inverse(876_664.710_270_299, 997_312.603_863_199)
            .unwrap();
        assert_close(longitude, -83.574_990_955_694_8, 1.0e-10);
        assert_close(latitude, 9.006_299_716_764_705, 1.0e-10);
    }

    #[test]
    fn transverse_mercator_matches_independent_proj_9_8_1_references() {
        let reference =
            include_str!("../../../conformance/standards/cf-1.13/reference/tmerc-proj-9.8.1.csv");
        for line in reference
            .lines()
            .filter(|line| !line.starts_with('#') && !line.is_empty())
        {
            let v = line
                .split(',')
                .map(|value| value.parse::<f64>().unwrap())
                .collect::<Vec<_>>();
            let crs = ProjectedCrs::transverse_mercator(
                "reference",
                None,
                Ellipsoid::WGS84,
                TransverseMercator {
                    central_meridian: v[0],
                    latitude_of_origin: v[1],
                    scale_factor: v[2],
                    false_easting: v[3],
                    false_northing: v[4],
                },
            );
            let (x, y) = crs.forward(v[5], v[6]).unwrap();
            assert_close(x, v[7], 1e-6);
            assert_close(y, v[8], 1e-6);
            // Invert independently supplied projected values, not our output.
            let (longitude, latitude) = crs.inverse(v[7], v[8]).unwrap();
            assert_close(longitude, v[5], 2e-11);
            assert_close(latitude, v[6], 2e-11);
        }
    }

    #[test]
    fn transverse_mercator_rejects_out_of_domain_and_invalid_parameters() {
        let mut crs = ProjectedCrs::wgs84_utm(31, true).unwrap();
        assert!(crs.inverse(1e9, 0.0).is_none());
        assert!(crs.forward(93.0, 0.0).is_none());
        let ProjectionMethod::TransverseMercator(ref mut parameters) = crs.method;
        parameters.scale_factor = -1.0;
        assert!(crs.inverse(500000.0, 0.0).is_none());
    }

    #[test]
    fn rejects_non_wgs84_datums_and_non_metre_degree_wkt() {
        for wkt in [
            AVUELO_CRS_WKT.replace("WGS_1984", "North_American_Datum_1927"),
            AVUELO_CRS_WKT.replace("6378137,298.257223563", "6378206.4,294.9786982138982"),
            AVUELO_CRS_WKT.replace("PRIMEM[\"Greenwich\",0", "PRIMEM[\"Paris\",2.33722917"),
            AVUELO_CRS_WKT.replace("UNIT[\"metre\",1,", "UNIT[\"foot\",0.3048,"),
            AVUELO_CRS_WKT.replace("UNIT[\"degree\",0.0174532925199433,", "UNIT[\"radian\",1,"),
            AVUELO_CRS_WKT.replace("6378137,298.257223563", "0,0"),
        ] {
            assert!(ProjectedCrs::from_wkt(&wkt).is_none(), "{wkt}");
        }
    }

    #[test]
    fn rejects_unsupported_projected_methods() {
        let wkt = "PROJCS[\"WGS 84 / Pseudo-Mercator\",GEOGCS[\"WGS 84\",DATUM[\"WGS_1984\",SPHEROID[\"WGS 84\",6378137,298.257223563]],PRIMEM[\"Greenwich\",0],UNIT[\"degree\",0.0174532925199433]],PROJECTION[\"Mercator_1SP\"],PARAMETER[\"central_meridian\",0],PARAMETER[\"scale_factor\",1],PARAMETER[\"false_easting\",0],PARAMETER[\"false_northing\",0],UNIT[\"metre\",1],AUTHORITY[\"EPSG\",\"3857\"]]";
        assert!(ProjectedCrs::from_wkt(wkt).is_none());
    }
}
