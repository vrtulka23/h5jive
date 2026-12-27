# AVUELO workflow benchmarks and visualization checks

Refreshed on 2026-12-27 with the current H5Jive 0.4.0 release build. The local
product was reopened, its projected-coordinate and map-reading regressions
were rerun, and all three screenshots were regenerated through the offscreen
Metal renderer.

Input: `AV320250228t154201_000_L2A_OE_5988d8f5_RFL_ORT_enhanced_v1.nc`,
the AVUELO file identified in the HDF Forum request.

| Verified property | Value |
| --- | --- |
| File size | 1,299,831,251 bytes |
| File SHA-256 | `9c33b2887a3197456ded0fefb12074debcd18a0b93b705651a8f67ddda90dcf4` |
| Reflectance dataset | `/reflectance` |
| Stored type | float32, little endian |
| Shape | 284 × 1,563 × 1,743 |
| Axes | wavelength, northing, easting |
| Chunk shape | 2 × 256 × 256 |
| Compression | deflate, level 4 |
| Projected CRS | WGS 84 / UTM zone 16N, EPSG:32616 |
| RGB selection | `/reflectance/@h5jive/rgb_named/True Color/37/23/14` |

The native HDF5 tools independently confirmed the reflectance type, shape,
chunk shape, and compression. H5Jive's real-file regressions confirmed the
projected CRS, wavelength-axis metadata, and populated map previews/loads
with geographic footprints in the expected area. The fixture existed during
these tests, so their optional-fixture checks actually exercised the product.

```sh
cargo test --locked -p h5jive-data --test geolocation \
  avuelo_mock_product_discovers_projected_utm_geolocation_when_available \
  -- --exact --test-threads=1
cargo test --locked -p h5jive avuelo_ -- --test-threads=1
./benchmarks/setup.sh --screenshots
```

The input location, output files, RGB selection, dimensions, and GUI scale
are recorded in [scenes.dip](scenes.dip). Settings files and pinned indices
use the current array-based scene format. [camera.dip](camera.dip) caps map
auto-fit at 96× and globe auto-fit at 48×, keeping surrounding coastlines and
terrain visible while retaining the AVUELO tile near the center. The captures
use the bundled Earth background. These limits apply to this screenshot
project; normal viewer defaults are documented in the central methodology.

The [2D](avuelo-true-color-2d.png),
[world-map](avuelo-true-color-world-map.png), and
[globe](avuelo-true-color-globe.png) captures are 2,546 × 1,430 pixels and use
adaptive previews. Their badges identify overview/sampled presentation.
Home-directory prefixes are replaced with a neutral placeholder by H5Jive
before paths are rendered into the images.

## Scalar reflectance captures

Two additional 2D scenes pin the wavelength axis to independently inspected
source coordinates: index 35 is **648.8824 nm** (red), and index 62 is
**850.4264 nm** (near infrared). The red slice emphasizes cloud/ground contrast;
the near-infrared slice shows additional vegetation and river structure.
Their geographic row/column axes retain northing and easting.

- [Red reflectance slice](avuelo-reflectance-red-2d.png)
- [Near-infrared reflectance slice](avuelo-reflectance-nir-2d.png)
- [3D reflectance preview](avuelo-reflectance-3d.png)

`reflectance.dip` applies a fixed linear 0–1 color range for these scalar
captures. Values outside that interval saturate in the display; source values
and statistics are unchanged. Fill values remain hidden. The 3D scene is a
bounded adaptive preview of the wavelength/northing/easting cube, with opacity
0.85 and an isometric camera; the wavelength axis is spectral, not elevation.
The existing RGB composite captures use their separate RGB display method.

```sh
./benchmarks/setup.sh --scene avuelo-reflectance-red-2d \
  --scene avuelo-reflectance-nir-2d --scene avuelo-reflectance-3d
```

## Real-product read benchmarks

The optional AVUELO suite compares `h5jive-data`, `hdf5-metno`, and
`hdf5-pure` on this local product. Its implementation and dependencies stay
under `benchmarks/`, registered as the `avuelo_benchmark` example of the
existing data-source crate. The application backend and default build remain
unchanged. The protected input is never downloaded or copied into Git.

```sh
./benchmarks/setup.sh --suite avuelo --install --run all --cache fresh,warm
./benchmarks/setup.sh --suite avuelo --list
./benchmarks/setup.sh --suite avuelo --run avuelo-spectrum --pixel 781,871
./benchmarks/setup.sh --suite avuelo --run avuelo-spatial-window \
  --band 62 --window 256,256 --input ../mock_datasets/AVUELO/AV320250228t154201_000_L2A_OE_5988d8f5_RFL_ORT_enhanced_v1.nc
./benchmarks/setup.sh --suite avuelo --test
```

| Workload | Default selection |
| --- | --- |
| `avuelo-rgb-bands` | Three complete stored planes, bands 37/23/14 (663.8043/559.4022/492.3779 nm) |
| `avuelo-spectrum` | All 284 wavelengths at row 781, column 871 |
| `avuelo-spatial-window` | Band 23, rows 653–908 and columns 743–998: a 256 × 256 window crossing chunk boundaries |

All indices are zero-based. `--rgb-bands`, `--pixel`, `--band`, `--window`,
and `--dataset` configure these selections. The suite expects the AVUELO
float32 `[wavelength,northing,easting]` layout and WGS84/UTM zone 16N metadata;
it is not a generic arbitrary-product benchmark. Each region stays within the
public API's compiled allocation ceiling. RGB timing reads raw scalar planes;
it does not include stretching, color composition, sampling, or rendering.

Each reader returns allocated `f64` values in stored encoding. The default
20 samples and 3 warmups apply to each backend/workload/timing series.
`--phase read` excludes file/direct-library dataset setup but includes
H5Jive's public path lookup, metadata checks, allocation, and conversion.
`--phase end-to-end` also includes opening, lookup, and H5Jive tree discovery.
Closing handles and freeing output are excluded. `--cache warm` retains one
reader; `fresh` reopens it per call. Library/application cache defaults apply.

One subprocess owns each backend/workload/phase/cache series, so native HDF5
cannot share handles or chunk caches between comparison backends. Processes
run serially, rotating backend order between workloads. Parent h5py reference
reads and source hashing warm the uncontrolled OS cache. These are warm-OS-cache
observations, not cold-storage throughput measurements.

Linux/macOS worker lifetime peak RSS is recorded with `getrusage` (Linux KiB
are converted to bytes; macOS already reports bytes). It includes setup,
warmups, outputs, reader caches, digest validation, and final result writing.
It excludes the separate Python reference process and GUI. It is not the
incremental memory cost of one read; unsupported platforms report unavailable.
All three adapters are linked into the same worker executable, so this is
benchmark-worker RSS rather than a standalone distribution size for each library.
The memory panel shows the maximum worker peak across the selected timing
modes for each workload/backend, without treating it as repeated per-call data.

## Independent correctness report

Before timing, h5py reads the exact requested regions and computes reference
digests and finite/NaN/infinity/explicit-fill counts. Every worker warmup and
measured result must match the canonical little-endian `f64` SHA-256 digest
outside timing. NaN payloads are normalized; signed zeros and infinities are
preserved. The final result from every series is also compared element by
element with fresh h5py reads. Fill counts use the explicit `_FillValue`
cast to stored float32; other CF/default validity rules are outside this
raw-read contract. No CF packing or missing-value filtering is applied.

Nine source center-coordinate positions (corners, edge midpoints, and center)
are read independently through attached HDF5 dimension scales. H5Jive's
inverse transform is compared against pyproj/PROJ using the source WKT,
EPSG:32616 → EPSG:4326, with longitude/latitude order fixed explicitly.
`--coordinate-tolerance` defaults to 1e-7 degrees for the maximum absolute
component error. The report also records geodesic differences in metres.
This compares center positions; it does not validate every footprint or prove
RGB/GUI correctness, CF conformance, or arbitrary-dataset support.

h5py is a separate binding/application path and uses native HDF5, which it
shares with the native baseline; it is not an independent HDF5 implementation.
PROJ is separate from H5Jive's coordinate implementation. The pinned references
are h5py 3.16.0 and pyproj 3.8.0; the published run records PROJ 9.8.1,
matching the project's existing projection-reference version. All actual
runtime versions are recorded. The result is supplemental benchmark evidence,
not an extension of the global conformance catalogs' supported scope.

Generated outputs are `raw.json`, `summary.csv`, `Cargo.lock`,
`verification.json`, `verification.md`, and one four-panel PNG/SVG figure.
The report fails and exits nonzero on any value, coordinate, or worker-series
failure; partial failures are never published as passing results. Source
SHA-256 is checked before and after the run. Shared reports record the input
filename and fingerprint rather than local home paths.

The tests `three_dimensional_planes_and_spectra_match_analytic_values_for_all_backends`,
`test_elementwise_reference_rejects_changed_and_truncated_values`, and
`test_coordinate_reference_rejects_shifted_missing_and_nonfinite_positions`
link the public 3D read and projection checks to explicit positive and negative
controls. They supplement the existing
[HDF5 primitive/filter requirements](../../conformance/standards/hdf5-backend-1/README.md)
and [CF coordinate requirements](../../conformance/standards/cf-1.13/README.md)
without changing their guarantees or declared coverage status.

The original [generated HDF5 workloads](../io/README.md) remain available as
the default synthetic suite. Screenshots are functional presentation evidence;
AVUELO read timing and memory are measured separately as described above.
See the [central methodology reference](../../docs/src/methodologies.md)
for coordinate interpretation, sampling, and RGB presentation methods.
