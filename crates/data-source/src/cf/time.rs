//! Exact named-calendar time decoding. Unknown calendars are errors, never
//! silently interpreted as Gregorian. Epoch seconds retain their calendar.
use netcdf_reader::cf::time::{decode_time_exact, parse_time_units, CfTimeRef, CfTimeUnit};
pub use netcdf_reader::cf::time::{CfCalendar, CfDate, CfDateTime, CfTimeOfDay};

pub fn calendar_name(name: &str) -> Result<&'static str, String> {
    match name.trim().to_ascii_lowercase().as_str() {
        "" | "standard" | "gregorian" => Ok("standard"),
        "proleptic_gregorian" => Ok("proleptic_gregorian"),
        "noleap" | "365_day" => Ok("365_day"),
        "all_leap" | "366_day" => Ok("366_day"),
        "360_day" => Ok("360_day"),
        "julian" => Ok("julian"),
        other => Err(format!(
            "CF calendar {other} is not implemented; refusing a Gregorian fallback"
        )),
    }
}

#[derive(Debug, Clone)]
pub struct CfTimeAxis {
    reference: CfTimeRef,
    calendar: &'static str,
    value_scale: f64,
}

impl CfTimeAxis {
    pub fn parse(units: &str, calendar: &str) -> Result<Self, String> {
        let calendar = calendar_name(calendar)?;
        let units = units.trim();
        let separator = units
            .to_ascii_lowercase()
            .find(" since ")
            .ok_or("CF time units require '<unit> since <reference datetime>'")?;
        let unit = units[..separator].trim();
        let (epoch, timezone_seconds) = epoch_timezone(&units[separator + 7..])?;
        // SI prefixes are case-sensitive: "Ms" must never become "ms".
        let milliseconds = matches!(unit, "ms" | "millisecond" | "milliseconds");
        let normalized_units = format!(
            "{} since {epoch}",
            if milliseconds { "seconds" } else { unit }
        );
        let mut reference = parse_time_units(&normalized_units, CfCalendar::parse(calendar))
            .map_err(|error| error.to_string())?;
        if timezone_seconds != 0 {
            // Shift the epoch once, in its own calendar. Adding the timezone
            // correction to every numeric sample could lose small fractions
            // through cancellation and would mishandle calendar-month units.
            let zone_reference = CfTimeRef {
                unit: CfTimeUnit::Seconds,
                ..reference
            };
            reference.epoch = decode_time_exact(-f64::from(timezone_seconds), &zone_reference)
                .map_err(|error| error.to_string())?;
        }
        Ok(Self {
            reference,
            calendar,
            value_scale: if milliseconds { 0.001 } else { 1.0 },
        })
    }

    pub fn calendar(&self) -> &'static str {
        self.calendar
    }

    pub fn decode(&self, value: f64) -> Result<CfDateTime, String> {
        decode_time_exact(value * self.value_scale, &self.reference)
            .map_err(|error| error.to_string())
    }

    /// Seconds since 1970-01-01 in this calendar, not necessarily UTC/Unix time.
    pub fn epoch_seconds(&self, value: f64) -> Result<f64, String> {
        let date = self.decode(value)?;
        let anchor = day_number(self.reference.calendar, 1970, 1, 1);
        let days = day_number(date.calendar, date.year, date.month, date.day) - anchor;
        Ok(days as f64 * 86400.0
            + f64::from(date.hour) * 3600.0
            + f64::from(date.minute) * 60.0
            + f64::from(date.second)
            + f64::from(date.nanosecond) / 1e9)
    }

    /// Date-only filter limits are interpreted in the source calendar, so
    /// February 30 is legal for 360_day but is rejected for standard dates.
    pub fn date_limit(&self, text: &str) -> Result<f64, String> {
        let text = text.trim();
        let formatted = if text.len() == 8 && text.bytes().all(|c| c.is_ascii_digit()) {
            format!("{}-{}-{}", &text[..4], &text[4..6], &text[6..8])
        } else {
            text.to_owned()
        };
        let limit = Self::parse(&format!("seconds since {formatted}"), self.calendar)?;
        limit.epoch_seconds(0.0)
    }
}

/// CF 1.13 reference offsets: Z, signed one/two-digit hours, or hours:minutes.
/// A timezone is allowed only with an explicit reference time. No timezone
/// database, daylight-saving rule, calendar conversion or leap second is inferred.
fn epoch_timezone(epoch: &str) -> Result<(&str, i32), String> {
    let epoch = epoch.trim();
    let time_start = epoch.find([' ', 'T']);
    let zone_start = if epoch.ends_with('Z') {
        Some(epoch.len() - 1)
    } else {
        time_start.and_then(|start| epoch[start..].rfind(['+', '-']).map(|i| start + i))
    };
    let Some(zone_start) = zone_start else {
        return Ok((epoch, 0));
    };
    let datetime = epoch[..zone_start].trim_end();
    if !datetime.contains(':') {
        return Err("CF reference timezone requires an explicit reference time".into());
    }
    let zone = &epoch[zone_start..];
    if zone == "Z" {
        return Ok((datetime, 0));
    }
    let invalid = || format!("Invalid CF reference timezone {zone:?}; expected signed H or H:MM");
    let digits = &zone[1..];
    let (hour, minute) = if let Some((hour, minute)) = digits.split_once(':') {
        if minute.len() != 2 || !minute.bytes().all(|c| c.is_ascii_digit()) {
            return Err(invalid());
        }
        (hour, minute.parse::<i32>().map_err(|_| invalid())?)
    } else {
        (digits, 0)
    };
    if hour.is_empty() || hour.len() > 2 || !hour.bytes().all(|c| c.is_ascii_digit()) {
        return Err(invalid());
    }
    let hour = hour.parse::<i32>().map_err(|_| invalid())?;
    if hour > 23 || minute > 59 || (zone.starts_with('-') && hour == 0 && minute == 0) {
        return Err(invalid());
    }
    Ok((
        datetime,
        (hour * 3600 + minute * 60) * if zone.starts_with('-') { -1 } else { 1 },
    ))
}

fn day_number(calendar: CfCalendar, year: i32, month: u8, day: u8) -> i64 {
    let y = i64::from(year);
    let m = i64::from(month);
    let d = i64::from(day);
    if calendar == CfCalendar::Day360 {
        return 360 * y + 30 * (m - 1) + d - 1;
    }
    if matches!(calendar, CfCalendar::NoLeap | CfCalendar::AllLeap) {
        let leap = calendar == CfCalendar::AllLeap;
        let offsets = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334];
        return y * if leap { 366 } else { 365 }
            + offsets[usize::from(month - 1)]
            + i64::from(leap && month > 2)
            + d
            - 1;
    }
    let a = (14 - m).div_euclid(12);
    let yy = y + 4800 - a;
    let mm = m + 12 * a - 3;
    let base = d + (153 * mm + 2).div_euclid(5) + 365 * yy + yy.div_euclid(4);
    let julian = calendar == CfCalendar::Julian
        || calendar == CfCalendar::Standard && (year, month, day) < (1582, 10, 15);
    if julian {
        base - 32083
    } else {
        base - yy.div_euclid(100) + yy.div_euclid(400) - 32045
    }
}
