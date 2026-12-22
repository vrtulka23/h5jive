# GeoTIFF and TIFF coverage for H5Jive raster workflows

H5Jive targets **GeoTIFF and TIFF interpretation for the raster workflows it
provides**. It is not a universal TIFF/GeoTIFF validator, writer, compression
matrix, or coordinate-transformation engine. The enforceable [product
requirements](requirements.json) connect the supported scope to pinned
standards, implementation files, exact Rust tests, and an independent
GDAL/libtiff verification adapter.

The OGC GeoTIFF Standard and TIFF 6.0 define much broader file, storage, and
coordinate-system behavior. Passing this catalog establishes only the explicit
H5Jive scope below; it does not certify arbitrary third-party files.

## Requirement summary

| ID | Scoped behavior |
| --- | --- |
| GTIFF-001 | Extension/magic detection, read-only GeoTIFF opening, and top-left orientation enforcement |
| GTIFF-002 | Single-band and chunky or planar multiband decoding for the tested integer and floating-point sample types |
| GTIFF-003 | ModelPixelScaleTag/ModelTiepointTag affine georeferencing, pixel centers, bounds, and WGS 84 geographic GeoKeys |
| GTIFF-004 | ModelTransformationTag affine transforms and pixel-is-area versus pixel-is-point bounds |
| GTIFF-005 | WGS 84 UTM and WGS 84 Transverse Mercator GeoKeys converted to latitude/longitude |
| GTIFF-006 | GDAL nodata extension exposed as `_FillValue` and excluded from masked reads/statistics |
| GTIFF-007 | Pixel-only fallback when no supported CRS is present |
| GTIFF-008 | Read-only file API with explicit rejection of cell edits |
| GTIFF-009 | Virtual `Derived` group, aligned projected axes, and omission of 1D axes for rotated/sheared transforms |
| GTIFF-010 | Shared TIFF sample interpretation for EnMAP archive layers, including planar and chunky multiband shape, nodata, and explicit errors |

## Supported

- **Detection and orientation.** TIFF/GeoTIFF files are recognized by `.tif` or
  `.tiff` extension or by TIFF magic bytes, including files without a TIFF
  extension. An absent orientation or orientation 1 (top-left) is accepted.
  Other TIFF orientations are rejected explicitly instead of being silently
  misread.
  WhiteIsZero photometric interpretation is also rejected because the decoder
  normalizes its stored samples, which would alter scientific values and nodata.
- **Shapes and values.** Single-band rasters use `[line, sample]`; chunky and
  planar multiband rasters use `[band, line, sample]`. Every plane is decoded
  into compact native sample storage, including planar images larger than the
  TIFF decoder's default single-allocation buffer, and values are exposed as
  `f64` for the tested 8-64-bit integer sample types and IEEE floating-point
  types. Band-interleaved and band-separated pixel values are reordered into
  bands without losing sample order.
- **Georeferencing.** `ModelPixelScaleTag` plus `ModelTiepointTag`, and
  `ModelTransformationTag` affine matrices, produce pixel-center coordinates
  and four-corner bounds ordered upper-left, upper-right, lower-right, and
  lower-left. `GTRasterTypeGeoKey` selects pixel-is-area or pixel-is-point
  geometry for both centers and bounds.
- **Coordinate systems.** WGS 84 geographic GeoKeys (`GeographicTypeGeoKey`
  4326/4979 with degree angular units), WGS 84 UTM projected GeoKeys, and
  WGS 84 Transverse Mercator GeoKey definitions are converted to latitude and
  longitude. The original CRS is exposed as a dataset attribute.
- **Derived metadata group.** The tree separates native raster values under
  `data` from reconstructed arrays in a virtual sibling `Derived` group.
  Supported georeferencing adds latitude, longitude, and four-corner bounds;
  axis-aligned projected grids also add one-dimensional easting and northing
  axes resolved as dataset coordinate axes and auxiliary coordinates. Derived
  datasets are read-only views and have no separate file storage.
- **Nodata.** TIFF tag 42113 (`GdalNodata`) is exposed as `_FillValue` and is
  excluded from masked reads and statistics. This is a GDAL GeoTIFF extension,
  not a requirement of the OGC GeoTIFF standard.
  Float16/float32 markers are rounded to storage precision for exact comparison;
  adjacent representable values remain valid. Wide integer markers are compared
  before f64 conversion. Attributes retain the original marker text.
- **No CRS.** A plain TIFF without a supported CRS still opens and reads its
  pixels, but exposes no latitude/longitude coordinates or CRS claim.
- **Read-only API.** Values, coordinates, attributes, and statistics can be
  read. Cell-edit validation rejects editing with an explicit HDF5/NetCDF-4
  only error.
- **EnMAP archive layers.** TIFF members use the same sample decoder and
  bounded reads as standalone files. Single-band layers retain `[line, sample]`;
  chunky and planar multiband layers preserve all channels as
  `[band, line, sample]` without truncating large planar images to one plane.
  Nodata masks and statistics use the same storage-precision and wide-integer
  rules. Non-top-left orientation and WhiteIsZero are rejected. Corrupt or
  unsupported members stop archive opening with the member name in the error
  instead of silently omitting the layer. This scope covers sample
  interpretation; it does not infer a layer's geolocation or spectral axes
  from nearby cube metadata. See the
  [central methodology reference](../../../docs/src/methodologies.md#enmap-envi-and-geotiff-rasters).

## Partial

- Only top-left TIFF orientation is accepted; mirrored or rotated orientation
  tags are not normalized.
- The geographic CRS scope is WGS 84 geographic, WGS 84 UTM zones, and WGS 84
  Transverse Mercator user-defined parameters. No datum transformation or
  arbitrary projected CRS support is provided.
- ModelPixelScaleTag/ModelTiepointTag interpretation covers the tested affine
  case without rotation. Rotated or sheared rasters are covered through
  ModelTransformationTag only when they use supported GeoKeys. Such transforms
  omit independent one-dimensional easting/northing axes while retaining
  per-pixel geographic coordinates.
- Compression tags are reported and common TIFF compression is delegated to
  the TIFF decoder, but H5Jive does not claim a complete compression matrix or
  lossless validation across every TIFF predictor or tile configuration. The
  conformance fixtures specifically exercise chunky and planar multiband and
  uncompressed rasters.
- TIFF metadata beyond the fields used by H5Jive is not surfaced as a full
  generic TIFF tag browser.

## Unsupported or out of scope

- Writing, editing, repairing, or validating general TIFF/GeoTIFF files.
- Full TIFF 6.0 tag, IFD, BigTIFF, palette, CMYK, JPEG-in-TIFF, tile-layout, or
  exotic compression coverage. BigTIFF magic detection is not a claim of
  complete BigTIFF support.
- Arbitrary projected or geographic CRSs, datum grids, vertical CRSs, geoid
  models, axis-order conversion beyond latitude/longitude output, and
  reprojection to another map projection.
- Full GeoTIFF validation or certification of third-party metadata. Passing the
  fixture suite does not mean every construct in a file is understood.

## Independent GDAL/libtiff verification

[`conformance/independent/gdal/run.py`](../../independent/gdal/run.py) generates
deterministic fixtures through the `raster_conformance_fixtures` example and
checks them with GDAL and libtiff command-line tools. For this catalog it uses
`gdalinfo -json`, `gdal_translate -of XYZ`, `tiffinfo`, and `tiffdump` to verify
driver recognition, dimensions, band types, band values, pixel-center
coordinates, geotransforms, CRS text, `AREA_OR_POINT`, nodata, and raw GeoTIFF
tag IDs. The adapter requires all four tools on `PATH`; on Linux CI they come
from `gdal-bin` and `libtiff-tools`. GDAL 3.6 or newer is required because the
shared adapter also verifies ENVI per-band scale/offset support.

```sh
python3 conformance/verify.py geotiff-1
```

This runs twenty-one named Rust checks plus the `gdal-json` adapter over five
GeoTIFF fixtures: `geotiff_geographic`, `geotiff_utm_multiband`,
`geotiff_transform`, `geotiff_transverse_mercator`, and `geotiff_no_crs`.
The same adapter run also covers the nine ENVI fixtures in the
[ENVI catalog](../envi-raster-1/README.md). Raw tool output and `summary.json`
are written under `conformance/results/independent-gdal/`. The verifier rejects
zero-point runs, unexpected failures, failed assertions, missing checker or
tool identities, and unreasoned limitations or skipped checks.

## Pinned references

- [OGC GeoTIFF Standard 1.1 (OGC 19-008r4)](https://docs.ogc.org/is/19-008r4/19-008r4.html),
  stored as [source/ogc-19-008r4.html](source/ogc-19-008r4.html).
- [TIFF Specification Revision 6.0](https://download.osgeo.org/libtiff/doc/TIFF6.pdf),
  stored as [source/tiff6.pdf](source/tiff6.pdf).

Both snapshots are pinned with retrieval dates and SHA-256 hashes in the
catalog. The GDAL nodata extension is linked to its GDAL documentation in the
catalog because it is an H5Jive interoperability boundary rather than an OGC
GeoTIFF requirement.
