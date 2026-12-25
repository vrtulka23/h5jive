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

/// Sweep previews visit source observations at a uniform display cadence;
/// elapsed-time playback retains its original nearest-time selection.
pub(crate) fn satellite_track_sample_index_at_progress(
    track: &SatelliteTrack,
    progress: f32,
) -> Option<usize> {
    match track.sampling {
        h5jive_data::SatelliteSampling::UniformTime => {
            satellite_sample_index_at_progress(&track.samples, progress)
        }
        h5jive_data::SatelliteSampling::ScanSweep { .. } => {
            let last = track.samples.len().checked_sub(1)?;
            let progress = if progress.is_finite() {
                progress.clamp(0., 1.)
            } else {
                0.
            };
            Some(((f64::from(progress) * last as f64).round() as usize).min(last))
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct SatelliteSunDirection {
    /// Globe axes: x east at zero longitude, y north, z at zero longitude.
    pub(crate) vector: [f64; 3],
    pub(crate) above_horizon: bool,
}

/// Ground-to-Sun direction from local zenith and clockwise-from-north azimuth.
/// No ephemeris or missing-angle inference is performed.
pub(crate) fn satellite_sun_direction(
    track: &SatelliteTrack,
    sample: &SatelliteSample,
) -> Option<SatelliteSunDirection> {
    let radians = |value: f32, units: Option<&str>| -> Option<f64> {
        if !value.is_finite() {
            return None;
        }
        match units?.trim().to_ascii_lowercase().as_str() {
            "degree" | "degrees" | "deg" => Some(f64::from(value).to_radians()),
            "radian" | "radians" | "rad" => Some(f64::from(value)),
            _ => None,
        }
    };
    let zenith = radians(
        sample.solar_zenith_angle?,
        track.solar_zenith_units.as_deref(),
    )?;
    let azimuth = radians(
        sample.solar_azimuth_angle?,
        track.solar_azimuth_units.as_deref(),
    )?;
    if !(0.0..=std::f64::consts::PI).contains(&zenith) {
        return None;
    }
    let (sl, cl) = f64::from(sample.pixel_longitude).to_radians().sin_cos();
    let (sp, cp) = f64::from(sample.pixel_latitude).to_radians().sin_cos();
    let up = [cp * sl, sp, cp * cl];
    let north = [-sp * sl, cp, -sp * cl];
    let east = [cl, 0., -sl];
    let (sz, cz) = zenith.sin_cos();
    let (sa, ca) = azimuth.sin_cos();
    Some(SatelliteSunDirection {
        vector: std::array::from_fn(|i| cz * up[i] + sz * (ca * north[i] + sa * east[i])),
        above_horizon: zenith <= std::f64::consts::FRAC_PI_2,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SatelliteDiagramPlane {
    CrossTrack,
    Geographic,
}

#[derive(Clone, Copy)]
pub(crate) struct SatelliteDiagramReference {
    /// Clockwise-from-north azimuth of the diagram's positive horizontal axis.
    pub(crate) azimuth: f64,
    pub(crate) cross_track: bool,
}

/// Orient the slice to the right of forward ground-track motion, independent
/// of the pixel's viewing azimuth. Equal-time pixels cannot define motion.
/// Exact inspection can use the preview track as context for the same frame.
pub(crate) fn satellite_diagram_reference(
    context: &SatelliteTrack,
    sample: &SatelliteSample,
    plane: SatelliteDiagramPlane,
    geographic_azimuth: f64,
) -> SatelliteDiagramReference {
    let fallback = SatelliteDiagramReference {
        azimuth: if geographic_azimuth.is_finite() {
            geographic_azimuth.rem_euclid(std::f64::consts::TAU)
        } else {
            std::f64::consts::FRAC_PI_2
        },
        cross_track: false,
    };
    if plane == SatelliteDiagramPlane::Geographic {
        return fallback;
    }
    let position = |point: &SatelliteSample| -> Option<[f64; 3]> {
        let lat = f64::from(point.subsatellite_latitude);
        let lon = f64::from(point.subsatellite_longitude);
        if !(-90.0..=90.0).contains(&lat) || !lon.is_finite() {
            return None;
        }
        let (sl, cl) = lon.to_radians().sin_cos();
        let (sp, cp) = lat.to_radians().sin_cos();
        Some([cp * sl, sp, cp * cl])
    };
    let Some(current) = position(sample) else {
        return fallback;
    };
    let mut before: Option<(f64, &SatelliteSample)> = None;
    let mut after: Option<(f64, &SatelliteSample)> = None;
    for candidate in &context.samples {
        let delta = candidate.time_seconds - sample.time_seconds;
        if !delta.is_finite() || delta == 0. {
            continue;
        }
        let slot = if delta < 0. { &mut before } else { &mut after };
        if slot.as_ref().is_some_and(|(gap, _)| *gap <= delta.abs()) {
            continue;
        }
        if !(-90.0..=90.0).contains(&candidate.subsatellite_latitude)
            || !candidate.subsatellite_longitude.is_finite()
            || (candidate.subsatellite_latitude == sample.subsatellite_latitude
                && candidate.subsatellite_longitude == sample.subsatellite_longitude)
        {
            continue;
        }
        *slot = Some((delta.abs(), candidate));
    }
    let (start, end) = match (before, after) {
        (Some((_, start)), Some((_, end))) => (position(start), position(end)),
        (Some((_, start)), None) => (position(start), Some(current)),
        (None, Some((_, end))) => (Some(current), position(end)),
        (None, None) => return fallback,
    };
    let (Some(start), Some(end)) = (start, end) else {
        return fallback;
    };
    let (sl, cl) = f64::from(sample.pixel_longitude).to_radians().sin_cos();
    let (sp, cp) = f64::from(sample.pixel_latitude).to_radians().sin_cos();
    let north = [-sp * sl, cp, -sp * cl];
    let east = [cl, 0., -sl];
    let along: [f64; 3] = std::array::from_fn(|i| end[i] - start[i]);
    let dot = |axis: [f64; 3]| (0..3).map(|i| along[i] * axis[i]).sum::<f64>();
    let (northward, eastward) = (dot(north), dot(east));
    if !northward.is_finite()
        || !eastward.is_finite()
        || northward.hypot(eastward) <= 32. * f64::EPSILON
    {
        return fallback;
    }
    SatelliteDiagramReference {
        azimuth: northward.atan2(-eastward).rem_euclid(std::f64::consts::TAU),
        cross_track: true,
    }
}

#[derive(Clone, Copy)]
pub(crate) struct SatelliteDiagramAngles {
    pub(crate) solar_zenith: Option<f64>,
    pub(crate) solar_azimuth: Option<f64>,
    pub(crate) view_zenith: Option<f64>,
    pub(crate) view_azimuth: Option<f64>,
    pub(crate) relative_azimuth: Option<f64>,
    pub(crate) plane: SatelliteDiagramReference,
    pub(crate) view_in_plane: Option<[f64; 2]>,
    pub(crate) sun_in_plane: Option<[f64; 2]>,
    pub(crate) sun_out_of_plane: Option<f64>,
    pub(crate) sun_view_angle: Option<f64>,
}

pub(crate) fn satellite_diagram_angles(
    track: &SatelliteTrack,
    sample: &SatelliteSample,
    plane: SatelliteDiagramReference,
) -> SatelliteDiagramAngles {
    let angle = |value: Option<f32>, units: Option<&str>, zenith: bool| -> Option<f64> {
        let value = f64::from(value?);
        if !value.is_finite() {
            return None;
        }
        let value = match units?.trim().to_ascii_lowercase().as_str() {
            "degree" | "degrees" | "deg" => value.to_radians(),
            "rad" | "radian" | "radians" => value,
            _ => return None,
        };
        (!zenith || (0.0..=std::f64::consts::PI).contains(&value)).then_some(value)
    };
    let solar_zenith = angle(
        sample.solar_zenith_angle,
        track.solar_zenith_units.as_deref(),
        true,
    );
    let solar_azimuth = angle(
        sample.solar_azimuth_angle,
        track.solar_azimuth_units.as_deref(),
        false,
    );
    let view_zenith = angle(
        sample.satellite_zenith_angle,
        track.satellite_zenith_units.as_deref(),
        true,
    );
    let view_azimuth = angle(
        sample.satellite_azimuth_angle,
        track.satellite_azimuth_units.as_deref(),
        false,
    );
    let relative_azimuth = solar_azimuth
        .zip(view_azimuth)
        .map(|(sun, view)| (sun - view).sin().atan2((sun - view).cos()));
    let project = |zenith: Option<f64>, azimuth: Option<f64>| {
        zenith
            .zip(azimuth)
            .map(|(z, a)| [z.sin() * (a - plane.azimuth).cos(), z.cos()])
    };
    let view_in_plane = project(view_zenith, view_azimuth);
    let sun_in_plane = project(solar_zenith, solar_azimuth);
    let sun_out_of_plane = solar_zenith
        .zip(solar_azimuth)
        .map(|(z, a)| z.sin() * (a - plane.azimuth).sin());
    let sun_view_angle =
        solar_zenith
            .zip(view_zenith)
            .zip(relative_azimuth)
            .map(|((sun, view), delta)| {
                (sun.cos() * view.cos() + sun.sin() * view.sin() * delta.cos())
                    .clamp(-1., 1.)
                    .acos()
            });
    SatelliteDiagramAngles {
        solar_zenith,
        solar_azimuth,
        view_zenith,
        view_azimuth,
        relative_azimuth,
        plane,
        view_in_plane,
        sun_in_plane,
        sun_out_of_plane,
        sun_view_angle,
    }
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
            sampling: h5jive_data::SatelliteSampling::UniformTime,
            solar_zenith_units: Some("degree".into()),
            solar_azimuth_units: Some("degree".into()),
            satellite_zenith_units: Some("degree".into()),
            satellite_azimuth_units: Some("degree".into()),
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
    fn geometry_track(samples: Vec<SatelliteSample>) -> SatelliteTrack {
        SatelliteTrack {
            sampling: h5jive_data::SatelliteSampling::ScanSweep {
                steps: 4,
                scanlines: 4,
            },
            samples,
            valid_sample_count: 96,
            sampled: true,
            time_reference: None,
            coverage_start: None,
            coverage_end: None,
            altitude_units: Some("m".into()),
            time_units: Some("s".into()),
            angle_units: Some("degree".into()),
            solar_zenith_units: Some("degree".into()),
            solar_azimuth_units: Some("degree".into()),
            satellite_zenith_units: Some("degree".into()),
            satellite_azimuth_units: Some("degree".into()),
        }
    }

    #[test]
    fn satellite_sweep_playback_visits_equal_time_pixels_without_jumping() {
        let track = geometry_track(vec![
            sample(0, 0, 0.),
            sample(1, 2, 0.),
            sample(2, 4, 0.),
            sample(3, 7, 10.),
        ]);
        for (progress, index) in [(0., 0), (1. / 3., 1), (2. / 3., 2), (1., 3)] {
            assert_eq!(
                satellite_track_sample_index_at_progress(&track, progress),
                Some(index)
            );
        }
        assert_eq!(
            satellite_track_sample_index_at_progress(&track, f32::NAN),
            Some(0)
        );
    }

    #[test]
    fn satellite_cross_track_slice_keeps_sun_stable_and_view_crosses_nadir() {
        let mut points = vec![sample(0, 0, 0.), sample(1, 1, 1.), sample(2, 2, 2.)];
        for (i, point) in points.iter_mut().enumerate() {
            point.subsatellite_latitude = i as f32 - 1.;
        }
        let mut track = geometry_track(points);
        let mut selected = track.samples[1].clone();
        selected.solar_zenith_angle = Some(60.);
        selected.solar_azimuth_angle = Some(135.);
        let mut previous_sun: Option<[f64; 2]> = None;
        for (zenith, azimuth, sign) in [
            (35., 90., 1.),
            (0., 0., 0.),
            (0., 180., 0.),
            (35., 270., -1.),
        ] {
            selected.satellite_zenith_angle = Some(zenith);
            selected.satellite_azimuth_angle = Some(azimuth);
            let plane = satellite_diagram_reference(
                &track,
                &selected,
                SatelliteDiagramPlane::CrossTrack,
                0.,
            );
            assert!(plane.cross_track);
            assert!((plane.azimuth - std::f64::consts::FRAC_PI_2).abs() < 1e-12);
            let angles = satellite_diagram_angles(&track, &selected, plane);
            let view = angles.view_in_plane.unwrap();
            assert!((view[0] - sign * 35_f64.to_radians().sin()).abs() < 1e-12);
            assert!((angles.view_zenith.unwrap().to_degrees() - f64::from(zenith)).abs() < 1e-12);
            let sun = angles.sun_in_plane.unwrap();
            if let Some(previous) = previous_sun {
                assert_eq!(sun, previous);
            }
            previous_sun = Some(sun);
            assert!((sun[0] - 6_f64.sqrt() / 4.).abs() < 1e-12);
            assert!((sun[1] - 0.5).abs() < 1e-12);
        }
        // Scrubbing backwards and direct inspection use the same time-based frame.
        track.samples.reverse();
        let plane =
            satellite_diagram_reference(&track, &selected, SatelliteDiagramPlane::CrossTrack, 0.);
        assert!((plane.azimuth - std::f64::consts::FRAC_PI_2).abs() < 1e-12);
        for selected in &track.samples {
            assert!(
                satellite_diagram_reference(
                    &track,
                    selected,
                    SatelliteDiagramPlane::CrossTrack,
                    0.
                )
                .cross_track
            );
        }
        let fixed =
            satellite_diagram_reference(&track, &selected, SatelliteDiagramPlane::Geographic, 0.3);
        assert!(!fixed.cross_track);
        assert_eq!(fixed.azimuth, 0.3);
        let mut stationary = track.clone();
        for point in &mut stationary.samples {
            point.subsatellite_latitude = 0.;
        }
        let fallback = satellite_diagram_reference(
            &stationary,
            &selected,
            SatelliteDiagramPlane::CrossTrack,
            0.7,
        );
        assert!(!fallback.cross_track);
        assert_eq!(fallback.azimuth, 0.7);
        // Missing viewing azimuth cannot acquire a fabricated left/right direction.
        selected.satellite_azimuth_angle = None;
        assert!(satellite_diagram_angles(&track, &selected, plane)
            .view_in_plane
            .is_none());
    }

    #[test]
    fn satellite_cross_track_reference_handles_dateline_without_longitude_subtraction() {
        let mut start = sample(0, 0, 0.);
        let mut middle = sample(1, 0, 1.);
        let mut end = sample(2, 0, 2.);
        start.subsatellite_longitude = 179.;
        middle.subsatellite_longitude = 180.;
        middle.pixel_longitude = 180.;
        end.subsatellite_longitude = -179.;
        let track = geometry_track(vec![start, middle.clone(), end]);
        let plane =
            satellite_diagram_reference(&track, &middle, SatelliteDiagramPlane::CrossTrack, 0.);
        assert!(plane.cross_track);
        assert!((plane.azimuth - std::f64::consts::PI).abs() < 1e-12);
    }

    #[test]
    fn satellite_sun_vectors_and_planar_projection_preserve_true_three_dimensional_angles() {
        let mut sample = sample(0, 0, 0.);
        sample.pixel_latitude = 0.;
        sample.pixel_longitude = 0.;
        let mut track = geometry_track(vec![]);
        for (zenith, azimuth, expected) in [
            (0., 0., [0., 0., 1.]),
            (90., 0., [0., 1., 0.]),
            (90., 90., [1., 0., 0.]),
            (180., 0., [0., 0., -1.]),
        ] {
            sample.solar_zenith_angle = Some(zenith);
            sample.solar_azimuth_angle = Some(azimuth);
            let direction = satellite_sun_direction(&track, &sample).unwrap();
            for i in 0..3 {
                assert!((direction.vector[i] - expected[i]).abs() < 1e-12);
            }
            assert_eq!(direction.above_horizon, zenith <= 90.);
        }
        sample.solar_zenith_angle = Some(60.);
        sample.solar_azimuth_angle = Some(90.);
        sample.satellite_zenith_angle = Some(30.);
        sample.satellite_azimuth_angle = Some(0.);
        let angles = satellite_diagram_angles(
            &track,
            &sample,
            SatelliteDiagramReference {
                azimuth: 0.,
                cross_track: false,
            },
        );
        let projected = angles.sun_in_plane.unwrap();
        assert!(projected[0].abs() < 1e-12);
        assert!((projected[1] - 0.5).abs() < 1e-12);
        assert!((angles.sun_out_of_plane.unwrap() - 3_f64.sqrt() / 2.).abs() < 1e-12);
        assert!((angles.sun_view_angle.unwrap().cos() - 3_f64.sqrt() / 4.).abs() < 1e-12);
        track.solar_zenith_units = Some("rad".into());
        sample.solar_zenith_angle = Some(std::f32::consts::FRAC_PI_3);
        assert!(
            (satellite_diagram_angles(
                &track,
                &sample,
                SatelliteDiagramReference {
                    azimuth: 0.,
                    cross_track: false
                }
            )
            .solar_zenith
            .unwrap()
                - std::f64::consts::FRAC_PI_3)
                .abs()
                < 1e-7
        );
        track.solar_zenith_units = None;
        assert!(satellite_sun_direction(&track, &sample).is_none());
        sample.solar_azimuth_angle = None;
        assert!(satellite_diagram_angles(
            &track,
            &sample,
            SatelliteDiagramReference {
                azimuth: 0.,
                cross_track: false
            }
        )
        .sun_in_plane
        .is_none());
    }
}
