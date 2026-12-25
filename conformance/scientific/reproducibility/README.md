# Subset-export provenance and reproducibility contract

This is a scoped, self-defined H5Jive contract, not an external standard or a
claim that arbitrary input metadata is validated. [requirements.json](requirements.json)
defines five required provenance invariants with direct code and test links:

| ID | Invariant | Check |
| --- | --- | --- |
| H5-REP-001 | Every subset export records H5Jive version, source revision, UTC timestamp, mode, and history identifiers | `provenance-metadata` |
| H5-REP-002 | Selection bounds, date range, scan filter, and requested variables are recorded before dependency expansion | `provenance-metadata` |
| H5-REP-003 | Every source product records its canonical path, SHA-256 digest, and byte size independently | `provenance-metadata`, `source-identity` |
| H5-REP-004 | Mode-specific series and mosaic settings are recorded | `provenance-metadata` |
| H5-REP-005 | Real-product exports match independent recomputation of provenance from ncdump headers and source files | `real-product-provenance` |

```sh
python3 conformance/verify.py scientific-reproducibility
```

The Rust checks are named integration tests in
[provenance_conformance.rs](../../../crates/data-source/tests/provenance_conformance.rs).
The independent check runs the `real-products-json` adapter in
[conformance/independent/real-products/run.py](../../independent/real-products/run.py),
which recomputes source digests and sizes and compares ncdump headers with the
committed real-product exports.

## Supported

- Native, combined-series, and mosaic subset exports write root provenance
  attributes on the published output.
- The export records the workspace version, embedded Git revision (with a
  `-dirty` suffix when tracked files differ), UTC timestamp, export mode,
  selection settings, requested variable metadata, per-source identity, and a
  history entry.
- Outputs are staged and published only after provenance is written; failed
  exports do not publish partial provenance.

## Partial or deliberately limited

- Source variable metadata is copied, not validated or certified.
- Provenance identifies the source files at export time by SHA-256; it does not
  record the environment, dependency lockfile, or future content changes.
- The independent real-product check covers the four committed ERA5 and GridMET
  exports exercised by the adapter, not arbitrary user files.

## Out of scope

- Provenance for non-subset operations such as metadata editing or figure export.
- Cryptographic signatures, remote provenance services, or W3C PROV serialization.

H5-REP-006 covers scientific dataset-operation provenance and mosaic weighting/exclusion diagnostics. Source revision dirtiness is refreshed when tracked build inputs change. The independent synthetic fixtures recompute operand file digests.
