# Independent numerical and real-product reference validation

This is a scoped, self-defined H5Jive contract for numerical reference behavior
and independent recomputation of committed real-product workflows. It is not
NIST StRD certification, arbitrary-precision arithmetic, or validation of
arbitrary datasets. [requirements.json](requirements.json) defines nine required
invariants with code and test links:

| ID | Invariant | Check |
| --- | --- | --- |
| H5-REF-001 | High-offset statistics preserve reference moments, quartiles, and outlier counts | `high-precision` |
| H5-REF-002 | Bounded sampling is deterministic, marks approximations, and preserves exact min/max/mean/variance | `sampled-statistics` |
| H5-REF-003 | ERA5 and GridMET statistics match independent ncdump recomputation | `real-product-statistics`, `independent-statistics` |
| H5-REF-004 | ERA5 and GridMET native, series, and mosaic exports match independent array and coordinate recomputation | `independent-exports` |
| H5-REF-005 | Real-product provenance matches independently computed source identity and settings | `independent-provenance` |
| H5-REF-006 | GOME-2 discovery has a stable variable-path and metadata baseline | `gome2-baseline` |
| H5-REF-007 | GOME-2 satellite geometry resolves through DIPL and yields a time-ordered track of real values with invalid altitudes filtered | `gome2-satellite-track` |
| H5-REF-008 | Analytic packed-coordinate mosaics and masked arithmetic match ncdump | `independent-scientific-counterexamples` |
| H5-REF-009 | Deterministic sweeps, exact reads, and analytic Sun/viewing projections retain geometry across nadir and dateline crossings | `satellite-sweep-exact-fixtures`, `satellite-solar-vector-reference` |

```sh
python3 conformance/verify.py scientific-reference-validation
```

The Rust checks are named integration tests in
[reference_validation_conformance.rs](../../../crates/data-source/tests/reference_validation_conformance.rs).
The independent checks run
[conformance/independent/real-products/run.py](../../independent/real-products/run.py),
which builds and runs `real_product_reference` to produce H5Jive outputs and
then recomputes reference values from `ncdump` output with the Python standard
library. Raw ncdump logs, `h5jive_results.json`, and `summary.json` are written
below `conformance/results/independent-real-products/`.

## Supported

- Full-sample statistics use stable centered moments and exact sample
  quartiles; the large-offset regression case checks against analytic values.
- Bounded samples are deterministic and explicitly flagged as approximate.
- ERA5 u10/v10 and GridMET air_temperature statistics are compared with
  independently recomputed counts, extrema, moments, quartiles, and outliers.
- ERA5 native, combined-series, and mosaic exports and the GridMET native
  export are compared value-by-value with ncdump-derived selections.
- Real-product export headers are checked for omitted placeholder
  `standard_name` values while preserving ordinary metadata such as `long_name`.
- Source SHA-256 digests, byte sizes, canonical paths, and provenance settings
  are independently recomputed.
- The GOME-2 satellite mapping resolves through the format rule and returns
  real elapsed-time, position, altitude, and angle samples with declared units.

## Partial or deliberately limited

- The real-product comparison covers only the committed ERA5, GridMET, and
  GOME-2 example samples. It is a regression baseline, not a guarantee for all
  scientific datasets.
- Python standard-library arithmetic is used for independent recomputation;
  float32 source values are converted with explicit float32 round-tripping so
  comparisons reflect stored precision. This is not an arbitrary-precision or
  formal-methods proof.
- Statistics return f64 values; exact 64-bit integer missingness does not imply
  exact 64-bit arithmetic in derived values.

## Out of scope

- NIST Statistical Reference Datasets certification, certified uncertainty
  propagation, or arbitrary-precision statistics.
- Independent real-product verification of GUI rendering or methods not
  exercised by the committed adapter. Synthetic preview and geometry checks
  are limited to the named analytic cases and do not establish instrument
  scanner-plane accuracy.

H5-REF-008 adds independent ncdump checks of a synthetic packed-coordinate mosaic and packed-mask arithmetic product. Expected values are analytic, and coordinate packing, metadata and source digests are checked independently of H5Jive readers.

H5-REF-009 adds analytic vector/projection checks and synthetic sweep/exact-read
fixtures. The [pinned convention excerpt](source/solar-geometry.md) identifies
the angle convention; geometric dAz and Sun/view angle are explicitly distinct
from radiative-transfer angle conventions.

The cross-track frame tests check positive/zero/negative projected view positions
with an unchanged Sun direction, reversed playback order, endpoint reference
motion, fixed geographic mode, stationary fallback, and a dateline crossing.
True SZA/VZA and the 3D Sun/view angle remain independent of the selected plane.
