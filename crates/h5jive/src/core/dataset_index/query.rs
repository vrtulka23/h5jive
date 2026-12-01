//! Compiled metadata searches: numeric prefixes/ranges and date/time wildcards.
use super::{identifier_matches, numeric_identifier_cmp, Product, ProductColumn};
use std::cmp::Ordering;

pub(crate) struct ProductFilter {
    column: ProductColumn,
    expression: Expression,
}

enum Expression {
    Any,
    Prefix(String),
    Temporal(TemporalRange),
    Range {
        start: Option<String>,
        stop: Option<String>,
    },
}

impl ProductFilter {
    pub(crate) fn parse(column: ProductColumn, input: &str) -> Result<Self, &'static str> {
        let input = input.trim();
        let expression = if input.is_empty() {
            Expression::Any
        } else if temporal_width(column).is_some() {
            Expression::Temporal(TemporalRange::parse(column, input)?)
        } else if let Some((start, stop)) = split_range(column, input) {
            let normalize_bound = |text: &str| {
                if text.trim().is_empty() {
                    Ok(None)
                } else {
                    normalize(column, text).map(Some)
                }
            };
            let start = normalize_bound(start)?;
            let stop = normalize_bound(stop)?;
            if start.is_none() && stop.is_none() {
                return Err("Enter at least one range endpoint.");
            }
            if start
                .as_ref()
                .zip(stop.as_ref())
                .is_some_and(|(start, stop)| numeric_identifier_cmp(start, stop).is_gt())
            {
                return Err("The range start must not be after its stop.");
            }
            Expression::Range { start, stop }
        } else {
            Expression::Prefix(normalize(column, input)?)
        };
        Ok(Self { column, expression })
    }

    pub(crate) fn matches(&self, product: &Product) -> bool {
        if matches!(self.expression, Expression::Any) {
            return true;
        }
        match self.column {
            ProductColumn::Orbit => self.matches_value(&product.orbit),
            ProductColumn::Index => self.matches_value(&product.index),
            ProductColumn::Date => {
                let date: String = [&product.year, &product.month, &product.day]
                    .into_iter()
                    .take_while(|part| !part.is_empty())
                    .map(String::as_str)
                    .collect();
                self.matches_value(&date)
            }
            ProductColumn::Time => self.matches_value(&product.time),
            _ => unreachable!("only metadata columns have metadata filters"),
        }
    }

    fn matches_value(&self, value: &str) -> bool {
        match &self.expression {
            Expression::Any => true,
            Expression::Prefix(query) => identifier_matches(value, query),
            Expression::Temporal(range) => {
                let Ok(value) = normalize(self.column, value) else {
                    return false;
                };
                range.matches(&value)
            }
            Expression::Range { start, stop } => {
                if value.is_empty() {
                    return false;
                }
                let Ok(value) = normalize(self.column, value) else {
                    return false;
                };
                start
                    .as_ref()
                    .is_none_or(|start| numeric_identifier_cmp(&value, start) != Ordering::Less)
                    && stop.as_ref().is_none_or(|stop| {
                        numeric_identifier_cmp(&value, stop) != Ordering::Greater
                    })
            }
        }
    }
}

fn temporal_width(column: ProductColumn) -> Option<usize> {
    match column {
        ProductColumn::Date => Some(8),
        ProductColumn::Time => Some(6),
        _ => None,
    }
}

struct TemporalRange {
    lower: [u8; 8],
    upper: [u8; 8],
    width: usize,
}

impl TemporalRange {
    fn parse(column: ProductColumn, input: &str) -> Result<Self, &'static str> {
        let width = temporal_width(column).unwrap();
        let pattern = |text: &str| -> Result<[u8; 8], &'static str> {
            let mut result = [b'*'; 8];
            let text = text.trim();
            if text.is_empty() {
                return Ok(result);
            }
            if !text.contains('*') {
                // Retain existing compact/partial inputs for compatibility.
                let value = normalize(column, text)?;
                result[..value.len()].copy_from_slice(value.as_bytes());
                return Ok(result);
            }
            let (length, separator, positions, error): (_, _, &[usize], _) = match column {
                ProductColumn::Date => (
                    10,
                    b'/',
                    &[4, 7],
                    "Use YYYY/MM/DD with * for any digit, or start - stop.",
                ),
                ProductColumn::Time => (
                    8,
                    b':',
                    &[2, 5],
                    "Use HH:MM:SS with * for any digit, or start - stop.",
                ),
                _ => unreachable!(),
            };
            let bytes = text.as_bytes();
            if bytes.len() != length {
                return Err(error);
            }
            let mut digit = 0;
            for (position, &byte) in bytes.iter().enumerate() {
                if positions.contains(&position) {
                    if byte != separator {
                        return Err(error);
                    }
                } else {
                    if byte != b'*' && !byte.is_ascii_digit() {
                        return Err(error);
                    }
                    result[digit] = byte;
                    digit += 1;
                }
            }
            let components: &[(usize, u8, u8)] = if column == ProductColumn::Date {
                &[(4, 1, 12), (6, 1, 31)]
            } else {
                &[(0, 0, 23), (2, 0, 59), (4, 0, 59)]
            };
            for &(offset, minimum, maximum) in components {
                if !(minimum..=maximum).any(|value| {
                    let digits = [b'0' + value / 10, b'0' + value % 10];
                    result[offset..offset + 2]
                        .iter()
                        .zip(digits)
                        .all(|(&mask, digit)| mask == b'*' || mask == digit)
                }) {
                    return Err(error);
                }
            }
            Ok(result)
        };
        let (start, stop) = split_range(column, input).unwrap_or((input, input));
        if start.trim().is_empty() && stop.trim().is_empty() {
            return Err("Enter at least one range endpoint.");
        }
        let mut lower = pattern(start)?;
        let mut upper = pattern(stop)?;
        for i in 0..width {
            // Wildcards shared by both endpoints are recurring coordinates:
            // ****/07/**-****/08/** compares months, independently of year/day.
            if lower[i] == b'*' && upper[i] == b'*' {
                continue;
            }
            if lower[i] == b'*' {
                lower[i] = b'0';
            }
            if upper[i] == b'*' {
                upper[i] = b'9';
            }
        }
        if lower[..width] > upper[..width] {
            return Err("The range start must not be after its stop.");
        }
        Ok(Self {
            lower,
            upper,
            width,
        })
    }

    fn matches(&self, value: &str) -> bool {
        let compare = |bound: &[u8; 8], padding| {
            bound[..self.width]
                .iter()
                .enumerate()
                .filter(|(_, byte)| **byte != b'*')
                .map(|(i, &byte)| (value.as_bytes().get(i).copied().unwrap_or(padding), byte))
                .find_map(|(digit, bound)| (digit != bound).then(|| digit.cmp(&bound)))
                .unwrap_or(Ordering::Equal)
        };
        // A trailing component absent from a product is unknown, not zero.
        compare(&self.lower, b'9') != Ordering::Less
            && compare(&self.upper, b'0') != Ordering::Greater
    }
}

fn split_range(column: ProductColumn, input: &str) -> Option<(&str, &str)> {
    if let Some(range) = input.split_once("..") {
        return Some(range);
    }
    if column != ProductColumn::Date || input.contains('*') {
        return input.split_once('-');
    }
    for (position, character) in input.char_indices() {
        if character != '-' {
            continue;
        }
        let (start, rest) = input.split_at(position);
        let stop = &rest[1..];
        let spaced = start.ends_with(char::is_whitespace) || stop.starts_with(char::is_whitespace);
        let complete_period =
            |text: &str| normalize_date(text).is_ok_and(|value| matches!(value.len(), 4 | 6 | 8));
        // A hyphen inside YYYY-MM[-DD] is a date separator. A range
        // boundary needs whitespace or two recognizable date periods.
        if spaced || complete_period(start) && complete_period(stop) {
            return Some((start, stop));
        }
    }
    None
}

fn normalize(column: ProductColumn, input: &str) -> Result<String, &'static str> {
    match column {
        ProductColumn::Date => normalize_date(input),
        ProductColumn::Time => normalize_time(input),
        ProductColumn::Orbit | ProductColumn::Index => {
            let input = input.trim();
            if digits(input) {
                Ok(input.into())
            } else {
                Err("Use a number, a numeric prefix, or a start-stop range.")
            }
        }
        _ => unreachable!("only metadata columns have metadata filters"),
    }
}

fn digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
}

fn normalize_date(input: &str) -> Result<String, &'static str> {
    const ERROR: &str = "Use YYYY/MM/DD with * for any digit, or start - stop.";
    let input = input.trim();
    let compact = if input.contains(['-', '/']) {
        let parts: Vec<_> = input.split(['-', '/']).map(str::trim).collect();
        if !(2..=3).contains(&parts.len()) || parts[0].len() != 4 || !digits(parts[0]) {
            return Err(ERROR);
        }
        let mut result = parts[0].to_owned();
        for part in &parts[1..] {
            if !digits(part) || part.len() > 2 {
                return Err(ERROR);
            }
            result.push_str(&format!("{part:0>2}"));
        }
        result
    } else {
        input.chars().filter(|c| *c != ' ').collect()
    };
    if !digits(&compact) || compact.len() > 8 {
        return Err(ERROR);
    }
    if compact.len() >= 6 && !(1..=12).contains(&compact[4..6].parse::<u8>().unwrap()) {
        return Err(ERROR);
    }
    // Calendar-independent: CF climate products can use non-Gregorian days.
    if compact.len() == 8 && !(1..=31).contains(&compact[6..8].parse::<u8>().unwrap()) {
        return Err(ERROR);
    }
    Ok(compact)
}

fn normalize_time(input: &str) -> Result<String, &'static str> {
    const ERROR: &str = "Use HH:MM:SS with * for any digit, or start - stop (hours 00-23).";
    let input = input.trim();
    let compact = if input.contains(':') {
        let parts: Vec<_> = input.split(':').map(str::trim).collect();
        if !(2..=3).contains(&parts.len()) {
            return Err(ERROR);
        }
        let mut result = String::new();
        for part in parts {
            if !digits(part) || part.len() > 2 {
                return Err(ERROR);
            }
            result.push_str(&format!("{part:0>2}"));
        }
        result
    } else {
        let value: String = input.chars().filter(|c| *c != ' ').collect();
        if !digits(&value) || value.len() > 6 {
            return Err(ERROR);
        }
        let width = value.len().div_ceil(2) * 2;
        format!("{value:0>width$}")
    };
    if compact[..2].parse::<u8>().unwrap() > 23 {
        return Err(ERROR);
    }
    if compact.len() >= 4 && compact[2..4].parse::<u8>().unwrap() > 59 {
        return Err(ERROR);
    }
    if compact.len() == 6 && compact[4..6].parse::<u8>().unwrap() > 59 {
        return Err(ERROR);
    }
    Ok(compact)
}

#[cfg(test)]
mod tests {
    use super::super::{
        matching_products, DatePrecision, ProductFields, ProductQuery, TimePrecision,
    };
    use super::*;

    fn matches(column: ProductColumn, query: &str, value: &str) -> bool {
        ProductFilter::parse(column, query)
            .unwrap()
            .matches_value(value)
    }

    #[test]
    fn date_wildcards_select_recurring_months_and_individual_digits() {
        for date in ["20140701", "20250731", "20260715", "2026"] {
            assert!(matches(ProductColumn::Date, "****/07/**", date), "{date}");
        }
        for date in ["20260630", "20260801", ""] {
            assert!(!matches(ProductColumn::Date, "****/07/**", date), "{date}");
        }
        assert!(matches(ProductColumn::Date, "2026/**/**", "20261231"));
        assert!(!matches(ProductColumn::Date, "2026/**/**", "20250101"));
        assert!(matches(ProductColumn::Date, "202*/07/1*", "20290719"));
        for date in ["20300719", "20290619", "20290720"] {
            assert!(!matches(ProductColumn::Date, "202*/07/1*", date), "{date}");
        }
        assert!(matches(ProductColumn::Date, "****/**/**", "20260230"));
        assert!(!matches(ProductColumn::Date, "****/**/**", ""));
    }

    #[test]
    fn wildcard_date_ranges_repeat_in_every_year_and_include_both_end_months() {
        for query in [
            "****/07/**-****/08/**",
            " ****/07/** - ****/08/** ",
            "****/07/**..****/08/**",
        ] {
            for year in ["1900", "2026", "2099"] {
                for suffix in ["0701", "0731", "0801", "0831"] {
                    let date = format!("{year}{suffix}");
                    assert!(
                        matches(ProductColumn::Date, query, &date),
                        "{query}: {date}"
                    );
                }
                for suffix in ["0101", "0630", "0901", "1231"] {
                    let date = format!("{year}{suffix}");
                    assert!(
                        !matches(ProductColumn::Date, query, &date),
                        "{query}: {date}"
                    );
                }
            }
        }
        let query = "2026/07/**-2027/08/**";
        for date in ["20260701", "20261231", "20270101", "20270831"] {
            assert!(matches(ProductColumn::Date, query, date));
        }
        for date in ["20260630", "20270901"] {
            assert!(!matches(ProductColumn::Date, query, date));
        }
        assert!(matches(
            ProductColumn::Date,
            "2026/07/15-2026/08/05",
            "20260805"
        ));
        assert!(!matches(
            ProductColumn::Date,
            "2026/07/15-2026/08/05",
            "20260806"
        ));
    }

    #[test]
    fn time_wildcards_and_recurring_minute_ranges() {
        assert!(matches(ProductColumn::Time, "08:**:**", "08:59:59"));
        assert!(!matches(ProductColumn::Time, "08:**:**", "09:00:00"));
        assert!(matches(ProductColumn::Time, "**:30:**", "23:30:59"));
        assert!(!matches(ProductColumn::Time, "**:30:**", "23:31:00"));
        for hour in ["00", "08", "23"] {
            for suffix in ["30:00", "35:15", "40:59"] {
                assert!(matches(
                    ProductColumn::Time,
                    "**:30:**-**:40:**",
                    &format!("{hour}:{suffix}")
                ));
            }
            for suffix in ["29:59", "41:00"] {
                assert!(!matches(
                    ProductColumn::Time,
                    "**:30:**-**:40:**",
                    &format!("{hour}:{suffix}")
                ));
            }
        }
        for time in ["08:30:00", "09:00:00", "10:15:59"] {
            assert!(matches(ProductColumn::Time, "08:30:**-10:15:**", time));
        }
        for time in ["08:29:59", "10:16:00"] {
            assert!(!matches(ProductColumn::Time, "08:30:**-10:15:**", time));
        }
        assert!(matches(ProductColumn::Time, "1*:3*:**", "19:39:59"));
        assert!(!matches(ProductColumn::Time, "1*:3*:**", "20:39:59"));
        assert!(matches(ProductColumn::Time, "**:**:**", "08"));
        assert!(!matches(ProductColumn::Time, "**:**:**", ""));
    }

    #[test]
    fn wildcard_open_ranges_partial_metadata_and_invalid_patterns() {
        assert!(matches(ProductColumn::Date, "..****/07/**", "20300731"));
        assert!(!matches(ProductColumn::Date, "..****/07/**", "20300801"));
        assert!(matches(ProductColumn::Date, "****/07/**..", "19001231"));
        assert!(!matches(ProductColumn::Date, "****/07/**..", "19000630"));
        assert!(matches(
            ProductColumn::Date,
            "****/07/**-****/08/**",
            "2026"
        ));
        assert!(!matches(
            ProductColumn::Date,
            "****/07/**-****/08/**",
            "202606"
        ));
        assert!(matches(ProductColumn::Time, "08:30:**", "08"));
        assert!(!matches(ProductColumn::Time, "08:30:**", "09"));
        for (column, query) in [
            (ProductColumn::Date, "****/08/**-****/07/**"),
            (ProductColumn::Date, "2026/07/**-2025/08/**"),
            (ProductColumn::Date, "****/2*/**"),
            (ProductColumn::Date, "****/**/4*"),
            (ProductColumn::Date, "****/00/**"),
            (ProductColumn::Date, "****/07/*"),
            (ProductColumn::Date, "****-07-**"),
            (ProductColumn::Date, "****/07/**-****/08/**-****/09/**"),
            (ProductColumn::Time, "3*:**:**"),
            (ProductColumn::Time, "**:6*:**"),
            (ProductColumn::Time, "**:**:6*"),
            (ProductColumn::Time, "**:40:**-**:30:**"),
            (ProductColumn::Time, "08:**"),
        ] {
            assert!(
                ProductFilter::parse(column, query).is_err(),
                "{column:?}: {query}"
            );
        }
    }

    #[test]
    fn dates_search_whole_periods_and_overlap_partial_product_dates() {
        for date in ["20260101", "2026/06/15", "2026-12-31", "2026"] {
            assert!(matches(ProductColumn::Date, "2026", date), "{date}");
        }
        for query in ["2026/06", "2026-06", "202606", "2026/6"] {
            for date in ["20260601", "20260630", "202606", "2026"] {
                assert!(matches(ProductColumn::Date, query, date), "{query}: {date}");
            }
            assert!(!matches(ProductColumn::Date, query, "20260701"));
            assert!(!matches(ProductColumn::Date, query, "20250630"));
        }
        assert!(matches(ProductColumn::Date, "2026/06/01", "20260601"));
        assert!(!matches(ProductColumn::Date, "2026/06/01", "20260602"));
        // Climate calendars can have dates absent from the Gregorian calendar.
        assert!(matches(ProductColumn::Date, "2026/02", "20260230"));
        assert!(!matches(ProductColumn::Date, "2026", ""));
    }

    #[test]
    fn date_ranges_disambiguate_date_hyphens_and_include_whole_end_period() {
        for query in [
            "2026/06..2026/08",
            "2026-06 - 2026-08",
            "2026/06-2026/08",
            "202606-202608",
        ] {
            for date in ["20260601", "20260715", "20260831", "2026"] {
                assert!(matches(ProductColumn::Date, query, date), "{query}: {date}");
            }
            assert!(!matches(ProductColumn::Date, query, "20260531"));
            assert!(!matches(ProductColumn::Date, query, "20260901"));
        }
        assert!(matches(ProductColumn::Date, "2025-2026", "20261231"));
        assert!(!matches(ProductColumn::Date, "2025-2026", "20270101"));
        assert!(matches(
            ProductColumn::Date,
            "2026-06-01-2026-06-03",
            "20260603"
        ));
        assert!(!matches(
            ProductColumn::Date,
            "2026-06-01-2026-06-03",
            "20260604"
        ));
        assert!(matches(ProductColumn::Date, "2026-06-01", "20260601"));
        assert!(!matches(ProductColumn::Date, "2026-06-01", "20260602"));
        assert!(matches(ProductColumn::Date, "..2026/06", "20260630"));
        assert!(!matches(ProductColumn::Date, "..2026/06", "20260701"));
        assert!(matches(ProductColumn::Date, "2026/06..", "20270101"));
        assert!(!matches(ProductColumn::Date, "2026/06..", "20260531"));
    }

    #[test]
    fn time_periods_and_ranges_include_entire_hours_and_minutes() {
        for query in ["08", "8"] {
            for time in ["08:00:00", "08:30:15", "08:59:59", "08"] {
                assert!(matches(ProductColumn::Time, query, time));
            }
            assert!(!matches(ProductColumn::Time, query, "09:00:00"));
        }
        for query in ["08:30", "0830", "8:30", "830"] {
            assert!(matches(ProductColumn::Time, query, "08:30:00"));
            assert!(matches(ProductColumn::Time, query, "08:30:59"));
            assert!(matches(ProductColumn::Time, query, "08"));
            assert!(!matches(ProductColumn::Time, query, "08:31:00"));
        }
        for query in ["08:30-10:15", "0830..1015"] {
            assert!(matches(ProductColumn::Time, query, "08:30:00"));
            assert!(matches(ProductColumn::Time, query, "10:15:59"));
            assert!(!matches(ProductColumn::Time, query, "08:29:59"));
            assert!(!matches(ProductColumn::Time, query, "10:16:00"));
        }
        assert!(matches(ProductColumn::Time, "08-10", "10:59:59"));
        assert!(matches(ProductColumn::Time, "..08:30", "08:30:59"));
        assert!(!matches(ProductColumn::Time, "..08:30", "08:31:00"));
        assert!(matches(ProductColumn::Time, "08:30..", "23:59:59"));
        assert!(!matches(ProductColumn::Time, "08:30..", "08:29:59"));
    }

    #[test]
    fn numeric_ranges_are_inclusive_unpadded_and_do_not_expand_prefixes() {
        for column in [ProductColumn::Orbit, ProductColumn::Index] {
            for query in ["10-20", "0010..0020", "10 - 20"] {
                assert!(matches(column, query, "00010"));
                assert!(matches(column, query, "20"));
                assert!(!matches(column, query, "9"));
                assert!(!matches(column, query, "21"));
                assert!(!matches(column, query, "100"));
            }
            assert!(matches(column, "10", "00100"));
            assert!(!matches(column, "10-10", "100"));
            assert!(matches(column, "10-10", "00010"));
            assert!(matches(column, "..20", "0"));
            assert!(!matches(column, "..20", "21"));
            assert!(matches(
                column,
                "10..",
                "100000000000000000000000000000000000000"
            ));
            assert!(!matches(column, "10..", "9"));
            assert!(matches(
                column,
                "100000000000000000000000000000000000000-200000000000000000000000000000000000000",
                "150000000000000000000000000000000000000"
            ));
        }
    }

    #[test]
    fn malformed_and_reversed_ranges_are_errors() {
        for (column, query) in [
            (ProductColumn::Date, "2027..2026"),
            (ProductColumn::Date, "2026/07..2026/06"),
            (ProductColumn::Date, "2026/99"),
            (ProductColumn::Date, "2026..garbage"),
            (ProductColumn::Time, "10:00-08:00"),
            (ProductColumn::Time, "24:00"),
            (ProductColumn::Time, "08:60"),
            (ProductColumn::Time, "08::30"),
            (ProductColumn::Index, "20-10"),
            (ProductColumn::Index, "1-2-3"),
            (ProductColumn::Orbit, "1..2..3"),
        ] {
            assert!(
                ProductFilter::parse(column, query).is_err(),
                "{column:?}: {query}"
            );
        }
        for column in [
            ProductColumn::Date,
            ProductColumn::Time,
            ProductColumn::Orbit,
            ProductColumn::Index,
        ] {
            assert!(ProductFilter::parse(column, "..").is_err());
            assert!(ProductFilter::parse(column, "")
                .unwrap()
                .matches(&Product::default()));
        }
    }

    #[test]
    fn combined_ranges_work_through_browser_filtering_and_ignore_hidden_queries() {
        let products: Vec<_> = [
            ("01", "08:30:15", "0012", "2"),
            ("30", "10:15:59", "20", "9"),
            ("15", "10:16:00", "15", "5"),
        ]
        .into_iter()
        .map(|(day, time, orbit, index)| Product {
            year: "2026".into(),
            month: "06".into(),
            day: day.into(),
            time: time.into(),
            orbit: orbit.into(),
            index: index.into(),
            ..Default::default()
        })
        .collect();
        let fields = ProductFields {
            date: Some(DatePrecision::Day),
            time: Some(TimePrecision::Second),
            orbit: true,
            index: true,
        };
        let query = ProductQuery {
            name: "",
            date: "2026/06/**",
            time: "08:30:**-10:15:**",
            orbit: "10-20",
            index: "2..9",
        };
        assert_eq!(
            matching_products(&products, fields, query, ProductColumn::Index, false),
            [0, 1]
        );
        let fields = ProductFields {
            index: true,
            ..Default::default()
        };
        let query = ProductQuery {
            date: "reversed/invalid",
            time: "24:60",
            orbit: "20-10",
            index: "5-9",
            ..Default::default()
        };
        assert_eq!(
            matching_products(&products, fields, query, ProductColumn::Index, false),
            [2, 1]
        );
    }
}
