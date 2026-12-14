//! Exact named-calendar time decoding. Unknown calendars are errors, never
//! silently interpreted as Gregorian. Epoch seconds retain their calendar.
use netcdf_reader::cf::time::{decode_time_exact, parse_time_units, CfTimeRef};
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
}

impl CfTimeAxis {
    pub fn parse(units: &str, calendar: &str) -> Result<Self, String> {
        let calendar = calendar_name(calendar)?;
        let reference = parse_time_units(units, CfCalendar::parse(calendar))
            .map_err(|error| error.to_string())?;
        Ok(Self {
            reference,
            calendar,
        })
    }

    pub fn calendar(&self) -> &'static str {
        self.calendar
    }

    pub fn decode(&self, value: f64) -> Result<CfDateTime, String> {
        decode_time_exact(value, &self.reference).map_err(|error| error.to_string())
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
