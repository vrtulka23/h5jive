# Scientific correctness corrections

This records the scientific work-order corrections on the 0.3.3 codebase,
based on revision `3457b35` with local changes. It describes the supported
workflows and retained limitations, not certification of arbitrary files or
universal scientific accuracy. The authoritative methods and defaults remain
in [Methodologies](methodologies.md); executable evidence is registered in
[Conformance](conformance.md).

| Item | Correction and evidence | Scope and compatibility |
| --- | --- | --- |
| SCI-000 | Recipe evidence paths follow the extracted modules; integrity tests enumerate the registry and retain the supplementary CF inventory. Named tests must execute. | Catalog integrity alone is not scientific conformance. |
| SCI-001 | Comparison consumes authoritative per-cell masks. Full preparation tests cover decoded fill collisions, vector validity, adjacent wide-integer masks, swapped operands, stored/physical values, sampling, ranges and nonfinite-result signs. | Existing comparison values, excluded counts and ranges can change where sentinel reclassification was incorrect. Source data are unchanged. |
| SCI-002 | Mosaic centers, bounds, inferred axes and ordering times use shared physical decoding; native dimension bindings are checked. Negative packed time is tested with a 360-day calendar. | Static coordinates and supported bounds layouts only; unsupported layouts fail. Plain HDF5 without native dimension bindings uses explicit path/axis mappings, not NetCDF-generated phony IDs. |
| SCI-003 | Footprint and center modes stay separate. Invalid footprints are excluded and reported; unsupported geometry, absent footprints and exceeded limits fail. Area weights use a stated spherical polygon model; online means avoid overflowing sums. | Intensive-quantity means only; ellipsoidal/geodesic intersection and conservative remapping of cell totals are unsupported. Recreate mosaics affected by the previous fallback or packed-coordinate bug. |
| SCI-004 | Physical admission requires declared quantity, recognized identical units, supported references and complete matching coordinate arrays/order. Index arithmetic is explicitly unverified and is recorded in recipes. | Unit conversion, coordinate tolerance/reordering, resampling, and unverifiable metadata are not silently assumed. Unequal units and affine-temperature ratios are refused. Old recipes retain index semantics. |
| SCI-005 | Scientific slices retain native numeric bits, packing, masks, and supported axis/bounds subsets. Physical arithmetic masks before decoding, writes compatible derived metadata and records operand hashes. Raw output is explicitly unannotated. | One-dimensional axes/two-endpoint bounds are reconstructed in HDF5. Unsupported auxiliary grids/CRS/dependencies fail with an explicit raw alternative. Stored integer arithmetic remains checked; lossy wide-integer floating arithmetic is refused. |
| SCI-006 | Scaled moments recover representable extreme means/deviations. Unrepresentable variance is unavailable, never clamped to false zero. Weight and contribution-count failures are explicit. | Population variance; full valid-population moments; deterministic bounded quantile/distribution estimates retain approximation labels. Floating derived arithmetic still has f64 precision. |
| SCI-007 | The independent ncdump adapter retains real-product checks and adds analytically known persisted packed-coordinate and packed-mask arithmetic products, including units, coordinates and independently recomputed source hashes. | Independent evidence is scoped to the named fixtures and committed examples. Passing these checks does not establish support outside that scope. |

## Regressions and independent references

`core::value_comparison::tests::comparison_preparation_*` reproduces the
original loss of valid decoded fill collisions and wide-integer observations.
`tests/scientific_workflows.rs` covers persisted mosaics and dataset operations,
physical admission and safe refusals. `subset::mosaic::scientific_tests` compares
rectangles against closed-form spherical areas and a triangle against independent
Simpson integration, tests the periodic seam/partial terminal cell, and checks
resource/count refusal and stable weighted means. Extreme statistics use
closed-form symmetric finite datasets plus the existing high-offset references.

The independent real-product adapter verifies nine fixtures. Its added synthetic
checks inspect the persisted files through Unidata tooling rather than H5Jive's
reader. Analytic mosaic values/counts and packed-mask arithmetic are fixed
reference expectations; operand SHA-256 values are recomputed independently.
The parser handles NetCDF string metadata and unsigned wide-integer suffixes
without dropping metadata or rounding integer diagnostics.

## Validation environment and records

Local validation uses macOS with Rust 1.99.0, HDF5 2.3.0, NetCDF 4.10.1 and
GDAL 3.13.3. The commands are the repository's serial Rust suites, workspace
all-targets check, formatting and layering checks, verifier unit tests, catalog
integrity checks, and `python3 conformance/verify.py --all`. Machine-local
reports and independent tool logs remain under ignored `conformance/results/`;
they identify the actual revision, dirty checkout, commands, observed tests,
source hashes and versions. Build metadata now refreshes the dirty qualifier
when tracked build inputs change.

The normal test suite permits unavailable graphics. Separate rendering evidence
requires `H5JIVE_REQUIRE_FIGURE_GPU=1`; the comparison offscreen/interactive
regression was executed successfully with native Metal access. The sandbox
exposed no adapter, so its earlier unavailable-adapter result is not counted as
rendering evidence. Linux software-OpenGL and Windows native validation remain
with their platform CI jobs and are not claimed from this macOS run.

For exact current evidence, inspect the generated catalog reports and rerun:

```sh
cargo fmt --all -- --check
./scripts/check-layering.sh
./scripts/test-check-layering.sh
cargo check --workspace --all-targets --locked
cargo test --locked -p h5jive-data -- --test-threads=1
cargo test --locked -p h5jive -- --test-threads=1
python3 -m unittest discover -s conformance/tests -v
python3 conformance/verify.py --all --catalog-only
python3 conformance/verify.py --all
H5JIVE_REQUIRE_FIGURE_GPU=1 cargo test --locked -p h5jive \
  comparison_offscreen_matches_settled_plugin_limits_zoom_and_specials \
  -- --test-threads=1
```
