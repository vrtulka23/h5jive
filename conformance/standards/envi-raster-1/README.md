# ENVI raster coverage for H5Jive raster workflows

H5Jive targets **standalone ENVI `.hdr` labelled raster interpretation for the
read-only workflows it provides**. ENVI is a de facto vendor format rather than
an OGC or ISO standard, so this catalog pins GDAL and NV5 Geospatial
documentation as its reference sources. The enforceable [product
requirements](requirements.json) connect the supported scope to implementation
files, exact Rust tests, and an independent GDAL/libtiff verification adapter.

The references describe much broader legacy functionality than H5Jive
implements. Passing this catalog establishes only the explicit read-only scope
below; it does not certify every ENVI header, projection, or file variant.

## Requirement summary

| ID | Scoped behavior |
| --- | --- |
| ENVI-001 | Header/data detection, required header parsing, defaults, and read-only ENVI opening |
| ENVI-002 | BSQ/BIL/BIP decoding and `[line, sample]` / `[band, line, sample]` shapes |
| ENVI-003 | Data types 1, 2, 3, 4, 5, 12, 13, 14, 15 and little-/big-endian byte order |
| ENVI-004 | Header offset skipping and two-dimensional single-band rasters |
| ENVI-005 | Data ignore value as `_FillValue`, masking, and statistics exclusion |
| ENVI-006 | Geographic/WGS 84 UTM map info, one-based reference pixels, and generated coordinates |
| ENVI-007 | Coordinate-system-string WKT fallback and non-geographic Arbitrary map info |
| ENVI-008 | Read-only file API with explicit rejection of cell edits |
| ENVI-009 | Virtual `Derived` group for reconstructed coordinates, bounds, projected axes, and spectral vectors |
| ENVI-010 | Per-band `data gain values` / `data offset values` calibration in physical reads, with stored fill preserved |
| ENVI-011 | EnMAP archive cube quantity/level labels, explicit absolute-reflectance unity units, unchanged paths and calibration |

## Supported

- **EnMAP quantity metadata.** For ENVI cube members in EnMAP ZIP products,
  recognized XML quantity declarations and levels label L1B TOA radiance, L1C
  geometrically corrected TOA radiance, and L2A surface reflectance. Absolute
  reflectance receives unity (`1`) units; explicit units remain unchanged.
  Unknown quantities remain generic. Labels preserve object paths, stored
  values, per-band calibration and masks. The pinned EnMAP product reference
  supplements the ENVI header references for this scoped behavior; it does not
  extend support to every EnMAP image layout or XML-only calibration.
  `enmap-quantity-metadata` checks all three levels and conservative fallbacks.
  See the [central methodology](../../../docs/src/methodologies.md).

- **Detection and opening.** ENVI rasters open from a `.hdr` sidecar or from a
  matching `.bsq`, `.bil`, or `.bip` file, and from `.dat`, `.img`, `.raw`, or
  `.bin` data files when a matching `.hdr` sibling exists. The parser reads
  positive `samples` and `lines`, a supported `data type`, and optional
  `bands`, `interleave`, `byte order`, and `header offset` fields. Missing
  `bands` defaults to one, `interleave` defaults to BSQ, `byte order` defaults
  to little-endian, and `header offset` defaults to zero.
- **Interleave and shape.** BSQ, BIL, and BIP data are decoded into the same
  logical order. Single-band rasters use `[line, sample]`; multiband rasters
  use `[band, line, sample]`. Full and region reads preserve sample, line, and
  band ordering.
- **Data types and endianness.** Data types 1 (`uint8`), 2 (`int16`),
  3 (`int32`), 4 (`float32`), 5 (`float64`), 12 (`uint16`), 13 (`uint32`),
  14 (`int64`), and 15 (`uint64`) are decoded to `f64`. `byte order = 0`
  selects little-endian and `byte order = 1` selects big-endian decoding.
- **Header offset.** `header offset` skips leading bytes before the first
  sample and is reported in the dataset attributes.
- **Ignore value.** `data ignore value` is exposed as `_FillValue`, excluded
  from masked reads and statistics, and retained in unmasked region reads.
  Floating markers are rounded to storage precision for exact comparison;
  adjacent representable values remain valid. Wide integer markers are
  compared before f64 conversion. Attributes retain the original marker text.
  EnMAP ZIP cubes share the same header/sample decoder and nodata rules while
  retaining their leading band axis. `enmap-nodata-parity` verifies direct/ZIP
  masks, statistics, RGB, adjacent float32 markers, and
  exact signed/unsigned 64-bit markers. Format-specific wavelength defaults and
  other scientific methods are recorded in the
  [central methodology reference](../../../docs/src/methodologies.md#enmap-envi-and-geotiff-rasters).
- **Band calibration.** `data gain values` and `data offset values` lists with
  one finite value per band are exposed in dataset attributes. Physical reads
  decode each band as `stored * gain + offset` while Stored reads keep raw
  samples. The ignore value is matched in stored space before calibration, so
  fill remains masked. Standalone ENVI rasters and EnMAP ZIP cubes share the
  same region, values, CF, masked, derived RGB, and statistics path.
  `envi-gain-offset` and `enmap-gain-offset` cover the Rust regression paths;
  the independent GDAL fixture verifies reported `scale`/`offset` metadata and
  `gdal_translate -unscale` physical values.
- **Map info georeferencing.** Geographic Lat/Lon and WGS 84 UTM `map info`
  entries generate latitude/longitude and four-corner bounds datasets and
  expose a CRS label. The one-based reference pixel offsets the raster origin
  correctly, and recognized UTM zone/hemisphere forms are supported.
- **Coordinate system string.** For another projected `map info`, a
  `coordinate system string` containing a supported WGS 84 Transverse Mercator
  WKT definition provides the CRS and georeferencing. `Arbitrary` map info
  stays non-geographic even when a WKT string is present.
  Geographic and supported projected WKT accept NV5's `D_WGS_1984` datum
  spelling while continuing to reject other datums, units, rotations, and
  conflicting WKT without changing the source pixel values.
- **Derived metadata group.** The tree separates native raster values under
  `data` from reconstructed arrays in a virtual sibling `Derived` group.
  Supported georeferencing adds latitude, longitude, and four-corner bounds;
  axis-aligned projected grids also add one-dimensional easting and northing
  axes. Header `wavelength` and `fwhm` lists matching the band count add
  wavelength and FWHM vectors with normalized `wavelength units`. Derived
  datasets are read-only views and have no separate file storage.
- **Read-only API.** Values, coordinates, attributes, and statistics can be
  read. Cell-edit validation rejects editing with an explicit HDF5/NetCDF-4
  only error.

## Partial

- Only the tested `.hdr` labels and metadata fields are interpreted. The
  parser ignores unrelated ENVI header fields rather than exposing a complete
  ENVI metadata model.
- Spectral metadata is limited to `wavelength`, `fwhm`, and `wavelength units`
  when the vectors match the band count; other sensor and band descriptors are
  ignored.
- Geographic and WGS 84 UTM map info are native; other projections require a
  supported WGS 84 Transverse Mercator WKT in `coordinate system string`.
  Rotated `map info` entries are not interpreted, and one-dimensional projected
  axes are omitted for rotated or sheared transforms.
- One-based reference-pixel handling is implemented for the supported map-info
  forms, but arbitrary non-axis-aligned map orientations are outside the
  current scope.
- Data values are decoded to `f64`, including 64-bit integer types, which can
  lose precision above 2^53. The catalog covers decode behavior, not exact
  integer preservation for display or export.

## Unsupported or out of scope

- Creating, writing, editing, repairing, or validating ENVI headers and data
  files.
- Complete ENVI header support, including full sensor/band characterization,
  classification, coordinate-system variants, projections, map rotations,
  RPC/RSM, and custom spectral metadata.
- Arbitrary map projections or datum transformations.
- Full ENVI conformance certification. GDAL and NV5 documentation are used as
  de facto references because ENVI has no single formal standard.

## Independent GDAL/libtiff verification

[`conformance/independent/gdal/run.py`](../../independent/gdal/run.py) generates
deterministic fixtures through the `raster_conformance_fixtures` example and
checks them with GDAL and libtiff command-line tools. For this catalog it uses
`gdalinfo -json` and `gdal_translate -of XYZ` to verify driver recognition,
dimensions, band types, band values, per-band scale/offset through
`gdal_translate -unscale`, nodata, geotransforms, CRS text, and pixel-center
coordinates. The adapter requires GDAL 3.6 or newer for ENVI gain/offset
support, plus `gdalinfo`, `gdal_translate`, `tiffinfo`, and `tiffdump` on
`PATH`; on Linux CI they come from `gdal-bin` and `libtiff-tools`.

```sh
python3 conformance/verify.py envi-raster-1
```

This runs nineteen named Rust checks plus the `gdal-json` adapter over nine ENVI
fixtures: `envi_bsq`, `envi_bil`, `envi_bip`, `envi_geographic`, `envi_utm`,
`envi_offset_big_endian`, `envi_gain_offset`, `envi_arbitrary`, and
`envi_crs_string`. The same
adapter run also covers the five GeoTIFF fixtures in the
[GeoTIFF catalog](../geotiff-1/README.md). Raw tool output and `summary.json`
are written under `conformance/results/independent-gdal/`. The verifier rejects
zero-point runs, unexpected failures, failed assertions, missing checker or
tool identities, and unreasoned limitations or skipped checks.

## Pinned references

- [GDAL ENVI -- ENVI .hdr Labelled Raster](https://gdal.org/en/stable/drivers/raster/envi.html),
  stored as [source/gdal-envi.html](source/gdal-envi.html).
- [NV5 Geospatial ENVI Header Files](https://www.nv5geospatialsoftware.com/docs/enviheaderfiles.html),
  stored as [source/nv5-envi-header.html](source/nv5-envi-header.html).
- [NV5 Geospatial ENVI Image Files](https://www.nv5geospatialsoftware.com/docs/enviimagefiles.html),
  stored as [source/nv5-envi-image-files.html](source/nv5-envi-image-files.html).

All three snapshots are pinned with retrieval dates and SHA-256 hashes in the
catalog. They are de facto format references, not H5Jive specifications.
