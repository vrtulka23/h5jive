# Conformance and scientific assurance

H5Jive keeps its conformance evidence in the repository's
[conformance directory](https://github.com/vrtulka23/h5jive/tree/main/conformance).
This is the common entry point for standards and scientific requirements:
each versioned catalog links requirement IDs to implementation files and
named regression tests. Reports distinguish passing scoped contracts from
failed checks and incomplete coverage.

| Target | Current coverage | Requirements and evidence |
| --- | --- | --- |
| CF 1.13 interpretation | Existing H5Jive workflows; 17 implemented requirements and 105 registered checks, with explicit capability limits | [Supported / partial / unsupported coverage and exact tests](https://github.com/vrtulka23/h5jive/tree/main/conformance/standards/cf-1.13) |
| HDF5 backend 1 | 11 scoped requirements for groups, links, supported datatypes, layouts/filters, typed attributes, guarded mutations, dimension scales, and copy safety | [HDF5 coverage, exact tests, and independent tool check](https://github.com/vrtulka23/h5jive/tree/main/conformance/standards/hdf5-backend-1) |
| NetCDF model 1 | 8 scoped requirements for classic/offset/CDF-5/NetCDF-4 containers, classic and enhanced model reads, user-defined type boundaries, metadata edits, fill/packing, and copy guard | [NetCDF coverage, exact tests, and independent tool check](https://github.com/vrtulka23/h5jive/tree/main/conformance/standards/netcdf-model-1) |
| GeoTIFF and TIFF 1 | 10 scoped requirements for read-only detection, sample decoding, affine/GeoKey georeferencing, WGS 84 geographic/UTM/Transverse Mercator, virtual `Derived` coordinate arrays, nodata, no-CRS fallback, and edit rejection | [GeoTIFF coverage, exact tests, and independent GDAL/libtiff check](https://github.com/vrtulka23/h5jive/tree/main/conformance/standards/geotiff-1) |
| ENVI raster 1 | 11 scoped requirements for standalone BSQ/BIL/BIP headers, sample types, offsets, ignore values, per-band gain/offset calibration, map-info/coordinate-string georeferencing, virtual `Derived` coordinate/spectral arrays, Arbitrary fallback, and read-only edits | [ENVI coverage, exact tests, and independent GDAL check](https://github.com/vrtulka23/h5jive/tree/main/conformance/standards/envi-raster-1) |
| Scientific numeric contract 1 | Seven implemented requirements for stored-space validity, exact integer masks, default fills, and physical export encoding | [Numeric contract and exact tests](https://github.com/vrtulka23/h5jive/tree/main/conformance/scientific/numeric) |
| Virtual derived-dataset contract | Seven implemented requirements for canonical single- and multi-source recipes, compatible-cube grouping and root product entries, on-demand physical reads, RGB stretch and 2D/map/globe rendering with 1D/3D view restrictions, product-agnostic spectral matching with configurable product-level RGB presets, and geolocation transformations | [Derived-dataset contract and exact tests](https://github.com/vrtulka23/h5jive/tree/main/conformance/scientific/derived) |
| Native spectrum viewer contract | Five scoped requirements for original-cube pixel/area spectra, physical masks, exact counts, native geographic picking, cancellable pane jobs, and CSV publication | [Spectrum methods and named regressions](https://github.com/vrtulka23/h5jive/tree/main/conformance/scientific/spectrum) |
| Reproducible export provenance | Five required provenance invariants covering version, revision, timestamp, selection, per-source SHA-256 identity, mode-specific settings, and real-product validation | [Provenance contract and independent check](https://github.com/vrtulka23/h5jive/tree/main/conformance/scientific/reproducibility) |
| Independent reference validation | Six required invariants covering high-offset statistics, deterministic sampling, committed real-product statistics/exports, and GOME-2 discovery | [Reference-validation contract and independent ncdump check](https://github.com/vrtulka23/h5jive/tree/main/conformance/scientific/reference-validation) |
| Figure recipe and windowless plotting | Seven scoped requirements covering versioned `h5jive.figure` recipes, validation and CIELAB data colors, range semantics, GUI snapshots, portable inputs, staged publication, and `h5jive plot` CLI behavior | [Figure-recipe contract and exact tests](https://github.com/vrtulka23/h5jive/tree/main/conformance/scientific/figure-recipes) |

CF conformance applies to files. H5Jive's product contract covers interpretation
for workflows the application provides, rather than every construct CF permits.
The coverage table explicitly separates tested backend behavior, tested GUI
and export behavior with explicit capability limits, and features such as mesh
decoding or unsupported projection transformations that are not provided. Map
and globe geolocation converts supported CF Transverse Mercator/UTM projected
grids to geographic coordinates; subset export does not reproject them.
Opening a raw array is not a claim that its scientific coordinate system has
been interpreted.

A separate full-standard reference inventory retains 216 imported
requirement/recommendation records and the delegated UGRID dependency. It is not
the product backlog or a promise to add unrelated workflows. Existing regression
tests do not establish universal CF support or full file compliance, and a
file's `Conventions` attribute is not proof that its contents conform.

Native, combined-series, and mosaic exports now declare `CF-1.13` and add CF
geographic, time, and generated-helper metadata. H5Jive's conformance gate
also runs the independently developed IOOS compliance-checker pinned at
`ioos/compliance-checker@d07d07732538f11d5def03931edfc956b88ecb09`
(`6.1.1.dev169+gd07d07732`). At pinning time, the latest PyPI release (`6.1.0`)
did not include `cf:1.12`, and no `cf:1.13` checker suite existed. The pinned
checker therefore runs its latest suite, `cf:1.12`, against 14 generated
exports. This is independent `cf:1.12` evidence for files declaring
`CF-1.13`, not official CF 1.13 certification. The adapter parses checker JSON,
requires positive check-point coverage, rejects unexpected failures, and
accepts only the documented version-string, dimension-order, and grouped-check
limitations. The checkout must contain the environment described below.

Every subset export now writes root provenance metadata: H5Jive version,
embedded source revision (with a `-dirty` marker for modified tracked files),
UTC timestamp, export mode, selection settings, requested variable metadata,
canonical source paths with streaming SHA-256 digests and byte sizes, and
mode-specific series or mosaic settings. Source metadata remains copied rather
than certified. The independent real-product adapter runs H5Jive on the
committed ERA5, GridMET, and GOME-2 examples and recomputes expected source
hashes, provenance, statistics, coordinate selections, and exported arrays from
`ncdump` output with the Python standard library. This is scoped numerical and
provenance evidence for those workflows, not NIST StRD certification or a
guarantee for arbitrary datasets.

## Verify the checked-out revision

Use Python 3.9 or newer for the verifier and the usual Rust/native build
dependencies. Install the pinned IOOS checker into a Python 3.11 or newer
environment (CI uses 3.12), then run:

```sh
python3 -m venv conformance/independent/ioos/.venv
conformance/independent/ioos/.venv/bin/python -m pip install \
  -r conformance/independent/ioos/requirements.txt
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

The HDF5, NetCDF, raster, and real-product catalogs also require the
independent command-line tools on `PATH`: HDF Group `h5dump`, `h5ls`, `h5diff`,
`h5repack`; Unidata `ncdump`, `nccopy`, `nc-config` with NetCDF-4 and CDF-5
support; and GDAL/libtiff `gdalinfo`, `gdal_translate`, `tiffinfo`, and
`tiffdump`. GDAL 3.6 or newer is required for ENVI band scale/offset
verification. Linux CI installs them on Ubuntu 24.04 from `hdf5-tools`,
`netcdf-bin`, `gdal-bin`, and `libtiff-tools`.

The verifier runs the exact named tests, checks source links and pinned source
hashes, and writes JSON reports, check logs, and raw independent-checker output
under `conformance/results/`. Reports record the commit, local changes,
evidence hashes, scope, commands, adapter results, checker identity, observed
test results, and remaining requirements. Tests create local fixtures or reuse
the committed example datasets; no downloaded scientific dataset is required.

The HDF5 adapter validates seven generated fixtures with the HDF Group tools,
including XML inspection, link checks, layout/filter properties, and
`h5repack`/`h5diff` round trips. The NetCDF adapter validates nine generated
fixtures with Unidata tools, including container kinds, headers, data, missing
markers, NetCDF-4 special metadata, mutation results, copy-guard integrity, and
`nccopy` round trips. The raster adapter validates fourteen generated fixtures:
five GeoTIFFs with `gdalinfo`, `gdal_translate`, `tiffinfo`, and `tiffdump` for
dimensions, sample types, band values, coordinates, CRS, nodata, pixel area or
point metadata, and raw tags; and nine ENVI rasters with GDAL for dimensions,
sample types, values, per-band scale/offset, coordinates, CRS, and nodata. All
adapters reject zero-point runs, unexpected failures, failed assertions, missing
tool identities, and unreasoned limitations or skipped checks. Their scope is
H5Jive's backend workflows, not universal file validation.

The real-product adapter validates seven fixtures over the committed ERA5,
GridMET, and GOME-2 examples: provenance, statistics, native, combined-series,
and mosaic exports, and output coordinate/count grids. It rejects zero-point
runs and unexpected failures and records raw ncdump output, tool versions, and
the generated H5Jive results below `independent-real-products/`.

The figure-recipe catalog executes twenty-eight named CPU Rust tests covering
recipe round trips and validation, recomputed versus frozen range limits,
CIELAB special-value color validation, relocated relative inputs, GUI snapshot
equivalence for scalar 2D, RGB, Value Comparison, 1D profiles, 3D projections,
world maps, and globes, pending-state refusal, staged no-overwrite publication,
and CLI argument, timeout, output, and exit code behavior. It has no
independent external checker. The GPU-tolerant
windowless render test is excluded from the deterministic catalog; run the Rust
suite with `H5JIVE_REQUIRE_FIGURE_GPU=1` to require an actual offscreen render.

PASS means the reviewed, explicitly scoped inventory has passing evidence for
all required items or documented applicability exemptions. FAIL means evidence
failed. INCOMPLETE means requirements or inventory review remain unfinished,
even if every existing test passes. Their exit codes are 0, 1, and 2. A PASS
for the numeric contract is not a PASS for CF or for every scientific method.

CI installs Python 3.12 plus the HDF5, NetCDF, GDAL, and libtiff command-line
tools and builds the pinned checker environment on Linux, then uses `--all` as
a strict gate for the registered scoped contracts. The independent HDF5,
NetCDF, raster, CF, and real-product checks therefore run in normal push and
pull-request testing, and raw reports are retained with the conformance
artifact.
The optional development flag `--check-implemented` permits INCOMPLETE coverage
and is not used by this CI gate. Neither mode certifies universal CF support. Skipped tests, zero-test invocations, and integrity checks alone
cannot produce passing test evidence.

## Extend the evidence

Add a catalog for another standard, standard version, or scientific contract
and register it in
[registry.json](https://github.com/vrtulka23/h5jive/blob/main/conformance/registry.json).
The shared [format and extension contract](https://github.com/vrtulka23/h5jive/blob/main/conformance/FORMAT.md)
defines source pinning, scope, requirement IDs, implementation links, exact test
commands, applicability justifications, and report semantics. Examples include
ACDD, mesh handling, aggregation conservation, and footprint geometry; these
are possible future catalogs, not current claims.

[Methodologies](methodologies.md) remains the reference for actual algorithms,
defaults, selectable alternatives, and effects on derived statistics. Catalogs
link those scientific claims to executable evidence. This infrastructure adds
no GUI controls; any UI changes needed for further scientific support require
separate design discussion.
