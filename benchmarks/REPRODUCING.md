# Reproducing the published benchmark snapshot

Both numerical suites were measured on **2026-12-27** from clean source revision
`3899e811915bdb7d22ca07282bb4b84c4a79d949`.
Their raw reports record that revision and `tracked_changes: false`. Published
results and this guide were added afterward, separately from the measured code.
See the [showcase](BENCHMARKS.md) for all four grouped figures and six AVUELO
screenshots.

## Environment and interpretation

The host had an Apple M1, eight logical CPUs, and 8 GiB RAM. Both the temporary
workspace and AVUELO input were on APFS SSD storage using the Apple Fabric bus;
the exact storage model was not collected. Battery power and Low Power Mode
were observed before and after the runs. Thermal state was not measured, CPU
affinity was not set, and background load was uncontrolled. The benchmark did
not change the power settings. This is a single-host development measurement.

- [Generic hardware, power observations, software, and exact run commands](published/environment.json)
- [Installed Python package versions](published/python-requirements.txt) (Python 3.15.3)
- [Rust dependency lockfile](published/io/Cargo.lock) (identical for both suites)
- [Artifact checksum manifest](published/SHA256SUMS)

The Python list captures the packages installed for this snapshot, including
transitive dependencies. It is an environment record for this platform;
availability of the same wheels on other platforms is not guaranteed. Native
HDF5 2.3.0 was used by the Rust native baseline, H5Jive, and h5py. Rust and Python
lockfiles do not install or pin that system library; follow the repository's
[native build prerequisites](../docs/src/development.md#build-and-api-reference)
and record the actual library version for a new run.

## Run from the measured source

From a checkout containing this result snapshot, create a separate worktree so
the measured source stays clean. Build and install dependencies before timing;
run the two suites serially. The output directories must be new.

```sh
snapshot_root="$(pwd)"
git worktree add --detach ../h5jive-benchmark-3899e81 \
  3899e811915bdb7d22ca07282bb4b84c4a79d949
cd ../h5jive-benchmark-3899e81

./benchmarks/setup.sh --suite avuelo --install --build
benchmarks/.venv/bin/python -m pip install \
  -r "$snapshot_root/benchmarks/published/python-requirements.txt"
cargo build --locked --release -p h5jive-data --features benchmark \
  --example io_benchmark --example avuelo_benchmark

./benchmarks/setup.sh --run all --cache fresh,warm \
  --output benchmarks/results/reproduction-synthetic \
  --label "CPU; RAM; storage; power mode; background load"
./benchmarks/setup.sh --suite avuelo --run all --cache fresh,warm \
  --output benchmarks/results/reproduction-avuelo \
  --label "CPU; RAM; storage; power mode; background load"
```

Replace the label with non-personal details of the reproduction host. The
[environment record](published/environment.json) preserves the actual labels
and destination names used for the published run. To use the same Python
interpreter, select it during installation with `--python python3.15`; using a
different version is useful external evidence too, provided it is recorded.

AVUELO requires authorized local access to the NASA product. The launcher
does not download it. Its default location is the worktree's sibling
`mock_datasets/AVUELO/` directory; use `--input /path/to/product.nc` otherwise.
Verify the product SHA-256 against the [input record](avuelo/README.md).
The synthetic suite requires no external dataset. For a synthetic-only run,
install with `./benchmarks/setup.sh --install` and omit the AVUELO commands.

Each series has three warmups and 20 measured samples. A complete run produces
2,160 synthetic observations across 108 series, then 540 AVUELO observations
across 27 isolated workers. AVUELO's `verification.md` must report PASS for all
27 value series and nine coordinate positions. Every timed and warmup value
output is checked; the last output of each AVUELO worker is also compared
elementwise to h5py. These are stored-value and sampled-coordinate checks.

The synthetic fixtures and adapted upstream workload definitions are documented
in the [synthetic measurement contract](io/README.md); real-product selections,
memory accounting, and reference independence are documented in the
[AVUELO contract](avuelo/README.md). Fresh handles do not imply cold disk reads:
OS caches remain uncontrolled and are warmed by reference reads, generation,
hashing, and preceding calls. Reproduction should match the protocol and value
checks; identical timings or plot bytes are not expected.

## Inspect or refresh the artifacts

From the checkout containing the published results, verify the reviewed files:

```sh
cd benchmarks
shasum -a 256 -c published/SHA256SUMS
```

The manifest covers both numerical result sets, environment records, and six
screenshots. It excludes itself and the prose documentation. Replot a new run
from the repository root with `./benchmarks/setup.sh --plot RESULT_DIRECTORY`.
Keep raw observations and validation evidence with the figures when sharing.

Screenshot scenes can be reproduced separately with
`./benchmarks/setup.sh --screenshots`. They require graphics support and can
replace the checked-in captures; their fixed wavelength selections and display
methods are described in [AVUELO visualization](avuelo/README.md). Screenshot
rendering is outside the numerical timings.

An external reproduction is the next useful check. Share the complete result
directories with non-personal environment and power details, including any
failures, rather than only the fastest medians. A second host is evidence of
portability and timing variation, not a basis for pooling different machines
into one ranking.
