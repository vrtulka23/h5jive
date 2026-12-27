//! Standalone comparison example owned by h5jive-data, outside the GUI build.
mod fixtures;

use fixtures::{cases, Case};
use h5jive_data::{canonical_path, display_path, File, TempWorkspace};
use hdf5_metno::{Hyperslab, SliceOrIndex};
use serde_json::{json, Value};
use std::{
    error::Error,
    fs,
    hint::black_box,
    path::{Path, PathBuf},
    process::Command,
    time::{Instant, SystemTime, UNIX_EPOCH},
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
const BACKENDS: [&str; 3] = ["hdf5-metno", "hdf5-pure", "h5jive-data"];
const USAGE: &str = "io_benchmark --output DIR [--case NAME ...] [--samples N] [--warmup N]
  [--phase read,end-to-end] [--cache fresh,warm] [--backend NAME ...]
  [--label TEXT] [--list]

Default: all 12 cases, all three backends, 20 samples, 3 warmups,
read and end-to-end phases, fresh library handles. OS caches are not flushed.
Output must be a new directory. All values are checked outside timing.";

struct Options {
    output: PathBuf,
    selected: Vec<String>,
    backends: Vec<String>,
    phases: Vec<String>,
    caches: Vec<String>,
    samples: usize,
    warmup: usize,
    label: String,
}

fn main() {
    if let Err(error) = run() {
        eprintln!("Benchmark failed: {error}");
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    let Some(options) = parse(std::env::args().skip(1).collect())? else {
        return Ok(());
    };
    let selected: Vec<_> = cases()
        .into_iter()
        .filter(|case| {
            options.selected.is_empty() || options.selected.iter().any(|id| id == case.id)
        })
        .collect();
    // Reserve the destination before doing expensive work; never mix different runs.
    fs::create_dir_all(options.output.parent().ok_or("output has no parent")?)?;
    fs::create_dir(&options.output)?;
    let workspace = TempWorkspace::new("io-benchmark")?;
    let mut measurements = Vec::new();
    let mut inputs = Vec::new();
    for case in &selected {
        eprintln!("Preparing {}", case.id);
        let path = canonical_path(&workspace.path().join(format!("{}.h5", case.id)));
        let input = fixtures::generate(case, &path)?;
        inputs.push(input);
        // libhdf5 may share open-file/dataset caches within a process. Distinct
        // files with identical bytes isolate retained native readers from Jive.
        let backend_paths = isolated_inputs(&path, &options.backends)?;
        let expected = case.expected();
        for phase in &options.phases {
            for cache in &options.caches {
                if phase == "end-to-end" && cache == "warm" {
                    continue; // An end-to-end call always creates a fresh reader.
                }
                eprintln!("Measuring {} / {phase} / {cache}", case.id);
                let mut retained = Vec::new();
                for (backend, backend_path) in options.backends.iter().zip(&backend_paths) {
                    retained.push(if cache == "warm" {
                        Some(Reader::open(backend, backend_path)?)
                    } else {
                        None
                    });
                }
                // Rotate backend order each round instead of always giving one the first read.
                for round in 0..options.warmup + options.samples {
                    for offset in 0..options.backends.len() {
                        let index = (round + offset) % options.backends.len();
                        let backend = &options.backends[index];
                        let backend_path = &backend_paths[index];
                        let (elapsed, values) = if phase == "end-to-end" {
                            let started = Instant::now();
                            let reader = Reader::open(backend, backend_path)?;
                            let values = black_box(reader.read(case)?);
                            let elapsed = started.elapsed();
                            drop(reader); // Close and deallocation are outside both phases.
                            (elapsed, values)
                        } else {
                            let fresh;
                            let reader = if let Some(reader) = &retained[index] {
                                reader
                            } else {
                                fresh = Reader::open(backend, backend_path)?;
                                &fresh
                            };
                            let started = Instant::now();
                            let values = black_box(reader.read(case)?);
                            (started.elapsed(), values)
                        };
                        validate(case.id, &values, &expected)?;
                        if round >= options.warmup {
                            measurements.push(json!({
                                "case": case.id, "backend": backend, "phase": phase,
                                "cache": cache, "sample": round - options.warmup,
                                "elapsed_ns": elapsed.as_nanos() as u64,
                                "elements": values.len(), "output_bytes": values.len() * 8,
                                "input_bytes": values.len() * case.item_bytes,
                            }));
                        }
                    }
                }
            }
        }
        for backend_path in backend_paths {
            fs::remove_file(backend_path)?;
        }
        fs::remove_file(path)?;
    }
    let report = json!({
        "schema_version": 1,
        "suite": "h5jive-hdf5-io-v1",
        "upstream_commit": fixtures::UPSTREAM,
        "label": options.label,
        "unix_time": SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs(),
        "environment": {
            "os": std::env::consts::OS, "arch": std::env::consts::ARCH,
            "cpu_model": cpu_model(),
            "logical_cpus": std::thread::available_parallelism().map(|n| n.get()).ok(),
            "rustc": command_line("rustc", &["--version"]),
            "commit": command_line("git", &["rev-parse", "HEAD"]),
            "tracked_changes": !command_line("git", &["diff", "--name-only", "HEAD"]).is_empty(),
            "cargo_lock_sha256": fixtures::digest(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Cargo.lock"))?,
            "h5jive_data": env!("CARGO_PKG_VERSION"),
            "hdf5_pure": "0.49.0-rc.2", "libhdf5": format!("{:?}", hdf5_metno::library_version()),
            "build_profile": if cfg!(debug_assertions) { "debug" } else { "release" },
        },
        "method": {
            "samples": options.samples, "warmup": options.warmup,
            "backends": options.backends, "phases": options.phases, "caches": options.caches,
            "output_type": "f64", "validation": "every returned value, outside timing",
            "os_cache": "uncontrolled; fixture generation and previous reads warm the OS cache",
            "chunk_cache": "library/application defaults; fresh handles reset retained library state",
            "library_isolation": "separate byte-identical file copies per backend; no cross-backend libhdf5 handle sharing",
            "read": "file and dataset setup excluded where API permits; allocation and conversion included",
            "end-to-end": "open, dataset lookup, read; H5Jive also discovers the file tree",
            "close_and_output_deallocation": "excluded",
            "backend_order": "rotated each round; one operation per sample, serial execution",
        },
        "inputs": inputs, "measurements": measurements,
    });
    fs::write(
        options.output.join("raw.json"),
        serde_json::to_vec_pretty(&report)?,
    )?;
    fs::write(
        options.output.join("Cargo.lock"),
        fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Cargo.lock"))?,
    )?;
    eprintln!("Saved {}", display_path(&options.output.join("raw.json")));
    Ok(())
}

fn isolated_inputs(source: &Path, backends: &[String]) -> Result<Vec<PathBuf>> {
    let mut paths = Vec::new();
    for backend in backends {
        let path = source.with_file_name(format!(
            "{}-{backend}.h5",
            source
                .file_stem()
                .ok_or("input has no filename")?
                .to_string_lossy()
        ));
        fs::copy(source, &path)?;
        paths.push(canonical_path(&path));
    }
    Ok(paths)
}

fn validate(case: &str, values: &[f64], expected: &[f64]) -> Result<()> {
    if values != expected {
        let mismatch = values.iter().zip(expected).position(|(a, b)| a != b);
        return Err(format!(
            "{case}: incorrect output (length {} vs {}, first mismatch {mismatch:?})",
            values.len(),
            expected.len()
        )
        .into());
    }
    Ok(())
}

enum Reader {
    Native(hdf5_metno::File, hdf5_metno::Dataset),
    Pure(hdf5_pure::File, hdf5_pure::Dataset),
    Jive(Box<File>),
}

impl Reader {
    fn open(backend: &str, path: &Path) -> Result<Self> {
        Ok(match backend {
            "hdf5-metno" => {
                let file = hdf5_metno::File::open(path)?;
                let dataset = file.dataset("dataset")?;
                Self::Native(file, dataset)
            }
            "hdf5-pure" => {
                let file = hdf5_pure::File::open(path)?;
                let dataset = file.dataset("dataset")?;
                Self::Pure(file, dataset)
            }
            "h5jive-data" => Self::Jive(Box::new(File::open(path)?)),
            _ => return Err(format!("unknown backend: {backend}").into()),
        })
    }

    fn read(&self, case: &Case) -> Result<Vec<f64>> {
        match self {
            Self::Native(file, dataset) => {
                black_box(file); // Keep the file alive until the operation completes.
                if case.slice {
                    let selection = Hyperslab::from(vec![
                        SliceOrIndex::from(0..1),
                        SliceOrIndex::from(100..200),
                    ]);
                    Ok(dataset
                        .read_slice::<f64, _, ndarray::IxDyn>(selection)?
                        .into_raw_vec_and_offset()
                        .0)
                } else {
                    Ok(dataset.read_raw::<f64>()?)
                }
            }
            Self::Pure(file, dataset) => {
                black_box(file);
                if case.slice {
                    Ok(dataset.read_region::<f64>([0..1, 100..200])?)
                } else {
                    Ok(dataset.read::<f64>()?)
                }
            }
            Self::Jive(file) => {
                if case.slice {
                    Ok(file.region("/dataset", &[0, 100], &[1, 100])?.data)
                } else {
                    Ok(file.values("/dataset", case.shape.iter().product())?.data)
                }
            }
        }
    }
}

fn command_line(command: &str, args: &[&str]) -> String {
    Command::new(command)
        .args(args)
        .output()
        .ok()
        .filter(|output| output.status.success())
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned())
        .unwrap_or_default()
}

fn cpu_model() -> String {
    if cfg!(target_os = "macos") {
        command_line("sysctl", &["-n", "machdep.cpu.brand_string"])
    } else if cfg!(target_os = "linux") {
        fs::read_to_string("/proc/cpuinfo")
            .ok()
            .and_then(|text| {
                text.lines().find_map(|line| {
                    line.strip_prefix("model name")
                        .and_then(|value| value.split_once(':'))
                        .map(|(_, value)| value.trim().to_owned())
                })
            })
            .unwrap_or_default()
    } else {
        String::new()
    }
}

fn parse(args: Vec<String>) -> Result<Option<Options>> {
    let mut options = Options {
        output: PathBuf::new(),
        selected: Vec::new(),
        backends: Vec::new(),
        phases: vec!["read".into(), "end-to-end".into()],
        caches: vec!["fresh".into()],
        samples: 20,
        warmup: 3,
        label: String::new(),
    };
    let mut args = args.into_iter();
    while let Some(flag) = args.next() {
        if flag == "--help" || flag == "-h" {
            println!("{USAGE}");
            return Ok(None);
        }
        if flag == "--list" {
            for case in cases() {
                println!("{}", case.id);
            }
            return Ok(None);
        }
        let value = args
            .next()
            .ok_or_else(|| format!("{flag} requires a value"))?;
        match flag.as_str() {
            "--output" => options.output = canonical_path(Path::new(&value)),
            "--case" => options.selected.push(value),
            "--backend" => options.backends.push(value),
            "--phase" => options.phases = value.split(',').map(str::to_owned).collect(),
            "--cache" => options.caches = value.split(',').map(str::to_owned).collect(),
            "--samples" => options.samples = value.parse()?,
            "--warmup" => options.warmup = value.parse()?,
            "--label" => options.label = value,
            _ => return Err(format!("unknown flag: {flag}").into()),
        }
    }
    if options.output.as_os_str().is_empty() || options.samples == 0 {
        return Err("--output and at least one sample are required".into());
    }
    options
        .samples
        .checked_add(options.warmup)
        .ok_or("sample count overflow")?;
    if options.backends.is_empty() {
        options.backends = BACKENDS.map(str::to_owned).to_vec();
    }
    check_choices(
        &options.selected,
        &cases().iter().map(|case| case.id).collect::<Vec<_>>(),
    )?;
    check_choices(&options.backends, &BACKENDS)?;
    check_choices(&options.phases, &["read", "end-to-end"])?;
    check_choices(&options.caches, &["fresh", "warm"])?;
    if options.phases == ["end-to-end"] && options.caches == ["warm"] {
        return Err("end-to-end always uses fresh handles; select --cache fresh".into());
    }
    Ok(Some(options))
}

fn check_choices(values: &[String], allowed: &[&str]) -> Result<()> {
    for (index, value) in values.iter().enumerate() {
        if !allowed.contains(&value.as_str()) || values[..index].contains(value) {
            return Err(format!("unknown or duplicate selection: {value}").into());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_plot_workloads_return_identical_values_through_three_backends() -> Result<()> {
        let workspace = TempWorkspace::new("benchmark-regression")?;
        for case in cases() {
            let path = workspace.path().join(format!("{}.h5", case.id));
            fixtures::generate(&case, &path)?;
            let expected = case.expected();
            for backend in BACKENDS {
                let reader = Reader::open(backend, &path)?;
                validate(case.id, &reader.read(&case)?, &expected)?;
                validate(case.id, &reader.read(&case)?, &expected)?;
            }
        }
        Ok(())
    }

    #[test]
    fn isolated_inputs_preserve_bytes_without_sharing_file_identity() -> Result<()> {
        let workspace = TempWorkspace::new("benchmark-isolation")?;
        let source = workspace.path().join("source.h5");
        fs::write(&source, b"independent file identities, identical payload")?;
        let backends = BACKENDS.map(str::to_owned);
        let paths = isolated_inputs(&source, &backends)?;
        let expected = fixtures::digest(&source)?;
        for (index, path) in paths.iter().enumerate() {
            assert_eq!(fixtures::digest(path)?, expected);
            assert!(!h5jive_data::same_file(&source, path));
            for other in &paths[..index] {
                assert!(!h5jive_data::same_file(path, other));
            }
        }
        Ok(())
    }

    #[test]
    fn invalid_or_empty_measurement_selections_are_rejected() {
        for flags in [
            vec!["--samples", "0"],
            vec!["--case", "typo"],
            vec!["--phase", "end-to-end", "--cache", "warm"],
            vec!["--backend", "hdf5-pure", "--backend", "hdf5-pure"],
        ] {
            let mut args = vec!["--output".to_owned(), "results".to_owned()];
            args.extend(flags.into_iter().map(str::to_owned));
            assert!(parse(args).is_err());
        }
        assert!(validate("test", &[1.0, 2.0], &[1.0, 3.0]).is_err());
        assert!(validate("test", &[1.0], &[1.0, 2.0]).is_err());
    }
}
