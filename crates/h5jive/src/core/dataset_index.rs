//! Product discovery and cached indexes for registered dataset repositories.
use super::OverpassDiscovery;
use h5jive_data::{canonical_path, display_path, File, OpenOptions};
use regex::Regex;
use scinumtools3::Project;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

mod query;
pub(crate) use query::ProductFilter;

#[derive(Clone, Debug)]
/// A local repository and the rule used to recognize its products.
pub(crate) struct DatasetSource {
    pub id: String,
    pub name: String,
    pub root: PathBuf,
    pub format: String,
    pub platform: String,
    pub sensor: String,
    pub product_type: String,
    pub version: String,
    pub tags: Vec<String>,
    pub product_regex: String,
    pub path_fields: ProductFields,
    pub cache_path: PathBuf,
    #[allow(dead_code)] // Reserved for the future overpass plugin.
    pub overpass: OverpassDiscovery,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct ProductFields {
    pub date: Option<DatePrecision>,
    pub time: Option<TimePrecision>,
    pub orbit: bool,
    pub index: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DatePrecision {
    Year,
    Month,
    Day,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TimePrecision {
    Hour,
    Minute,
    Second,
}

impl ProductFields {
    pub(crate) fn from_regex(pattern: &str, setting: &str) -> Result<Self, String> {
        let regex = Regex::new(pattern).map_err(|error| error.to_string())?;
        let has = |name| {
            regex
                .capture_names()
                .flatten()
                .any(|capture| capture == name)
        };
        let inferred = Self {
            date: has("year").then(|| {
                if has("month") && has("day") {
                    DatePrecision::Day
                } else if has("month") {
                    DatePrecision::Month
                } else {
                    DatePrecision::Year
                }
            }),
            time: has("hour").then(|| {
                if has("minute") && has("second") {
                    TimePrecision::Second
                } else if has("minute") {
                    TimePrecision::Minute
                } else {
                    TimePrecision::Hour
                }
            }),
            orbit: has("orbit"),
            index: has("index"),
        };
        if setting == "auto" {
            return Ok(inferred);
        }
        if setting == "none" {
            return Ok(Self::default());
        }
        let mut fields = Self::default();
        for field in setting.split(',') {
            match field {
                "date" if inferred.date.is_some() => fields.date = inferred.date,
                "time" if inferred.time.is_some() => fields.time = inferred.time,
                "orbit" if inferred.orbit => fields.orbit = true,
                "index" if inferred.index => fields.index = true,
                "date" | "time" | "orbit" | "index" => {
                    return Err(format!(
                        "path_fields requests {field}, but product_regex has no named {} capture",
                        match field {
                            "date" => "year",
                            "time" => "hour",
                            _ => field,
                        }
                    ))
                }
                _ => return Err(format!("Unknown path_fields value: {field}")),
            }
        }
        Ok(fields)
    }

    pub(crate) fn missing_metadata(self, product: &Product) -> bool {
        self.date.is_some() && product.year.is_empty()
            || self.time.is_some() && product.time.is_empty()
            || self.orbit && product.orbit.is_empty()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum ProductColumn {
    #[default]
    Name,
    Path,
    Date,
    Time,
    Orbit,
    Index,
    Size,
}

impl ProductColumn {
    pub(crate) const ALL: [Self; 7] = [
        Self::Name,
        Self::Path,
        Self::Date,
        Self::Time,
        Self::Orbit,
        Self::Index,
        Self::Size,
    ];

    pub(crate) fn available(self, fields: ProductFields) -> bool {
        match self {
            Self::Date => fields.date.is_some(),
            Self::Time => fields.time.is_some(),
            Self::Orbit => fields.orbit,
            Self::Index => fields.index,
            _ => true,
        }
    }
}

#[derive(Default)]
pub(crate) struct ProductQuery<'a> {
    pub name: &'a str,
    pub date: &'a str,
    pub time: &'a str,
    pub orbit: &'a str,
    pub index: &'a str,
}

/// Resolve DIPL repositories relative to the release-owned runtime project.
pub(crate) fn read_dataset_sources(
    dip: &Project,
    settings_dir: &Path,
    state_dir: &Path,
) -> Result<Vec<DatasetSource>, Box<dyn std::error::Error>> {
    let mut sources = Vec::new();
    for (id, _) in dip.node("dataset_sources")?.entries()? {
        if !dip
            .node(&format!("dataset_sources[{id}].enabled"))?
            .as_bool()?
        {
            continue;
        }
        let field = |name: &str| {
            dip.node(&format!("dataset_sources[{id}].{name}"))?
                .as_string()
        };
        let format = field("format.name")?;
        let version = field("version")?;
        let tags = dip
            .node(&format!("dataset_sources[{id}].tags"))?
            .as_string_array()?
            .into_iter()
            .map(|tag| tag.trim().to_ascii_lowercase())
            .filter(|tag| !tag.is_empty())
            .collect();
        let root = PathBuf::from(field("root")?);
        let root = if root.is_absolute() {
            root
        } else {
            settings_dir.join(root)
        };
        let root = canonical_path(&root);
        let product_regex = field("product_regex")?;
        let path_fields = ProductFields::from_regex(&product_regex, &field("path_fields")?)
            .map_err(|error| format!("dataset_sources[{id}]: {error}"))?;
        let group_depth = dip
            .node(&format!(
                "dataset_sources[{id}].format.overpass_group_depth"
            ))?
            .as_i64()?;
        sources.push(DatasetSource {
            id: id.clone(),
            name: field("name")?,
            root,
            format,
            platform: field("format.identification.platform")?,
            sensor: field("format.identification.sensor")?,
            product_type: field("format.identification.product_type")?,
            version,
            tags,
            product_regex,
            path_fields,
            cache_path: state_dir.join(".cache/datasets").join(format!("{id}.json")),
            overpass: OverpassDiscovery {
                coordinate_group: field("format.coordinate_group")?,
                latitude: field("format.latitude")?,
                longitude: field("format.longitude")?,
                group_depth: group_depth as usize,
            },
        });
    }
    Ok(sources)
}

#[derive(Clone, Default, Serialize, Deserialize)]
/// Fields kept in the on-disk index for fast filtering without opening products.
pub(crate) struct Product {
    pub(crate) filename: String,
    pub(crate) relative_path: String,
    pub(crate) year: String,
    pub(crate) month: String,
    pub(crate) day: String,
    pub(crate) orbit: String,
    #[serde(default)]
    pub(crate) index: String,
    #[serde(default)]
    pub(crate) time: String,
    pub(crate) size: u64,
}

impl Product {
    pub(crate) fn date_label(&self) -> String {
        let parts: Vec<_> = [&self.year, &self.month, &self.day]
            .into_iter()
            .take_while(|part| !part.is_empty())
            .map(String::as_str)
            .collect();
        if parts.is_empty() {
            "—".into()
        } else {
            parts.join("/")
        }
    }
}

#[derive(Serialize, Deserialize)]
pub(crate) struct IndexFile {
    version: u8,
    root: String,
    product_regex: String,
    products: Vec<Product>,
}

pub(crate) fn date_query(input: &str) -> Option<String> {
    input
        .chars()
        .all(|character| character.is_ascii_digit() || matches!(character, '-' | '/' | ' '))
        .then(|| input.chars().filter(char::is_ascii_digit).collect())
}

pub(crate) fn time_query(input: &str) -> Option<String> {
    input
        .chars()
        .all(|c| c.is_ascii_digit() || matches!(c, ':' | ' '))
        .then(|| input.chars().filter(char::is_ascii_digit).collect())
}

pub(crate) fn source_matches_tags(
    source: &DatasetSource,
    selected_tag: Option<&str>,
    query: &str,
) -> bool {
    selected_tag.is_none_or(|tag| source.tags.iter().any(|candidate| candidate == tag))
        && (query.is_empty() || source.tags.iter().any(|tag| tag.contains(query)))
}

/// Return sorted product indexes while leaving the cached product vector untouched.
pub(crate) fn matching_products(
    products: &[Product],
    fields: ProductFields,
    query: ProductQuery<'_>,
    sort_column: ProductColumn,
    descending: bool,
) -> Vec<usize> {
    let search = query.name.to_lowercase();
    let date_search = ProductFilter::parse(ProductColumn::Date, query.date);
    let time_search = ProductFilter::parse(ProductColumn::Time, query.time);
    let orbit_search = ProductFilter::parse(ProductColumn::Orbit, query.orbit);
    let index_search = ProductFilter::parse(ProductColumn::Index, query.index);
    let mut matching: Vec<_> = products
        .iter()
        .enumerate()
        .filter_map(|(index, product)| {
            let name_matches = search.is_empty()
                || product.filename.to_lowercase().contains(&search)
                || product.relative_path.to_lowercase().contains(&search);
            let date_matches = fields.date.is_none()
                || date_search
                    .as_ref()
                    .is_ok_and(|filter| filter.matches(product));
            let time_matches = fields.time.is_none()
                || time_search
                    .as_ref()
                    .is_ok_and(|filter| filter.matches(product));
            let orbit_matches = !fields.orbit
                || orbit_search
                    .as_ref()
                    .is_ok_and(|filter| filter.matches(product));
            let index_matches = !fields.index
                || index_search
                    .as_ref()
                    .is_ok_and(|filter| filter.matches(product));
            (name_matches && date_matches && time_matches && orbit_matches && index_matches)
                .then_some(index)
        })
        .collect();
    matching.sort_unstable_by(|&a, &b| {
        let left = &products[a];
        let right = &products[b];
        let result = match sort_column {
            ProductColumn::Date => (&left.year, &left.month, &left.day, &left.time).cmp(&(
                &right.year,
                &right.month,
                &right.day,
                &right.time,
            )),
            ProductColumn::Time => left.time.cmp(&right.time),
            ProductColumn::Orbit => numeric_identifier_cmp(&left.orbit, &right.orbit),
            ProductColumn::Index => numeric_identifier_cmp(&left.index, &right.index),
            ProductColumn::Size => left.size.cmp(&right.size),
            ProductColumn::Path => left.relative_path.cmp(&right.relative_path),
            _ => left.filename.cmp(&right.filename),
        };
        let result = if descending { result.reverse() } else { result };
        result.then_with(|| left.relative_path.cmp(&right.relative_path))
    });
    matching
}

/// Compare numeric identifiers without losing leading zeros or overflowing u64.
fn numeric_identifier_cmp(left: &str, right: &str) -> std::cmp::Ordering {
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    match (digits(left), digits(right)) {
        (true, true) => {
            let left = left.trim_start_matches('0');
            let right = right.trim_start_matches('0');
            left.len().cmp(&right.len()).then_with(|| left.cmp(right))
        }
        (true, false) => std::cmp::Ordering::Less,
        (false, true) => std::cmp::Ordering::Greater,
        (false, false) => left.cmp(right),
    }
}

fn identifier_matches(value: &str, query: &str) -> bool {
    if query.is_empty() || value.starts_with(query) {
        return true;
    }
    if !value.is_empty()
        && value.bytes().all(|b| b.is_ascii_digit())
        && query.bytes().all(|b| b.is_ascii_digit())
    {
        let value = value.trim_start_matches('0');
        let query = query.trim_start_matches('0');
        if query.is_empty() {
            value.is_empty()
        } else {
            value.starts_with(query)
        }
    } else {
        false
    }
}

/// Read metadata only when path and filename discovery left fields empty.
pub(crate) fn read_product_metadata(path: &Path) -> Result<[String; 5], String> {
    let attributes = File::open_with_options(
        path,
        OpenOptions {
            spectral: None,
            max_depth: 1,
            max_objects: 1,
        },
    )
    .and_then(|file| file.attributes("/"))
    .map_err(|error| error.to_string())?;
    let value = |name: &str| {
        attributes
            .iter()
            .find(|attribute| attribute.name == name)
            .map_or("", |attribute| attribute.value.as_str())
    };
    let date = ["time_coverage_start", "start_time", "date_start"]
        .into_iter()
        .map(value)
        .find(|value| value.len() >= 10)
        .unwrap_or("");
    let time = date
        .get(11..19)
        .filter(|time| time_query(time).is_some())
        .unwrap_or("")
        .to_owned();
    let date = date.as_bytes();
    let component = |start: usize, end: usize| {
        std::str::from_utf8(date.get(start..end).unwrap_or(&[]))
            .unwrap_or("")
            .to_owned()
    };
    Ok([
        component(0, 4),
        component(5, 7),
        component(8, 10),
        value("orbit").to_owned(),
        time,
    ])
}

pub(crate) fn cache_path(source: &DatasetSource) -> PathBuf {
    source.cache_path.clone()
}

pub(crate) fn read_cache(source: &DatasetSource) -> Option<Vec<Product>> {
    let cache: IndexFile = serde_json::from_slice(&fs::read(cache_path(source)).ok()?).ok()?;
    // Older indexes contain date/orbit captures, but no numeric index or time.
    ((cache.version == 3
        || cache.version == 2 && !source.path_fields.index && source.path_fields.time.is_none())
        && cache.root == source.root.to_string_lossy()
        && cache.product_regex == source.product_regex)
        .then_some(cache.products)
}

/// Replace the cache after a complete scan so a partial result never looks valid.
pub(crate) fn write_cache(source: &DatasetSource, products: &[Product]) -> Result<(), String> {
    let path = cache_path(source);
    fs::create_dir_all(path.parent().unwrap()).map_err(|error| error.to_string())?;
    let bytes = serde_json::to_vec(&IndexFile {
        version: 3,
        root: source.root.to_string_lossy().into_owned(),
        product_regex: source.product_regex.clone(),
        products: products.to_vec(),
    })
    .map_err(|error| error.to_string())?;
    let nonce = std::time::SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| error.to_string())?
        .as_nanos();
    let temporary = path.with_extension(format!("{nonce}.tmp"));
    fs::write(&temporary, bytes).map_err(|error| error.to_string())?;
    fs::rename(&temporary, path).map_err(|error| error.to_string())
}

/// Progress reported while walking a repository.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct ScanProgress {
    pub(crate) visited: usize,
    pub(crate) found: usize,
}

/// Walk a repository in the background, reporting progress and honoring cancellation.
pub(crate) fn scan_source(
    source: &DatasetSource,
    cancelled: &(dyn Fn() -> bool + Sync),
    progress: &(dyn Fn(ScanProgress) + Sync),
) -> Result<Vec<Product>, String> {
    let regex = Regex::new(&source.product_regex).map_err(|error| error.to_string())?;
    if !source.root.is_dir() {
        return Err(format!(
            "Directory not found: {}",
            display_path(&source.root)
        ));
    }
    let mut products = Vec::new();
    let mut pending = vec![source.root.clone()];
    let mut visited = 0;
    while let Some(directory) = pending.pop() {
        if cancelled() {
            return Err("Scan cancelled".into());
        }
        let entries = fs::read_dir(&directory)
            .map_err(|error| format!("{}: {error}", display_path(&directory)))?;
        for entry in entries {
            if cancelled() {
                return Err("Scan cancelled".into());
            }
            let entry = entry.map_err(|error| error.to_string())?;
            let file_type = entry.file_type().map_err(|error| error.to_string())?;
            if file_type.is_symlink() {
                continue;
            }
            let path = entry.path();
            if file_type.is_dir() {
                pending.push(path);
                continue;
            }
            if !file_type.is_file() {
                continue;
            }
            visited += 1;
            if visited % 1024 == 0 {
                progress(ScanProgress {
                    visited,
                    found: products.len(),
                });
            }
            let relative = path
                .strip_prefix(&source.root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            let Some(captures) = regex.captures(&relative) else {
                continue;
            };
            let field = |name: &str| {
                captures
                    .name(name)
                    .map_or("", |capture| capture.as_str())
                    .to_owned()
            };
            let metadata = entry.metadata().map_err(|error| error.to_string())?;
            products.push(Product {
                filename: entry.file_name().to_string_lossy().into_owned(),
                relative_path: relative.clone(),
                year: field("year"),
                month: field("month"),
                day: field("day"),
                orbit: field("orbit"),
                index: field("index"),
                time: [field("hour"), field("minute"), field("second")]
                    .into_iter()
                    .take_while(|part| !part.is_empty())
                    .collect::<Vec<_>>()
                    .join(":"),
                size: metadata.len(),
            });
        }
    }
    products.sort_by(|a, b| a.relative_path.cmp(&b.relative_path));
    progress(ScanProgress {
        visited,
        found: products.len(),
    });
    Ok(products)
}

#[cfg(test)]
mod tests {
    use super::*;
    use scinumtools3::Project;
    use std::path::Path;

    const ALL_FIELDS: &str = "^(?P<year>[0-9]{4})(?P<month>[0-9]{2})(?P<day>[0-9]{2})T(?P<hour>[0-9]{2})(?P<minute>[0-9]{2})(?P<second>[0-9]{2})_(?P<orbit>[0-9]+)_(?P<index>[0-9]+)[.]nc$";

    fn temporary_root(label: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "h5jive-{label}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&root).unwrap();
        root
    }

    fn fixture_source(root: &Path, regex: &str, fields: &str) -> DatasetSource {
        DatasetSource {
            id: "test".into(),
            name: "Test".into(),
            root: canonical_path(root),
            format: String::new(),
            platform: String::new(),
            sensor: String::new(),
            product_type: String::new(),
            version: String::new(),
            tags: vec![],
            product_regex: regex.into(),
            path_fields: ProductFields::from_regex(regex, fields).unwrap(),
            cache_path: root.join("cache/index.json"),
            overpass: OverpassDiscovery::default(),
        }
    }

    fn sources_with_override(text: &str) -> Result<Vec<DatasetSource>, Box<dyn std::error::Error>> {
        let runtime = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../settings/runtime");
        let user = temporary_root("path-field-settings");
        fs::write(
            user.join("DIPfile"),
            "overrides[]\n  file = \"overrides.dip\"\n",
        )?;
        fs::write(user.join("overrides.dip"), text)?;
        let result = (|| {
            let mut project = Project::new()?;
            project.add_project(runtime.join("DIPfile"))?;
            project.add_project(user.join("DIPfile"))?;
            project.parse()?;
            read_dataset_sources(&project, &runtime, &user)
        })();
        fs::remove_dir_all(user).unwrap();
        result
    }

    #[test]
    fn dataset_tags_are_typed_arrays_and_preserve_commas_inside_items() {
        let sources =
            sources_with_override("dataset_sources[gome].tags = [\" Ocean,Color \", \" UVN \"]\n")
                .unwrap();
        let source = sources.iter().find(|source| source.id == "gome").unwrap();
        assert_eq!(source.tags, ["ocean,color", "uvn"]);
        assert!(sources_with_override("dataset_sources[gome].tags = \"uvn,local\"\n").is_err());
        assert!(sources_with_override("dataset_sources[gome].tags = [[\"nested\"]]\n").is_err());
    }

    #[test]
    fn dipl_concatenated_regex_keeps_captures_and_validates_field_declarations() {
        let sources = sources_with_override(
            r#"
dataset_sources[gome].product_regex = (
  "^"
  "(?P<year>[0-9]{4})(?P<month>[0-9]{2})(?P<day>[0-9]{2})"
  "T(?P<hour>[0-9]{2})(?P<minute>[0-9]{2})(?P<second>[0-9]{2})"
  "_(?P<index>[0-9]+)[.]nc"
  "$"
)
dataset_sources[gome].path_fields = "date,time,index"
"#,
        )
        .unwrap();
        let source = sources.iter().find(|source| source.id == "gome").unwrap();
        let regex = Regex::new(&source.product_regex).unwrap();
        assert_eq!(source.product_regex, "^(?P<year>[0-9]{4})(?P<month>[0-9]{2})(?P<day>[0-9]{2})T(?P<hour>[0-9]{2})(?P<minute>[0-9]{2})(?P<second>[0-9]{2})_(?P<index>[0-9]+)[.]nc$");
        let captures = regex.captures("20261130T083015_42.nc").unwrap();
        assert_eq!(&captures["index"], "42");
        assert_eq!(source.path_fields.time, Some(TimePrecision::Second));
        assert!(source.path_fields.index && !source.path_fields.orbit);

        let missing =
            sources_with_override("dataset_sources[gome].path_fields = \"index\"\n").unwrap_err();
        assert!(
            missing.to_string().contains("no named index capture"),
            "{missing}"
        );
        assert!(sources_with_override("dataset_sources[gome].path_fields = \"banana\"\n").is_err());

        let literal = sources_with_override(
            r##"
dataset_sources[gome].product_regex = (
  "^frame "
  "#(?P<index>[0-9]+)[.]nc$"
)
dataset_sources[gome].path_fields = "index"
"##,
        )
        .unwrap();
        let source = literal.iter().find(|source| source.id == "gome").unwrap();
        assert_eq!(source.product_regex, "^frame #(?P<index>[0-9]+)[.]nc$");
        assert!(Regex::new(&source.product_regex)
            .unwrap()
            .is_match("frame #42.nc"));
    }

    #[test]
    fn path_fields_support_every_combination_and_infer_precision() {
        let names = ["date", "time", "orbit", "index"];
        for mask in 0..16 {
            let selected: Vec<_> = names
                .iter()
                .enumerate()
                .filter(|(bit, _)| mask & (1 << bit) != 0)
                .map(|(_, name)| *name)
                .collect();
            let setting = if selected.is_empty() {
                "none".into()
            } else {
                selected.join(",")
            };
            let fields = ProductFields::from_regex(ALL_FIELDS, &setting).unwrap();
            assert_eq!(fields.date.is_some(), mask & 1 != 0);
            assert_eq!(fields.time.is_some(), mask & 2 != 0);
            assert_eq!(fields.orbit, mask & 4 != 0);
            assert_eq!(fields.index, mask & 8 != 0);
        }
        let all = ProductFields::from_regex(ALL_FIELDS, "auto").unwrap();
        assert_eq!(all.date, Some(DatePrecision::Day));
        assert_eq!(all.time, Some(TimePrecision::Second));
        let partial = ProductFields::from_regex(
            "(?P<year>[0-9]{4})_(?P<hour>[0-9]{2})(?P<minute>[0-9]{2})",
            "auto",
        )
        .unwrap();
        assert_eq!(partial.date, Some(DatePrecision::Year));
        assert_eq!(partial.time, Some(TimePrecision::Minute));
        assert!(!partial.orbit && !partial.index);
        assert!(ProductFields::from_regex("product[.]nc", "date")
            .unwrap_err()
            .contains("year"));
        assert!(ProductFields::from_regex("product[.]nc", "time")
            .unwrap_err()
            .contains("hour"));
        assert_eq!(
            ProductFields::from_regex("product[.]nc", "auto").unwrap(),
            ProductFields::default()
        );
    }

    #[test]
    fn scan_and_cache_preserve_independent_date_time_orbit_and_index() {
        let root = temporary_root("product-fields");
        for (regex, name, date, time, orbit, index) in [
            ("^(?P<year>[0-9]{4})[.]nc$", "2026.nc", "2026", "", "", ""),
            ("^(?P<orbit>[0-9]+)[.]nc$", "00042.nc", "—", "", "00042", ""),
            ("^(?P<index>[0-9]+)[.]nc$", "00042.nc", "—", "", "", "00042"),
            (
                "^(?P<hour>[0-9]{2})(?P<minute>[0-9]{2})[.]nc$",
                "0830.nc",
                "—",
                "08:30",
                "",
                "",
            ),
            (
                ALL_FIELDS,
                "20261130T083015_42_9.nc",
                "2026/11/30",
                "08:30:15",
                "42",
                "9",
            ),
        ] {
            fs::write(root.join(name), b"path metadata needs no file open").unwrap();
            let source = fixture_source(&root, regex, "auto");
            let products = scan_source(&source, &|| false, &|_| {}).unwrap();
            assert_eq!(products.len(), 1);
            assert_eq!(products[0].date_label(), date);
            assert_eq!(products[0].time, time);
            assert_eq!(products[0].orbit, orbit);
            assert_eq!(products[0].index, index);
            write_cache(&source, &products).unwrap();
            let cached = read_cache(&source).unwrap();
            assert_eq!(cached[0].index, index);
            assert_eq!(cached[0].time, time);
            fs::remove_file(root.join(name)).unwrap();
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn scan_progress_reports_visited_files_and_found_products() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        let root = temporary_root("scan-progress");
        fs::write(root.join("2026.nc"), b"product").unwrap();
        fs::write(root.join("notes.txt"), b"not a product").unwrap();
        let source = fixture_source(&root, "^(?P<year>[0-9]{4})[.]nc$", "auto");
        let latest_found = AtomicUsize::new(0);
        let latest_visited = AtomicUsize::new(0);
        let products = scan_source(&source, &|| false, &|progress| {
            latest_found.store(progress.found, Ordering::Relaxed);
            latest_visited.store(progress.visited, Ordering::Relaxed);
        })
        .unwrap();
        assert_eq!(products.len(), 1);
        assert_eq!(latest_found.load(Ordering::Relaxed), 1);
        assert_eq!(latest_visited.load(Ordering::Relaxed), 2);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn numeric_indexes_sort_without_overflow_and_ignore_hidden_queries() {
        let products: Vec<_> = [
            "10",
            "0002",
            "9",
            "100000000000000000000000000000000000000",
            "11x",
        ]
        .into_iter()
        .map(|value| Product {
            filename: format!("{value}.nc"),
            relative_path: format!("{value}.nc"),
            index: value.into(),
            ..Default::default()
        })
        .collect();
        let fields = ProductFields {
            index: true,
            ..Default::default()
        };
        let sorted = matching_products(
            &products,
            fields,
            ProductQuery {
                date: "invalid hidden date",
                time: "invalid hidden time",
                orbit: "missing",
                ..Default::default()
            },
            ProductColumn::Index,
            false,
        );
        assert_eq!(
            sorted
                .iter()
                .map(|&n| products[n].index.as_str())
                .collect::<Vec<_>>(),
            [
                "0002",
                "9",
                "10",
                "100000000000000000000000000000000000000",
                "11x"
            ]
        );
        let found = matching_products(
            &products,
            fields,
            ProductQuery {
                index: "2",
                ..Default::default()
            },
            ProductColumn::Index,
            true,
        );
        assert_eq!(found, [1]);
        assert!(!identifier_matches("42", "000"));
        assert!(identifier_matches("0000", "0"));
    }

    #[test]
    fn date_and_time_search_combine_and_time_sorts_chronologically() {
        let fields = ProductFields::from_regex(ALL_FIELDS, "date,time").unwrap();
        let products: Vec<_> = ["12:00:00", "08:30:15", "08:31:00"]
            .into_iter()
            .map(|time| Product {
                year: "2026".into(),
                month: "11".into(),
                day: "30".into(),
                time: time.into(),
                ..Default::default()
            })
            .collect();
        let sorted = matching_products(
            &products,
            fields,
            ProductQuery::default(),
            ProductColumn::Time,
            false,
        );
        assert_eq!(sorted, [1, 2, 0]);
        for query in ["08:30", "0830", "08:30:15"] {
            assert_eq!(
                matching_products(
                    &products,
                    fields,
                    ProductQuery {
                        date: "2026/11/30",
                        time: query,
                        index: "ignored",
                        ..Default::default()
                    },
                    ProductColumn::Date,
                    false
                ),
                [1]
            );
        }
        assert!(matching_products(
            &products,
            fields,
            ProductQuery {
                time: "08x",
                ..Default::default()
            },
            ProductColumn::Time,
            false
        )
        .is_empty());
        assert!(matching_products(
            &products,
            fields,
            ProductQuery {
                date: "2025",
                ..Default::default()
            },
            ProductColumn::Time,
            false
        )
        .is_empty());
        let partial = Product {
            year: "2026".into(),
            ..Default::default()
        };
        assert_eq!(partial.date_label(), "2026");
        assert!(!ProductFields {
            date: Some(DatePrecision::Year),
            ..Default::default()
        }
        .missing_metadata(&partial));
    }

    #[test]
    fn legacy_date_orbit_caches_remain_valid_but_new_fields_require_refresh() {
        let root = temporary_root("legacy-index-fields");
        let mut source = fixture_source(&root, ALL_FIELDS, "date,orbit");
        let product = Product {
            year: "2026".into(),
            orbit: "42".into(),
            index: "9".into(),
            time: "08:30:15".into(),
            ..Default::default()
        };
        write_cache(&source, &[product.clone()]).unwrap();
        let mut legacy: serde_json::Value =
            serde_json::from_slice(&fs::read(&source.cache_path).unwrap()).unwrap();
        legacy["version"] = 2.into();
        legacy["products"][0]
            .as_object_mut()
            .unwrap()
            .remove("index");
        legacy["products"][0]
            .as_object_mut()
            .unwrap()
            .remove("time");
        fs::write(&source.cache_path, serde_json::to_vec(&legacy).unwrap()).unwrap();
        assert!(read_cache(&source).is_some());
        source.path_fields.index = true;
        assert!(read_cache(&source).is_none());
        source.path_fields.index = false;
        source.path_fields.time = Some(TimePrecision::Second);
        assert!(read_cache(&source).is_none());
        write_cache(&source, &[product]).unwrap();
        assert_eq!(read_cache(&source).unwrap()[0].time, "08:30:15");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn metadata_fallback_reads_time_from_coverage_start() {
        use std::str::FromStr;
        let root = temporary_root("metadata-time");
        let path = root.join("product.h5");
        let file = hdf5_metno::File::create(&path).unwrap();
        let start = hdf5_metno::types::VarLenUnicode::from_str("2026-11-30T08:30:15Z").unwrap();
        file.new_attr::<hdf5_metno::types::VarLenUnicode>()
            .create("time_coverage_start")
            .unwrap()
            .write_scalar(&start)
            .unwrap();
        drop(file);
        let fields = read_product_metadata(&path).unwrap();
        assert_eq!(fields, ["2026", "11", "30", "", "08:30:15"]);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn disabled_sources_are_omitted() {
        let runtime = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../settings/runtime");
        let root = std::env::temp_dir().join(format!(
            "h5jive-disabled-source-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let user = root.join("user");
        std::fs::create_dir_all(&user).unwrap();
        std::fs::write(
            user.join("DIPfile"),
            "overrides[]\n  file = \"overrides.dip\"\n",
        )
        .unwrap();
        std::fs::write(
            user.join("overrides.dip"),
            "dataset_sources[gome].enabled = false\n",
        )
        .unwrap();

        let mut project = Project::new().unwrap();
        project.add_project(runtime.join("DIPfile")).unwrap();
        project.add_project(user.join("DIPfile")).unwrap();
        project.parse().unwrap();
        let sources = read_dataset_sources(&project, &runtime, &user).unwrap();

        assert!(sources.iter().any(|source| source.id == "s5p"));
        assert!(!sources.iter().any(|source| source.id == "gome"));
        std::fs::remove_dir_all(root).unwrap();
    }
}
