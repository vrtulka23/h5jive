# Conformance and scientific assurance

Start here to inspect what H5Jive implements, what has been tested, and what
remains unfinished. The [registry](registry.json) lists versioned standards and
scoped scientific contracts. Each catalog connects stable requirement IDs to
source documents, implementation files, and executable named regression tests.
The [guide](../docs/src/conformance.md) gives a shorter overview.

The [generated catalog inventory](OVERVIEW.md) lists every registered catalog,
requirement count and check count directly from the registry and JSON catalogs.
It describes the inventory only; PASS, FAIL and INCOMPLETE come from executing
the verifier against a particular checkout. Each linked catalog retains its own
scientific scope, pinned references and limitations.

Regenerate with `python3 conformance/overview.py`; CI checks freshness with
`python3 conformance/overview.py --check`.

## Verify a checkout

Use Python 3.9 or newer for the verifier, Rust, and the normal H5Jive native
build dependencies. Commands run from the repository root. Tests generate their
own small fixtures; no external datasets or checker services are needed. Cargo
may need network access on the first build to retrieve locked dependencies.

The HDF5, NetCDF, GeoTIFF, and ENVI catalogs require the independent
command-line tools on `PATH`: HDF Group `h5dump`, `h5ls`, `h5diff`, `h5repack`;
Unidata `ncdump`, `nccopy`, and `nc-config` with NetCDF-4 and CDF-5 support;
and GDAL/libtiff `gdalinfo`, `gdal_translate`, `tiffinfo`, and `tiffdump`. GDAL
3.6 or newer is required for ENVI band scale/offset verification. On Linux CI
these come from the `hdf5-tools`, `netcdf-bin`, `gdal-bin`, and
`libtiff-tools` packages. The CF catalog also runs an independent checker that
must be installed once from the pinned requirements file; the pinned IOOS
checker requires Python 3.11 or newer (CI uses 3.12):

```sh
python3 -m venv conformance/independent/ioos/.venv
conformance/independent/ioos/.venv/bin/python -m pip install \
  -r conformance/independent/ioos/requirements.txt
```

```sh
python3 conformance/verify.py scientific-numeric
python3 conformance/verify.py scientific-derived
python3 conformance/verify.py scientific-reproducibility
python3 conformance/verify.py scientific-reference-validation
python3 conformance/verify.py cf-1.13
python3 conformance/verify.py hdf5-backend-1
python3 conformance/verify.py netcdf-model-1
python3 conformance/verify.py geotiff-1
python3 conformance/verify.py envi-raster-1
python3 conformance/verify.py scientific-figure-recipes
```

`verify.py cf-1.13` runs its registered Rust evidence and the `ioos-json`
adapter on generated exports. The adapter invokes the pinned IOOS
compliance-checker at `ioos/compliance-checker@d07d07732` with its latest
available suite, `cf:1.12`; no `cf:1.13` checker suite exists. It parses the
checker JSON and fails on unexpected failures, zero-check runs, or missing
fixtures. The only accepted limitations are the version-string expectation,
the dimension-order heuristic for auxiliary/trailing-channel dimensions, and a
skipped grouped-file check whose upstream implementation does not test
out-of-group references. These limits are documented in the
[CF coverage report](standards/cf-1.13/README.md#independent-ioos-checker).

`verify.py hdf5-backend-1` runs its registered Rust evidence and the `hdf5-json`
adapter. The adapter uses `h5dump`, `h5ls`,
`h5repack`, and `h5diff` to verify links, datatypes, layouts and filters,
attributes, dimension scales, mutations, copying, and the NetCDF-4 boundary,
including a repack-and-diff round trip for every fixture. Raw tool output is
written under `independent-hdf5/` in the report directory.

`verify.py netcdf-model-1` runs its registered Rust evidence and the
`netcdf-json` adapter. The adapter uses
`ncdump`, `nccopy`, and `nc-config` to verify container kinds, headers, data,
missing markers, NetCDF-4 special metadata, mutations, the group-copy guard,
and `nccopy` round trips. The one skipped full data dump is the intentionally
uninitialized `user_types` fixture and carries a written reason. Raw tool output
is written under `independent-netcdf/` in the report directory.

`verify.py geotiff-1` and `verify.py envi-raster-1` run their registered Rust
evidence and share the `gdal-json` adapter over generated GeoTIFF and ENVI fixtures. The adapter uses `gdalinfo`, `gdal_translate`, `tiffinfo`, and
`tiffdump` to verify driver recognition, dimensions, band types and values,
per-band scale/offset, pixel-center coordinates, geotransforms, CRS text,
nodata, pixel-is-area/point metadata, and raw GeoTIFF tags. Raw tool output is
written under `independent-gdal/` in the report directory.

`verify.py scientific-reference-validation` and
`verify.py scientific-reproducibility` execute named Rust checks plus the
`real-products-json` adapter. The adapter builds and runs
the `real_product_reference` example on the committed ERA5, GridMET, and
GOME-2 samples, then independently recomputes source hashes, provenance,
statistics, coordinate selections, and exported arrays from `ncdump` output
using the Python standard library. Raw ncdump logs and checker summaries are
written under `independent-real-products/` in the report directory.

`verify.py scientific-derived` runs registered Rust evidence across the
data-source integration tests and the app settings, rendering, spectral, and 3D
volume unit tests. It has no independent external checker. The five bundled RGB
preset combinations are documented product configuration in the runtime DIPL
settings, and user overrides can add more, not a standard-prescribed list.

`verify.py scientific-figure-recipes` runs registered CPU Rust evidence across
the recipe, `plot` CLI, and export-publication unit modules. The deterministic
evidence covers DIPL round trips and validation, recomputed versus frozen range
semantics, relocated inputs, GUI snapshot equivalence for all seven supported
outputs, pending-state refusal, CLI parsing and exit-code classification,
output resolution and no-overwrite policy, and staged recipe publication. The
GPU-tolerant windowless render test is deliberately excluded because it may
report unavailable graphics support on headless machines; set
`H5JIVE_REQUIRE_FIGURE_GPU=1` when running the Rust suite to require an actual
offscreen render.

The verifier writes JSON reports and complete check logs under
`conformance/results/`. Reports identify the commit, local modifications,
catalog and evidence hashes, environment, commands, observed tests, failed
checks, and unfinished requirements. Results are generated evidence and are
ignored by Git; retain them with the audited checkout or CI artifact.

- **PASS**: the scoped inventory is reviewed, every required item is implemented
  with passing evidence or has a documented applicability exemption, and all
  registered checks pass. This establishes only the catalog's explicit scope,
  not universal format support, certification of arbitrary input metadata, or
  official CF 1.13 certification (for which no checker suite exists).
- **FAIL**: a check fails or expected named tests did not actually execute.
- **INCOMPLETE**: required work or inventory review is unfinished, even when
  every implemented check passes. Unfinished profiles retain this status even when their implemented tests pass.

Exit codes are 0, 1, and 2 respectively. Invalid catalogs fail with exit 1.
Recommended items remain visible but do not prevent PASS. A standard's complete
normative inventory must be reviewed before its catalog can pass.

CI runs all registered scoped contracts as a strict regression gate:

```sh
python3 -m unittest discover -s conformance/tests -v
python3 conformance/verify.py --all
```

The Ubuntu 24.04 Linux CI job installs Python 3.12, `hdf5-tools`, `netcdf-bin`,
`gdal-bin` (GDAL 3.8), and `libtiff-tools`, and creates the pinned checker environment before running
`verify.py --all`, so the independent HDF5, NetCDF, raster, CF, and
real-product checks are part of normal pull-request and push testing rather
than optional manual steps. Raw tool output, checker JSON, and `summary.json`
are included in the conformance artifact.

`--check-implemented` is available for explicitly incomplete development catalogs,
but is not used by the current CI gate. It allows exit 0 for INCOMPLETE coverage, while keeping
**INCOMPLETE** in the report. It never allows failed checks. Remove that option
for a strict scoped-conformance gate. `--catalog-only` checks links and source hashes;
it does not run tests or establish conformance.

## Add another standard or scientific requirement

Follow the [catalog format and extension contract](FORMAT.md). Add a catalog
under `standards/<name-version>/`, `scientific/<method>/`, or `engineering/`,
and register it in `registry.json`. The verifier needs no standard-specific
code. Examples of future catalogs include ACDD metadata, UGRID mesh handling,
conservation in aggregation, and footprint geometry.
These examples are not claims of existing support.

Keep scientific methods and their user-visible limitations documented in
[Methodologies](../docs/src/methodologies.md), with evidence linked here.
Existing [view contracts](../contracts/README.md) remain the acceptance criteria
for GUI behavior; their presence alone is not automated conformance evidence.
File-format implementation stays inside `crates/data-source`; this directory
owns traceability and verification, not a second implementation.

`verify.py scientific-prisma-l1` checks the scoped native PRISMA L1 reader:
ZIP/HE5 equivalence, acquired-band ordering and identity, calibration and validity,
detector coordinates, RGB/spectrum integration, extraction lifetime and runtime
browser options. It does not certify the full ASI/HDF-EOS format or L2 workflows.
See [coverage](scientific/prisma-l1/README.md).

## Additional independent workflow references

The [independent workflow catalog](scientific/independent-workflows/README.md)
adds cftime calendar, NumPy native-spectrum/CSV, GDAL EnMAP archive and pinned
prismaread HCO L1 VNIR/SWIR comparisons. See its
[isolated setup and scope](independent/workflows/README.md). Mandatory fixtures
are small and generated independently; authorized real products can add sampled
window comparisons without being downloaded or committed.

The initial independent run exposed unsupported timezone-qualified epochs and
millisecond units. They are now normalized by the time decoder and covered by
cftime comparisons plus named negative and boundary regressions. Existing
catalog guarantees remain in place; passing this scope is not full CF or mission
certification.
The CI reference-install step installs the additional tools only for conformance;
normal application dependencies and distributed binaries are unchanged.

## Shared infrastructure

`evidence.py` owns process execution, complete stdout/stderr logs, tool lookup,
strict assertion envelopes and artifact routing. Scientific expectations,
reference calculations and tolerance choices remain in the individual adapters.
An empty fixture cannot pass. All existing adapter IDs and legacy report-directory
environment variables remain supported. Explicit adapter output arguments take
precedence; verifier `--output-dir` routes every adapter below that output root.
Shared infrastructure is included in each report's evidence hashes.
