//! EnMAP XML spectral and product-unit metadata.
pub(super) fn parse_band_ids(text: &str) -> Vec<(f64, f64)> {
    let mut result = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find("<bandID") {
        let Some(end) = rest[start..].find("</bandID>") else {
            break;
        };
        let block = &rest[start..start + end + 9];
        let center =
            xml_tag(block, "wavelengthCenterOfBand").and_then(|value| value.parse::<f64>().ok());
        let width = xml_tag(block, "FWHMOfBand").and_then(|value| value.parse::<f64>().ok());
        if let (Some(center), Some(width)) = (center, width) {
            result.push((center, width));
        }
        rest = &rest[start + end + 9..];
    }
    result
}

pub(super) fn xml_tag<'a>(block: &'a str, tag: &str) -> Option<&'a str> {
    let open = format!("<{tag}");
    let close = format!("</{tag}>");
    let start = block.find(&open)?;
    let start = block[start..].find('>')? + start + 1;
    let end = block[start..].find(&close)? + start;
    Some(&block[start..end])
}

pub(super) fn parse_product_formats(text: &str) -> Vec<(String, String)> {
    let Some(image_start) = text.find("<image>") else {
        return Vec::new();
    };
    let image_end = text[image_start..]
        .find("</image>")
        .map_or(text.len(), |offset| image_start + offset);
    let block = &text[image_start..image_end];
    let mut formats = Vec::new();
    let mut rest = block;
    while let Some(name_start) = rest.find("<name>") {
        let after_open = &rest[name_start + "<name>".len()..];
        let Some(name_end) = after_open.find("</name>") else {
            break;
        };
        let raw_name = after_open[..name_end].trim();
        let after_name = &after_open[name_end + "</name>".len()..];
        let scope_end = after_name.find("<name>").unwrap_or(after_name.len());
        if let Some(format) = xml_tag(&after_name[..scope_end], "format") {
            let stem = raw_name.rsplit_once('.').map_or(raw_name, |(stem, _)| stem);
            formats.push((stem.to_ascii_lowercase(), format.trim().to_owned()));
        }
        rest = after_name;
    }
    formats
}

pub(super) fn parse_data_unit(format: &str) -> Option<String> {
    let lower = format.to_ascii_lowercase();
    let unit_index = lower.find("unit:")?;
    let after = format[unit_index + "unit:".len()..].trim();
    // Product specification 1.9, Table 4-1: absolute reflectance is a ratio.
    // Preserve explicitly supplied units such as percent via the branch below.
    if after.eq_ignore_ascii_case("absolute value of surface reflectance") {
        return Some("1".into());
    }
    let lower_after = after.to_ascii_lowercase();
    if let Some(index) = lower_after.rfind(" in ") {
        let unit = after[index + 4..].trim();
        return (!unit.is_empty()).then(|| unit.to_owned());
    }
    (!after.is_empty() && !after.chars().any(char::is_whitespace)).then(|| after.to_owned())
}

pub(super) fn parse_processing_level(text: &str) -> Option<String> {
    let level = xml_tag(text, "processingLevel")
        .or_else(|| xml_tag(text, "level"))?
        .trim();
    matches!(level, "L1B" | "L1C" | "L2A").then(|| level.to_owned())
}

pub(super) fn quantity_label(format: Option<&str>, level: Option<&str>) -> Option<String> {
    let format = format.unwrap_or_default().to_ascii_lowercase();
    let radiance = format.contains("at-sensor-radiance") || format.contains("toa radiance");
    let reflectance =
        format.contains("surface reflectance") || format.contains("surface-reflectance");
    // A conflicting quantity declaration must not acquire a misleading level label.
    match (level, radiance, reflectance) {
        (Some("L1B"), true, false) => Some("TOA radiance (L1B)".into()),
        (Some("L1C"), true, false) => Some("Geometrically corrected TOA radiance (L1C)".into()),
        (Some("L2A"), false, true) => Some("Surface reflectance (L2A)".into()),
        (_, true, false) => Some("TOA radiance".into()),
        (_, false, true) => Some("Surface reflectance".into()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enmap_quantity_metadata_preserves_declared_units_and_unknown_quantities() {
        assert_eq!(
            parse_data_unit("binary, unit: absolute value of surface reflectance").as_deref(),
            Some("1")
        );
        assert_eq!(
            parse_data_unit("binary, unit: surface reflectance in %").as_deref(),
            Some("%")
        );
        assert_eq!(
            parse_data_unit("binary, unit: at-sensor-radiance in W/m^2/sr/nm").as_deref(),
            Some("W/m^2/sr/nm")
        );
        assert_eq!(
            parse_data_unit("binary, unit: unknown physical quantity"),
            None
        );
        assert_eq!(quantity_label(Some("binary"), Some("L2A")), None);
        assert_eq!(quantity_label(None, Some("L1C")), None);
        assert_eq!(
            quantity_label(
                Some("binary, unit: absolute value of surface reflectance"),
                Some("L1C")
            )
            .as_deref(),
            Some("Surface reflectance")
        );
        assert_eq!(
            quantity_label(
                Some("binary, unit: at-sensor-radiance in W/m^2/sr/nm"),
                None
            )
            .as_deref(),
            Some("TOA radiance")
        );
        assert_eq!(
            parse_processing_level("<metadata><processingLevel>L3</processingLevel></metadata>"),
            None
        );
        assert_eq!(
            parse_processing_level("<metadata><level>L1B</level></metadata>").as_deref(),
            Some("L1B")
        );
    }
}
