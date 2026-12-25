# Scientific numeric contract 1

This is a scoped H5Jive contract, not an external certification or a claim of
complete CF support. [requirements.json](requirements.json) defines twelve
required invariants with direct code and test links:

| ID | Invariant | Check |
| --- | --- | --- |
| SCI-NUM-001 | Explicit validity limits and all declared missing markers apply in stored space before unpacking and statistics | `numeric-validity` |
| SCI-NUM-002 | A valid decoded value equal to a stored fill marker remains valid in the CF region API, statistics, and cached table regions | `mask-collision`, `table-mask-collision` |
| SCI-NUM-003 | Native and combined-series exports exclude vector missing markers and explicit out-of-range values | `export-markers` |
| SCI-NUM-004 | CF regions and statistics distinguish adjacent 64-bit integer markers and validity bounds | `integer-mask` |
| SCI-NUM-005 | All three subset modes write physical values and compatible numeric metadata | `physical-exports` |
| SCI-NUM-006 | NetCDF implicit fill/validity rules do not change plain HDF5 semantics | `default-fill`, `implicit-validity` |
| SCI-NUM-007 | Double export rejects unrepresentable valid wide integers before publication | `lossless-export` |
| SCI-NUM-008 | Statistics and display percentiles interpolate finite endpoints without overflow across the full `f64` range | `finite-percentiles` |

The additional comparison, mosaic, and scientific-operation requirements
SCI-NUM-009 through SCI-NUM-012 cover authoritative per-cell masks, scaled
population moments, physically decoded coordinates and footprint refusal,
consistent spherical-area weights, and metadata-safe dataset operations.
Their end-to-end fixtures are in `crates/data-source/tests/scientific_workflows.rs`;
geometry oracles include closed-form spherical rectangles and independent
triangle quadrature. See the [central methodology reference](../../../docs/src/methodologies.md)
for defaults, strict physical admission, explicit raw/index alternatives,
scientific applicability and unsupported conversions/relationships.

```sh
python3 conformance/verify.py scientific-numeric
```

The checks are named Rust integration tests in
[cf_conformance.rs](../../../crates/data-source/tests/cf_conformance.rs).
The table-cache regression in
[table_reads.rs](../../../crates/h5jive/src/app/inspector/table_reads.rs) also verifies
that asynchronous reads retain the backend's explicit missing mask.
Review their fixtures and assertions along with the implementation references
in the catalog. The percentile unit regressions in
[statistics.rs](../../../crates/data-source/src/statistics.rs) cover interpolation,
clamping, and opposite-sign and same-sign finite extremes.
A PASS applies only to these twelve requirements at the reported
revision. It does not cover all GUI renderers, arbitrary-precision numeric
results, complete export metadata, or other scientific
methods. Add separate catalogs for those behaviors rather than broadening the
meaning of an existing PASS without adding evidence.
