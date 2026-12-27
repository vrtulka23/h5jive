# H5Jive benchmark showcase

These are measured comparisons of **H5Jive's data-access layer against
hdf5-pure**, with direct native HDF5 access as a third baseline. Each stack
reads the same generated file and selection and returns the same `f64`
values. Every returned value is verified outside timing.
Backends use separate byte-identical file copies to prevent native HDF5 from
sharing retained file/dataset caches between comparison series.

The 12 workloads are adapted from the
[PureHDF benchmark suite](https://apollo3zehn.github.io/hdf5-benchmark/).
The measurements below are from one local release build. They are not GUI
frame-rate measurements and cannot be compared numerically with the reference
website's results on another machine and with different allocation, datatype,
fixture, and cache rules. PureHDF (.NET) itself is not part of this run.

The figures compare **H5Jive (data access)**, **hdf5-pure**, and
**Native HDF5 (hdf5-metno)**. The native baseline uses the same HDF5 library
as H5Jive. Lower latency is faster. Points are medians, with whiskers
covering the 25th–75th percentiles; the time axis is logarithmic.

| Recorded run | Environment |
| --- | --- |
| CPU | Apple M1, 8 available logical CPUs |
| Platform | macOS, aarch64 |
| Rust | 1.99.0, release build |
| H5Jive data layer | 0.4.0 |
| hdf5-pure | 0.49.0-rc.2 |
| Native HDF5 | 2.3.0 |
| Samples | 20 after 3 warmups per series; 2,160 timed observations total |
| Cache policy | Separate byte-identical input copies; application/library defaults; OS cache uncontrolled |

Storage model, RAM, CPU affinity, and power/thermal state were not captured.
This is a local development snapshot, rather than a cross-platform ranking.

## Basic reads, slices and compression

Four panels compare the 1D full read, 2D full read, 100-value slice, and
shuffle + deflate workload. All selected timing modes are shown together.

![Basic read workloads](published/io/grouped-basic-reads.png)

[Vector figure](published/io/grouped-basic-reads.svg)

## Fixed-size chunk indexes

Four panels compare single-chunk, implicit, fixed-array, and paged fixed-array
layouts on the same 25,000 × 4 dataset shape.

![Fixed-size chunk-index workloads](published/io/grouped-fixed-indexes.png)

[Vector figure](published/io/grouped-fixed-indexes.svg)

## Extensible arrays and B-tree v2

Four panels compare extensible-array elements, data blocks, secondary blocks,
and the B-tree v2 layout.

![Extensible-array and B-tree v2 workloads](published/io/grouped-extensible-indexes.png)

[Vector figure](published/io/grouped-extensible-indexes.svg)

Each panel has its own logarithmic time limits. Read the numeric axis values
when comparing different workloads; horizontal positions between panels do
not share a common scale. Each point still represents the same median and
interquartile range as in the CSV; observations are not pooled across modes.

The three rows in each panel mean:

- **Read · fresh:** file and direct-library dataset setup excluded; allocation,
  conversion, and H5Jive's public path lookup/checks/metadata work included.
- **Read · retained:** readers stay open between calls. Cache reuse depends on
  the stack; H5Jive's full-read API reopens its dataset internally.
- **Open + read:** opening, dataset lookup, allocation, and reading included.
  H5Jive also discovers its browser tree. File closing and output deallocation
  are excluded, as are GUI startup and rendering.

The figure legend labels H5Jive directly as **H5Jive (data access)**. Raw
reports and CSVs retain its backend key, `h5jive-data`.

## Reproduce and inspect the measurements

```sh
./benchmarks/setup.sh --install --run all --cache fresh,warm \
  --output benchmarks/results/forum-comparison-isolated \
  --label "Generated fixtures; local development run; OS page cache uncontrolled"
```

The destination must be new. The default is 20 measured samples after 3
warmups per case/backend/phase/cache series. Backends run serially, rotating
their order each round. The OS page cache is not flushed: generation,
hashing, validation, and preceding calls warm it. Fresh library handles do
not imply cold disk access.

- [Raw observations, fixture hashes, and environment](published/io/raw.json)
- [CSV statistical summary](published/io/summary.csv)
- [Exact Cargo dependency lockfile](published/io/Cargo.lock)
- [Workload definitions and measurement contract](io/README.md)
- [Launcher flags and screenshot instructions](README.md)
- [Central methodology reference](../docs/src/methodologies.md#performance-comparison-plots)

The snapshot records an uncommitted development state; the source changes
belong to this benchmark addition. Native HDF5 generates the files, and the
runner checks their actual chunk-index families before timing. Each workload
has a separate file. The compressed input differs from upstream and uses
deterministic integers exactly representable in `f64`. Native HDF5, wrapper,
and reader versions are recorded in the raw report and lockfile.

## AVUELO visualization proof

These captures were refreshed on 2026-12-27 with the current release build,
after reopening the 1.30 GB AVUELO product and rerunning its three real-file
coordinate/reading checks. The reflectance cube has shape 284 × 1,563 × 1,743
and uses WGS 84 / UTM zone 16N (EPSG:32616). See the
[input fingerprint and verification record](avuelo/README.md).

They demonstrate opening and rendering adaptive previews of the product.
They are functional evidence, separate from the generated HDF5 read
benchmarks above; no comparative AVUELO read/render timings are claimed.

### True color, 2D

![AVUELO true-color 2D view](avuelo/avuelo-true-color-2d.png)

### True color, world map

![AVUELO true-color world map](avuelo/avuelo-true-color-world-map.png)

### True color, globe

![AVUELO true-color globe](avuelo/avuelo-true-color-globe.png)

Regenerate one capture with:

```sh
./benchmarks/setup.sh --screenshots --scene avuelo-true-color-globe
```

The protected NASA input must already exist at the location specified by the
[AVUELO scene project](avuelo/scenes.dip). Captures use H5Jive's neutral
home-path replacement before rendering filesystem paths.
