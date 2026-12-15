//! Reproducible export provenance shared by every subset writer.
use super::*;
use crate::geolocation::ScanDirectionRule;
use sha2::{Digest, Sha256};
use std::{
    fmt::Write as _,
    fs::File as StdFile,
    io::Read,
    time::{SystemTime, UNIX_EPOCH},
};

const VERSION: &str = env!("CARGO_PKG_VERSION");
const SOURCE_REVISION: &str = env!("H5JIVE_SOURCE_REVISION");

pub(super) fn write(
    out: &mut netcdf::FileMut,
    request: &SubsetRequest,
    requested_variables: &[SubsetVariable],
    limits: MosaicLimits,
    channels: Option<MosaicChannelRange>,
    exported_products: usize,
) -> Result<(), String> {
    let timestamp = utc_now();
    put_text(out, "H5Jive_version", VERSION)?;
    put_text(out, "H5Jive_source_revision", SOURCE_REVISION)?;
    put_text(out, "H5Jive_export_timestamp", &timestamp)?;
    put_text(out, "H5Jive_export_mode", mode_label(request.mode))?;
    put_number(out, "H5Jive_selection_bounds_west", request.bounds.west)?;
    put_number(out, "H5Jive_selection_bounds_east", request.bounds.east)?;
    put_number(out, "H5Jive_selection_bounds_south", request.bounds.south)?;
    put_number(out, "H5Jive_selection_bounds_north", request.bounds.north)?;
    put_text(out, "H5Jive_selection_from_date", &request.from_date)?;
    put_text(out, "H5Jive_selection_through_date", &request.through_date)?;
    put_text(
        out,
        "H5Jive_selection_scan_filter",
        scan_filter_label(request.scan_filter),
    )?;
    put_number(out, "H5Jive_source_count", request.products.len() as f64)?;
    put_number(out, "H5Jive_products_exported", exported_products as f64)?;
    put_text(
        out,
        "H5Jive_geolocation_rules",
        &geolocation_rules_json(&request.geolocation_rules),
    )?;

    put_number(
        out,
        "H5Jive_requested_variable_count",
        requested_variables.len() as f64,
    )?;
    for (index, variable) in requested_variables.iter().enumerate() {
        let prefix = format!("H5Jive_requested_variable_{index:04}");
        put_text(out, &format!("{prefix}_path"), &variable.path)?;
        put_text(
            out,
            &format!("{prefix}_shape"),
            &variable
                .shape
                .iter()
                .map(|value| value.to_string())
                .collect::<Vec<_>>()
                .join(","),
        )?;
        put_text(out, &format!("{prefix}_latitude"), &variable.latitude)?;
        put_text(out, &format!("{prefix}_longitude"), &variable.longitude)?;
        put_text(
            out,
            &format!("{prefix}_latitude_bounds"),
            variable.latitude_bounds.as_deref().unwrap_or(""),
        )?;
        put_text(
            out,
            &format!("{prefix}_longitude_bounds"),
            variable.longitude_bounds.as_deref().unwrap_or(""),
        )?;
        put_text(
            out,
            &format!("{prefix}_regular_grid"),
            bool_label(variable.regular_grid),
        )?;
        put_text(
            out,
            &format!("{prefix}_deduce_bounds"),
            bool_label(variable.deduce_bounds),
        )?;
        put_text(
            out,
            &format!("{prefix}_time"),
            variable.time.as_deref().unwrap_or(""),
        )?;
        put_text(
            out,
            &format!("{prefix}_scan_direction"),
            variable.scan.as_ref().map_or("", |scan| scan.path.as_str()),
        )?;
    }

    put_number(
        out,
        "H5Jive_exported_variable_count",
        request.variables.len() as f64,
    )?;
    for (index, variable) in request.variables.iter().enumerate() {
        put_text(
            out,
            &format!("H5Jive_exported_variable_{index:04}_path"),
            &variable.path,
        )?;
    }

    for (index, path) in request.products.iter().enumerate() {
        let prefix = format!("H5Jive_source_{index:04}");
        let display = display_path(path);
        let metadata = std::fs::metadata(path)
            .map_err(|error| format!("Could not read source metadata for {display}: {error}"))?;
        put_text(out, &format!("{prefix}_path"), &display)?;
        put_text(out, &format!("{prefix}_sha256"), &sha256(path, &display)?)?;
        put_number(out, &format!("{prefix}_size_bytes"), metadata.len() as f64)?;
    }

    match request.mode {
        SubsetMode::Native => {}
        SubsetMode::TimeSeries => {
            put_text(out, "H5Jive_series_group", &request.series_group)?;
            put_text(out, "H5Jive_series_dimension", &request.series_dimension)?;
        }
        SubsetMode::Mosaic => {
            put_text(out, "H5Jive_mosaic_method", request.mosaic_method.label())?;
            put_text(
                out,
                "H5Jive_mosaic_sampling",
                mosaic_sampling_label(request.mosaic_sampling),
            )?;
            put_number(out, "H5Jive_mosaic_resolution", request.resolution)?;
            put_number(out, "H5Jive_mosaic_max_cells", limits.max_cells as f64)?;
            put_number(out, "H5Jive_mosaic_max_values", limits.max_values as f64)?;
            match channels {
                Some(window) => {
                    put_text(out, "H5Jive_mosaic_channel_selection", "explicit")?;
                    put_number(out, "H5Jive_mosaic_channel_start", window.start as f64)?;
                    put_number(out, "H5Jive_mosaic_channel_count", window.count as f64)?;
                }
                None => {
                    put_text(out, "H5Jive_mosaic_channel_selection", "all")?;
                }
            }
        }
    }

    let history = format!(
        "{timestamp}: H5Jive {VERSION} ({SOURCE_REVISION}) exported {} subset from {} source product(s) to {}",
        mode_label(request.mode),
        request.products.len(),
        display_path(&request.output)
    );
    put_text(out, "history", &history)
}

fn put_text(out: &mut netcdf::FileMut, name: &str, value: &str) -> Result<(), String> {
    out.add_attribute(name, value).map_err(err)?;
    Ok(())
}

fn put_number(out: &mut netcdf::FileMut, name: &str, value: f64) -> Result<(), String> {
    out.add_attribute(name, value).map_err(err)?;
    Ok(())
}

fn mode_label(mode: SubsetMode) -> &'static str {
    match mode {
        SubsetMode::Native => "native",
        SubsetMode::TimeSeries => "time_series",
        SubsetMode::Mosaic => "mosaic",
    }
}

fn scan_filter_label(filter: ScanFilter) -> &'static str {
    match filter {
        ScanFilter::Both => "both",
        ScanFilter::Forward => "forward",
        ScanFilter::Backward => "backward",
    }
}

fn mosaic_sampling_label(sampling: MosaicSampling) -> &'static str {
    match sampling {
        MosaicSampling::FootprintOverlap => "footprint_overlap",
        MosaicSampling::Center => "center",
    }
}

fn bool_label(value: bool) -> &'static str {
    if value {
        "true"
    } else {
        "false"
    }
}

fn sha256(path: &Path, display: &str) -> Result<String, String> {
    let mut file =
        StdFile::open(path).map_err(|error| format!("Could not read source {display}: {error}"))?;
    let mut hasher = Sha256::new();
    let mut buffer = [0_u8; 64 * 1024];
    loop {
        let read = file
            .read(&mut buffer)
            .map_err(|error| format!("Could not read source {display}: {error}"))?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    let mut output = String::with_capacity(64);
    for byte in hasher.finalize() {
        write!(&mut output, "{byte:02x}").expect("writing to String cannot fail");
    }
    Ok(output)
}

fn utc_now() -> String {
    let (seconds, millis) = match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(duration) => (duration.as_secs() as i64, duration.subsec_millis()),
        Err(error) => {
            let duration = error.duration();
            let mut seconds = duration.as_secs() as i64;
            let mut millis = duration.subsec_millis();
            if millis > 0 {
                seconds += 1;
                millis = 1000 - millis;
            }
            (-seconds, millis)
        }
    };
    format_utc(seconds, millis)
}

fn format_utc(seconds: i64, millis: u32) -> String {
    let days = seconds.div_euclid(86_400);
    let day_seconds = seconds.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    let hour = day_seconds / 3600;
    let minute = (day_seconds % 3600) / 60;
    let second = day_seconds % 60;
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{millis:03}Z")
}

fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let shifted = days + 719_468;
    let era = if shifted >= 0 {
        shifted
    } else {
        shifted - 146_096
    } / 146_097;
    let day_of_era = shifted - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let mut year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = month_prime + if month_prime < 10 { 3 } else { -9 };
    if month <= 2 {
        year += 1;
    }
    (year, month as u32, day as u32)
}

fn geolocation_rules_json(rules: &[GeolocationRule]) -> String {
    let mut output = String::from("[");
    for (index, rule) in rules.iter().enumerate() {
        if index > 0 {
            output.push(',');
        }
        output.push('{');
        json_field(&mut output, "file_glob", &json_string(&rule.file_glob));
        output.push(',');
        json_field(&mut output, "platform", &json_string(&rule.platform));
        output.push(',');
        json_field(&mut output, "sensor", &json_string(&rule.sensor));
        output.push(',');
        json_field(
            &mut output,
            "product_type",
            &json_string(&rule.product_type),
        );
        output.push(',');
        json_field(
            &mut output,
            "observation_group",
            &json_string(&rule.observation_group),
        );
        output.push(',');
        json_field(
            &mut output,
            "coordinate_group",
            &json_string(&rule.coordinate_group),
        );
        output.push(',');
        json_field(&mut output, "latitude", &json_string(&rule.latitude));
        output.push(',');
        json_field(&mut output, "longitude", &json_string(&rule.longitude));
        output.push(',');
        json_field(
            &mut output,
            "latitude_bounds",
            &json_string(&rule.latitude_bounds),
        );
        output.push(',');
        json_field(
            &mut output,
            "longitude_bounds",
            &json_string(&rule.longitude_bounds),
        );
        output.push(',');
        json_field(
            &mut output,
            "time_coordinate",
            &json_string(&rule.time_coordinate),
        );
        output.push(',');
        json_field(&mut output, "deduce_bounds", bool_label(rule.deduce_bounds));
        output.push(',');
        json_field(&mut output, "default_time", &rule.default_time.to_string());
        output.push(',');
        output.push_str("\"scan_direction\":");
        match &rule.scan_direction {
            Some(scan) => scan_direction_json(&mut output, scan),
            None => output.push_str("null"),
        }
        output.push('}');
    }
    output.push(']');
    output
}

fn scan_direction_json(output: &mut String, scan: &ScanDirectionRule) {
    output.push('{');
    json_field(output, "group", &json_string(&scan.group));
    output.push(',');
    json_field(output, "variable", &json_string(&scan.variable));
    output.push(',');
    json_field(
        output,
        "forward_values",
        &i64_array_json(&scan.forward_values),
    );
    output.push(',');
    json_field(
        output,
        "backward_values",
        &i64_array_json(&scan.backward_values),
    );
    output.push(',');
    json_field(
        output,
        "forward_groups",
        &string_array_json(&scan.forward_groups),
    );
    output.push(',');
    json_field(
        output,
        "backward_groups",
        &string_array_json(&scan.backward_groups),
    );
    output.push(',');
    json_field(
        output,
        "default_filter",
        &json_string(scan_filter_label(scan.default_filter)),
    );
    output.push('}');
}

fn json_field(output: &mut String, name: &str, value: &str) {
    write!(output, "\"{name}\":{value}").expect("writing to String cannot fail");
}

fn json_string(value: &str) -> String {
    let mut output = String::with_capacity(value.len() + 2);
    output.push('"');
    for character in value.chars() {
        match character {
            '"' => output.push_str("\\\""),
            '\\' => output.push_str("\\\\"),
            '\n' => output.push_str("\\n"),
            '\r' => output.push_str("\\r"),
            '\t' => output.push_str("\\t"),
            character if character < '\u{20}' => {
                write!(&mut output, "\\u{:04x}", character as u32)
                    .expect("writing to String cannot fail");
            }
            character => output.push(character),
        }
    }
    output.push('"');
    output
}

fn i64_array_json(values: &[i64]) -> String {
    let mut output = String::from("[");
    for (index, value) in values.iter().enumerate() {
        if index > 0 {
            output.push(',');
        }
        write!(&mut output, "{value}").expect("writing to String cannot fail");
    }
    output.push(']');
    output
}

fn string_array_json(values: &[String]) -> String {
    let mut output = String::from("[");
    for (index, value) in values.iter().enumerate() {
        if index > 0 {
            output.push(',');
        }
        output.push_str(&json_string(value));
    }
    output.push(']');
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utc_timestamp_format_matches_iso_8601() {
        assert_eq!(format_utc(0, 0), "1970-01-01T00:00:00.000Z");
        assert_eq!(format_utc(1_735_689_600, 123), "2025-01-01T00:00:00.123Z");
        assert_eq!(format_utc(1_735_689_599, 999), "2024-12-31T23:59:59.999Z");
    }
}
