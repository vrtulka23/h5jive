//! Satellite swath playback selection, timestamps, and visual geometry helpers.
use h5jive_data::{SatelliteSample, SatelliteTrack};

/// Choose the nearest stored sample at a normalized playback progress.
///
/// Samples are ordered by their real elapsed time. Playback never invents
/// intermediate geometry: it selects one of the stored samples.
pub(crate) fn satellite_sample_index_at_progress(
    samples: &[SatelliteSample],
    progress: f32,
) -> Option<usize> {
    let last = samples.len().checked_sub(1)?;
    let progress = if progress.is_finite() {
        progress.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let first_time = samples.first()?.time_seconds;
    let last_time = samples.last()?.time_seconds;
    if last == 0 || (last_time - first_time).abs() <= f64::EPSILON {
        return Some(((progress * last as f32).round() as usize).min(last));
    }
    let target = first_time + (last_time - first_time) * f64::from(progress);
    let inserted = samples.partition_point(|sample| sample.time_seconds < target);
    if inserted == 0 {
        return Some(0);
    }
    if inserted >= samples.len() {
        return Some(last);
    }
    let before = inserted - 1;
    let after = inserted;
    let before_gap = (target - samples[before].time_seconds).abs();
    let after_gap = (samples[after].time_seconds - target).abs();
    Some(if before_gap <= after_gap {
        before
    } else {
        after
    })
}

fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let year = year - i64::from(month <= 2);
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let year_of_era = year - era * 400;
    let month = i64::from(month);
    let day_of_year = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + i64::from(day) - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let days = days + 719_468;
    let era = if days >= 0 { days } else { days - 146_096 } / 146_097;
    let day_of_era = days - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = month_prime + if month_prime < 10 { 3 } else { -9 };
    (year + i64::from(month <= 2), month as u32, day as u32)
}

fn parse_utc_offset(offset: &str) -> Option<f64> {
    let offset = offset.trim();
    if offset.is_empty() || matches!(offset, "Z" | "z") {
        return Some(0.0);
    }
    let (sign, digits) = match offset.as_bytes().first().copied()? {
        b'+' => (1.0, &offset[1..]),
        b'-' => (-1.0, &offset[1..]),
        _ => return None,
    };
    let (hours, minutes) = if let Some((hours, minutes)) = digits.split_once(':') {
        (hours.parse::<f64>().ok()?, minutes.parse::<f64>().ok()?)
    } else if digits.len() == 4 {
        (
            digits[..2].parse::<f64>().ok()?,
            digits[2..].parse::<f64>().ok()?,
        )
    } else {
        (digits.parse::<f64>().ok()?, 0.0)
    };
    Some(sign * (hours * 3600.0 + minutes * 60.0))
}

fn parse_iso_utc_seconds(text: &str) -> Option<f64> {
    let text = text.trim();
    let (date, rest) = text
        .split_once('T')
        .or_else(|| text.split_once(' '))
        .unwrap_or((text, ""));
    let mut date_parts = date.split('-');
    let year = date_parts.next()?.parse::<i64>().ok()?;
    let month = date_parts.next()?.parse::<u32>().ok()?;
    let day = date_parts.next()?.parse::<u32>().ok()?;
    if date_parts.next().is_some() || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let (time_text, offset_text) =
        if let Some(time) = rest.strip_suffix('Z').or_else(|| rest.strip_suffix('z')) {
            (time, "Z")
        } else if rest.len() >= 6 {
            let split = rest
                .rfind(['+', '-'])
                .filter(|&index| index > 0)
                .unwrap_or(rest.len());
            (&rest[..split], &rest[split..])
        } else {
            (rest, "")
        };
    let offset = parse_utc_offset(offset_text)?;
    let mut time_parts = time_text.split(':');
    let hour = time_parts.next().unwrap_or("0").parse::<u32>().ok()?;
    let minute = time_parts.next().unwrap_or("0").parse::<u32>().ok()?;
    let second = time_parts.next().unwrap_or("0").parse::<f64>().ok()?;
    if time_parts.next().is_some() || hour > 23 || minute > 59 || !(0.0..60.0).contains(&second) {
        return None;
    }
    let days = days_from_civil(year, month, day);
    Some(
        days as f64 * 86_400.0 + f64::from(hour) * 3600.0 + f64::from(minute) * 60.0 + second
            - offset,
    )
}

fn format_utc_seconds(seconds: f64) -> String {
    let tenths = (seconds * 10.0).round() as i64;
    let day_tenths = tenths.div_euclid(86_400 * 10);
    let within_day = tenths.rem_euclid(86_400 * 10);
    let (year, month, day) = civil_from_days(day_tenths);
    let whole_seconds = within_day / 10;
    let fractional = within_day % 10;
    let hour = whole_seconds / 3600;
    let minute = (whole_seconds % 3600) / 60;
    let second = whole_seconds % 60;
    if fractional == 0 {
        format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02} UTC")
    } else {
        format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}.{fractional} UTC")
    }
}

/// Human-readable timestamp for a stored sample using real reference and elapsed time.
pub(crate) fn satellite_time_label(track: &SatelliteTrack, sample: &SatelliteSample) -> String {
    match track
        .time_reference
        .as_deref()
        .and_then(parse_iso_utc_seconds)
    {
        Some(reference) => format_utc_seconds(reference + sample.time_seconds),
        None => {
            let units = match track.time_units.as_deref() {
                Some(units) => {
                    let units = units.trim();
                    (!units.is_empty() && units != "1").then_some(units)
                }
                None => Some("s"),
            };
            let value = format!("+{:.1}", sample.source_time);
            match units {
                Some(units) => format!("{value} {units}"),
                None => value,
            }
        }
    }
}

/// Format a configured ISO coverage timestamp when it is valid UTC metadata.
pub(crate) fn satellite_coverage_label(value: &str) -> String {
    parse_iso_utc_seconds(value)
        .map(format_utc_seconds)
        .unwrap_or_else(|| value.trim().to_owned())
}

/// Illustrative orbital radius. Real altitude is reported separately and is
/// deliberately not used to place the satellite icon.
pub(crate) fn satellite_visual_orbit_radius(globe_radius: f32, radius_factor: f32) -> f32 {
    globe_radius * radius_factor.max(1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(scanline: usize, pixel: usize, time_seconds: f64) -> SatelliteSample {
        SatelliteSample {
            scanline,
            pixel,
            time_seconds,
            source_time: time_seconds,
            pixel_latitude: 0.0,
            pixel_longitude: 0.0,
            subsatellite_latitude: 0.0,
            subsatellite_longitude: 0.0,
            altitude: 800_000.0,
            scanner_angle: None,
            solar_zenith_angle: None,
            solar_azimuth_angle: None,
            satellite_zenith_angle: None,
            satellite_azimuth_angle: None,
        }
    }

    #[test]
    fn satellite_progress_selects_nearest_stored_sample_by_time() {
        let samples = vec![
            sample(0, 0, 100.0),
            sample(1, 0, 101.0),
            sample(2, 0, 110.0),
        ];
        assert_eq!(satellite_sample_index_at_progress(&samples, 0.0), Some(0));
        assert_eq!(satellite_sample_index_at_progress(&samples, 0.15), Some(1));
        assert_eq!(satellite_sample_index_at_progress(&samples, 0.6), Some(2));
        assert_eq!(satellite_sample_index_at_progress(&samples, 1.0), Some(2));
        assert_eq!(satellite_sample_index_at_progress(&[], 0.5), None);
    }

    #[test]
    fn satellite_timestamp_formats_reference_plus_delta_time() {
        let reference = parse_iso_utc_seconds("2013-01-06T00:00:00.000Z").unwrap();
        assert_eq!(
            format_utc_seconds(reference + 36809.7),
            "2013-01-06 10:13:29.7 UTC"
        );
        let near_midnight = parse_iso_utc_seconds("2013-01-06T23:59:59.900Z").unwrap();
        assert_eq!(
            format_utc_seconds(near_midnight + 0.2),
            "2013-01-07 00:00:00.1 UTC"
        );
        assert_eq!(
            satellite_coverage_label("2013-01-06T10:13:29.000Z"),
            "2013-01-06 10:13:29 UTC"
        );
        assert_eq!(satellite_coverage_label("not a time"), "not a time");
    }

    #[test]
    fn satellite_timestamp_falls_back_to_elapsed_source_time() {
        let track = SatelliteTrack {
            samples: Vec::new(),
            valid_sample_count: 0,
            sampled: false,
            time_reference: None,
            coverage_start: None,
            coverage_end: None,
            altitude_units: None,
            time_units: Some("s".into()),
            angle_units: None,
        };
        assert_eq!(
            satellite_time_label(&track, &sample(0, 0, 36809.7)),
            "+36809.7 s"
        );
    }

    #[test]
    fn satellite_visual_orbit_radius_uses_presentable_factor() {
        assert!((satellite_visual_orbit_radius(100.0, 1.14) - 114.0).abs() < 1e-4);
        assert_eq!(satellite_visual_orbit_radius(100.0, 0.5), 100.0);
    }
}
