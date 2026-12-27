//! Isolated AVUELO read worker; owned by the feature-gated data-source example.
#[path = "../io/reader.rs"]
mod reader;

use h5jive_data::{canonical_path, display_path, File, REGION_VALUE_LIMIT};
use reader::Reader;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    error::Error,
    fs,
    hint::black_box,
    io::{BufWriter, Write},
    path::Path,
    time::Instant,
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

fn main() {
    if let Err(error) = run() {
        eprintln!("AVUELO worker failed: {error}");
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let mut options = HashMap::new();
    while let Some(flag) = args.next() {
        if flag == "--coordinates" {
            options.insert(flag, String::new());
        } else {
            let value = args.next().ok_or("worker option requires a value")?;
            if options.insert(flag, value).is_some() {
                return Err("duplicate worker option".into());
            }
        }
    }
    let required = |key: &str| -> Result<&str> {
        options
            .get(key)
            .map(String::as_str)
            .ok_or_else(|| format!("missing {key}").into())
    };
    let input = canonical_path(Path::new(required("--input")?));
    let plan_path = canonical_path(Path::new(required("--plan")?));
    let plan: Value = serde_json::from_slice(&fs::read(&plan_path)?)?;
    let dataset = plan["dataset"].as_str().ok_or("missing dataset path")?;
    if options.contains_key("--coordinates") {
        println!("{}", coordinate_report(&input, dataset, &plan)?);
        return Ok(());
    }
    let backend = required("--backend")?;
    let phase = required("--phase")?;
    let cache = required("--cache")?;
    if !["read", "end-to-end"].contains(&phase)
        || !["fresh", "warm"].contains(&cache)
        || (phase == "end-to-end" && cache == "warm")
    {
        return Err("invalid worker timing mode".into());
    }
    let samples: usize = required("--samples")?.parse()?;
    let warmup: usize = required("--warmup")?.parse()?;
    if samples == 0 {
        return Err("at least one measured sample is required".into());
    }
    let total = samples.checked_add(warmup).ok_or("sample count overflow")?;
    let case = required("--case")?;
    let workload = &plan["workloads"][case];
    let selections = selections(workload, &array(&plan["shape"])?)?;
    let expected = workload["sha256_f64le"]
        .as_str()
        .ok_or("missing independent digest")?;
    let fill = plan["fill_value"].as_f64();
    let output = canonical_path(Path::new(required("--values")?));
    let retained = if cache == "warm" {
        Some(Reader::open_dataset(backend, &input, dataset)?)
    } else {
        None
    };
    let mut observations = Vec::new();
    let mut last_counts = Value::Null;
    for round in 0..total {
        let fresh;
        let reader = if phase == "read" {
            if let Some(reader) = &retained {
                Some(reader)
            } else {
                fresh = Reader::open_dataset(backend, &input, dataset)?;
                Some(&fresh)
            }
        } else {
            None
        };
        let started = Instant::now();
        let opened;
        let reader = if let Some(reader) = reader {
            reader
        } else {
            opened = Reader::open_dataset(backend, &input, dataset)?;
            &opened
        };
        let values = black_box(read_workload(reader, &selections)?);
        let elapsed = started.elapsed();
        let (digest, counts) = fingerprint(&values, fill);
        if digest != expected {
            return Err(format!(
                "{case}/{backend}: output differs from independent h5py reference"
            )
            .into());
        }
        last_counts = counts;
        if round >= warmup {
            observations
                .push(json!({"sample":round-warmup, "elapsed_ns":elapsed.as_nanos() as u64}));
        }
        if round + 1 == total {
            let file = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&output)
                .map_err(|error| format!("Could not create {}: {error}", display_path(&output)))?;
            let mut writer = BufWriter::new(file);
            for value in values.iter().flatten() {
                writer.write_all(&canonical_bytes(*value))?;
            }
            writer.flush()?;
        }
        // Closing reader handles and freeing returned values happen outside timing.
    }
    println!(
        "{}",
        json!({
            "case":case, "backend":backend, "phase":phase, "cache":cache,
            "observations":observations, "counts":last_counts, "sha256_f64le":expected,
            "peak_rss_bytes":peak_rss(),
            "peak_rss_scope":"isolated worker lifetime: setup, warmup, reads, digest validation, final output writing; excludes Python reference process",
            "libhdf5":format!("{:?}",hdf5_metno::library_version()),
            "hdf5_pure":"0.49.0-rc.2", "h5jive_data":env!("CARGO_PKG_VERSION"),
            "build_profile":if cfg!(debug_assertions) {"debug"} else {"release"},
        })
    );
    Ok(())
}

fn array(value: &Value) -> Result<Vec<usize>> {
    value
        .as_array()
        .ok_or("expected an index array")?
        .iter()
        .map(|value| {
            value
                .as_u64()
                .and_then(|n| usize::try_from(n).ok())
                .ok_or_else(|| "invalid index".into())
        })
        .collect()
}

type Selection = (Vec<usize>, Vec<usize>);

fn selections(workload: &Value, shape: &[usize]) -> Result<Vec<Selection>> {
    if shape.len() != 3 || shape.contains(&0) {
        return Err("expected a nonempty [band,row,column] cube".into());
    }
    let selections = workload["selections"]
        .as_array()
        .ok_or("missing workload selections")?;
    if selections.is_empty() {
        return Err("empty workload".into());
    }
    selections
        .iter()
        .map(|selection| {
            let start = array(&selection["start"])?;
            let count = array(&selection["count"])?;
            if start.len() != 3
                || count.len() != 3
                || count.contains(&0)
                || start
                    .iter()
                    .zip(&count)
                    .zip(shape)
                    .any(|((&first, &length), &size)| first >= size || length > size - first)
                || count
                    .iter()
                    .try_fold(1usize, |n, &length| n.checked_mul(length))
                    .is_none_or(|n| n > REGION_VALUE_LIMIT)
            {
                return Err(
                    "selection exceeds source bounds or the public region safety ceiling".into(),
                );
            }
            Ok((start, count))
        })
        .collect()
}

fn read_workload(reader: &Reader, selections: &[Selection]) -> Result<Vec<Vec<f64>>> {
    selections
        .iter()
        .map(|(start, count)| reader.region(start, count))
        .collect()
}

fn canonical_bytes(value: f64) -> [u8; 8] {
    if value.is_nan() {
        f64::NAN.to_le_bytes()
    } else {
        value.to_le_bytes()
    }
}

fn fingerprint(values: &[Vec<f64>], fill: Option<f64>) -> (String, Value) {
    let mut hash = Sha256::new();
    let mut buffer = Vec::with_capacity(8192);
    let (mut finite, mut nan, mut positive_infinity, mut negative_infinity, mut fill_count) =
        (0u64, 0u64, 0u64, 0u64, 0u64);
    for &value in values.iter().flatten() {
        buffer.extend_from_slice(&canonical_bytes(value));
        if buffer.len() == 8192 {
            hash.update(&buffer);
            buffer.clear();
        }
        if value.is_nan() {
            nan += 1;
        } else if value == f64::INFINITY {
            positive_infinity += 1;
        } else if value == f64::NEG_INFINITY {
            negative_infinity += 1;
        } else {
            finite += 1;
        }
        if fill == Some(value) {
            fill_count += 1;
        }
    }
    hash.update(&buffer);
    (
        format!("{:x}", hash.finalize()),
        json!({"finite":finite,"nan":nan,
        "positive_infinity":positive_infinity,"negative_infinity":negative_infinity,
        "explicit_fill":fill_count}),
    )
}

fn coordinate_report(input: &Path, dataset: &str, plan: &Value) -> Result<Value> {
    let file = File::open(input)?;
    let projected = file
        .geolocation(dataset)?
        .and_then(|geo| geo.projected)
        .ok_or("no projected geolocation")?;
    let mut points = Vec::new();
    for sample in plan["coordinate_samples"]
        .as_array()
        .ok_or("missing coordinate samples")?
    {
        let row = sample["row"].as_u64().ok_or("invalid row")? as usize;
        let column = sample["column"].as_u64().ok_or("invalid column")? as usize;
        let x = file.region(&projected.x, &[column], &[1])?.data[0];
        let y = file.region(&projected.y, &[row], &[1])?.data[0];
        let (longitude, latitude) = projected
            .inverse(x, y)
            .ok_or("coordinate transform failed")?;
        points.push(json!({"row":row,"column":column,"x":x,"y":y,"longitude":longitude,"latitude":latitude}));
    }
    Ok(
        json!({"epsg":projected.crs.epsg,"x_path":projected.x,"y_path":projected.y,
        "x_axis":projected.x_axis,"y_axis":projected.y_axis,"axis_names":file.axis_names(dataset)?,
        "shape":file.dataset_info(dataset)?.shape,"points":points}),
    )
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn peak_rss() -> Option<u64> {
    // SAFETY: zero is a valid initial rusage; getrusage writes to a live value.
    let mut usage: libc::rusage = unsafe { std::mem::zeroed() };
    // SAFETY: RUSAGE_SELF is valid and usage points to writable memory.
    if unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut usage) } != 0 {
        return None;
    }
    let value = u64::try_from(usage.ru_maxrss).ok()?;
    Some(if cfg!(target_os = "macos") {
        value
    } else {
        value * 1024
    })
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn peak_rss() -> Option<u64> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn three_dimensional_planes_and_spectra_match_analytic_values_for_all_backends() -> Result<()> {
        let workspace = h5jive_data::TempWorkspace::new("avuelo-worker-test")?;
        let path = workspace.path().join("cube.h5");
        let file = hdf5_metno::File::create(&path)?;
        let data: Vec<f32> = (0..3)
            .flat_map(|band| {
                (0..2).flat_map(move |row| {
                    (0..4).map(move |column| (100 * band + 10 * row + column) as f32)
                })
            })
            .collect();
        let dataset = file
            .new_dataset::<f32>()
            .shape((3, 2, 4))
            .chunk((1, 2, 2))
            .create("reflectance")?;
        dataset.write_raw(&data)?;
        drop(dataset);
        drop(file);
        for backend in ["hdf5-metno", "hdf5-pure", "h5jive-data"] {
            let reader = Reader::open_dataset(backend, &path, "/reflectance")?;
            assert_eq!(
                reader.region(&[1, 0, 1], &[1, 2, 2])?,
                vec![101., 102., 111., 112.]
            );
            assert_eq!(
                reader.region(&[0, 1, 2], &[3, 1, 1])?,
                vec![12., 112., 212.]
            );
        }
        Ok(())
    }

    #[test]
    fn selection_contract_rejects_overflow_and_out_of_bounds_windows() {
        for selection in [
            json!({"start":[0,0,0],"count":[1,0,1]}),
            json!({"start":[0,2,0],"count":[1,1,1]}),
            json!({"start":[0,0,0],"count":[1,u64::MAX,2]}),
        ] {
            assert!(selections(&json!({"selections":[selection]}), &[3, 2, 2]).is_err());
        }
    }

    #[test]
    fn fingerprints_normalize_nan_payloads_but_preserve_signed_zero_and_missing_counts() {
        let first = vec![vec![
            0.0,
            -0.0,
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
            99.0,
        ]];
        let mut second = first.clone();
        second[0][2] = f64::from_bits(0x7ff0000000000001);
        assert_eq!(
            fingerprint(&first, Some(99.0)),
            fingerprint(&second, Some(99.0))
        );
        second[0][1] = 0.0;
        assert_ne!(fingerprint(&first, None).0, fingerprint(&second, None).0);
        assert_eq!(
            fingerprint(&first, Some(99.0)).1,
            json!({"finite":3,"nan":1,
            "positive_infinity":1,"negative_infinity":1,"explicit_fill":1})
        );
    }
}
