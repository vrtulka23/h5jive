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
the alternative stored representation. In plot views one full-width button
shows the current encoding (Physical or Stored) and toggles it on each click.
It sits immediately above an identical Lin/Log toggle beside the color scale.
The 1D, 2D, 3D, world-map, and globe views share a fixed-width value/control
panel. Its compiled `gui_spacing.plot_value_panel_width` default is 107 logical
pixels, enlarged only when the font/control padding needs more room for either
encoding label; it does not shrink with the canvas. This replaces the old
per-view legend fractions. Both toggles use the shared GUI button theme.
The control layout does not change numeric decoding, scale defaults, samples,
or derived statistics.

Missing markers are recognized in stored space before decoding. Both `_FillValue` and every entry of scalar or vector
`missing_value` attributes are excluded from derived calculations; NaN and
infinities retain their separate display classes. Masked reads represent finite
missing markers with one fill sentinel. Exact copies and stored-value editing
preserve the original stored representation.

Gridded mosaics always calculate in physical space with the same packing and
missing-marker rules as masked reads. Invalid or nonfinite decoded values do
not contribute to the output value or `_count`. This includes every vector
missing marker, so correcting their exclusion can change mosaic means,
extremes, and counts compared with older exports. Native and time-series
exports retain their existing storage/encoding conventions. No quality flags
or additional missing-value inference are introduced. The shared decoding
implementation is `crates/data-source/src/numeric.rs`; read adapters are in
`lib.rs` and `subset/mod.rs`, and mosaic accumulation is in `subset/mosaic.rs`.

## Coordinates and footprints

### Geolocation

Datasets are geolocated through CF-style `coordinates`, `bounds`, and `axis`
metadata, or through the format rules under `dataset_formats` in DIPL settings.
Explicit latitude/longitude coordinates take precedence over name-based
guessing.

### Pixel corner bounds

When a format supplies four-corner latitude and longitude bounds, the world map,
globe, and gridded mosaic use those corners as the sample footprint. Corner
values must be finite and latitudes must be within -90 to 90 degrees. A sample
with invalid corner data falls back to its coordinate center.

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
detail is represented by area-averaged cells rather than by dropping values at
random. Zooming in loads finer detail and returns to native samples when the
source resolution is reached. The map cache stores decoded source planes and is
invalidated when the file changes.

The latitude/longitude graticule labels are presentation aids. Their positions
follow the visible grid lines and do not change the underlying coordinates.

### Large 3D volumes

The 3D view renders native voxels when the selected volume fits the exact
loader. Larger selections use a bounded sampled preview, labeled as such in the
view; crop the axis ranges to inspect native voxels. The preview limit is
`viewer.views.spatial_3d.preview_max_voxels`, subject to the compiled resource
ceiling in `settings/build/resource_limits.dip`.

## Interpolation policy

H5Jive does not create interpolated scientific values for analysis or export.
In particular:

- Profiles draw lines between sampled source positions; the line does not create
  new stored samples.
- 2D slices and 3D volumes may load a sampled overview before native-resolution
  tiles or voxels; the final view identifies when a preview is still in use.
- Gridded mosaics accumulate overlapping source samples and leave uncovered
  cells as NaN. They do not fill gaps by interpolation.
- Map and globe reduced-detail cells use area averages for display, not
  interpolation of missing observations.

Any future interpolation or smoothing method must be added here with its
default, settings, limitations, and effect on derived statistics before it is
presented as a data product.

## Visualizations and color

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
see the [data profile defaults](../../settings/runtime/data_colors/README.md).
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
| Map footprint and reduced-detail aggregation | `crates/h5jive/src/core/geospatial.rs`, `crates/h5jive/src/app/views/world_map/data.rs` |
| 3D raycast and volume previews | `crates/h5jive/src/app/volume_raycast.rs` |
| Export figure composition | `crates/h5jive/src/app/export.rs` and the view-specific figure modules |
| Runtime defaults and limits | `settings/runtime/` and `settings/build/resource_limits.dip` |
