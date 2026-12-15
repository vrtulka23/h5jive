# Methodologies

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

Inspector numeric views default to physical values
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
defaults, samples, or derived statistics.

Missing markers and explicit `valid_range`, `valid_min`, and `valid_max` limits
are recognized in stored space before decoding. Both `_FillValue` and every
entry of scalar or vector `missing_value` attributes are excluded from derived
calculations; NaN and infinities retain their separate display classes.
Malformed or conflicting validity metadata and nonscalar packing metadata are
rejected. The CF region API carries a separate boolean missing mask, and
statistics use that mask so a valid decoded value equal to a stored fill marker
remains valid. Tables, profiles, heatmaps, volumes, and shared world/globe loading use the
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
grid. There is no automatic CRS transformation or categorical-flag aggregation. No quality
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

## Coordinates and footprints

### Geolocation

Datasets are geolocated through CF-style `coordinates`, `bounds`, and `axis`
metadata, or through the format rules under `dataset_formats` in DIPL settings.
Generic NetCDF/CF coordinate discovery runs first, including dimension
coordinates with arbitrary names and explicit coordinate relationships. DIPL
provides fallback mappings for nonstandard layouts and supplies product-specific
scan rules and preview defaults; it does not replace valid generic coordinates.
CF time metadata also takes precedence over a configured fallback name.
All CF latitude/longitude unit aliases are recognized. Rotated geographic and
projected axis standard names are excluded from ordinary geographic axes;
transforming those coordinates to geographic positions is not implemented.
References resolve explicit paths or the closest containing/ancestor group;
dimension-aware lateral lookup is not implemented. Legacy format-specific
coordinate-name heuristics remain available. Main implementation:
`crates/data-source/src/cf/mod.rs` and `geolocation.rs`.

### Time coordinates and date filtering

Native and combined-series subset date filters interpret numeric CF time using
the declared calendar, with `standard` as the default. Supported calendars are
standard/Gregorian, proleptic Gregorian, Julian, noleap/365-day,
all-leap/366-day, and 360-day. Standard calendar arithmetic observes the 1582
Gregorian reform. Date limits are inclusive source-calendar dates, including
February 30 in a 360-day calendar. Combined series retain that calendar when
converting units to seconds since 1970; these are calendar-relative seconds,
not Unix timestamps for model calendars.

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

Explicit corner bounds take precedence over deduced edges. If neither is
available, sampling falls back to pixel centers.

## Sampling and aggregation

### Gridded mosaic

The spatiotemporal subset plugin writes one target grid per selected variable.
`Pixel mapping` controls how a source sample reaches target cells.

**Footprint overlap** is the default. Each source pixel is distributed over
every target cell it overlaps. Contributions are weighted by overlap area and
by `cos(mid-latitude)`, which reduces the distortion of equal-degree cells near
the poles. This method fills target cells between coarse source centers and
avoids many avoidable NaNs.

**Pixel centers** assigns each source sample to exactly one target cell. It is
faster and matches traditional nearest-cell binning, but a target grid finer
than the source spacing can leave empty cells.

The mosaic method then chooses how contributions become a cell value:

- `Mean` uses the area-weighted all-contribution mean, not an unweighted mean
  of sample centers.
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

### Map and globe display

Large geolocated datasets first show a labeled sampled preview and then replace
it with the full map when loading finishes. When the map is zoomed out, reduced
detail groups neighboring bounded pixels into display cells. Each cell uses the
arithmetic mean of finite, non-missing source values and the block's outer
corners; this is not an area-weighted mean. Datasets without bounds use point
sampling. Zooming in loads finer detail and returns to native samples when the
source resolution is reached. `viewer.views.world_map.max_points` (30,000 by
default) sets the whole-world display budget; `zoom_detail_factor` (4 by default)
controls its growth as zoom doubles. Both settings apply to map and globe.
Display aggregation changes the preview values, not source statistics or subset
export methods. The map cache stores decoded source planes and is invalidated
when the file changes. Main implementation: `core/geospatial.rs`.

The latitude/longitude graticule labels are presentation aids. Their positions
follow the visible grid lines and do not change the underlying coordinates.

### Large 3D volumes

The 3D view renders native voxels when the selected volume fits the exact
loader. Larger selections use a bounded sampled preview, labeled as such in the
view; crop the axis ranges to inspect native voxels. The preview limit is
`viewer.views.spatial_3d.preview_max_voxels`, subject to the compiled resource
ceiling in `settings/build/resource_limits.dip`.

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

`viewer.views.spatial_3d.hover_tooltip` defaults to `true`. Hover details are
always suppressed while any figure mouse button is down, during wheel zoom,
while the displayed raster is stale or at reduced screen resolution, and during
figure export. Picking does not change rendering, source values, masks, or
statistics. The shared traversal and picker are in `app/volume_raycast.rs`;
interaction gating and tooltip composition are in `app/views/spatial3d/mod.rs`.

## Interpolation policy

H5Jive does not create interpolated scientific values for analysis or export.
In particular:

- Profiles draw lines between sampled source positions; the line does not create
  new stored samples.
- 2D slices and 3D volumes may load a sampled overview before native-resolution
  tiles or voxels; the final view identifies when a preview is still in use.
- Gridded mosaics accumulate overlapping source samples and leave uncovered
  cells as NaN. They do not fill gaps by interpolation.
- Map and globe reduced-detail cells use arithmetic means for display, not
  interpolation of missing observations.

Any future interpolation or smoothing method must be added here with its
default, settings, limitations, and effect on derived statistics before it is
presented as a data product.

## Visualizations and color

### Scientific labels

Inspector colorbars and profile value axes use the selected dataset's
`long_name`, or **Data values** when it is absent or blank. Available `units`
are appended in parentheses. Coordinate units discovered by the backend are
appended to axis names and dimension selectors. The file tree exposes the same
dataset long name and units on hover, even with Tutorial tips disabled.
Labels are cached per dataset and pane and refreshed on file replacement,
metadata writes, and explicit reload. Long figure labels wrap without ellipses
inside the compact value panel; exported figures use that same rendering and
retain the name and units. Log mode does not add a suffix to the heading.
Existing table-cell, 2D-slice (including sampled and native tiles), map, and globe
value tooltips append source units to ordinary numeric values. They preserve
the displayed number, including exact staged table-edit text, and keep Fill,
NaN, and infinity class labels unchanged. Missing units add no suffix.
Colorbar handle tooltips also append these units to each range endpoint.

All four `viewer.labels` switches default to `true`: `show_value_units`,
`show_axis_units`, `show_long_name`, and `tree_metadata_tooltips`. These choices
affect presentation only. Unit text is taken from source metadata, with
whitespace normalized; there is no unit conversion, global-attribute fallback,
dimensional analysis, or unit validation. Stored mode still shows declared
source units alongside its explicit Stored selector. Index-based geometry and
ticks retain their existing meaning; adding coordinate units does not turn
index spacing into physical-distance spacing. Samples, masks, and derived
statistics are unchanged. Implementation: `app/labels.rs`,
`app/views/colorbar.rs`, `app/views/profiles.rs`, and `app/ui.rs`.

### Data presentation

- **Profiles (1D):** source samples against an index or coordinate axis, linear
  or logarithmic value scaling, optional top-to-bottom value origin via
  `viewer.views.profiles_1d.invert_value_axis`.
- **Slices (2D):** row 0 at the top by default to match table order, native zoom
  tiles after the overview, and optional bottom-left origin via
  `viewer.views.slice_2d.invert_row_axis`.
- **Volumes (3D):** perspective raycast, native or bounded sampled volume,
  opacity and depth dimming, and special-value visibility independent of the
  ordinary-value opacity.
- **Maps and globes:** points, pixel edges, or filled footprints; regular-grid
  footprints are deduced only when the format enables `deduce_bounds`.
  Ordinary observations always use the active data colormap, with separate
  profile colors for fill, NaN, and infinities. Data opacity adjusts transparency;
  the globe also dims colors with depth. There is no single-color override.
  This presentation change does not affect samples or derived statistics.
  Color mapping is shared in `app/views/geospatial.rs`.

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
Shared heatmap registration is in `app/views/color.rs`, profile rendering in
`app/views/profiles.rs`, and profile loading/validation in `app/settings.rs`.

Logarithmic color scales use positive finite values only. Automatic 3D linear
colors use the central 5–95% of ordinary values so rare extremes do not flatten
the palette; logarithmic colors use the positive finite range. NaN, infinity,
and fill colors are data-semantic colors, not GUI chrome colors.

In the 2D, 3D, world-map, and globe views, the vertical colorbar also sets the
display range directly. Dragging the upper or lower handle creates a fixed
display range and stretches the active colormap between the two handles so
values inside that interval use the full color scale; values outside it clamp
to the endpoint colors. Linear handles move in equal value increments and
logarithmic handles move in geometric increments over positive finite values.
Handles cannot cross and keep a small visual separation. **Auto** restores the
automatic range, including the 2D background scan when needed. Switching
**Linear** / **Log** resets any fixed colorbar limits and returns to the
automatic range for the selected scale. The handles and
**Auto** control are interactive-only and are omitted from exported figures,
which retain the selected fixed range. The behavior defaults to enabled through
`viewer.views.slice_2d.colorbar_range_drag` and can be disabled to hide the
handles. Colorbar limits, clamp colors, and logarithmic spacing affect
presentation only; they do not change source samples, masks, or derived
statistics. The shared implementation is `app/views/colorbar.rs`.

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
then the home folder.

## Interpretation limits

- Mosaic methods do not apply quality flags, uncertainty weights, or observation
  error models. Combine scientifically comparable observations.
- Footprint overlap uses planar polygon clipping with a cosine-latitude area
  factor. It is a practical equal-area approximation, not a full geodesic area
  computation.
- Scan flags filter samples; they do not correct for viewing geometry,
  atmospheric effects, or calibration differences.
- Reduced-detail map cells and sampled 3D volumes are display previews. Do not
  use them as substitutes for native-resolution data in quantitative analysis.

## Implementation map

| Method | Main implementation |
| --- | --- |
| Gridded-mosaic sampling and aggregation | `crates/data-source/src/subset/mosaic.rs` |
| Subset geolocation and coordinate selection | `crates/data-source/src/subset/mod.rs` |
| Subset-export provenance metadata | `crates/data-source/src/subset/provenance.rs` |
| Statistics and sampled approximations | `crates/data-source/src/statistics.rs` |
| Map footprint and reduced-detail aggregation | `crates/h5jive/src/core/geospatial.rs`, `crates/h5jive/src/app/views/world_map/data.rs` |
| 3D raycast and volume previews | `crates/h5jive/src/app/volume_raycast.rs` |
| Export figure composition | `crates/h5jive/src/app/export.rs` and the view-specific figure modules |
| Runtime defaults and limits | `settings/runtime/` and `settings/build/resource_limits.dip` |
