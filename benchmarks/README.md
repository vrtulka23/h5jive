# Benchmarks and proof captures

This directory holds reproducible measurement inputs and functional proof
captures for H5Jive.

See the [benchmark showcase](BENCHMARKS.md) for measured comparison figures,
raw observations, and the AVUELO captures.
The [reproduction guide](REPRODUCING.md) records the published source revision,
environment, commands, and artifact checksums.

- `avuelo/` contains the headless screenshot proof for the large UTM-based
  AVUELO product, optional real-product read benchmarks, and independent
  h5py/PROJ correctness checks. Screenshots and timed read measurements are
  documented separately in its [measurement contract](avuelo/README.md).
- `io/` contains the reproducible HDF5 read comparison with `hdf5-pure`, the
  native `hdf5-metno` wrapper, and H5Jive's actual `h5jive-data` API. See its
  [workloads and measurement contract](io/README.md) before interpreting plots.

Run everything from the repository root with `./benchmarks/setup.sh`. The
launcher also works when invoked from another directory; relative paths in its
flags are interpreted against the repository root.

```sh
# Install isolated plotting dependencies, build, and run the numerical suite.
./benchmarks/setup.sh --install --build --run all

# Discover names and select one case (repeat --run for several).
./benchmarks/setup.sh --list
./benchmarks/setup.sh --run chunked_btree1_no_filter_2d_slice --samples 30

# Compare fresh handles with repeated reads through retained handles.
./benchmarks/setup.sh --run all --phase read --cache fresh,warm

# Real AVUELO reads, process memory, and independent value/coordinate checks.
./benchmarks/setup.sh --suite avuelo --install --run all --cache fresh,warm

# Keep separate named runs; the output directory must not already exist.
./benchmarks/setup.sh --run all --output benchmarks/results/ssd-run \
  --label "CPU model; RAM size; SSD model; power mode"

# Rebuild plots from an existing run without repeating measurements.
./benchmarks/setup.sh --plot benchmarks/results/ssd-run

# Optional single-column arrangement of the workload panels.
./benchmarks/setup.sh --plot benchmarks/results/ssd-run --plot-columns 1

# Build H5Jive and regenerate all AVUELO screenshots, or one named scene.
./benchmarks/setup.sh --screenshots
./benchmarks/setup.sh --screenshots --scene avuelo-true-color-globe

# Check benchmark output values and the report statistics.
./benchmarks/setup.sh --test
```

`--help` lists every flag. `--build` alone builds only the numerical runner;
`--screenshots` builds the GUI executable automatically. `--scene` implies
`--screenshots`. Set `H5JIVE_BIN` to use an existing GUI executable, or
`--scenes FILE` to use a different screenshot project. Captures use the
existing scene outputs and can replace those screenshots. The screenshot
pipeline substitutes neutral home-directory prefixes before rendering paths.

The checked-in AVUELO scenes expect the product under the repository's sibling
`mock_datasets/AVUELO/` directory, as specified in `avuelo/scenes.dip`. The
script does not download the protected NASA product. Screenshot rendering
requires the platform's graphics support. Synthetic numerical benchmarks need
neither that product nor a display; AVUELO numerical benchmarks require the
product but no display.

The default synthetic suite needs Python only for plots and their tests.
The optional AVUELO suite uses Python with h5py/pyproj for orchestration and
independent checks, including with `--no-plot`. Use `--suite avuelo --install`
to install its pinned references. Use `--install --python
python3.13` to choose an interpreter, or `--no-plot` to run measurements with
only Rust and the existing native HDF5/NetCDF build prerequisites. The
`benchmark` Cargo feature pins `hdf5-pure` solely for this comparison;
ordinary application builds retain the existing backend. Both Rust packages
and the selected Matplotlib release are pinned; Python transitive packages
are resolved by pip at installation time.
The published run also includes its exact installed
[Python package versions](published/python-requirements.txt).

Generated runs live in ignored `benchmarks/results/` directories and include
raw samples, the Cargo lockfile, a CSV summary, and three grouped multipanel
figures in PNG/SVG format for the full suite. `--plot-columns` defaults to 2;
each panel combines the available timing modes for one workload. Replotting
removes the previous individual and overview plots after saving replacements.
The default destination has a UTC timestamp. Preserve the full
run directory when sharing results. Add non-personal hardware, storage, and
power-state details with `--label`; the runner records OS, architecture, CPU
model where available, compiler, native HDF5 version, commit, and fixture
hashes without collecting account names, hostnames, or home paths.

`published/io/` and `published/avuelo/` hold the reviewed snapshots shown in
`BENCHMARKS.md`. New runs
write to `results/` and leave that snapshot intact. To refresh the showcase,
review a complete run, copy its `raw.json`, `summary.csv`, `Cargo.lock`, and
PNG/SVG figures into `published/io/`, and update the recorded environment and
command in `BENCHMARKS.md` together. For AVUELO, also preserve `verification.json`
and `verification.md`. Refresh `published/environment.json`, the installed
Python version list, and `published/SHA256SUMS` for the reviewed snapshot.
Keep the comparison limits with the figures when sharing them.
