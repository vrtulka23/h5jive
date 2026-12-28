# Independent scientific workflows

Dependencies are test-only: `.venv/`, `.Rlibrary/` and downloaded `.reference/`
sources are ignored. Normal H5Jive builds install, link and distribute none of
them. The Rust example uses existing dev dependencies; the native spectrum
exporter is compiled only in tests and calls the real core loader and CSV API.

Prerequisites: Python 3.12, R, GDAL (`gdalinfo`, `gdal_translate`, `gdaltransform`),
and the native headers required by R raster/terra/hdf5r. From the repository root:

```sh
python3 conformance/independent/workflows/setup.py --install-python --install-r
python3 conformance/independent/workflows/run.py --check calendars
python3 conformance/independent/workflows/run.py --check spectra
python3 conformance/independent/workflows/run.py --check enmap
python3 conformance/independent/workflows/run.py --check prisma
python3 conformance/verify.py scientific-independent-workflows
```

Python versions are pinned in `requirements.txt`. `prismaread-lock.json` pins
the unmodified L1 helper source commit and hashes, checked during installation
and execution. Those external sources are GPL-3 and are not vendored into the
application. R dependencies are installed only in the isolated library when
unavailable; R/GDAL and transitive versions are recorded in reports, not fixed
across platforms. Setup does not install the R runtime.

Strict assertion reports and generated fixtures live under ignored
`conformance/results/independent-<check>/`. Missing tools/inputs, altered source,
empty evidence and scientific mismatches fail. Default checks need no protected
products or network after installation. Add an authorized real EnMAP ZIP or
PRISMA L1 HE5 with `--input FILE`; the generated fixture still runs first.
Products are never downloaded. Hashes and sizes identify inputs without personal
source paths. Some references share native HDF5/PROJ; independence is in the
product interpretation and calculations, not every implementation layer.

## Methods and limits

- **cftime:** named calendars, reform dates, fractional seconds, epochs and
  date-only limits, millisecond inputs, and explicit Z/signed hour/hour:minute
  reference offsets. Calendar identity is retained across reference-offset
  normalization, including model-calendar and Gregorian-reform boundaries.
  The pinned cftime parser ignores short-hour timezone spellings; only its
  reference input is expanded to equivalent two-digit `HH:MM` syntax. H5Jive
  receives the original spelling, and cftime still computes the date arithmetic.
- **NumPy:** native pixel/area means, exact per-band valid counts, Stored/Physical
  values, negative gains, marker collisions, all-missing bands, bounded reads,
  wavelength conversion and CSV contents. No geographic picking or area weighting.
- **GDAL:** EnMAP archive ENVI stored/calibrated windows, masks and centers.
  `-unscale` uses Float64 to avoid rounding into the source integer datatype.
  GDAL/PROJ transforms projected centers. XML semantics, RPCs and approximate
  L1B polygon geolocation are not independently validated by this adapter.
- **prismaread:** original HCO VNIR/SWIR L1 functions convert three acquired
  bands per detector. Only documented orientation permutations are reversed.
  Reprojection, gap filling, band joining and automatic quality masking are off.
  Converter output is Float32: tolerance is `2e-6` relative/absolute. Stored fill
  masks are checked separately with h5py; prismaread is not a mask oracle.
  PAN/all-swath coverage, registration and mission certification are not claimed.
