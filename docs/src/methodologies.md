# Methodologies

The [independent workflow checks](../../conformance/independent/workflows/README.md)
compare actual native spectra/CSV with NumPy, EnMAP ENVI windows and centers
with GDAL, HCO PRISMA L1 VNIR/SWIR calibration and coordinates with pinned
prismaread functions, and calendars with cftime. Small independently generated
fixtures are mandatory; authorized real products add sampled-window evidence.
These checks change no source data, statistics or runtime defaults. Calendar
reference offsets and millisecond units are normalized within the source calendar.
See the linked methods for reference independence, orientation normalization,
Float32 tolerances and excluded workflows.

This page collects the user-visible scientific and presentation methods used by
H5Jive. Keep it as the shared reference for sampling, aggregation,
interpolation policy, visualization, and figure export. Settings named here are
the supported tuning points; method-specific plugin pages give the detailed
workflow.

## Principles

- Source values are read as stored, with CF packing applied when the format
  declares it. Fill and missing markers are excluded from derived calculations.
- Derived results and reduced-detail previews are labeled in the interface or
  output. H5Jive does not silently turn a preview into a new source file.
- Sampling and aggregation choices are explicit. Where a method can change
  statistics, the user can select the behavior or inspect the generated count.
- H5Jive does not interpolate, smooth, or gap-fill scientific values. Views may
  sample source positions or average visible cells to stay responsive, but
  those methods are described below and are not presented as observations.

## Numeric interpretation and missing values

Inspector numeric views and the Dataset value comparison plugin default to physical values
(`viewer.data.value_encoding = "physical"`): stored samples are decoded
as `stored * scale_factor + add_offset`. The Physical/Stored choice selects
the alternative stored representation. In plot views a two-segment control
always shows both Physical and Stored; the selected segment is highlighted and
clicking either segment selects it directly. It sits immediately above an
identical Linear/Log selector beside the color scale. The 1D, 2D, 3D, world-map,
and globe views share a fixed-width value/control panel. Its compiled
`gui_spacing.plot_value_panel_width` default is 107 logical pixels as a floor,
enlarged only when needed to fit both full labels of the wider segmented
control with the global button padding; it does not shrink with the canvas.
This replaces the old per-view legend fractions. Both selectors use the shared
GUI button theme. The control layout does not change numeric decoding, scale
defaults, samples, or derived statistics. In the Dataset value comparison
plugin the Physical/Stored selector appears when either selected dataset
declares CF packing and applies the selected encoding to both inputs.

Missing markers and explicit `valid_range`, `valid_min`, and `valid_max` limits
are recognized in stored space before decoding. Both `_FillValue` and every
entry of scalar or vector `missing_value` attributes are excluded from derived
calculations; NaN and infinities retain their separate display classes.
Malformed or conflicting validity metadata and nonscalar packing metadata are
rejected. The CF region API carries a separate boolean missing mask, and
statistics and dataset comparison use that mask so a valid decoded value equal to a stored fill marker
remains valid. Comparison arithmetic carries each sampled cell's authoritative
classification through differences, ratios, counts, quantiles, and recipe rendering;
it never reclassifies decoded numbers against stored sentinels. Missing operands
produce Fill. Zero denominators produce NaN. Nonfinite observations remain excluded:
if their arithmetic would produce a finite result it is classified NaN, otherwise
the actual arithmetic determines NaN or the infinity sign. Finite arithmetic
overflow is excluded and displayed with its computed infinity sign. Tables, profiles, heatmaps, volumes, and shared world/globe loading use the
explicit mask, including previews and derived ranges. Map plane caches retain
the mask; caches from the previous representation are invalidated. NaN and
infinities keep their separate display classes. CF region reads and
statistics compare signed and unsigned 64-bit markers and limits as integers
before converting values to f64. Returned values and derived arithmetic still
have f64 precision; exact missingness does not imply exact 64-bit arithmetic.
Exact copies and stored-value editing preserve the original stored representation.

NetCDF interpretation also applies the NUG type-specific default fill and
implicit validity limits when explicit limits are absent. Integer limits are
one step from the fill value; floating limits are two representable steps away.
Signed byte data without an explicit fill use the NUG all-values-valid
exception. Ordinary HDF5 datasets do not acquire these NetCDF defaults.

Gridded mosaics always calculate in physical space with the same packing and
missing-marker rules as masked reads. Invalid or nonfinite decoded values do
not contribute to the output value or `_count`. This includes every vector
missing marker, so correcting their exclusion can change mosaic means,
extremes, and counts compared with older exports. Native and time-series
exports now write decoded physical doubles, matching mosaic output. Packing is
applied exactly once, stored validity limits are transformed to physical double
attributes (with endpoints reversed for negative scale), and stale packing,
missing markers and `actual_range` are omitted. Source coordinates are decoded
before geographic selection and export. Differently packed products can be
combined when their physical units and quantity metadata agree. These encoding
rules are correctness invariants and have no user tuning switch. Wide integer
markers are compared before export conversion; valid integers not exactly
representable as doubles cause an error before publication, rather than silent
rounding.

All three modes exclude every explicit marker, out-of-range sample, and
applicable default fill; this can change derived statistics and output missing
counts. Bit-mask flag variables currently require an integer-preserving writer
and are rejected by double-valued subset export rather than emitting invalid
floating-point bit masks. Native and series exports automatically include ancillary and cell-measure
fields sharing the selected grid, preserve scalar CRS containers, rewrite links,
and validate retained references and dimension identities before publication.
Missing or unsupported dependency layouts stop the export with an error;
uncopied regular-axis bounds references are omitted. Series reject incompatible
relationship metadata and CRS definitions. Mosaics attach the generated count
field as ancillary data and omit source relationships invalidated by the new
grid. There is no automatic reprojection during subset export or categorical-flag aggregation. No quality
flag filtering or arbitrary-precision arithmetic is introduced. The shared decoding
implementation is `crates/data-source/src/numeric.rs`; read adapters are in
`lib.rs` and `subset/mod.rs`, and mosaic accumulation is in `subset/mosaic.rs`.

Subset exports declare `Conventions = "CF-1.13"` and write root `title` and
`history` attributes. H5Jive fills missing `standard_name` and canonical units
on generated latitude/longitude coordinates, adds `long_name` and
`units = "1"` to generated channel, scan-direction, source-index, row/column
count, and source-sample count helpers, and supplies time `standard_name` plus
`units_metadata = "leap_seconds: unknown"` when a standard, Gregorian,
proleptic Gregorian, or Julian calendar is used. A 4-D mosaic writes a
one-sample `time` coordinate representing the midpoint of the contributing
source time range, with a two-endpoint `time_bounds` variable; when no common
CF time coordinate is available it writes a dimensionless collapsed-layer
`time` coordinate instead. Native and series time coordinates retain source
units and calendar, and combined series normalize to seconds since 1970 in that
retained calendar. When copying source variable metadata, H5Jive omits a
placeholder `standard_name` whose trimmed value is empty or equals `unknown`
(case-insensitive), because CF requires a controlled-vocabulary standard name;
generated coordinates receive their canonical names instead. Other source
`standard_name` values are copied without validating them against the CF
Standard Name Table, so H5Jive does not certify arbitrary input attributes.

Subset exports also record reproducibility provenance in root attributes. The
output stores the H5Jive version, embedded source revision (with `-dirty` when
tracked files differ), a UTC ISO-8601 export timestamp, the export mode, the
selection bounds, date range, scan filter, and each originally requested
variable's path, shape, regular-grid status, time coordinate, and coordinate
metadata. Each source product is identified by canonical path, streaming
SHA-256 digest, and byte size. Combined-series exports record the series group
and dimension; mosaics record the method, sampling, resolution, configured
limits, and explicit channel selection. A matching `history` entry summarizes
the export identity. These attributes describe the inputs and settings used;
they do not validate the scientific correctness of arbitrary source metadata.
The implementation is `crates/data-source/src/subset/provenance.rs`.

The conformance evidence independently recomputes several of these claims from
committed real products using `ncdump` and the Python standard library. That
adapter checks source hashes, provenance, ERA5 and GridMET statistics, and
selected native, combined-series, and mosaic export arrays, but it is a scoped
regression baseline rather than NIST StRD certification. See
[Conformance and scientific assurance](conformance.md).

### Descriptive statistics and representability

Means and population variances (division by N, not N-1) use every valid finite
observation with equal per-observation weights. They are not area-weighted
geographic means. Ordinary Welford updates retain normal-range precision; a
scaled second-moment accumulator and overflow-safe mean updates handle extreme
finite magnitudes. Standard deviation is computed in a scaled representation
when variance cannot fit in `f64`. An unrepresentable variance is `None` and the
Statistics tab labels it `Unrepresentable in f64`; it is never clamped to a
plausible zero. Empty/all-missing data have no moments, and genuine constants
have zero spread. Source masks and counts remain exact; derived arithmetic has
`f64` precision.

Quartiles, percentiles, distribution and Tukey-outlier estimates use the existing
deterministic bounded reservoir governed by the statistics sample budget. They
are marked approximate when the population exceeds the reservoir; min/max and
moments still use the full valid population. Histogram counts scaled from the
sample are estimates and need not sum to an exact population count. Tukey
outliers are descriptive, not automatic measurement errors. Implementation:
`crates/data-source/src/statistics.rs` and `numeric/accumulation.rs`.

### Dataset manipulation and scientific metadata

`plugins.dataset_manipulation.mode = "physical"` and `.encoding = "physical"`
are the defaults. Scientific slices always retain native stored datatype and
samples, packing, missing/validity metadata, supported one-dimensional axis
coordinates and their two-endpoint bounds. Sliced bounds and coordinate paths
are rebuilt; NetCDF-managed links are not copied as dangling HDF5 references.
The output is HDF5, not a claim of a NetCDF data model. Applicable implicit
NetCDF fill/validity defaults become explicit in the HDF5 output. Stale
`actual_range` is omitted.

Physical arithmetic shares the strict comparison admission above, decodes once
after masking and writes double values. Missing operands, nonfinite operands,
zero denominators, and nonfinite arithmetic results become NaN. Stale packing,
validity limits and source `standard_name` are not copied to the derived result;
result units and supported coordinates are retained or rebuilt. Equal-unit sums
and differences retain that unit, products record the squared unit expression,
and admitted ratios use `1`. Valid wide integers that cannot be represented
exactly as doubles are refused before publication.

Raw index mode is an explicit unannotated-array operation. Its encoding choice
selects physical or stored numbers; it does not claim unit/coordinate/quantity
compatibility. Stored integer arithmetic without numeric metadata keeps checked
integer operations and rejects overflow. Raw slicing preserves all source bits
and omits scientific metadata deliberately. Unsupported auxiliary grids, CRS or
relationship dependencies are rejected in scientific mode with an explicit raw
alternative; they are not silently dropped. Outputs record operation, mode,
encoding, ranges, software revision, operand paths and source SHA-256 digests.
Staging and no-overwrite publication protect existing inputs and outputs.
Implementation: `crates/data-source/src/dataset_operations.rs` and
`dataset_operations/scientific.rs`. See [Plugin Lab](plugin-lab.md#dataset-manipulation).

## Coordinates and footprints

### Geolocation

Datasets are geolocated through CF-style `coordinates`, `bounds`, and `axis`
metadata, or through the format rules under `dataset_formats` in DIPL settings.
Generic NetCDF/CF coordinate discovery runs first, including dimension
coordinates with arbitrary names and explicit coordinate relationships. DIPL
provides fallback mappings for nonstandard layouts and supplies product-specific
scan rules and preview defaults; it does not replace valid generic coordinates.
CF time metadata also takes precedence over a configured fallback name.
Format `layouts` collections inherit the `dataset_layout` schema, including
the existing latitude/longitude defaults, optional bounds and time names,
`deduce_bounds = false`, and `default_time = 0`. Scan-mode ancestor groups use
string arrays; pixel flag codes use optional nonempty integer arrays and are
required when a flag variable is named. Forward and backward classes remain
disjoint. These settings change representation and validation, with the same
coordinate mappings, filtering, footprint inference, and derived statistics
for the same configured values. Implementation is in
`settings/runtime/schemas/dataset_format.dip`, `dataset_layout.dip`, and
`crates/h5jive/src/app/settings.rs`.

Calibration-site schemas require nonempty per-item `?url` metadata so the
displayed catalog attribution is available before loading sites. The citation
constraint does not alter site coordinates, search regions, or sampled data;
its schemas are `settings/runtime/schemas/pics.dip`, `pics_catalog.dip`, and
`calibration_site.dip`.

All CF latitude/longitude unit aliases are recognized. Rotated geographic and
projected axis standard names are excluded from ordinary geographic axes.
Projected grids are geolocated when a CF `grid_mapping` variable supplies a
Transverse Mercator or UTM definition, either as WKT (`crs_wkt`, `spatial_ref`,
or `wkt`) or as CF `grid_mapping_name` plus projection parameters, and the data
variable has 1D projected x/y axes (`projection_x_coordinate` /
`projection_y_coordinate`, `axis = X`/`Y`, or easting/northing names). Map and
globe views inverse-project cell centers and cell corners to longitude and
latitude. The supported projection family is Transverse Mercator, including
UTM, on the WGS 84 ellipsoid with no datum shift; other projections,
ellipsoid/datum transformations, and rotated grids are not transformed.
Projected axes must declare metre or kilometre units (including their singular
and plural US/UK spellings); x and y are normalized independently to metres.
CF false easting/northing use the units of the corresponding axis. Missing or
unsupported axis units disable projected geolocation. WKT definitions must use
metres and degrees, a WGS 84 datum/ensemble and ellipsoid, and the Greenwich
prime meridian. Other datums, units, nonzero datum shifts, and invalid ellipsoids
are rejected, without falling back from an unsupported WKT to CF parameters.
CF-only definitions without explicit Earth-shape metadata retain the WGS 84
default; explicit non-WGS84 metadata is rejected. This is bounded coordinate
normalization, not a general UDUNITS converter or datum transformation.
Subset discovery and export still require geographic latitude/longitude
coordinates, so projected variables are not offered as reprojected subset
choices. Coordinate conversion is driven by source metadata and always uses physical
coordinate values, independently of the Stored/Physical observation selector.
It does not change stored observations or source statistics. NetCDF dimensions
are matched by identity and HDF5 attached scales by object identity; both X/Y
spatial orders are supported. Plain HDF5 without scales needs explicit dimension
names or unique spatial lengths; ambiguous square grids are not guessed. The
existing leading-slice/trailing-channel layout remains required for 3D/4D maps.
Poder/Engsager sixth-order Transverse Mercator is provided by pinned pure-Rust
`proj4rs` 0.3.1, with no native PROJ dependency or datum transformation.
Independent pyproj 3.8.0 / PROJ 9.8.1 reference coordinates cover both directions,
high latitudes, nonzero origins and meridian offsets up to 27 degrees. Named
tests require 1 micrometre in projected coordinates and 2e-11 degrees in
geographic coordinates at those reference samples. This is sampled validation,
not a universal accuracy certification. Non-finite results and coordinates
outside the algorithm's numerical domain are rejected.
References resolve explicit paths or the closest containing/ancestor group;
dimension-aware lateral lookup is not implemented. Legacy format-specific
coordinate-name heuristics remain available. Main implementation:
`crates/data-source/src/cf/mod.rs`, `crates/data-source/src/crs.rs`, and
`crates/data-source/src/geolocation.rs`; projected map loading is in
`crates/h5jive/src/core/geospatial.rs`.

### PRISMA L1 products

PRISMA L1 opens either as an extracted `.he5` file or as a ZIP containing one
HE5 member. Both expose the same read-only normalized views under
`/PRISMA/{HCO,HRC}/{VNIR,SWIR}/data` and `/PRISMA/{PCO,PRC}/PAN/data`.
The original HDF-EOS5 hierarchy is also listed by default. L2 interpretation is
not implemented by this adapter; an unrecognized direct HE5 remains a generic
HDF5 input, without a PRISMA calibration claim.

The hyperspectral source layout `[line, band, sample]` is read in bounded
regions as `[band, line, sample]`. Native lines and samples retain their order;
there is no flip, transpose of the spatial grid, interpolation or reprojection.
Zero-wavelength slots are unacquired and omitted from the normalized view;
acquired positive wavelengths are sorted in ascending nm, carrying their FWHM,
samples and normalized quality arrays through the same permutation. Duplicate,
negative or nonfinite centers are rejected. The sibling `source_band` vector
records the one-based original HE5 band index. Native arrays retain all original
slots. Statistics on a normalized view therefore include only its acquired
bands; native source statistics still include the complete stored array.
Spectrum CSV band indices refer to the normalized source view; use `source_band`
when matching them back to the original HE5 band axis.

**Stored** reads unchanged DN in the selected order. **Physical** uses the
root L1 parameters exactly once: `DN / ScaleFactor - Offset`, separately for
VNIR, SWIR and PAN, with radiance units `W/m^2/sr/um`. This follows the
[CNR-IREA prismaread L1 interpretation](https://rdrr.io/github/IREA-CNR-MI/prismaread/src/R/pr_create_vnir.R).
Declared missing markers and validity remain in stored space. Zero DN is not
automatically missing. Error/quality codes are available separately and do not
automatically mask radiance; atmospheric correction, quality-code policies and
reflectance conversion are not implemented. Shared RGB uses its usual radiance
quicklook stretch and transfer; those display transforms do not change samples
or statistics.

Each detector/swath uses its own supplied two-dimensional latitude/longitude
centers. Missing or incompatible coordinate arrays leave the image readable
without a geographic claim. Map, globe and native-spectrum selection share these
coordinates. With `viewer.products.prisma.infer_footprints = true` (the explicit
runtime product default), normalized views also expose estimated
`latitude_bounds`/`longitude_bounds` arrays of shape `[line, sample, 4]`.
Their corners are top-left, top-right, bottom-right, bottom-left in native
row/sample space. The native center arrays are unchanged. Shared vertices use
bilinear latitude and locally unwrapped longitude at half-index positions;
outer vertices use one-sided half-cell extrapolation. Longitude is normalized
back to [-180,180), so a date-line crossing never averages through Greenwich.
This estimates the grid cells represented by adjacent centers, not the supplied
instrument field of view, an orthorectification or a terrain model.

Every source stencil must have finite, nonmissing, valid geographic coordinates,
a nondegenerate convex arrangement, and adjacent-center separations no greater
than `viewer.products.prisma.footprint_max_spacing` (default 1000 m). This guard
uses spherical distance with the WGS84 semi-major radius. Estimated quadrilaterals
must be convex and contain their source center. Missing, folded, discontinuous
or degenerate neighborhoods have all four corners missing; grids smaller than
two centers in either direction remain center-only. An aggregated display block
is unbounded when any constituent estimated footprint is invalid, so a valid
outer perimeter cannot hide an internal geolocation gap. Shapes, masks, edge
values and shared vertices are identical for independent, paired, partial and
tiled reads. A reader-local LRU retains up to
`viewer.products.prisma.footprint_cache_tiles` tiles (default 32, compiled cap
256), each up to 64 by 64 source pixels and about 256 KiB. Cache sizing changes
storage reuse only; workers inherit the opening source's inference policy,
spacing limit and cache budget until all readers close.

The same scalar/RGB map/globe footprint rendering, mean aggregation and visible
window refinement used for EnMAP consumes these arrays. Reduced display cells
therefore use the existing bounded arithmetic means instead of sparse center
sampling. Source arrays and source statistics do not change. Center-based native
spectrum selections continue to use actual source centers. Footprint-based
coverage or area weights, when requested by other supported workflows, use the
estimated cells and consequently inherit their approximation. Bounds metadata
records `boundary_status = estimated`, `bounds_method = center_grid_bilinear_v1`,
source coordinate paths and corner order; the Coordinates tab identifies them
as derived. Disabling inference restores center-only geographic display.

No shared detector grid, spacecraft ephemeris, scanner plane or Sun geometry is
inferred. Cross-cube RGB uses the shared full coordinate comparison and rejects
unequal grids. There is no VNIR/SWIR joining, pan sharpening, bowtie correction,
resampling of radiance, synthetic replacement of source centers or L2 coordinate
substitution.

`settings/runtime/products.dip` and `schemas/products.dip` expose
`viewer.products.prisma.hco`, `.hrc`, `.pco`, `.prc`, `.show_quality` and
`.show_native`, all true by default. These affect browser listing after reopen;
explicit paths still read the same values. `viewer.products.enmap.show_quality`
(default true) similarly lists or hides EnMAP TIFF quality layers. Shared
`viewer.rgb`, `rgb_presets`, `viewer.spectrum`, `viewer.data.value_encoding`,
map/globe sampling and tree budgets keep their existing meanings. Calibration,
axis order and source wavelengths follow product metadata rather than tunable
formulas. `viewer.products.prisma.chunk_cache` sets the decoded HDF5
chunk-cache byte count per dataset (default 536870912, 512 MiB; compiled ceiling
1 GiB). Some L1 products store each entire VNIR/SWIR cube as one compressed
chunk (132/346 MB in the inspected layout); the generic 16 MiB cache then
repeatedly decompresses that chunk for RGB overview rows. The PRISMA native
reader retains large decoded chunks instead. This changes neither samples,
sampling populations nor statistics. The opening reader's budget is shared with
worker reopens for ZIP and HE5; close all readers before changing the budget.
Lower budgets save memory but can greatly slow small reads when a source chunk
cannot fit. The limit is per dataset, not a process-wide memory bound. There is
no new band resampling or on-disk cube duplication. ZIP extraction uses `TempWorkspace`, shared by file identity while
readers are alive and removed after the last closes; changed bundles are
prepared anew. The compiled extraction ceiling is 64 GiB per HE5 member.

Implementation: `crates/data-source/src/products/prisma.rs`,
`crates/data-source/src/raster/center_bounds.rs`, the common `File` routing, and the shared RGB, geolocation and spectrum implementations.
The [scoped PRISMA contract](../../conformance/scientific/prisma-l1/README.md)
records named deterministic tests and pinned interpretation references. It is
not certification against the complete ASI or HDF-EOS specifications.

### EnMAP, ENVI, and GeoTIFF rasters

Standalone ENVI rasters, GeoTIFF images, and cubes inside EnMAP ZIP archives
open as read-only datasets alongside HDF5 and NetCDF. Standalone single-band
rasters use the shape `[line, sample]`; multiband rasters and EnMAP cubes use
`[band, line, sample]`. Pixel centers and four-corner bounds are generated from
the recognized georeference. The four bound corners are ordered upper-left,
upper-right, lower-right, lower-left. When no supported georeference is
present, the raster still opens and reads its pixels without map or globe
geolocation.

Each raster root separates the native raster array under `data` from a virtual
sibling group named `Derived` (path `/.../derived`). The group is present only
when at least one reconstructed array exists, and its datasets are read-only
views generated from source metadata rather than stored in the file. Depending
on the metadata, it contains latitude/longitude centers and four-corner bounds,
projected easting/northing axes, and wavelength/FWHM vectors. Independent
one-dimensional projected axes are omitted for rotated or sheared affine
transforms because independent axes cannot represent the transform, while
per-pixel geographic coordinates remain available. Axis-aligned projected axes
and spectral vectors are exposed as dataset coordinate axes. The **Coordinates**
tab lists these and other native or derived auxiliary coordinates with their
role, shape, units, bounds, and CRS. Derivation does not alter the native raster
values or statistics, and it has no DIP tuning controls.
The backend supplies coordinate provenance: stored HDF5/NetCDF arrays remain
native even when their parent group is named `derived`.

When virtual latitude/longitude centers or four-corner bounds are requested as
a pair for the same raster, the backend evaluates the georeference once per
point or corner and returns both regions from that traversal. Values, shapes,
validity masks, and fill handling match independent masked reads. Non-paired
requests, non-raster backends, and mismatched coordinate paths fall back to
independent reads. This is a read-path optimization only and does not change
derivation, provenance, or statistics.

ENVI inputs are detected from a `.hdr` sidecar or a matching `.bsq`, `.bil`,
`.bip`, `.dat`, `.img`, `.raw`, or `.bin` data file with the same stem. The
header interleave controls BSQ, BIL, or BIP ordering; `byte order` selects
little- or big-endian decoding; and `header offset` skips leading bytes. Data
types 1, 2, 3, 4, 5, 12, 13, 14, and 15 are decoded to f64. `data ignore value`
is exposed as `_FillValue` and excluded from statistics and masked reads.
Floating markers are rounded to the stored sample precision before exact
comparison; adjacent representable values remain valid. Signed and unsigned
64-bit integer markers are compared before conversion to f64. Attribute text
retains the original marker spelling. These rules also apply to GeoTIFF nodata.
When a header supplies `data gain values` or `data offset values` lists with
one finite value per band, Physical encoding decodes each band as
`stored * gain + offset`; Stored encoding keeps the raw samples. The ignore
value is matched against the stored sample before calibration, so fill remains
masked and does not turn into a calibrated value. The gain and offset lists are
also exposed in dataset attributes. This calibration path is shared by
standalone ENVI rasters and EnMAP cubes and is used by physical reads, derived
recipes, statistics, RGB, map, and globe views.
`map info` recognizes Geographic Lat/Lon and UTM, including the one-based
reference pixel. Other projected map-info forms are georeferenced only when
`coordinate system string` contains a supported Transverse Mercator WKT;
`Arbitrary` map info remains non-geographic. Rotated ENVI map info is not
interpreted. When `wavelength` and `fwhm` lists match the band count, their
vectors are exposed under `Derived` with the declared `wavelength units`
normalized for display; mismatched lists are omitted.
The WGS 84 datum spelling `D_WGS_1984` from the pinned NV5 reference is accepted
in geographic and supported projected WKT. Other datums, non-metre/degree
units, and conflicting WKT remain unsupported; no datum conversion is added.

EnMAP ZIP archives use the same ENVI cube interpretation for their `.hdr` and
BSQ members, including nodata masks, storage-precision marker matching, and
exact 64-bit integer marker classification before conversion to f64. Archives
retain the leading band dimension even for single-band cubes. Wavelengths with
no declared unit keep the format-specific defaults: nm for EnMAP headers and
micrometres for standalone ENVI headers. `metadata.xml` supplies wavelength/FWHM
vectors and product units. Recognized image quantity declarations and processing
levels supply descriptive `long_name` metadata: **TOA radiance (L1B)**,
**Geometrically corrected TOA radiance (L1C)**, and **Surface reflectance (L2A)**.
The original dataset name and `/.../data` object path remain unchanged.
Prepared descriptions label the tree entries and feed figure labels
and tree metadata tooltips. `viewer.labels.show_long_name` (default `true`)
controls descriptions in the tree and value labels; `show_value_units` and
`tree_metadata_tooltips` retain their existing roles. Unrecognized quantities
stay generic, and a conflicting level does not qualify the declared quantity.
The explicit XML phrase `absolute value of surface reflectance` supplies unity
units (`1`); this is a dimensionless ratio, and shared labels omit the unity unit.
Explicit units such as `%` remain as declared. This metadata correction does
not rescale samples, reapply calibration, alter masks or statistics, or perform
atmospheric correction. Calibration still uses header gains and offsets; an
XML-only gain/offset fallback is not implemented. Reference:
[EnMAP product specification, issue 1.9, Table 4-1](https://www.enmap.org/data/doc/EN-PCV-ICD-2009-2_HSI_Product_Specification_Level1_Level2.pdf).
A four-point product bounding polygon is used as a geographic fallback when a
cube has no supported `map info`. This is an approximate, bilinearly reconstructed
preview footprint, not per-detector geolocation or orthorectification. Its
provenance is exposed in the cube's `geolocation_method` attribute. A shared
product polygon cannot establish VNIR/SWIR pixel registration: independent
sensor-grid cubes such as EnMAP L1B remain separate for spectral discovery and
cross-cube RGB products are rejected without supported map georeferencing.
Single-detector composites remain available. Registered
L1C/L2A cubes can supply the cross-spectral Moisture False Color preset; H5Jive
does not apply RPC orthorectification, detector shifts, or a guessed pixel
offset to L1B images. The
[EnMAP L1C ATBD, issue 1.7, section 4.5](https://www.enmap.org/data/doc/EN-PCV-TN-5006_Level_1C_Processor_Geometric_Correction.pdf)
describes the independent orthorectification and subsequent co-registration
performed by that processor. H5Jive does not reproduce those processing steps.

TIFF members in EnMAP archives share the standalone TIFF sample decoder and
bounded pixel reads. Single-band layers retain `[line, sample]`; chunky and
planar multiband layers expose `[band, line, sample]` with bands separated
without changing sample values. All planes are decoded even when a planar image
exceeds the TIFF decoder's default single-allocation buffer, so large masks are
not truncated to their first plane. GDAL nodata markers are exposed as
`_FillValue` and excluded from statistics with the same storage-precision and
exact integer mask rules as standalone TIFFs. Only top-left orientation is
accepted, and WhiteIsZero is rejected before its display normalization can
change scientific values. An unreadable or unsupported TIFF member fails
archive opening with the member name in the error; layers are not silently
omitted. These layers do not inherit cube geolocation or wavelength metadata.
Their interpretation comes from the source TIFF, with no interpolation or DIP
tuning choices.

GeoTIFF georeferencing uses `ModelPixelScaleTag` together with
`ModelTiepointTag`, or `ModelTransformationTag` for rotated or sheared
transforms. GeoKeys recognize WGS 84 geographic (`GeographicTypeGeoKey`
4326/4979 with degree angular units), WGS 84 UTM (`ProjectedCSTypeGeoKey`
32601-32660 and 32701-32760), and WGS 84 Transverse Mercator definitions with
GeoKey parameters. `GTRasterTypeGeoKey` selects pixel-is-area or
pixel-is-point treatment for centers and corners. `GdalNodata` becomes
`_FillValue`. Only top-left TIFF orientation is accepted. TIFFs without a
supported CRS still open and read their pixels but expose no geographic
coordinates. WhiteIsZero photometric interpretation is rejected because the
TIFF decoder would alter the stored samples. No datum transformation is
performed. GeoTIFF integer sample types from 8 to 64 bits and floating-point
16/32/64-bit samples are decoded to f64.

None of these raster backends has DIP tuning settings; source metadata
determines the interpretation. Main implementation:
`crates/data-source/src/backends/envi/`,
`crates/data-source/src/backends/geotiff/`,
`crates/data-source/src/products/enmap/`,
`crates/data-source/src/raster.rs`, and
`crates/data-source/src/geolocation.rs`; the auxiliary coordinate table is in
`crates/h5jive/src/app/inspector/details/coordinates.rs`.
Shared TIFF decoding, nodata masks, and bounded sample reads are in
`crates/data-source/src/backends/geotiff/pixels.rs`.
ENVI, GeoTIFF, and EnMAP use the same path-based metadata catalog and bounded
coordinate/bounds iteration in `crates/data-source/src/raster/catalog.rs`.
The adapters still supply their own affine or approximate polygon coordinates;
this shared routing does not change interpolation, sampling, or statistics.

### Time coordinates and date filtering

Native and combined-series subset date filters interpret numeric CF time using
the declared calendar, with `standard` as the default. Supported calendars are
standard/Gregorian, proleptic Gregorian, Julian, noleap/365-day,
all-leap/366-day, and 360-day. Standard calendar arithmetic observes the 1582
Gregorian reform. Date limits are inclusive source-calendar dates, including
February 30 in a 360-day calendar. Combined series retain that calendar when
converting units to seconds since 1970; these are calendar-relative seconds,
not Unix timestamps for model calendars.
Reference datetimes accept an explicit `Z` or signed hour/hour:minute timezone
offset (hours 0–23, minutes 0–59). The offset is subtracted from the reference
epoch once using source-calendar arithmetic; no timezone database or daylight-saving
rules are inferred. Timezone offsets require an explicit reference time.
`ms`, `millisecond`, and `milliseconds` inputs scale to seconds before decoding,
including fractional and negative offsets. Existing seconds/minutes/hours/days
and supported 360-day integer-month behavior are retained. Malformed timezone
syntax, nonfinite values and unsupported calendars are errors. These source
metadata rules have no runtime tuning setting. Implementation: `crates/data-source/src/cf/time.rs`.

Unknown calendars are rejected when time interpretation is needed. UTC/TAI,
`none`, custom explicit calendars, leap-second interpretation, and complete
UDUNITS support are not implemented. Date filtering applies packing and missing
rules before comparisons and rejects missing time samples. Combined series
currently require strictly increasing per-product time. There is no calendar
conversion, interpolation, or averaging. Source metadata determines calendar
semantics; these correctness rules have no tuning settings. The existing date
filter is the user selection. Main implementation:
`crates/data-source/src/cf/time.rs`, `subset/mod.rs`, and `subset/series.rs`.

The regression evidence and remaining CF work are indexed under
[Conformance and scientific assurance](conformance.md). Exports declare
CF-1.13 and are independently checked with the pinned IOOS `cf:1.12` suite,
which is the latest available upstream suite rather than a CF 1.13 validator;
its documented limitations and the remaining certification boundary are
recorded there.

### Pixel corner bounds

When a format supplies four-corner latitude and longitude bounds, the world map,
globe, and gridded mosaic use those corners as the sample footprint. Corner
values must be finite and latitudes must be within -90 to 90 degrees. A sample
with invalid corner data falls back to its coordinate center.

For supported projected grids, declared numeric X/Y interval bounds take
precedence. Their shapes and NetCDF dimension identities must match the
coordinate; missing/invalid endpoints or intervals excluding their center
produce errors rather than an invented replacement. Native footprints retain
gaps and overlaps. Reduced displays use point sampling for disconnected or
overlapping cells, retaining each sampled native footprint; only contiguous
interval grids can be combined into rectangular display cells. If no bounds
are declared, centers render as points by default. Per-format/layout
`deduce_bounds = true` explicitly permits midpoint inference from monotonic
projected axes: interior edges are halfway between neighbors, and outer edges
extend half a spacing. Non-monotonic or duplicate axes cannot be inferred. All
four corners are inverse-projected. Projected midpoint inference uses the same
planar half-cell edge arithmetic as regular-grid deduction
(`crates/data-source/src/axis_edges.rs`), without longitude wrapping or a
latitude clamp. These are display methods; statistics and
subset export retain their existing methods.

The metadata bounds editor accepts two endpoints for 1D coordinates and at
least three vertices for multidimensional coordinates, with the same actual
NetCDF dimension identities as the coordinate. This editing support does not
add arbitrary-polygon rendering: geographic footprints still use quadrilaterals.
The validation is in `crates/data-source/src/metadata.rs` and `cf/dimensions.rs`.

### Deduced regular-grid bounds

For a regular grid with monotonic 1D latitude and longitude axes, half-cell edges
are deduced when the matching format rule sets `deduce_bounds = true`:

- Interior cell edges are midway between adjacent coordinate centers.
- Outer edges extend half a cell spacing beyond the first and last centers.
- Longitude is adjusted across the antimeridian before edges are deduced.
- Non-monotonic, duplicate, or non-finite axes produce no deduced footprint.

The numeric half-cell edge arithmetic is shared by gridded mosaics and the core
geographic and projected-grid helpers in `crates/data-source/src/axis_edges.rs`.
Callers retain the decision to infer footprints (`deduce_bounds` for regular
grids and the explicit projected-grid opt-in). The shared helper validates
finite, strictly monotonic centers, computes interior midpoints and half-spacing
outer extrapolation, unwraps consecutive longitudes into `[-180, 180]` before
inference, and rejects latitude edges outside `[-90, 90]`. This consolidation
changes no coordinates, footprints, or statistics.

Explicit corner bounds take precedence over deduced edges. If neither is
available, sampling falls back to pixel centers.

### Initial table and 2D slice axes

When a numeric dataset opens, H5Jive first discovers its spatial row and column
dimensions instead of assuming that the leading dimensions are the display
plane. Discovery uses, in order:

1. Projected geolocation axes (`y` maps to rows and `x` to columns).
2. Geographic latitude and longitude variables that match the dataset's
   dimension axes.
3. Coordinate-axis metadata: CF geographic units or `standard_name`
   (`latitude`/`longitude`), projected axis metadata
   (`projection_x_coordinate`, `projection_y_coordinate`, explicit `axis = X`/
   `Y`, or easting/northing names), and generic `x`/`y` names only when the
   dataset already has geolocation.
4. Two-dimensional latitude/longitude coordinate shapes matched against the
   dataset shape, preferring the spatial pair for the rank, followed by an
   unambiguous one-dimensional coordinate-length fallback.

The resulting spatial pair takes precedence over the leading-time fallback used
by the table and 2D slice, so a `[band, row, column]` cube opens on its spatial
grid. If no valid spatial pair is found, a leading time axis pins time and
displays the next two dimensions as before; otherwise the leading two axes are
used. The 2D heatmap promotes a single remaining dimension into the row axis.
These are initial presentation defaults only: manual row/column selections
override them, no data or coordinate values are transformed, and statistics are
unaffected. Main implementations: `File::spatial_axes` and
`discover_spatial_axes` in `crates/data-source/src/geolocation.rs`,
`TableSlice::with_default_axes` and `TableSlice::for_heatmap_with_axes` in
`crates/h5jive/src/core/model.rs`, and `App::refresh_selected_view` in
`crates/h5jive/src/app/inspector/jobs.rs`.

## Sampling and aggregation

### Gridded mosaic

The spatiotemporal subset plugin writes one target grid per selected variable.
`Pixel mapping` controls how a source sample reaches target cells.

**Footprint overlap** is the default. Each valid source footprint contributes to
every target cell it overlaps. Coordinate centers, explicit corner bounds, and
inferred regular-grid edges are decoded with each variable's own packing and
stored-space validity metadata. Regular-grid edge deduction requires explicit
`deduce_bounds = true` in its geolocation rule; it remains disabled by default.
Unsupported layouts or absent geometry cause an actionable error. Native NetCDF
dimension identities must match the coordinate and bounds axes. Plain HDF5
products without native dimension bindings use their explicit coordinate paths
and configured axis order; NetCDF's generated `phony_dim` IDs do not define
cross-group dimension identity for those products.

Clipping uses convex polygons whose edges are straight in longitude/latitude.
Weights are overlap areas on the unit sphere: the cosine-latitude area element
is integrated analytically around the clipped polygon. There is no polar cosine
clamp. This is exact for that spherical, straight-coordinate-edge model up to
floating-point error; it is **not** ellipsoidal or great-circle polygon
intersection. Closed-form rectangle cases (including polar cells) and independent
numerical triangle integration are regression references; no universal geometry
accuracy bound is claimed. Dateline footprints split across the periodic domain,
including partial terminal target cells, without duplicate contribution counts.

Invalid or missing individual footprints are excluded and counted; valid
footprints outside the selection contribute nothing. A source with no usable
geometry is refused. Unsupported/time-varying layouts, malformed polygons, or a
footprint exceeding the compiled 16,384 candidate-cell ceiling never switch to
center sampling. Resource-limit errors suggest a coarser resolution or an explicit
Pixel centers selection. Exclusion counts and the actual weighting model are
recorded in output attributes, and invalid exclusions appear in the completion
notice. These corrections can change previously exported mosaics: regenerate
products that used packed coordinates/bounds or the old implicit center fallback.

**Pixel centers** assigns each source sample to exactly one target cell. It is
faster and matches traditional nearest-cell binning, but a target grid finer
than the source spacing can leave empty cells.

The mosaic method then chooses how contributions become a cell value:

- `Mean` uses a positive-area weighted online mean in footprint mode and an
  equal-per-observation mean in center mode. Convex updates avoid overflowing
  unnormalized weighted sums. Nonfinite/invalid contributions are excluded;
  unrepresentable weight sums and overflowing contribution counts are errors.
  This is an intensive-quantity mean, not conservative remapping of cell totals.
- `Newest` and `Oldest` select by product order and, within a product, by CF time.
- `Minimum` and `Maximum` select the value extreme among valid contributions.

For 4D variables, every spectral channel is mosaicked separately; the channel
window only limits which channels are read and written. The companion `_count`
field records valid contributions per cell. With footprint overlap, one source
pixel can contribute to several cells, so counts are per-cell contributions,
not a global count of independent observations.

Where a product supplies a scan flag, the scan-direction filter masks source
pixels before accumulation. Use one scan direction for statistics and
aggregated quantities; mixing forward and backward pixels can bias means and
counts.

Grid size is bounded by `plugins.spatiotemporal_subset.mosaic_max_cells` and
`plugins.spatiotemporal_subset.mosaic_max_values`. These are memory safety
ceilings, not scientific thresholds.

### Bounded dataset traversal

Full-dataset statistics, dataset value comparison, dataset slice/arithmetic
operations, Find / Replace scans, and fill/marker rewrites traverse datasets
through the checked helpers in `crates/data-source/src/traversal.rs`. Tile
traversal partitions a shape into row-major tiles bounded by the caller's
element budget; row-chunk traversal walks the trailing axis in fixed-size
chunks and invokes a per-row hook before each row, including zero-width rows
where no values are read. Dimension products and row counts are overflow
checked, and scalar shapes are visited once. Callers retain their typed reads,
writes, masks, missing-value policies, and progress accounting, and cancellation
is checked at tile and row boundaries. Traversal order, chunk boundaries,
numeric results, and existing memory ceilings are unchanged.

### Map and globe display

Geolocated three- and four-dimensional datasets open on one spatial plane.
The leading non-spatial axis (for example time, wavelength, band, or level) is
reduced to one slice, and a 4D array also pins its fourth channel axis. Map and
globe use their own `pinned_default` setting (`start`, `middle`, or `end`;
default `middle`) for these initial indexes. A positive per-format or
per-layout `default_time` overrides the leading-axis choice with an explicit
one-based index. The slice-control label comes from dataset axis metadata, and
setting that slider to `0` explicitly loads every leading-axis slice, sharing
the display point budget across them. Auto-fit is controlled by
`viewer.views.world_map.auto_fit` and `viewer.views.globe.auto_fit` (both `true`
by default): it frames the selected observations and footprints when a dataset
opens or **Center** is clicked, while manual pan, rotation, or zoom cancels a
pending fit. Because the flat map has a fixed seam at +/-180 degrees, a dataset
whose fitted extent crosses that seam uses the full world view so both sides
remain visible; the globe retains its compact wrapped extent. Global or antipodal
observations with no unique spherical mean still receive a conservative extent
fit; no physical centroid is inferred from cancellation of spherical vectors. The flat map allows zoom up to
`viewer.views.world_map.max_zoom` (4096 by default) and the globe up to
`viewer.views.globe.zoom_max` (1024 by default).

The AVUELO screenshot project overrides these maxima to 96 for the flat map
and 48 for the globe in `benchmarks/avuelo/camera.dip`. Auto-fit centers the
product within a wider regional view, keeping its RGB tile visible alongside
surrounding coastlines and terrain. These scene-specific camera limits use
the bundled Earth texture and the existing adaptive preview policy. Framing
can change the displayed geographic extent and adaptive detail; stored data,
derived statistics, and benchmark measurements are unaffected. See the
[AVUELO capture record](../../benchmarks/avuelo/README.md).

That screenshot project also includes scalar reflectance slices pinned to
source wavelength index 35 (648.8824 nm) and 62 (850.4264 nm), plus a 3D
preview of the wavelength/northing/easting cube. The wavelength axis is
spectral rather than elevation. `benchmarks/avuelo/reflectance.dip` fixes
their linear color interval to 0–1, with out-of-range values saturated only
for display, fill cells hidden, and the active data-color profile retained.
The 3D scene uses the existing bounded adaptive voxel preview, isometric
camera, and opacity 0.85. These scene choices change presentation; they do
not alter source values, derived statistics, or the timed read selections.

The map and globe use the bundled 4096 × 2048 Natural Earth II shaded-relief
texture by default. An optional user-supplied equirectangular 2:1 image can
replace it over the visible view at high magnification through
`viewer.views.earth_background`. Supported local formats are PNG, JPEG, BMP,
and TIFF. `enabled` (default `true`) controls whether the configured image is
used; disabling it keeps the image cached but displays only the bundled
texture. The path may be absolute, start with `~`, or resolve relative to the
user home folder. On a background worker, H5Jive computes the visible
longitude/latitude window, adds `detail_buffer` (0.25 of the visible span on
each side by default), expands it to at least 256 output pixels, and decodes
only the source-pixel rectangle covering that window. For equirectangular
RGB/RGBA striped TIFFs, including the 21600 × 10800 Natural Earth II raster,
only the required TIFF strips are read. Other formats and unsupported TIFF
layouts use a whole-image decode fallback whose transient allocation budget is
2 GiB. The region is decimated to at most twice the output size and resampled
with a triangle filter to match the display's physical pixel density; it is
capped at `max_width` (8192 pixels by default) and the GPU's maximum 2D texture
dimension, then drawn over the bundled texture. A region is requested only when
the view needs more pixels per degree than the bundled texture provides.
The globe uses a shared longitude/latitude triangle grid, split at detail
boundaries and restricted to a conservative visible spherical cap (including
polar and date-line views). Grid spacing decreases with projected globe radius
to bound geometric interpolation error to
`viewer.views.globe.texture_error` (0.5 px by default; selectable 0.1 to 4 px).
The bound is `R * (d_lon + d_lat)^2 / 8`, with angles in
radians; viewport pixel density is included. Projection arithmetic uses doubles
until final screen vertices. Base and detail patches share grid edges. This
controls geometric alignment, not the cartographic resolution or accuracy of
the Earth raster. It does not change data values or statistics.
Existing regions are reused while they cover the view at sufficient resolution,
so panning reloads only after leaving the buffered region. Below `map_zoom`
(8 by default), below `globe_zoom` (2 by default), while a region is loading,
or after an error, the bundled texture remains visible. Sources up to
21600 × 10800 pixels are accepted. Non-equirectangular, oversized, over-budget,
unreadable, or unsupported images produce an error notice and leave the bundled
texture active. When no
local path is configured, crossing the threshold opens a one-time prompt. The
user can request the public-domain Natural Earth II 1:10m TIFF from the
configured `download_url` only by confirming the prompt or choosing
**Appearance > Download high-resolution Earth background...**. H5Jive downloads the ZIP
with `curl` on a cancellable background worker, extracts the largest TIFF entry
into `settings/user/.cache/earth_background/`, validates its equirectangular 2:1
dimensions, and saves the resulting path in `settings/user/overrides.dip` with
`enabled = true`. Once the image is available, the same Appearance menu entry
becomes a checkable **High-resolution Earth background** switch that saves
`enabled` without deleting the cached image.
Cache identity includes a SHA-256 digest of the complete configured URL, including
host, directories and query parameters; old filename-only entries are not
trusted for a new selection. Cached images are reused without downloading again, and any download or
extraction failure reports an error and leaves the bundled texture active.
Background texture choice affects presentation only and does not change derived
dataset statistics. The textures use one mip level; the bundled texture covers
the whole world, and high-resolution regions are drawn only at or above their
zoom threshold rather than being minified globally. Background decoding and
detail planning live in `rendering/earth.rs`, GPU texture registration in
`rendering/textures.rs`, and download/cache policy and app lifecycle in
`app/geo_texture.rs`.

Map and globe rendering loads data in two tiers. A whole-dataset overview is
requested first at `min(max_points, map_render_max_points)` and supplies the
automatic flat-map fit, globe centering, and automatic **Full** colorbar range
so those do not jump as finer data arrives. Once the overview is available, its
recorded source cells translate the visible geographic rectangle into a
conservative source window, and a detail load covers only that window. This
window selection is uniform for projected grids, regular latitude/longitude
grids, and curvilinear swaths when the overview has complete block footprints.
Sampled centers and individual native-pixel footprints do not bound omitted
source cells. If a sampled overview lacks aggregated block footprints, has any
block without a footprint, or omits leading-axis slices, H5Jive retains the full
source window instead of estimating coverage from those samples. This is a
conservative display fallback, not footprint inference or interpolation.
Detail replaces the overview as the view zooms
in, and zooming back out returns to the overview while the corresponding detail
loads. A detail request is never started before an overview exists.

When the map is zoomed out, reduced detail groups neighboring bounded pixels
into display cells. Each cell uses the arithmetic mean of finite, non-missing
source values and the block's outer corners; this is not an area-weighted mean.
Datasets without bounds use point sampling. Zooming in loads finer detail and
returns to native samples when the visible window is fully sampled.
`viewer.views.world_map.max_points` (30,000 by default) sets the base display
budget and the whole-dataset overview budget; `zoom_detail_factor` (4 by
default) controls its growth as zoom doubles. Adaptive and Fixed budgets are
applied to the native sample count of the visible source window rather than
every unselected leading-axis slice or the entire dataset. Both settings apply
to map and globe.
Adaptive detail is also bounded by screen coverage. The
`viewer.views.world_map.screen_samples` setting (4 by default, selectable 1–16)
sets the maximum display samples per output pixel. H5Jive estimates the screen
area covered by the visible data by projecting the overview footprints that
intersect the visible source window, clipping them to the figure viewport,
summing their areas (sampling at most 4096 overview cells and scaling by the
sampling stride), and using the full viewport when no footprints are available.
The screen sample budget is the ceiling of that area multiplied by
`screen_samples`, rounded up to a power of two so panning does not flicker
between budgets, and bounded by the compiled `map_render_max_points` ceiling.
The adaptive sample budget is the minimum of the zoom budget and this screen
budget. This follows the screen-space-error rule used by map and globe
level-of-detail renderers: source cells that occupy fewer than a fraction of a
screen pixel are aggregated instead of being drawn as sparse points.
Derived RGB composites are read jointly across all three channels in bounded
row chunks rather than in separate channel traversals. Multi-chunk planes are
assembled channel-major before sampling and aggregation. Display-cell
selection, footprint handling, channel-collocation checks, and the
arithmetic-mean aggregation of finite valid samples are unchanged: each channel
uses the same cell boundaries and valid-sample selection as a scalar display
cell. Virtual latitude/longitude centers and corner bounds use paired raster
reads when available. These read-path changes do not alter samples, masks,
aggregation, or displayed values.
Each map and globe figure carries a status badge in its upper-right corner.
Hovering the badge expands a control that switches between **Adaptive** and
**Fixed** resolution and sets the fixed percentage. Adaptive is the default and
follows the zoom-dependent budget above. Fixed requests
`viewer.views.world_map.fixed_resolution` (1–100 %, default 100 %) of the
native geolocated samples in the visible source window regardless of zoom,
rounded up and bounded by the visible native count, the compiled
`map_render_max_points` ceiling (1,000,000), and the current view's screen
sample budget. When the current view cannot honor the preferred percentage
within those caps, the badge summary shows the effective percentage and the
expanded control notes the temporary view cap; the preferred percentage is
retained and restores automatically when zooming in reduces the visible native
count enough. For other figures, a compiled resource ceiling instead limits
the slider and notes that the ceiling must be lifted to allow 100%.
Startup defaults come from `viewer.views.world_map.resolution_mode` and
`viewer.views.world_map.fixed_resolution`, shared by the flat map and
globe; changing the policy invalidates and reloads the displayed map data.
Fixed-resolution display cells use the same arithmetic-mean aggregation as
adaptive cells.
Swath loading preserves every cross-track column when one scanline fits the
per-slice point budget. If even one scanline exceeds it, the loader samples
columns as well as rows and groups bounded pixels into rectangular source
blocks. The existing arithmetic-mean and outer-corner rules apply to both
dimensions; the sampling partition tiles the requested window without gaps or
overlap, and entries with invalid geolocation remain omitted. This enforces the
loaded-cell budget without stride-thinning filled footprints. Unbounded points
retain point sampling instead of invented cells.
With **All** leading-axis slices selected, the point budget is shared across
those slices. If there are more slices than available points, uniformly spaced
stored slice indices are selected (including both endpoints when at least two
fit). The budget is divided equally between the selected slices, rounded
down. This is temporal/index sampling, with no interpolation or averaging
between slices; the result remains marked sampled. Selecting an explicit slice
always retains that slice. A zero point budget is rejected.
While a new detail request is pending, the last completed detail layer owns its
source window exclusively, so already focused cells remain sharp. The overview
or current progressive preview fills only the uncovered part of the current
view; it is neither drawn above nor beneath retained detail. A fallback display
cell straddling the retained window is split into at most four outside pieces,
using bilinear fractions of its existing aggregate quadrilateral (with local
longitude unwrapping) before map/globe projection. Its color, value, opacity and
source sampling are unchanged; no radiance interpolation is introduced. Native
single-cell corners keep their original ordering. Retained detail cells are
likewise clipped to the current source window during panning. Point markers
whose represented source cells intersect the retained window are omitted from
the fallback layer. Clipping creates no new outline edges. This shared policy
applies to scalar and RGB views, satellite swaths, EnMAP, PRISMA and other
geolocated products; opacity is applied once to each owned region, eliminating
the transient darkening from stacked detail and fallback images. Final viewport
clipping still keeps drawing inside the frame. Filled area footprints are never strided when
they are drawn, because dropping every Nth cell would open holes in continuous
coverage; point markers without filled footprints retain stride sampling. The
badge reports **Updating** while the
overview or retained detail is shown and the
detail for the current view is still loading, **Preview** for a progressive
preview, **Aggregated** when display cells group bounded pixels, **Sampled**
when point sampling is active, and **Native** only when the displayed data
covers the visible source window at full sampling. An overview alone is not
labeled **Native** unless its request equals the visible detail request.
Display aggregation changes the preview values, not source statistics or subset
export methods. The map cache stores decoded source planes up to 4,000,000
cells and is invalidated when the file changes. Main implementation:
`core/geospatial.rs`, `rendering/geo_layers.rs`, `app/inspector/views/geo_figure.rs`,
`app/inspector/views/world_map/mod.rs`, and
`app/inspector/views/globe/mod.rs`.

The display-coverage estimate is approximate: it samples at most 4096 overview
footprints, assumes point-only data can occupy the full viewport, and on the
globe omits any footprint with a corner behind the horizon. Aggregation uses
arithmetic means, not area weighting, and gaps between cells remain gaps rather
than being interpolated. The conservative full-window fallback reduces local
refinement efficiency: zooming still increases the display budget, but a
dataset larger than the compiled point ceiling cannot become fully native
through zoom alone without complete overview block coverage. These budgets
affect display detail only; they never change source samples, statistics, or
export values.

Filled pixel footprints are emitted without per-cell anti-aliased edges so
adjacent cells share exact, watertight boundaries at high magnification;
anti-aliasing remains enabled for point markers, footprint outlines, and
standalone overlays.

The latitude/longitude graticule labels are presentation aids. Meridians label
where they cross the viewport border, or on the visible equator when the
meridian stays inside the clipped view. Latitude labels are placed where a
parallel meets the visible globe silhouette (the left limb, or the right limb
when the left is clipped) or, when that silhouette is outside the view, where
the parallel crosses the viewport border. Labels follow the visible grid lines
and do not change the underlying coordinates. Main implementation:
`app/inspector/views/globe/mod.rs`.

#### Satellite swath animation

The Globe can animate a per-pixel satellite swath when the selected dataset has
a DIPL `satellite` mapping and the required geometry and time variables resolve.
The bundled GOME-2 format maps `delta_time`, sub-satellite latitude and
longitude, altitude, scanner angle, and solar/satellite zenith and azimuth
angles from the sibling `GEODATA` and `OBSERVATIONS` groups. The Sentinel-5P
TROPOMI format maps scanline-level `delta_time`, `satellite_latitude`,
`satellite_longitude`, and `satellite_altitude`, plus full-swath solar and
viewing angles; no scanner-angle variable is mapped. Assignment of arrays to
scanline and pixel comes from the observation's spatial dimensions.

Required geometry and time variables must be numeric. They may match the
observation's spatial shape (per pixel), store one value per scanline that is
broadcast across that scanline's pixels, or store one value per column that is
broadcast across all scanlines. Optional angle arrays may carry one trailing
angle-sample dimension, and `angle_sample_index` selects which stored sample is
read. Full-spatial, scanline-broadcast, and column-broadcast layouts are all
resolved from the observation's two spatial dimensions rather than from product
names.

The reader loads bounded spatial tiles and excludes fill values, non-finite
samples, out-of-range latitudes, and zero or negative altitudes. Valid stored
values are retained without smoothing: scanline, pixel, elapsed time, altitude,
sub-satellite position, pixel position, scanner angle, and solar/satellite
zenith and azimuth angles all come from the file. Elapsed time is ordered by the
stored values. Its `units` attribute is interpreted from the leading unit token
(for example `seconds`, `minutes`, `hours`, `days`, `milliseconds`,
`microseconds`, or `nanoseconds`) and converted to seconds for playback and UTC
timestamps; missing or unrecognized units are treated as seconds. When the
configured root time reference is valid ISO UTC metadata, the sample time is
displayed as a UTC timestamp. Coverage start and end root attributes are shown
when present. Declared altitude, time, and angle units are displayed; blank and
unity (`1`) units are omitted. Altitude and angles are not converted, while
elapsed-time unit conversion affects only playback timing and displayed UTC
timestamps.

The default `viewer.views.globe.satellite_sampling = "scan_sweep"` selects
repeated left-to-right paths in increasing source pixel-index order. Each sweep
spans nearby scanlines, distributing its steps across the band instead of
requiring every point to have the same timestamp. Defaults are
`satellite_sweep_steps = 32` and `satellite_sweep_scanlines = 32`. The reader
partitions the full row extent into sweep bands and each band into disjoint
cross-track bins; each bin retains the valid source observation nearest its
intended row, then pixel. Selection is deterministic. The sample budget
`satellite_max_samples` (default 20,000) reduces steps for narrow arrays and
increases band width when needed to span the full swath. Empty bins are omitted;
missing observations are never reconstructed. The slider follows these samples
at an even display cadence, including pixels sharing a timestamp. This is a
presentation sweep, not a reconstruction of instrument timing; left-to-right
refers to source column order, which can appear reversed after globe rotation.

The selectable alternative `satellite_sampling = "uniform_time"` preserves
uniform deterministic reservoir sampling across valid observations when the
budget is exceeded, sorts by stored elapsed time, and maps progress onto that
real time range to choose the nearest stored sample. Neither mode interpolates
observations. The sample/time labels identify the retained observation.
Playback stops at the end by default; play/pause, restart, the sampled progress
slider, persisted `satellite_loop` checkbox, and **Speed** menu control the
preview. `satellite_playback_duration` defaults to 20 s at 1x for either mode;
actual wall-clock duration is the base duration divided by the unitless
`satellite_playback_speed` multiplier (default 1.0, allowed 0.05 to 4.0).
The menu offers 0.05x, 0.1x, 0.25x, 0.5x, 1x, 2x, and 4x; 0.25x plays four
times more slowly. Custom in-range DIP values are also displayed correctly.
Speed edits preserve progress, paused/exact-inspection state, retained samples,
and source timestamps; only future animation pacing changes. Choices persist in
`settings/user/overrides.dip`, and save failures use shared error notices while
retaining the selected speed for the current session. The compact menu shares
the playback row when it fits and wraps on narrow figures. Speed has no effect
on source values, statistics, geometry or figure exports.

The labelled **Scanline** and **Pixel** inputs display the current observation's
zero-based indices and replace a separate index readout. They share one compact
row with **Inspect** when space permits, stacking on narrow figures. Editing
pauses playback and preserves the draft until inspection or a return to the
preview. **Inspect** reads any in-range source observation through a bounded,
cancellable background job, independently of the preview sample budget.
Play, Restart, or moving the preview slider resumes the sampled track. Invalid
indices or missing required geometry produce an explicit error and never select
a neighbouring pixel. Source changes, reloads, and clears invalidate both jobs
and cached selections.

The collapsed bottom-left **Satellite swath** badge opens a semi-transparent
bubble with a schematic cross-track diagram, azimuth compass, exact-index
controls, and a **Details** toggle for source numeric readouts. Optional notes,
readout rows, and diagram height are reduced on small figures so the bubble
stays inside the plot. The globe remains navigable during playback and inspection;
pointer input on the bubble is reserved for its controls.

When stored solar zenith and azimuth have recognized degree or radian units,
`satellite_sun_enabled = true` draws a ground-to-Sun vector at the selected pixel.
The local north/east/up basis uses geodetic latitude/longitude on the spherical
globe. Azimuth is clockwise from geographic north, matching the configured
GOME-2/TROPOMI geometry convention; arbitrary other conventions are not inferred.
The vector is dashed and labelled when the Sun is below the local horizon.
`satellite_sun_vector_length = 70 px` and `satellite_sun_symbol_radius = 7 px`
are illustrative screen sizes, not a Sun distance. Unknown units or missing
angles suppress the affected annotation; no ephemeris is calculated.

The side diagram defaults to a stable **cross-track projection**
(`satellite_diagram_plane = "cross_track"`). Its horizontal axis points to the
right of increasing-time satellite ground-track motion, independent of the
selected pixel's viewing azimuth. The reference motion is the Cartesian chord
between the nearest distinct earlier/later stored sub-satellite positions,
projected into the selected pixel's local north/east tangent plane. At a track
endpoint it uses that endpoint and the nearest distinct neighbour. Cartesian
positions handle longitude wrapping without subtracting longitudes. Equal-time
or stationary positions cannot establish a direction. Exact inspection uses the
sampled preview as motion context, so selecting an unsampled point does not
reset the slice to a different orientation.

The selectable `satellite_diagram_plane = "geographic"` instead uses a fixed
clockwise-from-north horizontal azimuth. `satellite_diagram_azimuth = 90 deg`
makes east point right by default; it also supplies the explicit fallback when
cross-track motion is unavailable. The heading identifies whether the active
plane is cross-track or geographic, and **Details** reports its right-axis
azimuth. This is a local schematic reference inferred from stored positions,
not reconstruction of an instrument's calibrated scanner plane or footprint.
A sparse preview can reduce the accuracy of the inferred reference motion.

Both Sun and satellite vectors are projected into this same plane. For plane
azimuth `A`, zenith `Z`, and source azimuth `a`, the displayed components are
`(sin(Z) cos(a-A), cos(Z))`; the omitted component is `sin(Z) sin(a-A)`. Thus the
satellite can move continuously through nadir and appear on either side while
a 180-degree reversal of viewing azimuth no longer reverses the Sun's drawing
axis. No temporal smoothing or changes to source angles are introduced. The
small arc measures the signed projected view angle, which need not equal true
VZA. Numeric VZA is explicitly labelled **3D** in a caption row above the
slice axes; vector lengths reserve the symbol extents and the axes are clipped
below that row so moving Sun/satellite icons cannot cover the label. SZA retains the true source
zenith, and the compass marks true solar/viewing azimuths with Sun and satellite
icons. The source azimuth difference dAz is a signed geometric difference, not
a radiative-transfer relative azimuth or scattering angle. The true 3D Sun/view
angle remains `acos(cos(SZA) cos(VZA) + sin(SZA) sin(VZA) cos(dAz))`, with roundoff
clamped before `acos`; it is not the angle between projected arrows. Scanner
angle is a source readout without an invented nadir reference. All these
presentation choices leave source values, statistics, and exports unchanged.
The diagram defaults to `satellite_diagram_height = 150 px`; all sizes and
sampling choices above are runtime DIP settings under `viewer.views.globe`.
The convention reference is recorded in
[the scoped solar geometry reference](../../conformance/scientific/reference-validation/source/solar-geometry.md).

The satellite icon and local orbit trail use an illustrative spherical radius
of `globe_radius * viewer.views.globe.satellite_radius_factor` (default `1.14`,
allowed `> 1.01` to `2.0`). Real satellite altitude is reported in the
Satellite swath control bubble and is deliberately not used for icon
placement: a true-scale orbit would sit far outside a usable globe viewport.
The satellite icon is placed at the stored sub-satellite longitude and
latitude, rotated to follow the projected orbit direction, connected to the
current pixel by a screen-space scan ray, and dimmed on the far side. The orbit
trail, scan ray, satellite icon, and pixel target use paired dark/light casing
and core rendering so they remain visible over any colormap. No second readout
bubble follows the moving satellite; all values remain in the bottom-left
Satellite swath bubble. The orbit trail and icon are presentation aids and do
not modify values, statistics, color mapping, or exported arrays. The control
bubble and overlay are interactive-only and omitted from figure exports. Main
implementation:
`data-source/src/satellite.rs`, `data-source/src/geolocation.rs`,
`core/satellite.rs`, and `app/inspector/views/globe/satellite.rs`.

### Plot mappings

The Plot workspace offers **Line**, **Histogram**, and **Scatter**
as monochrome icon buttons with their names in hover tooltips. The icons use
the GUI palette and shared button theme.
The GUI launch flags `--view-line`, `--view-histogram`, and
`--view-scatter` select these mappings directly; `--view-plot --mapping NAME`
selects the same mapping. `--view-profiles` opens
dimension profiles; `--view-line` opens explicit XY Line. Explicit launch
choices take precedence over runtime defaults for this session, and
`--mapping` takes precedence over a view shortcut regardless of argument order.
They use the existing preparation and rendering methods below, with no change
to sampling, masks, bins, units, or statistics. `--view-plot` without a mapping
uses the configured `viewer.views.profiles_1d.plot` defaults. Implementation:
`app/startup.rs` and `h5jive.sh`.
Line starts with the existing dimension-profile renderer, including comparison
lines, envelope refinement and navigation. **Data and axes...** selects the
shared explicit XY workflow; **Dimension profiles** returns to the original
workflow. Existing `profile_1d` recipes keep their semantics.

The shared workflow selects a Y dataset (the current selection by default),
one array dimension with all remaining dimensions pinned at zero by default,
or **All values** in row-major order. Histogram initially selects all values;
other mappings initially select one dimension. Dimension selectors and pinned
dimension controls use the chosen Y dataset's short coordinate/dimension names,
with `Dimension N` as the fallback when names are unavailable. Dimension lengths
remain in selector options; coordinate long names and units appear in control
tooltips independently of figure label preferences and Tutorial tips. Plotted
quantity titles use the available `long_name`, falling back to the dataset's
final name rather than its full object path, for live plots and recipe exports.
`viewer.labels.show_long_name` selects long names (the default) or short dataset
names, and `viewer.labels.show_axis_units` controls plotted axis units.
Full dataset paths remain in source selections and sample hover details. These
labels do not change samples, pairing, binning, or derived statistics.
X can be the selected index
(default), a discovered one-dimensional numeric coordinate for that dimension,
or an explicit numeric dataset, including another loaded file. Explicit X must
have Y's full shape (the same pins are applied), or be a vector with the exact
selected observation count. No implicit truncation, sorting, joining,
interpolation, calendar conversion or unit conversion is performed. Coordinate
mode uses physical coordinate values even when Y uses stored encoding.
Irregular numeric coordinates retain their spacing. Explicit index pairing
(default) asserts only positional correspondence. **Verify shared coordinates**
uses the existing strict physical-alignment validator, requiring supported
matching coordinate metadata and values; X and Y quantities and units may
differ. It does not compare the quantities as if they were interchangeable.

Physical encoding is the default. Backend masks are evaluated in stored space
before decoding; fill, invalid and nonfinite values from either X or Y exclude
the entire pair. Positive values are required on logarithmic displayed axes.
The counter reports all selected observations, jointly valid pairs and
exclusions. XY data is scanned in two passes using reads of at most 1024 values.
The first counts valid pairs; the second retains evenly spaced **valid** source
positions in source order, including endpoints when the budget is at least two.
The display budget defaults to 50,000 (runtime `point_budget`, allowed
1–1,000,000). Sampling is explicitly marked and may omit extrema or small
features; it is not an envelope and does not change whole-dataset Statistics.
Lines connect retained endpoints in source order, break across any excluded
source position, and do not claim interpolated measurements. Hover reports
retained endpoint values and original multidimensional source coordinates.
Scatter uses those same retained pairs without aggregation.

Histograms scan every selected observation twice, independently of the XY point
budget. The default is 64 equal-width bins and **Count** heights. The **Height**
row offers three themed icon buttons for **Count**, **Probability**, and
**Density**, with the selected mode highlighted and named explanatory hover
tips. These footer choices apply through **Update**, as other binning controls
do. The initial mode is configurable through
`viewer.views.profiles_1d.plot.normalization`. Automatic bounds use the selected
valid minimum and maximum. Constant data expands by
max(1% of magnitude, 0.5), or 1% on a logarithmic value axis. Bounds that cannot
be represented safely produce an error; a fixed range is selectable. Bins are
lower-inclusive and upper-exclusive except that the final upper edge is
included. Out-of-range values are excluded. **Probability** divides each exact
count by the accepted in-range count. **Density** also divides by bin width, so
its integral is one when any values are accepted; units are reciprocal source
units. Bin counts are exact, not estimates from the Statistics sample. Zero
frequency bins are not drawn on a logarithmic frequency axis. Log axes change
presentation and admissible values; bins remain equal width in value space,
not logarithmically spaced. Histogram hover reports the interval and exact
count. These histograms do not alter cached Statistics/Distribution results.

Histogram rectangles have width 0.8 of each bin interval and a zero frequency
baseline. Histograms use an **Orientation** row with themed **Vertical** and
**Horizontal** icon buttons, selection highlighting and named hover tips.
Vertical is the default, configurable through
`viewer.views.profiles_1d.plot.horizontal`; footer orientation changes apply
through **Update**. Orientation changes presentation only, retaining the same
bin counts, normalization and derived statistics. A zero baseline on a
logarithmic frequency axis is clipped to the visible positive floor.
Scatter uses filled markers of radius 3 px; XY lines use
1.5 px width. Both axes independently support linear/log scales, automatic fit
or exact fixed bounds. All mappings use the shared figure layout: the figure at top left,
scrollable dataset/axis/mapping controls below, and the same fixed-width value,
scale, zoom and series-key panel on the right. Axes are passive: native menus,
highlights, side switching and dragging are disabled. Navigation uses the same
normalized `ProfileViewport` and canvas gestures as dimension profiles: wheel
zoom at the pointer, left-drag pan and right-drag box selection. Both pan and
zoom stay inside the full initial domain; zooming out stops at 1x and **Zoom
reset** restores it. Explicit fixed axis limits define that initial domain when
present. The compact **X [Lin] [Log]** and **Y [Lin] [Log]** rows, and the shared
Physical/Stored toggle, act immediately while retaining any pending footer
selection/style edits. A scale/encoding change resets the viewport and clears
fixed axis bounds before reloading. The existing
`viewer.views.profiles_1d.max_zoom`, `zoom_factor` and `box_zoom_min` settings
control navigation for all these mappings. A single-color plot uses a series
key rather than a numeric colorbar; a numeric colorbar requires a quantity
mapped to a colormap. Fit pads finite bounds by 5% per side in
linear or log10 space. Log limits must be positive. Nonrepresentable spans
require narrower fixed bounds. Data uses the active data-color profile's first
series color; interface colors never encode data. Available long names and
physical units label the axes; stored values omit physical units.

Useful startup defaults live at `viewer.views.profiles_1d.plot`: `mapping`,
`x_mode`, `point_budget`, `bins`, `normalization`, `logarithmic_x`,
`logarithmic_y`, `horizontal`, `bar_width`, `marker_radius`,
`line_width`, `column_min_width` (240 px) and `controls_height` (220 px maximum).
Bottom controls use compact labeled fields grouped into Data, Mapping/Binning,
and Appearance columns. At sufficient width there are three columns; medium
panes combine mapping and appearance into a second column and keep data/X
selection together. Very narrow panes stack the groups. Minimum group width is
selectable through `column_min_width`. The footer measures its content and
shrinks to fit, bounded by `controls_height` and half the available plot panel;
scrolling remains available for unusually small panes or expanded advanced
limits. Histogram bounds and fixed X/Y limits use paired min/max fields. Source paths, selection/pins, fixed histogram
range, coordinate pairing and exact axis limits are per-view controls and recipe fields rather
than machine-specific startup defaults. Footer edits apply with **Update**;
the previous figure remains visible while editing and is cleared while the
applied replacement loads. Toolbar mapping and right-panel encoding/scale
switches apply immediately. Work is cancellable through the shared loading
notice; failures appear in the shared notice stack.
Each pane owns its controls, cache, source revisions, job and viewport. GUI
image export and DIPL replay include the same series key and scientific axis
labels; value/scale switches, zoom controls and dataset controls are omitted
from exported figures.

Every mapping uses version-1 `kind = "plot_1d"` recipes with
`plot_1d.mapping = "line" | "histogram" | "scatter"`.
`inputs[main]` supplies Y and `inputs[x]` supplies explicit X. The recipe records
selection, encoding, pairing, sampling/binning, normalization, styles, scales
and `[xmin, xmax, ymin, ymax]` bounds (empty means fit). GUI recipe export
requires settled applied controls and source revisions and records the current
viewport. CLI and GUI share preparation, geometry and drawing; titles/captions
are composed by the existing figure exporter. Examples for all three mappings
and a reproducible synthetic HDF5 fixture are under `examples/recipes/` and
`examples/plots/`. Physical mesh connectivity, mesh probes, regression fitting,
multiple explicit XY series, categorical axes and date-formatted ticks are not
implemented by this change.

Implementation: `crates/data-source/src/plotting.rs` owns bounded reads, masks,
selection and exact binning; `app/inspector/views/plots.rs` owns controls, jobs
and tooltip descriptions; `rendering/plots.rs` owns shared prepared-data
geometry, drawing and picking. `app/recipe/` and `app/figure_consumer.rs` provide
recipe replay and export. The scoped contract is
[`scientific-plots`](../../conformance/scientific/plots/README.md).

### Large 3D volumes

The 3D view renders native voxels when the selected volume fits the exact
loader. Larger selections use a bounded sampled preview, labeled as such in the
view; crop the axis ranges to inspect native voxels. The preview limit is
`viewer.views.spatial_3d.preview_max_voxels`, subject to the compiled resource
ceiling in `settings/build/resource_limits.dip`. A single backend region read
is capped at 4,000,000 values. The exact loader requires each selected plane to
fit that limit; oversized planes use the sampled fallback, which splits the
remaining axes into reads of at most 1,000,000 values and preserves source
sample order across those chunks. The sampled preview reads only the
selected source planes and keeps only the bounded sample grid, so it does not
change statistics or export data.

The top-right status badge expands on hover to choose **Adaptive** (default) or
**Fixed** resolution. Fixed requests
`viewer.views.spatial_3d.fixed_resolution` (1–100 %, default 100 %) of the
full selected volume regardless of zoom, bounded by the native voxel count and
the compiled 2,000,000-voxel ceiling; a percentage below native forces sampled
loading even when the exact loader would fit. The fixed slider stops at the
highest percentage allowed by the compiled ceiling and notes that lifting the
ceiling is required for 100%. Sampling keeps the axis-strided sample grid and
does not change statistics or export data.

Virtual RGB composites are not offered in the 3D projection. Selecting an RGB
composite while the 3D view is active switches to the 2D slice; use the 2D
slice, World map, or Globe view for RGB composites.

The 3D hover picker follows the same perspective ray, voxel boundaries, and
fine-over-coarse layer precedence as rendering. It selects the outermost voxel
that contributes visible color: value filters and zero alpha/opacity are
respected; translucent views still report the first contributing voxel rather
than a blended value. The selected source cell is read through the masked
Stored/Physical region API and cached, so the tooltip retains source read
precision instead of reporting the renderer's f32 copy. Source indexes respect
axis remapping, crops, and the pinned fourth dimension. Sampled previews map
the display voxel back to the preview loader's source sample and label it as
sampled; they do not imply native resolution between samples.

Scalar 3D tooltips use the shared structured value layout: the heading is
`Outer voxel` or `Sampled outer voxel`, followed by `Value:`, an optional
`Unit:`, X/Y/Z lines containing the source index and the axis label with its
cached coordinate value and enabled unit when available, and then any pinned
coordinates. Pinned coordinates retain the same `Pinned: <axis> <index>
(<value>)` structure. Coordinate values may appear after the asynchronous
coordinate read completes; until then the line keeps the source index.

`viewer.views.spatial_3d.hover_tooltip` defaults to `true`. Hover details are
always suppressed while any figure mouse button is down, during wheel zoom,
while the displayed raster is stale or at reduced screen resolution, and during
figure export. Like the other figure data-value tooltips, it waits for
`viewer.labels.hover_tooltip_delay` after the pointer enters the figure and
resets when the pointer leaves or interaction begins. Picking does not change
rendering, source values, masks, or statistics. The shared traversal and picker
are in `rendering/volume.rs`; job, cache, and preview coordination are in
`app/volume_raycast.rs`; interaction gating and tooltip composition are in
`app/inspector/views/spatial3d/mod.rs`.

## Virtual derived datasets

H5Jive evaluates derived datasets on demand from an existing source dataset
instead of writing another file. The data-source crate owns the registry of
derived operations, validates each recipe against the source, and exposes
read-only path-based datasets through the same region, statistics, metadata,
attribute, axis, and geolocation APIs as native datasets. App and core code
query the resulting semantics (`Scalar` or `Rgb`) and plan capabilities rather
than matching operation variants, so new operations can be added under
`crates/data-source/src/derived/` without adding view-specific matches.

A recipe is addressed canonically as
`<source>/@h5jive/<operation>/<argument>...`, for example
`/scene/data/@h5jive/rgb/2/1/0`. Only paths whose prefix is an
actual source dataset are treated as derived recipes; native groups or
datasets whose names resemble that namespace retain ordinary HDF5/NetCDF
semantics. Unknown operations, noncanonical argument spellings, and invalid
band indices are rejected. A derived plan fixes the output shape, leading-axis
layout, semantics, shared-spatial-coordinate requirement, attributes, and
geolocation transformation before any pixels are read. Derived datasets are
session-scoped: closing the source removes them, and they are not stored in the
file. Reopening or reloading the source recreates automatic entries and
preserves session recipes that remain valid after a write.

Product recipes that read from several source cubes keep their canonical path
anchored at a participating source (the first RGB channel) and percent-encode
each source path argument.
Only unreserved ASCII bytes (`A-Z`, `a-z`, `0-9`, `-`, `.`, `_`, `~`) are left
literal; every other byte is written as uppercase `%XX`.

Single-cube derived entries are registered under a virtual `Derived` group beside the
source dataset. RGB entries are hidden by default and accessed through the cube
Color controls; `viewer.rgb.show_derived_entries` restores their tree visibility. Multi-cube product entries from compatible spectral cubes appear
in one root-level virtual `Derived` group at `/@h5jive/views`; the tree entry
keeps the recipe's canonical source-anchored path, while the group is shared by
all participating cubes.

Virtual groups never replace native file objects. An explicit request to add a
product view fails if its root `/@h5jive/views` path is already native; automatic
discovery skips that conflicting entry. Native attributes and children stay
accessible even when their names resemble virtual groups. A native group named
`Derived` is kept separate from session-derived entries.

Built-in operations require numeric `[band, row, column]` cubes and shared
spatial coordinates; band-varying latitude/longitude arrays are rejected.
Multi-source recipes additionally require every participating source cube to
have the same row and column shape and compatible spatial coordinates before
any source band values are read. Shared coordinate-variable identity is
sufficient. Distinct coordinate arrays are compared over their entire domain
in bounded reads, including matching validity masks; invalid coordinates must
occur at the same positions. Finite coordinates keep the existing comparison
tolerance `abs(a-b) <= 1e-6 * max(abs(a), abs(b), 1)`. Sampled endpoints or corners
alone cannot establish compatibility. Projected sources must also agree on CRS
and coordinate-unit factors. Compatibility results are cached for the open file
and cleared when its backend is released for a mutation. These are validation
rules with no separate DIP controls; they perform no resampling or coordinate
conversion.
Source values are read with physical encoding and existing missing markers, and
derived results are computed without interpolation, smoothing, or resampling.
No derived file is written; an explicit figure export creates an output image.

### RGB composites and display stretch

#### Inspection modes and cube color presentation

Inspector navigation has three permanent rows in Layout -> View -> Mapping
order. Layout offers Single/Mirror/Dual. View offers Table/Metadata, Plot,
Plane/Map, and Space/Globe, with full names and explanations in tooltips.
Unsupported views remain visible and disabled. Plot is the navigation name of
the plot workspace. The dimension-profile algorithms and `profiles_1d` settings,
screenshot keys, and `profile_1d` figure recipes remain unchanged. GUI launch
flags use current view names, with `--view-profiles` for dimension profiles.
Line, Histogram, and Scatter mappings are available as described below. Physical mesh probes are not implemented.

Mapping is contextual by default: Plane/Map/Globe show Scalar plus compatible
named RGB recipes; Plot shows Line/Histogram/Scatter and
Space shows Scalar; fixed RGB-only sources show their composite. Table,
Metadata, empty selections and unsupported sources show a disabled No mapping
placeholder. Each row retains its height across source/view and Mirror/Dual
pane changes, while mapping button widths and counts adapt. Set
`viewer.layout.show_unavailable_mappings = true` (default false) to keep all
configured mappings visible and disabled when unavailable. Enabled presets are
configured in `viewer.rgb.presets`; preset buttons show up to three word
initials, full names and matched bands in tooltips, and activate their composite
directly. Unavailable controls use `viewer.layout.view_disabled_opacity`
(default 0.22). Sizes and spacing retain `viewer.layout.view_button_height`,
`view_button_gap` and the shared plot-button height. These changes affect GUI
navigation only: source values, derived statistics, sampling, calibration,
interpolation and figure rendering methods do not change. Metadata and Table
have no local coordinate-presentation options.

GUI launches select these same color mappings with `--view-plane`,
`--view-map`, or `--view-globe` and `--mapping scalar|rgb|preset:KEY`.
`--view-space --mapping scalar` selects the scalar volume view. `rgb` uses the
preferred available composite; `preset:KEY` requires the enabled preset's DIP
map key or display label and fails explicitly when unknown, disabled, or
incompatible with the selected source. Explicit choices are applied after
source discovery and override `viewer.rgb.default_color` and `default_preset`
for the launch session without changing saved settings. An omitted mapping
keeps those runtime defaults. Source restrictions, spectral matching tolerance,
available presets, RGB stretch/transfer, sampling and statistics retain the
methods documented below. Implementation: `app/startup.rs`,
`app/inspector/presentation.rs`, and `h5jive.sh`.
Native HDF5/NetCDF objects retain
the typed metadata editor; product and virtual objects use their adapter
attributes read-only, cached by source and version independently in each pane.
Existing default-view keys, recipe
output identifiers, and rendering methods remain unchanged.

The Plane layout reserves the measured scalar footer and the plot child's
trailing GUI spacing separately. RGB image children also reserve that spacing
before the spectrum overlay restores the parent cursor. This prevents a
spacing-only outer viewport scrollbar; genuine content scrolling is retained.
The allocation uses the active GUI spacing rather than a fixed pixel offset.
Adaptive previews continue to use their actual available plot dimensions and
existing budgets. Source values, statistics, interpolation policy, and exported
scientific samples do not change. Implementation: `app/inspector/views/data.rs`.

For a cube with compatible discovered RGB recipes, Plane, Map, and Globe expose
direct Scalar and named RGB preset buttons. The default is Scalar
(`viewer.rgb.default_color = "scalar"`); `viewer.rgb.default_preset = "True Color"`
selects that label when available, otherwise the first compatible preset.
Source-cube choices are limited to enabled `viewer.rgb.presets` and the automatic
bands 0, 1, and 2 fallback for exactly three-band ENVI/GeoTIFF images without a
matching preset. Unconfigured, explicitly registered RGB combinations are not
offered or used as default source-cube presentations. Named combinations remain
configurable through DIP presets. Canonical saved recipes still resolve their
explicit combinations; a directly selected legacy RGB-only source keeps its
fixed composite indicator. This removes the unused arbitrary-recipe toolbar
selection path without changing channel reads, masks, calibration, or statistics.
These choices are retained per source and pane for the session. The underlying
selected dataset remains the original cube. Metadata, Table, 1D, Space, and
source statistics continue to use that cube, independent of graphical color.
RGB previews use the existing bounded physical reads, joint masks, stretch,
transfer, and sampling described below. Selecting RGB does not change scalar
source values, source statistics, coordinates, or calibration. RGB-specific
reads/statistics continue to use the established joint channel mask.

RGB recipes remain registered internally, including validated multi-source
products. A preset is offered on every cube actually supplying one of its
channels; compatible siblings that supply no channel are not listed for that
preset. Cube color rendering, spectrum preflight/picking, and RGB figure recipe
export resolve the selected presentation's canonical recipe path. Spectra
retain all bands from the participating native sources, not only the RGB
channels. Color/preset changes cancel obsolete RGB, geographic, and spectrum
jobs and invalidate their display caches; source identity and scalar controls
are preserved. Exported figure recipes retain the selected composite and its
canonical source paths, and image captions identify the RGB recipe.

`viewer.rgb.show_derived_entries = false` hides RGB recipe entries and empty
synthetic recipe groups from the tree; setting it to true restores legacy tree
access. Registration, native metadata, canonical paths, and existing saved
figure recipes remain available. Explicit RGB-only selections have no scalar
profile/volume representation and retain their prior restrictions. Mesh
interpretation, physical mesh probes, and a public RGB volume renderer are not
implemented here. Main implementation: `app/inspector/presentation.rs`,
`app/shell/layout.rs`, `app/shell/ui/tree.rs`, the existing RGB/geographic views,
and `data-source/src/derived/mod.rs`.


The `rgb` operation takes three zero-based band indices and produces a
`[3, row, column]` dataset with an `RGB channel` leading axis. The `rgb_named`
operation adds a display label, and `rgb_product` adds a label plus three
`(source dataset, band index)` pairs so channels can come from different
compatible cubes. Product recipes preserve the anchor source `units` attribute,
expose a `source_datasets` attribute listing the distinct participating cubes,
and validate every source before reading. Named products keep their configured
names in the Derived tree (for example `True Color [2, 1, 0]`). A pixel is valid
only when all three channels are present and finite; otherwise the pixel is
missing in every channel. Full-region reads, requests for a subset of channels,
component projections, and statistics all use that same joint mask. Thus the
Data and Statistics views cannot retain samples from an invalid RGB pixel.
A finite source fill marker propagates as masked finite Fill in every channel.
When multiple channels are invalid, finite fill takes precedence; otherwise the
first nonfinite channel preserves its NaN or signed-infinity class. Channel order
resolves multiple fill markers at one pixel. Explicit masks distinguish valid
physical values equal to a fill marker, so those values stay valid. These are
fixed missing-data rules with no tuning setting; valid samples and statistics
are unchanged, while invalid-value counts now retain the correct classes.

RGB rendering is display-only and available in the 2D slice, World map, and
Globe. Legacy RGB-only selections cannot use the 1D profile or Space volume;
selecting an RGB composite while either view is active switches to the 2D
slice. In the 2D slice, H5Jive uses the same Adaptive/Fixed resolution policy,
sample grid, top-right resolution bubble, and passive axes as scalar slices (no
axis context menus, highlighting, or side switching). Adaptive follows zoom and
uses `viewer.views.slice_2d.max_cells` and `cell_size`. Fixed requests the
configured percentage of native row/column cells in the visible window,
rounded up and bounded by the compiled slice ceiling; when the ceiling caps the
visible window, the preferred percentage is retained and the view reports the
effective cap. The bubble reports `Loading`, `Native`, `Overview`, or `Failed`
with the current sample or cell dimensions, and it shares the slice resolution
controls. RGB tick labels use the source row/column coordinate names and clamp
the right-edge label inside the plot, matching scalar 2D slices. The 2D plot
frame is fitted to the native row/column aspect ratio after accounting for axis
insets and centered within the available panel, so pixels keep a 1:1 display
aspect instead of stretching to the panel while the unconstrained axis keeps
equal blank margins; the vertical and horizontal axes use the source row and
column labels, not the leading `RGB channel` dimension. A right-hand column
mirrors the scalar 2D zoom controls with `Zoom reset` and `<`/`>` zoom-out and
zoom-in buttons around the current magnification label; wheel and button
zoom-out both clamp at the full source extent, so the image cannot be shrunk
past its complete row/column range. Zoom and pan navigation is debounced until
it settles, and keyed RGB loader jobs coalesce replacements to a single active
worker, so rapid gestures do not accumulate file readers. This is fixed
presentation behavior with no DIP setting and does not resample or change
derived samples or statistics. The 2D RGB worker snapshots applied state into
`RgbRequest` in `crates/h5jive/src/core/rgb.rs`; when the full-view request
matches the bounded stretch-sample grid, those samples are admitted to the
shared stretch cache before stretch limits are resolved, so limit calculation
reuses the same overview read. Map, globe, and 3D RGB paths continue to use the
shared core channel and stretch helpers. In the World map and Globe, H5Jive reads all
three channels jointly in bounded row chunks over the display point budget, so
the composite has one shared point count and coordinate layout, and checks the
channel special-value masks for collocation. Chunked planes are assembled
channel-major so arithmetic-mean aggregation uses the same display cells and
per-channel valid samples at every chunk boundary. Derived map planes bypass
the on-disk native map-plane cache. Cancellation is honored while reading and
while rendering.

The internal planar RGB volume kernel and its picking tests remain in the
repository for regression coverage, but the kernel is not exposed through the
3D projection view selector.

RGB display first reads physical channel values, including ENVI/EnMAP per-band
gain and offset calibration. The stretch and display transfer are separate
steps, and neither changes the source arrays or derived statistics.

`viewer.rgb.stretch` selects the stretch. `auto` (the default) checks the
source dataset metadata for a surface-reflectance declaration: `units`
containing `reflectance` or equal to `1`, `dimensionless`, or `unitless`, or a
`short_name`, `standard_name`, `long_name`, `data format`, or `title` containing
`reflectance`. Declared surface reflectance uses a fixed physical `0` to `1`
range; all other inputs use a per-channel percentile stretch, the conventional
quicklook normalization when band-dependent illumination and atmospheric path
terms dominate raw radiance. Explicit settings are always available:
`shared_percentile` applies one lower/upper percentile range to all three
channels without independent channel gain changes (when the lower limit is
nonzero this is a common contrast offset, not a ratio-preserving radiometric
scaling); `per_channel_percentile` stretches each channel independently for
contrast but can shift color balance; and `fixed` applies `fixed_lower` to
`fixed_upper` to all channels.

Percentile stretches use linear-interpolated quantiles over samples valid in
all three channels (defaults 2% and 98%). The percentile helper uses
weighted endpoints when an interpolation crosses zero, avoiding overflow
even between `-f64::MAX` and `f64::MAX`; same-sign endpoints use their finite
difference. This preserves finite stretch limits and display contrast for
extreme finite samples. The quantile population is a bounded
whole-dataset overview grid of up to `viewer.rgb.stretch_sample_values`
pixels (default 65,536), sampled uniformly across rows and columns. The
overview samples are cached per dataset version and budget, and the resulting
limits are reused across zoom levels and 2D, map, globe, and 3D RGB views so
display colors do not shift while navigating. Changing display percentiles or
the stretch mode recomputes limits from the cached overview without re-reading
the source for zoom or region changes; fixed-range stretches use no overview
sample. The overview grid is a bounded approximation, not the full-resolution
statistics sample, so changing the sample budget can slightly change quantile
estimates. The default 2%-98% span clips bright cloud, snow, or specular
outliers on non-reflectance data; setting `lower_percentile = 0` and
`upper_percentile = 100` uses the full valid range, which is not the default
because extreme outliers dominate linear radiance. For a constant channel or
an equal-range stretch, values map to the midpoint; finite extreme values are
scaled without overflow. Stretched values are clamped to `0` to `1` before
display transfer.

`viewer.rgb.transfer` selects the display transfer. `srgb` (the default)
applies the exact IEC 61966-2-1 sRGB encoding: `12.92 * x` for
`x <= 0.0031308`, otherwise `1.055 * x^(1/2.4) - 0.055`. This is appropriate
for linear surface reflectance and linear radiance once stretched to `0` to
`1`. `linear` passes clamped values through for already display-encoded RGB.
`gamma` applies `1/gamma` (`gamma` defaults to 2.2 and is limited to 0.1-5.0)
for explicit compatibility with power-law displays.

Automatic behavior is not a claim of colorimetric or surface-reflectance
processing. AVUELO L2B declares surface reflectance, so automatic fixed `0` to
`1` plus sRGB presents the product's calibrated reflectance without
per-channel range shifts. EnMAP L1C headers provide at-sensor radiance, not
surface reflectance, so automatic per-channel-percentile plus sRGB is a
documented quicklook display transform; atmospheric and solar effects remain
in the data, per-channel normalization can shift calibrated color balance, and
true surface color requires an atmospheric-correction product.

Missing pixels in 2D RGB images are transparent by default.
`viewer.rgb.show_missing` (default `false`) can show them in the active
data fill color; there is no missing-pixel checkbox in the 2D figure. This also
applies to 2D figure exports. Missing-pixel visibility participates in raster cache identity
and does not change channel stretches or validity masks. Map and globe RGB views
also start with NaN, infinity, and fill visibility off; their existing special-value
buttons can enable each class independently. Scalar and RGB geographic filters
retain independent choices. RGB hover labels retain Fill, NaN, or signed infinity according to the
propagated invalid-value class.
The source arrays and statistics are never modified, and the stretch may change
as zoom or the sampled region changes.

An RGB entry in the 2D view shows a **Spectrum** badge on the main figure when
asynchronous spectral preflight confirms support. It reads every band of the
original participating source cube or validated cross-cube product rather than
the three displayed RGB channels.

### Native spectrum bubble

The **Spectrum** badge overlays the main 2D image, World map, or Globe with the
same rounded surface and accent title as **Satellite swath**. Its default
bottom-right placement keeps it separate from that bottom-left globe badge;
`viewer.spectrum.badge_corner` also accepts `top_left`, `top_right`, or
`bottom_left`. A separate overlay child keeps it clickable above a nested RGB
panel. Navigation and the legend keep their normal positions in the right-hand
control rail, with no spectrum slot reserved there. The movable, resizable
bubble can occupy the whole 2D figure panel, including margins around an
aspect-fitted image; geographic bubbles remain within their figure bounds.
The bubble starts off and uses a
translucent panel background configured by `viewer.spectrum.opacity`
(default `0.96`) that is drawn in the bubble's own draw list above the 2D
heatmap child; controls and plot marks remain opaque, and the plot background
stays transparent so the translucent surface shows through. The spectrum plot
expands wavelength limits by a per-side fraction `viewer.spectrum.x_padding`
(default `0.02`, or 2%) and value limits by `viewer.spectrum.y_padding`
(default `0.05`, or 5%; measured in log space when logarithmic). Each successful
new pixel or area result refits both axes using that curve's full finite extent
and the selected padding, including when the preceding curve was displayed
while the read was pending. Scale changes also refit; otherwise user zoom/pan
is preserved. A stable plot identity prevents a pending request from consuming
the next curve's initial fit. Fractions may be set to zero to disable padding;
representational overflow can prevent a finite axis expansion at f64 limits.
These presentation limits do not alter source values, statistics or exports. Paired **Pixel**/**Area**, **Physical**/**Stored**, and
**Linear**/**Log** segmented selectors show both options joined together with
the active segment in the standard orange control color. **Pixel** reads a
spectrum on a click; **Area** reads one when a rectangle drag finishes. Hovering alone does not read data.
The bubble always shows the selection, source labels, CSV controls, and plot.
Closing the bubble cancels its pending read. Each dual-view pane has
independent selection, controls, cache, and jobs.

Supported sources are numeric `[wavelength, row, column]` cubes with an explicit,
positive, strictly increasing leading wavelength coordinate in nanometres or
micrometres. Micrometres are converted to nanometres for the numeric horizontal
axis. Spatial row/column axes may be swapped or inverted. In a 2D slice the
Spectrum control appears only when both displayed axes are spatial; a
wavelength-displayed slice does not show it. A 2D RGB composite uses its
spatial row/column grid and therefore shows the Spectrum badge on the figure. H5Jive asynchronously preflights
source support whenever the selection, dataset version, view, or configured
band limit changes. The control is disabled while checking and when the source
is unsupported, with the reason in its tooltip; no spectrum bands are read
until support is confirmed and the user makes an explicit selection. Other
axis orders, 4D spectral cubes, and wavelength interpolation are not
implemented.

RGB selections resolve the original participating source cubes, including
validated cross-cube RGB products. They read every source band, rather than
the three displayed RGB channels. Curves stay separate; H5Jive does not merge,
resample, or register detectors. Sources with different declared physical
units cannot share the spectrum value axis; select an individual cube instead.
An EnMAP L1B detector remains independent of the other detector.

**Physical** is the default and uses the backend's physical decoding, including
EnMAP per-band `DN * gain + offset`. **Stored** reads stored values and omits
physical units. Fill markers and explicit validity masks are interpreted before
calibration; valid decoded values equal to a stored marker remain valid.
Every band's area result is the arithmetic mean of its finite, nonmissing
samples, with an independent valid-pixel count. An empty band is a gap, rather
than zero. No spatial weighting, spectral interpolation, RGB stretch, or display
transfer is applied. These operations do not change source arrays or Statistics.

Image rectangles snap outward to the native cells touched by their endpoints;
the highlighted index rectangle is the actual sampled region. Row/column ranges
use zero-based indices and exclusive upper bounds. Geographic picking scans
native pixel centers in bounded tiles, using the current map or orthographic
globe projection. Pixel chooses the nearest visible native center within
`viewer.spectrum.pick_radius` (default `12 px`). Area includes exactly
the native centers projected into the screen rectangle; cells on the back of
the globe are excluded. This is a pixel-center mean, not a physical-area-weighted
mean. Display overview samples and aggregated cells never become spectrum
samples. Geographic selection retains its selected native pixels while the map
or globe camera moves; switching views clears the cached spectrum so the next
selection is explicit. A deterministic bounded reservoir sample of selected
centers marks geographic selections. Approximate product corner geolocation and
band-varying coordinates are rejected. L1B RPC spectrum geolocation is not
implemented; use the detector's spatial image instead.

Reads run on demand through cancellable shared background jobs. Requests are
limited by `viewer.spectrum.max_cells` (default 1,000,000 selected
native spatial pixels) and `viewer.spectrum.max_bands` (default 8,192 per source), with
compiled ceilings of 4,000,000 and 65,536. Large selections are rejected rather
than subsampled. Geographic center searches can visit the whole source grid;
the selected-pixel limit bounds the retained selection, not the search cost.
Contiguous reads contain at most 16,384 values. Initial bubble dimensions are
`viewer.spectrum.width = 480 px` and `viewer.spectrum.height = 340 px`; drag its header or
lower-right handle to change its placement or size within the 2D figure panel
or geographic figure bounds. Source, version, and view changes invalidate cached
spectra. Loading, cancellation, and errors use the shared notice stack.

The plot supports zoom and pan. The paired **Linear**/**Log** selector switches
the value scale; **Log** shows positive values only and changes presentation,
not the extracted values. Missing and nonpositive logarithmic
bands break the line. Hovering near a sample uses the shared delayed value
tooltip with wavelength, source band, units, and valid count. Source long names
label curves, with the source object path appended when participating cubes have
identical labels; unity units are omitted. Data colors come from the active data
color profile. The interactive bubble is omitted from figure exports.

**Save CSV** exports all extracted bands with source object path, one-based
source band, wavelength in nm, value, valid count, units, encoding, and native
selection summary. Missing values are empty fields. CSV is staged and published
without overwriting an existing file. Values are the same `f64` values used by
the plot; this is not an arbitrary-width integer-lossless or complete-provenance
export. Main implementation: `core/spectrum.rs`,
`app/inspector/views/spectrum.rs`, and `data-source/src/spectrum_export.rs`.
The scoped regression inventory is in `conformance/scientific/spectrum/`.

### Automatic spectral discovery

When opening a file with spectral discovery enabled, H5Jive scans numeric
`[band, row, column]` cubes whose leading coordinate is a spectral wavelength
axis. Matching is product-agnostic: any supported HDF5/NetCDF, ENVI, GeoTIFF,
EnMAP, AVUELO, or other product cube with a leading wavelength coordinate uses
the same configured presets without product-specific code. Wavelengths are read
from nm or micrometer (`um`, `micrometer`, `micrometre`, and spelling variants)
coordinates and converted to nm; every band wavelength must be finite and
positive. Malformed or unreadable wavelength metadata skips automatic entries
for that cube rather than failing file open.

Cubes with compatible spatial dimensions and coordinates are grouped before
matching. A group with one cube produces single-source `rgb_named` entries
under that cube's `Derived` group. A group with several
compatible cubes, such as VNIR and SWIR files in one EnMAP product, searches
their combined bands and produces `rgb_product` entries under the root
`Derived` group at `/@h5jive/views`. A channel can therefore come from a
sibling cube when the band is absent from the anchor cube. Cubes with
incompatible spatial grids stay separate and keep their own single-source
entries.

Settings live at product level under `viewer.rgb` and `viewer.spectrum`, not under a specific
view. Each enabled entry in `viewer.rgb.presets` defines one named RGB
composite by its red, green, and blue target wavelengths. The bundled defaults
are:

| DIPL key | Label | Red | Green | Blue |
| --- | --- | ---: | ---: | ---: |
| `true_color` | True Color | 665 nm | 560 nm | 490 nm |
| `false_color_vegetation` | False Color Vegetation | 842 nm | 665 nm | 560 nm |
| `agriculture` | Agriculture | 842 nm | 560 nm | 490 nm |
| `swir_geology` | SWIR Geology | 2200 nm | 1650 nm | 1200 nm |
| `moisture_false_color` | Moisture False Color | 1600 nm | 842 nm | 665 nm |

For each preset, the nearest band within `wavelength_tolerance` (30 nm by
default) is selected independently for red, green, and blue from the group's
combined bands, preferring a single cube when all three bands are present
there. When all three match, H5Jive adds a `rgb_product` entry such as
`True Color [2, 1, 0]` (or the single-source `rgb_named` form for a one-cube
group). A generic RGB fallback is not added when a named preset already
matched. ENVI and GeoTIFF cubes with exactly three bands and no wavelength
match fall back to generic bands `0`, `1`, and `2` only when no product recipe
matched. No other fallbacks, neighborhood filters, or expression evaluation are
implemented.

Add or override presets in `settings/user/overrides.dip`; no Rust change is
needed. An empty `label` uses the DIPL map key. For example:

```dipl
viewer.rgb.presets[red_edge]
  label = "Red Edge"
  red_wavelength = 842 nm
  green_wavelength = 705 nm
  blue_wavelength = 665 nm

viewer.rgb.presets[agriculture].enabled = false
```

The remaining `viewer.rgb` settings control discovery and RGB display:
`enabled` (default `true`), `wavelength_tolerance` (30 nm), `stretch` (`auto`;
also `shared_percentile`, `per_channel_percentile`, and `fixed`),
`lower_percentile` (2%), `upper_percentile` (98%), `stretch_sample_values`
(65,536 whole-dataset overview pixels), `fixed_lower` (0.0), `fixed_upper`
(1.0), `transfer` (`srgb`; also `linear` and `gamma`), `gamma` (2.2, used only
when `transfer = gamma`), and `show_missing` (default `false`, initial
missing-pixel visibility for RGB image, map, and globe views). Wavelengths and
tolerance use nm; `gamma` is limited to 0.1-5.0. Automatic entries are not
created when `enabled` is false. The stretch and transfer are implemented in
`crates/h5jive/src/core/model.rs`, `crates/h5jive/src/core/rgb.rs`, and
`crates/h5jive/src/rendering/rgb.rs`; `attributes_declare_reflectance` in
`core/rgb.rs` performs the automatic metadata check.

### On-demand evaluation versus materialization

Virtual, on-the-fly evaluation is the current and default model. It reads only
the requested region, avoids duplicating large cubes on disk, cannot become
stale relative to its source, and keeps derived definitions inspectable from
source metadata. Its cost is repeated computation: each zoom or pan in RGB
re-reads the visible source region and reapplies the stretch after navigation
settles, with intervening requests coalesced to the latest gesture. Percentile
limits come from a cached whole-dataset overview sample, so zooming does not
recompute quantiles from the visible subset.

Precalculated (materialized) derived datasets could amortize repeated scans or
support expensive operations that do not fit interactive region reads. They are
not implemented. If added later, materialization must store physical values
and validity masks together with the recipe, source identity, and provenance;
display-stretched RGBA must not be stored as a scientific product because it
depends on sampling resolution, percentiles, gamma, stretch settings, and the
active data fill color. Cache
invalidation must follow source changes. Add caching only after profiling shows
a repeated-read bottleneck.

### Limitations

- Only numeric `[band, row, column]` cubes with shared spatial coordinates are
  supported; band-varying coordinates and non-2D spatial layouts are rejected.
  Multi-cube product recipes additionally require every participating cube to
  have matching row/column dimensions and compatible spatial coordinates.
- No interpolation, gap filling, resampling, reprojection, or neighborhood
  filtering is performed.
- Derived datasets cannot be edited or written. Their values can be inspected
  in Data and Statistics. RGB composites are display-only images and render in
  2D, World map, and Globe; their 1D-profile and 3D-projection entries are
  disabled, and selecting one while either view is active switches to the 2D
  slice. The internal planar RGB volume kernel and its tests remain in the
  repository for regression coverage, but it is not exposed through the 3D
  projection view selector.
- The 2D RGB slice shares the Adaptive/Fixed resolution control with scalar
  slices; the map and globe use their display point budgets. RGB composites do
  not provide scalar visibility, opacity, colorbar, or depth-shading controls.
  Use the 2D, map, or globe resolution controls to trade detail for
  responsiveness. The 2D RGB plot frame preserves the native pixel aspect, so
  equal blank panel margins remain on the unconstrained axis when the panel and
  image aspect ratios differ.
- RGB display stretches are presentation choices. Percentile limits use a
  bounded whole-dataset overview sample (`viewer.rgb.stretch_sample_values`)
  and stay fixed across zoom and region changes for the same dataset version
  and display settings; they change with percentiles, transfer, gamma, the
  active data color profile, or dataset contents, and the overview quantiles
  are approximate rather than full-resolution statistics. They are not
  scientific values.
- The registry is a compiled set of built-in handlers. Dynamic plugins or user
  expressions are out of scope. Main implementation:
  `crates/data-source/src/derived/`, `crates/h5jive/src/core/rgb.rs`,
  `crates/h5jive/src/rendering/rgb.rs`,
  `crates/h5jive/src/app/inspector/views/rgb.rs`,
  `crates/h5jive/src/core/geospatial.rs`,
  `crates/h5jive/src/app/inspector/views/spatial3d/mod.rs`, and
  `crates/h5jive/src/rendering/volume.rs`.

## Interpolation policy

H5Jive does not create interpolated scientific values for analysis or export.
In particular:

- Profiles draw lines between sampled source positions; the line does not create
  new stored samples.
- 2D slices and 3D volumes may load a sampled overview before native-resolution
  tiles or voxels; the final view identifies when a preview is still in use.
- Adaptive and Fixed resolution policies choose sampling density and aggregation
  only; neither interpolates scientific values.
- Gridded mosaics accumulate overlapping source samples and leave uncovered
  cells as NaN. They do not fill gaps by interpolation.
- Map and globe reduced-detail cells use arithmetic means for display, not
  interpolation of missing observations.
- Virtual derived datasets read existing source samples and apply only
  pointwise operations; they do not interpolate, smooth, or fill gaps.

Any future interpolation or smoothing method must be added here with its
default, settings, limitations, and effect on derived statistics before it is
presented as a data product.

## Visualizations and color

### Scientific labels

Profile value axes use the selected dataset's `long_name`, or **Data values**
when it is absent or blank, with available `units` appended in parentheses.
The 2D, 3D, world-map, and globe figures show the value label in a rounded
upper-left overlay bubble opposite the resolution badge. The value name and
units are separate lines, with no parentheses around the units; the scalar 3D
value badge retains the dataset long name and units. RGB composites are
display-only images and omit the scalar value badge. Coordinate metadata
remains in control and voxel hover tooltips. Coordinate units discovered by the
backend are appended to 2D and profile figure axis names. 3D scene axes use short
coordinate names with X/Y/Z prefixes (for example `X: day`, `Y: lat`,
`Z: lon`), including saved 3D figures. This is a presentation choice and
changes no coordinates, samples or statistics. Tick
strokes point inward in screen space on all three scene axes, perpendicular
to the projected axis, so thin or edge-on dimensions do not hide them. They are
annotation lengths, not physical distances: `viewer.views.spatial_3d.axis_tick_length`
defaults to 7 logical pixels (selectable 2 to 32). Tick labels stay immediately
on the outward side of their projected axis, opposite the inward tick stroke,
using the projected visible-volume center for cropped or panned volumes. They
are placed as measured screen rectangles beside the axis instead of being
ray-exited to the volume silhouette, so long thin perspective volumes keep X
and Y labels beside their axes rather than sliding them across the thin
cross-section to the opposite edge. Tick labels then move outward until their
font-measured rectangles clear every previously placed label, so the origin
labels of X, Y, and Z are relaxed instead of overlapping at the shared corner.
All three scene axes share the camera-facing corner of the visible volume as
their origin. Each axis flips to the user-facing side as the view rotates, so
the shared origin carries the minimum or maximum coordinate value of an axis
depending on the rotation and coordinate order; an edge-on axis in a planar
projection keeps the camera-facing bound so the projection frames the front
face instead of shrinking to the back. Scene axes and their ticks are
composited above the volume raster so they remain visible. Axis names start
beyond each axis end, move outside the projected volume hull, and then move
outward until their font-measured rectangles clear all tick labels and
previously placed axis names.
`viewer.views.spatial_3d.axis_label_gap` sets
the minimum separation between tick labels and axis names (default 6 logical
pixels, selectable 0 to 64). Half a pixel protects against raster rounding.
Live views and saved figures use the same placement. These choices affect
annotations only, not samples or derived statistics.
Interactive dimension selectors and slice
controls use coordinate names alone (for example GridMET's `day`, `lat`, and
`lon`); selector options may also show dimension length. Coordinate long names
and units remain available in control hover tooltips, independently of Tutorial
tips and figure-label preferences. This keeps long time-unit definitions such
as `days since ...` out of compact controls. 2D/profile axes, value labels and
export captions retain their scientific metadata. The file tree exposes the same
dataset long name and units on hover, even with Tutorial tips disabled.
Labels are cached per dataset and pane and refreshed on file replacement,
metadata writes, and explicit reload. Long value names and units wrap without
ellipses inside the value bubble; exported figures retain the bubble, name, and
units. Log mode does not add a suffix to the value label.
Numeric data-value hover tooltips across table cells, 1D profiles, 2D slices (including
sampled and native tiles), 3D voxels, maps, globes, and the Dataset value
comparison plugin use one structured layout owned by `HoverValueTooltip` in
`app/inspector/labels.rs`. The first line is an optional short heading naming
the sample class (for example `Pixel`, `Sampled pixel`, `Outer voxel`, `Mean map
cell`, or `Comparison cell`); table cells omit the heading because the cell
provides context. Next come `Value:` and an optional `Unit:` line, followed by
structured coordinate or position lines such as `X: scanline 42 (17.5 km)` and
`Y: latitude 7`, and any path-specific details. The comparison plugin adds
`Left`, `Right`, and `Operation` detail lines, and uses the primary (left)
dataset for axis names, coordinate values, coordinate units, long name, and
units. Its `Unit:` line is shown for `Left - Right` only when both inputs share
a physical unit; `Left ÷ Right` is dimensionless.
Coordinate values in parentheses are shown only when they differ from the
source index, so an identity coordinate displays as the index alone in tables,
plot ticks, 3D axes, and hover lines. A hover coordinate line with a non-unity
physical unit keeps the value and unit.

Ordinary values keep their displayed number text, including exact staged
table-edit text. Fill, NaN, and infinity class labels remain unchanged and omit
the `Unit:` line. Missing, blank, and unity (`1`) units are treated as absent
and add no line or suffix for ordinary values and coordinate lines. Map and
globe latitude/longitude positions retain degrees when their coordinate units
are missing or blank; CF degree aliases render as `°`, unity (`1`) is omitted,
and other declared units are shown without conversion. `show_value_units`
controls dataset units in the `Unit:` line and comparison details;
`show_axis_units` controls coordinate units in axis lines and figure axis names.
Coordinate values appear only when the existing coordinate cache has loaded
them; otherwise the line keeps the source index. The value comparison plugin
reads primary coordinate values with its preview. Colorbar range tooltips
retain their endpoint-unit format. Metadata, control, and status tooltips
remain narrative rather than using the data-value layout and are not delayed.
The canonical formatter is `app/inspector/labels.rs`; tooltip chrome,
suppression, and dwell timing remain in `app/shell/tutorial_tips.rs`; inspector
coordinate composition is in `app/inspector/data_toolkit.rs`.

Figure data-value tooltips in 1D profiles, 2D slices, 3D volumes, the world map, globe, and
the value comparison plugin wait for `viewer.labels.hover_tooltip_delay`
(default 250 ms, schema range 0–2000; `0` is immediate) after the pointer enters
the figure. Moving within the same figure updates a visible tooltip without
restarting the delay; leaving the figure resets it. The timer only changes
presentation and never changes samples, statistics, or export data.

The four `viewer.labels` switches default to `true`: `show_value_units`,
`show_axis_units`, `show_long_name`, and `tree_metadata_tooltips`;
`hover_tooltip_delay` defaults to 250 ms. These choices affect presentation
only. Unit text is taken from source metadata, with whitespace normalized; there
is no unit conversion,
global-attribute fallback, dimensional analysis, or unit validation. Stored
mode still shows declared source units alongside its explicit Stored selector.
Index-based geometry and ticks retain their existing meaning; adding coordinate
units does not turn index spacing into physical-distance spacing. Samples,
masks, and derived statistics are unchanged. Implementation:
`app/inspector/labels.rs`, `app/inspector/data_toolkit.rs`,
`app/inspector/views/colorbar.rs`, `app/inspector/views/figure_chrome.rs`,
`app/inspector/details/coordinates.rs`, `app/settings.rs`,
`app/inspector/views/profiles.rs`, `app/inspector/views/geo_figure.rs`,
`plugins/value_comparison.rs`, `app/shell/ui.rs`,
`app/shell/tutorial_tips.rs`, and `settings/runtime/schemas/viewer.dip`.

### Data presentation

- **Tables and exact hover values:** numeric regions, scalar values, text tables,
  coordinate labels, and native voxel hover values are read on background workers
  and cached per pane. Numeric table rows are grouped into row-aligned 128-row
  region blocks; blocks covering visible rows are protected from cache eviction
  and the adjacent block in the scroll direction is prefetched so ordinary
  scrolling reuses cached data. A required table block shows `--` only while it is
  genuinely unavailable, such as during initial loading or after a large jump.
  Coordinate labels temporarily show source indexes, and cached coordinate values
  equal to their source index are omitted so identity axes display as indexes
  No sampling, interpolation, or aggregation
  is introduced by background loading, and statistics are unchanged. Physical/Stored
  encoding and explicit missing masks survive caching. Runtime settings
  `viewer.data.region_cache_entries` defaults to 4 (1–64),
  `viewer.data.table_text_value_limit` to 100000 (1–4000000), and
  `viewer.data.coordinate_cache_entries` to 8192 (1–4000000). Text datasets exceeding
  the value limit report an error rather than showing a truncated dataset. Cancellation
  preserves completed caches; Update, a page change, or source invalidation permits
  another request. A native backend read already in progress finishes before its
  cancelled result is discarded. Text memory also depends on individual string sizes.
  Implementations: `app/inspector/table_reads.rs`, `app/inspector/views/data.rs`,
  `app/inspector/data_toolkit.rs`, and `app/inspector/views/spatial3d/mod.rs`.
- **Profiles (1D):** source samples against an index or coordinate axis, linear
  or logarithmic value scaling, optional top-to-bottom value origin via
  `viewer.views.profiles_1d.invert_value_axis`. All valid finite samples are
  included independently of other views' sign/special-value filters; Log
  displays positive finite samples only. Physical/Stored selects encoding.
  Wheel zoom is centered at the pointer, left drag pans, and right drag selects
  a rectangle. Both axes are bounded by the full source index extent and full
  finite value range (positive range in Log); constant ranges receive display
  padding. Zoom reset restores these limits. Navigation is in source-index
  space, including for irregular coordinates; coordinate tick text annotates
  indexes rather than resampling the axis, omitting coordinate values equal to
  the index. Lines are visual connections,
  not interpolated measurements. Long profiles first show up to 256 sampled
  source positions across the selected lines. The complete scan preserves
  first, last, minimum, and maximum values in each display bin, rather than
  averaging; **Envelope** identifies binned display, **Settled** native samples.
  Hovering within `viewer.views.profiles_1d.hover_radius` (default `6 px`,
  selectable 1–32 logical pixels) selects the nearest rendered sample, line
  connection, or extrema segment across the visible profiles. Picking uses the
  same projected geometry and viewport clipping as drawing, including Log and
  inverted axes, and does not bridge empty bins or invisible Log values.
  Connections report their nearest cached endpoint value rather than an
  interpolated measurement. Native and sampled-preview points show their
  actual source index and cached coordinate value; envelope values show the
  exact source-index interval assigned to their bin, finite valid-sample count,
  minimum, and maximum without claiming an exact index for an extremum.
  Comparison-axis and pinned slice coordinates identify the selected line.
  The shared tooltip includes dataset units and respects label preferences and
  `viewer.labels.hover_tooltip_delay` (250 ms by default). It is enabled by
  `viewer.views.profiles_1d.hover_tooltip` (default `true`) and suppressed during
  wheel/drag/box navigation, over the resolution control, and in exports.
  Hover reads cached profile values; coordinate annotations reuse the shared
  asynchronous coordinate cache. It changes no samples, bins, or statistics.
  The plot badge expands on hover to switch between **Adaptive** (default) and
  **Fixed** resolution. Fixed requests
  `viewer.views.profiles_1d.fixed_resolution` (1–100 %, default 100 %) of
  the axis length as display bins regardless of zoom, bounded by the compiled
  65,536-bin ceiling; the fixed slider stops at the highest available
  percentage and notes that lifting the ceiling is required for 100%.
  Startup defaults come from `viewer.views.profiles_1d.resolution_mode` and
  `fixed_resolution`.
  The visible X window is reread after navigation stops, with one neighboring
  source sample on either side for line continuity. Global Y limits remain
  fixed to the complete scan. Under `viewer.views.profiles_1d`, defaults are
  `max_bins = 4096` (128–65536), `max_zoom = 1000000` (X additionally limited
  to one source-index width), `zoom_factor = 1.25` per wheel step or button,
  `box_zoom_min = 4 px`, and `refinement_delay = 150 ms`.
  The initial overview's value range is provisional until the full scan ends.
  Missing/nonfinite samples do not become measurements; bins containing no
  valid samples break lines, while aggregation can obscure gaps within a bin.
  Rendered exports retain the current viewport and displayed sample detail.
  Navigation changes neither dataset statistics nor stored/exported arrays.
  Main implementations: `core/profile_view.rs`, `core/model.rs`,
  `app/inspector/jobs.rs`, and `app/inspector/views/profiles.rs`.
- **Slices (2D):** row 0 at the top by default to match table order, native zoom
  tiles after the overview, and optional bottom-left origin via
  `viewer.views.slice_2d.invert_row_axis`. Scalar fill values start hidden while
  NaN and infinities start visible; RGB images hide all missing pixels by default
  through `viewer.rgb.show_missing`. For scalar slices, the value buttons
  change each class independently as a presentation filter. The top-right badge expands on hover
  to choose **Adaptive** (default) or **Fixed** resolution. Adaptive keeps the
  overview and zoom-tile behavior under `max_cells`.
  Fixed requests `viewer.views.slice_2d.fixed_resolution` (1–100 %, default
  100 %) of the native row/column cells in the visible 2D window, rounded up
  and bounded by the visible native count and the compiled 1,000,000-cell
  ceiling. When the visible window cannot honor the preferred percentage
  within that ceiling, the badge shows the effective percentage and the
  expanded control notes the temporary view cap; the preferred percentage is
  retained and restores as zooming in reduces the visible cell count. At 100%
  within the ceiling the view loads native cells and reports **Native** and
  **Fixed 100%**; lower Fixed percentages sample the visible window and report
  **Overview**, avoiding a misleading **Native** label beside a reduced
  percentage. The overview and visible windows are sampled to the effective
  budget with a budget-driven grid proportional to both native axes, ignoring
  the adaptive `cell_size` display cap so higher Fixed percentages request
  more cells even on a small panel. The fixed slider allows up to 100%.
  RGB composites use the same visible-window resolution state, bubble, and
  sample-grid rules. Their plot frame uses the active palette background with transparent
  axis backgrounds, matching scalar 2D slices, and the physical right-edge
  horizontal tick label is clamped inside the plot and aligned with the table
  end. Scalar slices, RGB composites, the value-comparison plugin, and the
  figure recipe renderer share pure 2D framing geometry in
  `crates/h5jive/src/rendering/layout.rs` and the ImGui/ImPlot axis adapter in
  `crates/h5jive/src/app/inspector/views/plot2d.rs` (tick positions and labels,
  axis flags, limits/zoom constraints, plot bounds, and edge tick-label
  clamping). Scalar slices, the comparison plugin, and the figure recipe
  renderer also share prepared-heatmap drawing in
  `crates/h5jive/src/app/inspector/views/heatmap.rs`, including the active data
  colormap, special-value colors and fallback via the source fill marker,
  class visibility filtering, and clip rectangle. Shared drawing iterates only
  the requested visible bins and keeps orientation and geometry unchanged; it
  does not alter samples, masks, ranges, colors, or interaction semantics.
- **Volumes (3D):** perspective raycast, native or bounded sampled volume,
  opacity and depth dimming, and special-value visibility independent of the
  ordinary-value opacity. RGB composites are not offered in this view; the
  internal planar true-color kernel remains for regression coverage only.
- **Maps and globes:** points, pixel edges, or filled footprints; regular-grid
  geographic footprints are deduced only when the format enables
  `deduce_bounds`, while supported projected grids use declared interval bounds, or explicitly
  enabled midpoint deduction, for CRS-transformed footprints.
  Ordinary observations always use the active data colormap, with separate
  profile colors for fill, NaN, and infinities. Data opacity defaults to 80%
  in both geographic views and adjusts transparency; set
  `viewer.views.world_map.default_opacity` or
  `viewer.views.globe.default_opacity` to change the startup default (0–1).
  The Data opacity slider changes it during use;
  the globe also dims colors with depth. Scalar fill values start hidden in both
  map and globe views while NaN and infinities start visible. RGB maps and globes
  hide all special-value classes by default through
  `viewer.rgb.show_missing`; the value buttons
  change each class independently. There is no single-color override.
  This presentation change does not affect samples or derived statistics.
  Color mapping is shared in `app/inspector/views/geospatial.rs`.

Continuous color scales use the active data color profile and colormap.
This includes the value-comparison plugin: both difference and ratio previews
use the active map selected by `viewer.data_colors.profile` (Viridis by
default), rather than selecting a built-in map by operation. Difference ranges
remain symmetric about zero, while ratio ranges retain their finite result
limits. Select an RdBu data profile when a diverging presentation is useful.
Inspector and comparison heatmaps register the same sampled colormap, and the
four special colors must stay at least 30 dE76 apart in CIELAB from 256 samples
of that effective map and from each other. Special colors must also have
CIELAB chroma of at least `data_color_profiles[<name>].min_special_chroma`
(default 30, selectable from 20 to 100), so grey, white, black, and near-neutral
colors are rejected. The default Viridis profile uses `#FF00D4` for NaN,
`#FF9800` for +Inf, `#125BFF` for -Inf, and `#FFB3A1` for fill. Other bundled
profiles choose chromatic special colors separated from their own colormap;
see the [data profile defaults](https://github.com/vrtulka23/h5jive/blob/main/settings/runtime/data_colors/README.md).
The same colors identify visibility filters across inspector views and plugins,
with an unchanged full-color edge even when hidden or unavailable. GUI profile
changes do not change these data colors. These are presentation and filtering
choices; color selection alone does not affect samples or derived statistics.
The separation checks do not guarantee color-vision accessibility for special
colors. Color loading and validation live in `app/settings.rs`; filter rendering
is shared in `app/value_visibility.rs`.

Profile lines and their legends use `series_1` through `series_6` in the active
`data_color_profiles[<name>]`, repeating after six lines. The defaults are
`#1F77B4`, `#FF7F0E`, `#2CA02C`, `#D62728`, `#9467BD`, and `#17BECF`.
Override these fields to choose categorical series colors. GUI themes and
notice colors do not change series or comparison colors. Color choices affect
presentation only; they do not change samples, comparisons, or statistics.
Categorical colors do not guarantee distinctness for more than six lines.
Shared heatmap registration is in `app/inspector/views/color.rs`, profile rendering in
`app/inspector/views/profiles.rs`, and profile loading/validation in `app/settings.rs`.

Logarithmic color scales use positive finite values only. Automatic 3D linear
colors use the central 5–95% of ordinary values so rare extremes do not flatten
the palette; logarithmic colors use the positive finite range. NaN, infinity,
and fill colors are data-semantic colors, not GUI chrome colors. A finite range
whose minimum equals its maximum is retained as a constant range rather than
discarded. Views map that value to the middle of the active colormap; the
colorbar shows a solid middle-color swatch with one exact value label, no drag
handles, and no missing-value message. 2D and value-comparison heatmap scales
apply display-only centered padding to a constant range so the rendered value
matches that midpoint; this padding does not change the reported range, labels,
samples, or statistics. Missing data still show `No finite values`, and
nonpositive data in Log still show `No positive finite values`.

The Dataset value comparison plugin uses the same vertical colorbar, preferred
range button, hover preference popup, and Custom editor. Its **Full** range is
symmetric around zero for **Left − Right**, the finite comparison range for
**Left ÷ Right**, and the positive finite range on a Logarithmic scale; only
ordinary finite comparison results contribute. **2%-98%** uses the 2nd and
98th percentiles and **Q1-Q3** uses the first and third quartiles, all
calculated from finite comparison results in the preview worker rather than
the Statistics tab cache. Both quantile presets fall back temporarily to the
automatic Full range when the interval is unavailable, not strictly
increasing, or unusable on the selected scale. Selecting a popup option applies
it immediately and saves the shared preference for the inspector and plugin.
`plugins.value_comparison.mode` defaults to `physical`. **Physical comparison**
requires physical value encoding, matching nonempty declared `standard_name`
quantity identifiers, identical recognized units, compatible method metadata,
and complete matching coordinate values, order, calendars, and supported
geographic references. Coordinates are checked in bounded tiles, with exact
physical-value equality; there is no numerical tolerance, reordering,
interpolation, reprojection, or unit conversion. Unknown or absent metadata is
an error with an explicit index-arithmetic alternative. Kelvin/Celsius and
metre/kilometre comparisons with unequal units are refused rather than silently
converted. Ratios on affine temperature scales are refused.

**Index arithmetic (unverified)** deliberately compares equally shaped array
positions. Its Left-axis labels identify the primary metadata as unverified;
it makes no collocation or common-quantity claim. Physical/Stored value encoding
is a separate choice. Only admitted Physical comparisons assign result units:
differences use the common unit and ratios are dimensionless. Recipe exports
record `value_comparison.mode`; old version-1 recipes without that leaf retain
explicit index semantics when parsed, and new serialization always records it. The switch
button beside the dataset selectors exchanges the Left and Right inputs, so
the displayed operation direction and primary metadata change with them.
Comparison arithmetic, special classification, fill and zero-denominator
handling, preview sampling, quantiles, and automatic ranges are computed in
`crates/h5jive/src/core/value_comparison.rs` and shared by the plugin and the
figure recipe renderer; the plugin retains its applied controls,
`BackgroundJob`, cache admission, and notices.

In the inspector 2D slice, 3D projection, world-map, and globe views for scalar
datasets, the vertical colorbar uses a preferred-range button plus **Custom**.
The first button displays the saved preference among **Full**, **2%-98%**, and
**Q1-Q3** and applies that preference when clicked without cycling. Hovering
opens a popup that lists the three options; choosing one applies it immediately
and persists the shared preference. **Full** uses the data-derived range,
including the 2D overview scan when needed; finite constant ranges remain valid
as described above. **2%-98%** uses the whole-dataset 2nd and 98th percentiles
and **Q1-Q3** uses the whole-dataset first and third quartiles (Q1 and Q3) from
the same one-pass statistics analysis used by the Statistics and Distribution
tabs, reusing that cached bounded sample instead of reloading it separately.
Both quantile presets describe the entire selected dataset rather than the
current 2D slice, visible map window, or 3D crop; for large datasets they can
be estimated from the bounded statistics sample in the same way as the
Statistics tab. If the selected interval is pending, missing, not strictly
increasing (including a constant Q1/Q3 or 2%-98% interval), or nonpositive on a
logarithmic scale, it falls back temporarily to the automatic Full range; on a
truly constant dataset that fallback is the same constant automatic range.
**Custom** opens the exact `Vmin`/`Vmax` popover and is also selected as soon as
either colorbar handle is dragged. In custom mode the active colormap stretches
between the handles so values inside that interval use the full color scale;
values outside it clamp to the endpoint colors. Linear handles move in equal
value increments and logarithmic handles move in geometric increments over
positive finite values. Handles cannot cross and keep a small visual
separation. The range controls use the same control spacing as the other plot
controls, leaving padding above the bar and its Vmax label, and the bar and Vmin
label align to the bottom of the figure in every view, including 3D. Switching
**Linear** / **Log** resets the active range to automatic **Full** for the
selected scale while keeping the saved preference. The range controls and
handles are interactive-only and are omitted from exported figures, which
retain the active range. Dragging defaults to enabled through
`viewer.views.slice_2d.colorbar_range_drag` and can be disabled to hide the
handles. The shared preference is stored in
`viewer.views.slice_2d.range_mode` (`auto` for Full or `quart` for 2%-98% and
Q1-Q3; legacy `fixed` remains accepted with stored custom limits from
`value_min` and `value_max`) and `viewer.views.slice_2d.quartile_range` (`q1_q3`
by default or `p2_p98`). Clicking the upper or lower numeric limit beside the
colorbar opens a transient popover with exact `Vmin` and `Vmax` text fields;
**Apply** or Enter commits a custom range, **Auto** restores the automatic Full
range, and Esc or clicking outside dismisses it without applying changes.
Entered limits must be finite with `Vmin` below `Vmax` (and positive on
logarithmic scales); invalid text is reported inline without changing the
range. Opening Custom or its limit editor from a constant range seeds centered
linear or geometric bounds around the constant value, since `Vmin` and `Vmax`
must still differ. The popover occupies no permanent panel space and stays
available when the drag handles are hidden. Changing the selected dataset,
reloading it, or clearing the selection returns every active graphical
colorbar to automatic **Full** and clears active custom bounds while preserving
the saved preferred preset. Colorbar range presets, clamp colors, and
logarithmic spacing affect presentation only; they do not change source
samples, masks, or derived statistics. Statistics collection and caching are
shared in `app/inspector/jobs.rs` and `app/view_state.rs`; whole-dataset
percentiles and quartiles are computed in `crates/data-source/src/statistics.rs`;
its shared linear interpolation also keeps statistics percentiles finite when
the sampled finite endpoints span the full `f64` range. The sample population
and validity rules remain those described for each view;
colorbar rendering is in `app/inspector/views/colorbar.rs`. Constant range
normalization and midpoint color mapping are shared in `core/data_toolkit.rs`,
with heatmap scale normalization in `app/shell/ui/plot.rs` and volume scaling
in `rendering/volume.rs`. Comparison-specific auto ranges, preview quantile
ranges, and result units are in `plugins/value_comparison.rs`.

## Figure export

Exported figures are composed separately from the application chrome. They
contain the plot, its colorbar or legend, an optional title, and a caption with
the source file and dataset path on their own lines, followed by one consolidated
line with shape, relevant axes or map settings, and the UTC export time. Menus,
navigation buttons, visibility switches, and other controls are omitted.

The export dialog chooses PNG, JPEG, or PDF, a figure-matching or white
background, and whether to include the title. Defaults come from
`viewer.export.format`, `viewer.export.white_background`, and
`viewer.export.include_title`. Files are written to
`viewer.export.figure_directory`, falling back to the system Pictures folder and
then the home folder. Native capture, composition, and publication are separated
in `app/export.rs`: capture supplies the current window image, composition
consumes that image with the selected title, caption, background, and legend,
and publication encodes and writes a new file without overwriting an existing
destination. This preserves the current formats, dimensions, cropping,
captions, legend placement, title/background choices, destination handling,
and failure cleanup. Native capture is in `platform/capture.rs`, composition
and image/PDF encoding in `rendering/figure.rs`, and dialog validation, capture
timing, notices, and file publication in `app/export.rs`.

### Figure recipes and windowless plotting

A figure recipe is a versioned DIPL document (`format = "h5jive.figure"`,
`version = 1`) describing one supported figure independently of the
interactive application state. The embedded schema lives under
`settings/recipes/schemas/` with `settings/recipes/DIPfile`; recipe loading
never reads persistent user overrides, recent files, or machine-local
catalogs. Eight stable output identifiers are supported:

- `scalar_2d`: one numeric dataset slice with the shared scalar colormap.
- `rgb`: one three-channel `[3, rows, columns]` dataset, including derived RGB
  paths restored from their canonical recipe before plotting.
- `value_comparison`: left-minus-right or left-divided-by-right between two
  same-shaped numeric datasets.
- `profile_1d`: one or more 1D profile lines from a numeric dataset, including
  a single line when `y_axis = -1`.
- `plot_1d`: explicit XY Line, Histogram, or Scatter using the shared
  masked selection and renderer described in [Plot mappings](#plot-mappings).
- `spatial_3d`: a scalar volume projection with explicit axis selection, crop,
  hidden-dimension pin, camera, opacity, and color scale.
- `world_map`: a static flat geographic map with recorded slice selection,
  resolution and pixel presentation, scan filter, opacity, overlays, framing,
  color range, and value visibility.
- `globe`: a static globe figure with the same common map options and an
  automatic fit or explicit yaw, pitch, and zoom camera.

Filesystem input paths resolve from the directory containing the recipe, while
dataset object paths remain object identifiers. Scalar 2D and Value Comparison
recipes record row and column axes, pinned leading indexes, stored or physical
encoding, an explicit or automatic sampling grid, viewport bounds and axis
inversion, value-class visibility, and color-range policy. A `profile_1d`
recipe records `x_axis`, an optional comparison `y_axis`, `pinned`,
comma-separated `y_indexes` (at most 16 lines and required when `y_axis` is
set), encoding, `resolution_mode`, `fixed_resolution`, `logarithmic`, and a
normalized viewport (`x_min`, `x_max`, `y_min`, `y_max` in `0`–`1`) with
`x_inverted` and `invert_value_axis`. Defaults are `x_axis = 0`,
`y_axis = -1` (a single line), `encoding = "physical"`,
`resolution_mode = "adaptive"`, `fixed_resolution = 100 %` (allowed `1`–`100
%`), `logarithmic = false`, a `[0, 1]` viewport on both axes, and disabled
inversion. An empty `pinned` uses `viewer.data.pinned_default` (`start` by
default). The profile viewport X fractions cover the source x-axis extent, and
Y fractions cover the full finite (or positive logarithmic) value domain.

A `spatial_3d` recipe records `x_axis`, `y_axis`, `z_axis`, `hidden_axis`,
`pinned`, per-dimension `crop_start` and `crop_end`, encoding,
`resolution_mode`, `fixed_resolution`, `opacity`, a camera orientation preset,
`yaw`, `pitch`, `roll`, `zoom`, `pan_x`, and `pan_y`, plus a color range and
value-class visibility. Missing visible axes auto-fill in ascending dataset
dimension order while preserving explicitly assigned slots; an explicit
`hidden_axis` pins one dimension and removes it from the volume. The defaults
are `x_axis = 0`, missing `y_axis` and `z_axis`, `hidden_axis = -1`,
`pinned = -1`, empty crops, `encoding = "physical"`, adaptive resolution,
opacity `1.0`, the isometric camera (`37.242366 deg` yaw, `25.783101 deg`
pitch, `0 deg` roll), zoom `1.0`, and centered pan. An empty pin uses
`viewer.data.pinned_default`. Camera angles are recorded in degrees and
converted to radians for the shared rotation. `zoom` is bounded by the runtime
`viewer.views.spatial_3d.max_zoom` setting and the camera values must be
finite.

A `world_map` recipe records `time` and `pinned` slice selection, `encoding`,
`resolution_mode`, `fixed_resolution`, `pixel_style`, `scan_filter`, `opacity`,
`show_pics`, `grid_labels`, `auto_fit`, `center_longitude`, `center_latitude`,
`zoom`, a color range, and value-class visibility. The defaults are
`time = -1` (every leading slice), `pinned = -1` (the runtime
`viewer.views.world_map.pinned_default`, `middle` by default),
`encoding = "physical"`, adaptive resolution with a `100 %` fixed preference,
filled footprints, both scan directions, opacity `0.8` (allowed `0`–`1`),
PICS and grid labels shown, and `auto_fit = true`. Manual map framing uses
`center_longitude` and `center_latitude` in degrees (default `0 deg`, allowed
`-180`–`180` and `-90`–`90`) and `zoom` (default `1.0`, at least `1.0` and no
higher than `viewer.views.world_map.max_zoom`, `4096` by default). `pixel_style`
selects `filled` (default), `outline`, or `points`, and `scan_filter` selects
`both` (default), `forward`, or `backward`.

A `globe` recipe records the same common fields with `yaw` and `pitch` in
degrees (default `0 deg`, finite; resolved pitch is clamped to the shared
`±1.5 rad` camera range) and `zoom` (default `1.0`, positive and within
`viewer.views.globe.zoom_min`–`zoom_max`, `0.55`–`1024` by default) when
`auto_fit = false`. Its default pin uses
`viewer.views.globe.pinned_default`. With `auto_fit = true`, both views frame
the scanned geospatial extent and ignore the explicit center or camera values.
Adaptive resolution uses `viewer.views.world_map.max_points`,
`zoom_detail_factor`, and the screen-coverage `screen_samples` budget; Fixed
requests a percentage of the native geolocated samples in the visible source
window, capped by the compiled `map_render_max_points` ceiling and the current
screen-coverage cap. RGB composites are accepted on both views only when
`time = -1` and `pinned = -1`; the recipe records the derived RGB source and
omits the scalar colorbar and legend.

These are the same typed requests used by the GUI, so source samples, masks,
fill precedence, coordinate order, and derived statistics are unchanged; the
recipe renderer does not add interpolation or another scientific method. For
1D profiles, the renderer uses the shared profile loader and drawing path:
valid finite samples are included independently of other views' value-class
filters, nonfinite and fill samples are omitted, and Log shows positive finite
samples only. Bins preserve first, last, minimum, and maximum values rather
than averaging. Adaptive resolution uses `viewer.views.profiles_1d.max_bins`;
Fixed resolution uses the requested percentage of the native x-axis length,
bounded by the compiled 65,536-bin ceiling. Resolution changes displayed bin
detail, not source samples or derived statistics. Profile lines use the
recorded categorical `appearance.data.series` colors; profile recipes have no
colorbar or value-class visibility switches because those controls do not
exist in the profile view. `x_inverted` records descending source coordinate
order, and `y_axis = -1` represents a single profile line. Scalar automatic
limits retain the GUI full-plane versus bounded-overview policy (`range_scan`
defaults to `auto` and can force `full_plane` or `overview`), and comparison
limits are computed from the comparison result rather than from either source
alone.

Color limits distinguish recomputed limits from frozen effective values.
`range_mode` selects `auto` (data extrema), `quartile` (`q1_q3` by default or
`p2_p98`), or `custom`. `range_source` is `recomputed` for auto and quartile
ranges and must be `frozen` for custom ranges. A GUI snapshot writes auto and
quartile ranges as recomputed and Custom limits as frozen, preserving the
effective displayed range; frozen logarithmic limits must be positive.
`logarithmic` defaults to `false`. Visible NaN, positive infinity, negative
infinity, and fill classes use the recorded data colors and visibility flags
instead of GUI chrome colors.

The 3D recipe renderer reuses the shared volume loader, exact or bounded
sampled preview policy, perspective camera, depth shading, axis placement, and
`render_exact_volume` path. Adaptive resolution uses the runtime
`viewer.views.spatial_3d.preview_max_voxels` budget subject to the compiled
`volume_preview_max_voxels` ceiling; Fixed requests the recorded percentage of
the cropped volume, capped by the same compiled ceiling. Sampled previews are
display approximations and do not alter source samples or derived statistics.
RGB composites are rejected because RGB is not offered in the 3D projection.
The recipe renderer draws the same scene box, inward tick marks, axis labels,
value badge, and colorbar as the interactive view, without hover or navigation
controls.

The world-map and globe recipe renderers reuse the shared geospatial loader
(`MapLoadRequest`, `load_map_data_with_cancel`), display-cell aggregation,
footprint-deduction rules, scan-direction filtering, RGB stretch, and color
mapping, so recipes add no interpolation, area weighting, or other scientific
method and never alter source statistics. The flat map draws the ocean, the
bundled Natural Earth II texture, graticule, coastlines, frame, two-pass
special-value points, footprints or point markers under the recorded opacity and
scan filter, optional PICS site regions and centers, optional grid labels, the
value badge, and a scalar colorbar. The globe draws the embedded Earth mesh
through the shared visible-patch tessellator together with the graticule,
coastlines, depth-tested footprints and points, PICS sites, grid labels, value
badge, and scalar colorbar. Recipe figures are a single static preparation and
draw pass: they do not reproduce post-render progressive detail refinement,
interactive pan/zoom/rotation, satellite swath animation, or the interactive
`viewer.views.earth_background` high-resolution override, and they always use
only the bundled Earth texture. Main implementation:
`crates/h5jive/src/app/figure_consumer.rs` together with the shared helpers in
`crates/h5jive/src/core/geospatial.rs`,
`crates/h5jive/src/app/inspector/views/world_map/mod.rs`,
`crates/h5jive/src/app/inspector/views/globe/mod.rs`, and
`crates/h5jive/src/rendering/earth.rs`.

Appearance is resolved before rendering rather than recomputed from the active
machine palette. A recipe records the GUI base (`dark` by default, or `light`
or `classic`), rounding, chrome colors, a concrete continuous data colormap
(`viridis` by default; `plasma`, `cividis`, `rdbu`, `spectral`, or `greys`),
special-value colors, categorical series colors, and label controls. The
special-value colors are validated in CIELAB against the sampled active
colormap and against each other using `min_special_chroma` (default `30`,
allowed `20`–`100`) through the shared data-color profile validator. RGB
recipes record stretch (`auto` by default, `shared_percentile`,
`per_channel_percentile`, or `fixed`), percentile or fixed limits, transfer
(`srgb` by default, `linear`, or `gamma`), gamma, missing-pixel visibility, and
a bounded stretch sample population; these affect presentation only, not
stored or calibrated scientific values.

Canvas geometry is explicit: `width` (`1200 px` default, `180`–`8192 px`),
`height` (`800 px` default, `150`–`8192 px`), and integer `pixel_ratio` (`1`
default, `1`–`4`). A compiled 64-megapixel ceiling bounds the offscreen
framebuffer, and RGB textures use a compiled 8192 px dimension limit.
Composition controls the optional title, caption lines, and white background.
GUI recipe-export defaults come from `viewer.export.recipe_width`,
`viewer.export.recipe_height`, `viewer.export.recipe_pixel_ratio`,
`viewer.export.include_title`, and `viewer.export.white_background`.

**Export figure recipe...** in the Files menu snapshots the active scalar 2D
slice, RGB composite, ready 1D profile, ready 3D projection, ready world map,
ready globe, or Value Comparison preview without changing the selection,
controls, caches, or persistent settings. A world-map snapshot records the
effective sampled center longitude, latitude, and zoom with `auto_fit = false`;
a globe snapshot records the effective yaw, pitch, and zoom the same way, so
the composited figure reproduces the current view rather than refitting.
The action is available only for a ready selection and completed calculations;
pending exports, unsettled RGB images, missing applied slices, pending profile
or volume loads, pending map fits, pending globe centering, pending comparison
previews, dual view, and unsupported views explain the reason before writing.
Additional reads use the established cancellable job and notice workflow. The
exported recipe is parsed and validated before staged publication, and an
existing destination is never overwritten. The default recipe filename ends in
`.dip`; the output image format is specified inside the recipe by the `output`
extension (for example `.png`).

`h5jive plot RECIPE [--output PATH] [--timeout DURATION]` renders the same
recipe without opening a desktop window or modifying persistent user state.
Relative `--output` paths resolve from the shell working directory and relative
recipe `output` paths resolve from the recipe directory. PNG, JPEG, and PDF are
selected by the output extension; an omitted extension uses
`viewer.export.format`. Existing output files are never overwritten.
`viewer.export.plot_timeout` sets the default timeout (`120 s`, allowed
`1`–`3600 s`); `--timeout` accepts PUQ time quantities such as `30 s`, `2 min`,
or `45*s`, and a bare number is read as seconds. Exit code `0` means staged
output was published, `1` means an input, preparation, renderer, or output
failure, and `2` means a usage error such as a malformed option or a recipe
with no output path and no `--output`. Staged files are removed on failure, and
the command does not modify recent files, settings, caches, or downloads. The
command prints the resolved recipe, input files and datasets, output path and
format, canvas dimensions, effective appearance and data settings, and timeout
before rendering, then reports the final saved path.

Windowless plotting does not promise a GPU-free renderer. It initializes the
offscreen WGPU path shared with scripted screenshots and requires an available
hardware or software adapter; unavailable graphics support produces a clear
terminal error and exit code `1`. The headless device, target, and readback
helpers live in `crates/h5jive/src/app/offscreen.rs`. RGB layout measures axis
insets and fits the inner image to the native pixel aspect, matching the GUI.
Capture requires prepared data, ready resources, and stable measured geometry
across consecutive frames; a bounded convergence loop reports failure instead
of publishing an unsettled frame and uses no sleeps. Recipe parsing,
validation, GUI snapshotting, and request planning are in
`crates/h5jive/src/app/recipe.rs`; the CLI is in
`crates/h5jive/src/app/plot.rs`; shared preparation and drawing are in
`crates/h5jive/src/app/figure_consumer.rs`; and composition and encoding remain
in `crates/h5jive/src/rendering/figure.rs`. Profile loading, binning, viewport
geometry, and drawing are shared through `crates/h5jive/src/core/model.rs`,
`crates/h5jive/src/core/profile_view.rs`, and
`crates/h5jive/src/app/inspector/views/profiles.rs`. Static map and globe
preparation, embedded-Earth upload, and drawing live in
`crates/h5jive/src/app/figure_consumer.rs` with shared helpers from
`crates/h5jive/src/core/geospatial.rs`,
`crates/h5jive/src/app/inspector/views/world_map/mod.rs`,
`crates/h5jive/src/app/inspector/views/globe/mod.rs`, and
`crates/h5jive/src/rendering/earth.rs`.

Paired regressions invoke the actual scalar, RGB, and comparison GUI drawing
functions with completed data, then compare them with the offscreen consumer.
They cover custom limits, zoom, descending coordinates, row inversion,
logarithmic color mapping, and visible/hidden NaN, infinity, and fill cells.
Scalar export legend geometry is compared separately. Same-backend
data-interior samples allow one 8-bit channel step and plot edges allow one
logical pixel; these tolerances do not excuse different scientific values or
masks. RGB tests also assert native pixel aspect. Comparison checks cover the
plot and its annotations, excluding the interactive plugin control rail from
the figure. The offscreen consumer test also renders a profile prepared through
the shared profile drawing path, a 3D projection prepared through the shared
volume drawing path, and scalar map and globe figures plus an RGB map prepared
through the shared geospatial path. Cross-backend fonts and antialiasing are
not pixel-identical.

Graphics tests explicitly report unavailable adapters; set
`H5JIVE_REQUIRE_FIGURE_GPU=1` when running them to make missing graphics support
a failure. CPU regressions separately verify masks, metadata, full-plane versus
overview extrema, recipe validation and round trips, relocated inputs, CLI
argument handling and output policy, and applied range restoration.

The supported output set is `scalar_2d`, `rgb`, `value_comparison`,
`profile_1d`, `plot_1d`, `spatial_3d`, `world_map`, and `globe`. Table, dual-pane
composition, animation, batch expansion, custom plugin outputs, and
vector-native output are not recipe outputs. Map and globe recipes are static
figures: interactive post-render navigation and detail refinement, satellite
swath animation, and external high-resolution Earth backgrounds are not recipe
outputs. Existing native view export continues to use `app/export.rs`; recipes
are additive and never required for normal GUI use.

## Performance comparison plots

The standalone `benchmarks/setup.sh` launcher measures data-access calls
through `hdf5-metno`, `hdf5-pure`, and the actual `h5jive-data` public API.
It generates 12 HDF5 workloads adapted from the PureHDF benchmark suite;
these do not measure GUI rendering or run PureHDF itself. Every stack returns
the same complete selection as `f64`, including allocation and conversion.
All returned values are checked outside timing. The 100-value slice reads
exactly row 0, columns 100–199; other cases read every value, without
sampling, aggregation, or interpolation. Compressed fixture values remain
exactly representable in `f64`; no scientific dataset or derived statistic
is changed by these benchmark presentation methods.

By default, the suite records 20 individual measured samples after 3 warmups,
uses fresh library handles, and measures both prepared-reader `read` latency
and `end-to-end` open/lookup/read latency. Closing and output deallocation are
excluded. `--run`, `--backend`, `--samples`, `--warmup`, `--phase`, and
`--cache` select the workload and measurement policy. `--cache warm` retains
readers between operations; end-to-end always opens fresh readers. Cache
budgets remain the application/library defaults, rather than a common budget.
The OS page cache is uncontrolled and warmed by generation and previous
operations; fresh handles must not be interpreted as cold storage reads.
Each backend receives a separate byte-identical file copy so native HDF5
cannot share retained file/dataset caches across comparison series. Copying
is outside timing and also warms the OS page cache.
H5Jive includes its public API's path lookup and metadata work, and its
end-to-end phase includes browser-tree discovery.

Matplotlib plots show median latency with 25th–75th percentile whiskers on a
logarithmic time axis. Percentiles use linear interpolation between adjacent
sorted observations; whiskers show sample spread, not confidence intervals.
The full suite produces three grouped figures, with four workload panels in
each: basic reads/compression, fixed-size chunk indexes, and extensible-array/
B-tree v2 indexes. Each panel compares the selected fresh-read, retained-read,
and end-to-end series with a shared backend legend. The default arrangement
has two columns; `--plot-columns` selects the column count. Each panel uses
independent logarithmic time limits, so visual positions across panels are
not a common scale. Grouping does not combine observations or change any
summary statistic. Replotting replaces the earlier individual/overview image
files with these grouped figures, preserving raw observations and CSV values.
CSV output also includes the 95th percentile, min/max, and output MiB/s based
on returned `f64` bytes and median latency. This rate does not represent
compressed disk bandwidth. Workload contents, output types, allocation rules,
and cache settings differ from the reference suite, so its published website
numbers are not directly comparable. AVUELO screenshots are functional
rendering evidence and have no comparative timing interpretation.

See the [benchmark contract](../../benchmarks/io/README.md) for all fixture
layouts, timing boundaries, reproducibility metadata, limitations, and
commands. The implementation is `benchmarks/io/runner.rs` and `fixtures.rs`,
registered as a feature-gated example of `h5jive-data`; `plot.py` computes the
summary and renders PNG/SVG plots. These standalone tool controls use CLI
flags; application methods and their runtime DIP settings are unchanged.

The optional `--suite avuelo` mode measures three real-product stored-read
workflows: three full RGB band planes (default indices 37/23/14), all
wavelengths at the center pixel, and a centered 256 × 256 window in band 23.
`--input`, `--dataset`, `--rgb-bands`, `--pixel`, `--window`, and `--band`
select the input and read geometry. These reads allocate `f64` output without
sampling, aggregation, CF decoding, RGB stretch, or rendering. Each
backend/workload/timing series runs in its own subprocess on the same
read-only input, avoiding cross-backend native cache sharing. Parent h5py
reference reads and hashing warm the uncontrolled OS cache. File setup,
allocation/conversion, path lookup, warmups, and read/end-to-end timing
boundaries follow the documented public-API contract.

Every warmup and sample must match an independent h5py canonical little-endian
`f64` digest, normalizing NaN payloads while retaining signed zeros and
infinities. The final output of each series also matches elementwise; finite,
NaN, infinity, and explicit-fill counts are checked. Fill counts use the
explicit marker cast to float32; other CF/default mask rules are outside
this raw-read contract. Nine source center positions are compared against
pyproj/PROJ inverse projection using the source WKT, WGS84/UTM zone 16N to
longitude/latitude. `--coordinate-tolerance` defaults to 1e-7 degrees for the
maximum component error; geodesic differences are recorded in metres. The
published reference environment uses pyproj 3.8.0/PROJ 9.8.1. h5py is a
separate binding that shares native HDF5; PROJ is an independent coordinate
implementation. These checks cover selected center positions and stored
reads, not footprint geometry, CF conformance, or RGB/GUI correctness.

The AVUELO figure groups three latency panels with a fourth panel showing
the maximum isolated-worker peak RSS across selected modes per backend and
workload. Linux/macOS `getrusage` high-water marks include worker setup,
warmups, read outputs/caches, digest checks, and final output writing; they
exclude the parent Python reference process and GUI. They are lifetime peaks,
not incremental read allocations or repeated per-call observations. Other
platforms report memory unavailable. The input hash is checked before and
after the run, and any value/coordinate/series failure fails the report.
Numerical source values and application-derived statistics are unchanged.
Implementation and named positive/negative controls live in
`benchmarks/avuelo/run.py`, `worker.rs`, and `test_reference.py`; backend
adapters are shared with the synthetic suite in `benchmarks/io/reader.rs`.
See the [AVUELO measurement contract](../../benchmarks/avuelo/README.md).

## Interpretation limits

- Mosaic methods do not apply quality flags, uncertainty weights, or observation
  error models. Combine scientifically comparable observations.
- Footprint overlap uses spherical area for polygons linear in longitude and
  latitude. It is not ellipsoidal/geodesic intersection or conservative remapping
  of extensive quantities. Invalid geometry cannot silently become center data.
- Scan flags filter samples; they do not correct for viewing geometry,
  atmospheric effects, or calibration differences.
- Reduced-detail map cells and sampled 3D volumes are display previews. Do not
  use them as substitutes for native-resolution data in quantitative analysis.
- Virtual RGB composites and their configured stretches are presentation
  outputs, not stored or calibrated scientific products. Use the source bands
  for quantitative work.

## Implementation map

| Method | Main implementation |
| --- | --- |
| Initial table and 2D spatial-axis discovery | `crates/data-source/src/geolocation.rs`, `crates/h5jive/src/core/model.rs`, `crates/h5jive/src/app/inspector/jobs.rs` |
| Gridded-mosaic sampling and aggregation | `crates/data-source/src/subset/mosaic.rs` |
| Shared geographic axis-edge inference | `crates/data-source/src/axis_edges.rs` (used by `crates/data-source/src/subset/mosaic.rs` and `crates/h5jive/src/core/geospatial.rs`) |
| Checked bounded dataset traversal | `crates/data-source/src/traversal.rs` (used by statistics, dataset comparison and operations, Find / Replace, and marker rewrites) |
| Subset geolocation and coordinate selection | `crates/data-source/src/subset/mod.rs` |
| Projected CRS parsing and geolocation | `crates/data-source/src/crs.rs`, `crates/data-source/src/geolocation.rs` |
| Subset-export provenance metadata | `crates/data-source/src/subset/provenance.rs` |
| Statistics and sampled approximations | `crates/data-source/src/statistics.rs` |
| Map footprint and reduced-detail aggregation | `crates/h5jive/src/core/geospatial.rs`, `crates/h5jive/src/app/inspector/views/world_map/mod.rs` |
| Paired virtual geographic coordinate reads | `crates/data-source/src/raster/catalog.rs`, `crates/data-source/src/file.rs`, `crates/data-source/src/backends/envi/mod.rs`, `crates/data-source/src/backends/geotiff/mod.rs`, `crates/data-source/src/products/enmap/mod.rs` |
| Virtual derived recipes, plans, and on-demand reads | `crates/data-source/src/derived/mod.rs` |
| Spectral wavelength discovery and preset matching | `crates/data-source/src/derived/spectral.rs` |
| Virtual RGB channel reads, stretch, and 2D view (including resolution bubble, plot styling, centered aspect fitting, right-side zoom controls with full-extent clamping, and coalesced navigation loading) | `crates/h5jive/src/core/rgb.rs`, `crates/h5jive/src/rendering/rgb.rs`, `crates/h5jive/src/app/background_job.rs`, `crates/h5jive/src/app/inspector/views/rgb.rs`, `crates/h5jive/src/app/inspector/views/slice2d/mod.rs`, `crates/h5jive/src/app/inspector/views/slice2d/layout.rs` |
| Shared 2D framing, tick/label geometry, and prepared-heatmap drawing | `crates/h5jive/src/rendering/layout.rs`, `crates/h5jive/src/app/inspector/views/plot2d.rs`, `crates/h5jive/src/app/inspector/views/heatmap.rs` |
| Typed 2D/RGB/comparison/1D profile/3D volume/map/globe preparation requests, loading, and shared comparison calculations | `crates/h5jive/src/core/heatmap.rs`, `crates/h5jive/src/core/rgb.rs`, `crates/h5jive/src/core/value_comparison.rs`, `crates/h5jive/src/core/model.rs`, `crates/h5jive/src/core/profile_view.rs`, `crates/h5jive/src/app/inspector/views/profiles.rs`, `crates/h5jive/src/rendering/volume.rs`, `crates/h5jive/src/app/figure_consumer.rs` |
| Versioned figure recipes, GUI recipe export, and windowless `h5jive plot` | `crates/h5jive/src/app/recipe.rs`, `crates/h5jive/src/app/plot.rs`, `settings/recipes/`, `crates/h5jive/src/app/figure_consumer.rs`, `crates/h5jive/src/app/offscreen.rs`, `crates/h5jive/src/app/screenshots.rs` |
| Automatic spectral grouping and cross-cube product recipes | `crates/data-source/src/derived/spectral.rs`, `crates/data-source/src/derived/mod.rs` |
| RGB view availability and 1D/3D fallback | `crates/h5jive/src/app/settings.rs`, `crates/h5jive/src/app/inspector/jobs.rs`, `crates/h5jive/src/app/shell/layout.rs` |
| Internal planar RGB volume kernel (not exposed in 3D projection) | `crates/h5jive/src/core/model.rs`, `crates/h5jive/src/rendering/volume.rs`, `crates/h5jive/src/app/volume_raycast.rs`, `crates/h5jive/src/app/inspector/views/spatial3d/tests.rs` |
| Virtual derived map/globe channel loading | `crates/h5jive/src/core/geospatial.rs`, `crates/h5jive/src/app/inspector/views/geo_figure.rs` |
| Shared map/globe figure orchestration and resolution badge | `crates/h5jive/src/app/inspector/views/geo_figure.rs` |
| Colorbar rendering, range modes, shared statistics reuse, value badge, and side-legend geometry | `crates/h5jive/src/app/inspector/views/colorbar.rs`, `crates/h5jive/src/app/inspector/jobs.rs`, `crates/h5jive/src/app/view_state.rs`, `crates/h5jive/src/app/inspector/views/figure_layout.rs`, `crates/h5jive/src/rendering/layout.rs` |
| Adaptive/Fixed resolution policy and point budgets | `crates/h5jive/src/core/resolution.rs`, `crates/h5jive/src/app/resolution.rs` |
| Globe satellite swath animation and illustrative orbit placement | `crates/data-source/src/satellite.rs`, `crates/data-source/src/geolocation.rs`, `crates/h5jive/src/core/satellite.rs`, `crates/h5jive/src/app/inspector/views/globe/satellite.rs`, `crates/h5jive/src/app/inspector/views/globe/mod.rs` |
| 3D raycast and volume previews | `crates/h5jive/src/rendering/volume.rs`, `crates/h5jive/src/app/volume_raycast.rs` |
| Export capture, composition, and publication | `crates/h5jive/src/platform/capture.rs`, `crates/h5jive/src/rendering/figure.rs`, `crates/h5jive/src/app/export.rs`, and the view-specific figure modules |
| Runtime defaults and limits | `settings/runtime/` and `settings/build/resource_limits.dip` |
