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
    let lower_after = after.to_ascii_lowercase();
    if let Some(index) = lower_after.rfind(" in ") {
        let unit = after[index + 4..].trim();
        return (!unit.is_empty()).then(|| unit.to_owned());
    }
    (!after.is_empty() && !after.chars().any(char::is_whitespace)).then(|| after.to_owned())
}
