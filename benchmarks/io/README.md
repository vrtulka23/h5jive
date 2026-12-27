# HDF5 data-access comparison

This suite answers the HDF Forum request for plots resembling
[Apollo3zehn's HDF5 benchmarks](https://apollo3zehn.github.io/hdf5-benchmark/)
and a comparison with [hdf5-pure](https://github.com/CramBL/hdf5-pure).
It measures the three data-access stacks on the same generated files:

- `hdf5-metno`: direct safe wrapper around the native HDF5 library.
- `hdf5-pure`: the pinned pure Rust implementation, using its filesystem API.
- `h5jive-data`: H5Jive's real public `File::values` and `File::region` APIs,
  including their native datatype conversion and metadata work.

This is a backend benchmark. It does not measure GUI startup, time to first
visible image, GPU drawing, responsiveness, or AVUELO rendering. The native
baseline and H5Jive share the same linked HDF5 library. PureHDF (.NET) itself
is not run by this suite. Do not combine these observations with timings from
other computers or from the reference website into a speedup claim.

## Running and selecting workloads

```sh
./benchmarks/setup.sh --install --run all
./benchmarks/setup.sh --run chunked_btree1_no_filter_1d --samples 50 --warmup 5
./benchmarks/setup.sh --run chunked_btree1_no_filter_2d \
  --run chunked_btree1_no_filter_2d_slice --phase read --cache fresh,warm
./benchmarks/setup.sh --run all --backend hdf5-pure --backend h5jive-data
./benchmarks/setup.sh --run all --no-plot --output benchmarks/results/raw-only
```

Defaults are 20 measured samples, 3 warmups, all cases and backends, fresh
library handles, and both `read` and `end-to-end` phases. `--cache warm`
selects retained readers; use `--cache fresh,warm` to obtain both read series.
End-to-end always uses fresh readers, so its warm combination is skipped.
Selecting only `--phase end-to-end --cache warm` is an error. Case/backend
names are exact, and duplicate or unknown selections are rejected.

The inputs reproduce the names, dimensions, chunk sizes, filter level, and
maximum dimensions of the reference suite at
[`f4fdfe647fd9fdd4795f8cf0634bc997cc6c1bf7`](https://github.com/Apollo3zehn/hdf5-benchmark/tree/f4fdfe647fd9fdd4795f8cf0634bc997cc6c1bf7).
Generation is independent and uses the installed native HDF5 library. File
hashes and the actual chunk-index type are recorded. The index type is checked
through `H5Dget_chunk_index_type` before measuring; an unexpected index fails
the run instead of silently publishing a differently labelled workload.
Each backend gets a separate byte-identical file copy. This prevents native
HDF5 from sharing file/dataset cache state between H5Jive and the direct
native baseline when retained readers are open in the same process. Copying
is outside timing, and the OS page cache remains uncontrolled.

| Case (all names start with `chunked_`) | Shape | Chunk shape | Storage/selection |
| --- | --- | --- | --- |
| `btree1_no_filter_1d` | 1,000,000 | 1,000 | int64, B-tree v1, full read |
| `btree1_no_filter_2d` | 1,000 × 10,000 | 100 × 100 | int64, B-tree v1, full read |
| `btree1_no_filter_2d_slice` | 1,000 × 10,000 | 100 × 100 | Same layout; row 0, columns 100–199 |
| `btree1_shuffle_deflate_1d` | 1,000,000 | 100,000 | int64, shuffle then deflate level 4, full read |
| `single_chunk_no_filter_2d` | 25,000 × 4 | 25,000 × 4 | int32, single-chunk index |
| `implicit_no_filter_2d` | 25,000 × 4 | 1,000 × 3 | int32, early allocation, implicit index |
| `fixed_array_no_filter_2d` | 25,000 × 4 | 1,000 × 3 | int32, fixed array |
| `fixed_array_paged_no_filter_2d` | 25,000 × 4 | 1 × 3 | int32, fixed array with enough chunks for paging |
| `extensible_array_elements_no_filter_2d` | 25,000 × 4 | 1,000 × 3 | int32, first dimension unlimited |
| `extensible_array_data_blocks_no_filter_2d` | 25,000 × 4 | 100 × 3 | int32, first dimension unlimited |
| `extensible_array_secondary_blocks_no_filter_2d` | 25,000 × 4 | 3 × 3 | int32, first dimension unlimited |
| `btree2_no_filter_2d` | 25,000 × 4 | 1,000 × 3 | int32, both dimensions unlimited, B-tree v2 |

The modern layouts use the HDF5 1.10 lower format bound; legacy layouts use
the earliest bound. For fixed/extensible-array subcases, the chunk counts
match upstream's intended paging and block regimes; the native API confirms
the index family, rather than independently inspecting each internal block.
Each case has its own file and a single `/dataset`; the reference stores its
modern layouts together in one file. This affects open/metadata timings.

Uncompressed values are row-major indices. The compressed fixture uses
SplitMix64 with seed 10, restricted to nonnegative integers below 2^53 so all
values are exactly representable in the common `f64` output. This deliberately
differs from upstream's Python random int64 sequence. Compression ratio and
timings therefore need not match upstream. No CF packing, sampling,
aggregation, interpolation, or missing-value interpretation is involved.

## Timing and cache contract

All three stacks allocate and return `Vec<f64>`, matching H5Jive's numerical
read interface. Allocation and numeric conversion are timed. The reference
native baseline instead uses preallocated int32/int64 buffers; these are
adapted workloads, not a byte-for-byte reproduction of its timing protocol.

`read` opens each file and direct-library dataset handle before starting the
clock. H5Jive's public API accepts a dataset path, so its internal lookup,
limit checks, and fill-attribute lookup remain in the measured call. Full
reads use `File::values`; the 100-value slice uses `File::region`. There is
no extra benchmark-only shortcut through H5Jive's internals.

`end-to-end` starts before opening the file and stops after the returned
values are ready. H5Jive also discovers its browser tree during `File::open`,
so this phase includes application work absent from a direct dataset open.
File closing and output deallocation are outside both phases. Every value is
validated after stopping the clock, including warmups; validation failure
stops the entire run. Backends run serially and their execution order rotates
each round to reduce a fixed ordering advantage.

`fresh` opens and closes file and dataset handles for each sample. `warm`
keeps readers between samples and warmups. H5Jive's full-read API still opens
its dataset internally on each call; its region API retains a dataset handle.
Consequently, "warm" describes retained readers, not guaranteed chunk-cache
hits. All stacks retain their application/library cache defaults: H5Jive uses
its current 16 MiB native chunk cache, while direct libraries use their own
defaults. This suite does not normalize cache budgets or reproduce the
reference suite's disabled 1D and enlarged 2D cache settings.

The OS page cache is **not flushed**. Input generation, hashing, earlier
measurements, and validation warm it. Fresh library handles do not measure
cold disk access. Tiny slice samples include timer/call overhead; no batching
or overhead subtraction is applied. These observations describe individual
calls on the recorded machine and are not disk-throughput measurements.

The largest dataset holds 10 million values (80 MB of int64). Generation,
expected values, and one result can require a few hundred MB of RAM. Fixtures
use `TempWorkspace` and are removed after the process finishes. No files are
downloaded and no installed application settings are changed. Benchmark
choices are standalone command-line flags, separate from runtime GUI DIP
settings. Screenshot appearance continues to use the existing DIPL scenes.

## Results and plots

Each new output directory contains:

- `raw.json`: every elapsed nanosecond observation, input/layout metadata,
  validation/timing contract, environment, and fixture SHA-256 hashes.
- `Cargo.lock`: the dependency lockfile used by the build.
- `summary.csv`: sample count, median, 25th/75th/95th percentiles, min/max,
  and median-based output MiB/s for every case/backend/phase/cache series.
- `grouped-basic-reads.png` and `.svg`: bulk reads, the small slice, and compression.
- `grouped-fixed-indexes.png` and `.svg`: single-chunk, implicit, and fixed-array indexes.
- `grouped-extensible-indexes.png` and `.svg`: extensible-array and B-tree v2 indexes.

The full suite produces three figures in both formats (six image files).
Each figure has four workload panels, arranged in two columns by default.
Each panel compares all selected timing modes and backends, using one shared
backend legend per figure. Use `setup.sh --plot-columns N` to change the
column count. Selecting fewer cases emits only the applicable figures and
panels. Replotting removes superseded individual/overview images owned by
the renderer after all replacement figures are saved; unrelated files remain.

Plots show median latency with the interquartile range on a logarithmic time
axis; lower is faster. Each panel has its own time limits, so compare numeric
axis values across workloads rather than point positions between panels.
Whiskers represent the sample distribution, not a
confidence interval. Percentiles use linear interpolation between adjacent
sorted observations. Output MiB/s counts returned `f64` bytes, not compressed
file bytes; it is an effective materialization rate and is omitted from the
latency plots. Existing data files and application-derived statistics are
unaffected. See the [central methodology reference](../../docs/src/methodologies.md#performance-comparison-plots).

Generated results and the Python virtual environment are ignored by Git.
Before publishing, retain the whole run, include non-personal hardware and
storage details, and identify any modified source state recorded by the run.
No result establishes HDF5 standards conformance. The existing conformance
catalogs and their independent checks remain the source of those guarantees.

The runner is a feature-gated example of `h5jive-data`, registered in
`crates/data-source/Cargo.toml` with its source here. This preserves the
two-crate workspace and keeps direct backend APIs out of GUI/core code.
`setup.sh --test` checks all 12 workloads through all three backends and
rejects malformed or incomplete report series.
