# Virtual derived-dataset methodology contract

This is a scoped, self-defined H5Jive contract for read-only derived datasets,
not an external standard, certification, or a claim that arbitrary spectral
indexes are supported. [requirements.json](requirements.json) links each
requirement to repository implementation files and named tests:

| ID | In-scope behavior | Checks |
| --- | --- | --- |
| H5-DER-001 | Canonical `/<source>/@h5jive/<operation>/<args>` recipes, including source-anchored percent-encoded multi-source product arguments; unknown, noncanonical, and derived-of-derived recipes rejected; native names preserved | `derived-registry`, `native-namespace`, `spectral-discovery` |
| H5-DER-002 | On-demand physical values, masks, statistics, attributes, axes, and geolocation; read-only; no file writes | `virtual-reads`, `native-namespace` |
| H5-DER-003 | RGB, named-preset RGB, and cross-cube `rgb_product` `[3, row, column]` plans, channel order, canonical labels, region bounds, source validation, and invalid recipe rejection | `rgb-shape-order`, `spectral-discovery` |
| H5-DER-004 | Physical RGB reads with ENVI/EnMAP gain/offset calibration; automatic reflectance detection selecting fixed 0-1 or per-channel percentile stretch; explicit shared-percentile, per-channel-percentile, and fixed modes; whole-dataset bounded overview quantiles cached and reused across zoom, 2D, map, globe, and 3D views; midpoint constant channels, overflow-safe clamping, IEC 61966-2-1 sRGB, linear, or gamma transfer; caller-selected missing-pixel RGBA; and unchanged source samples | `rgb-stretch`, `rgb-stretch-cache`, `rgb-stretch-cache-before-limits`, `rgb-stable-stretch`, `rgb-reflectance-auto`, `spectral-presets` |
| H5-DER-005 | Bounded 2D RGB loads; shared scalar/RGB Adaptive/Fixed resolution relative to the visible window, with the preferred Fixed percentage retained across temporary caps, Overview for capped or sampled windows, and Native only when fully sampled; centered native pixel-aspect plot fitting, transparent missing pixels by default through runtime settings, right-side zoom/reset controls with full-extent zoom-out clamping, debounced/coalesced navigation loading, source row/column axis labels, plot frame styling, and edge-clamped ticks; joint single-pass RGB map/globe loading with channel collocation, unchanged display-cell sampling and per-channel aggregation across chunk boundaries, source-window detail refinement with aligned channels, and independent RGB visibility with NaN, infinities, and fill hidden by default; 1D/3D RGB view restrictions and switch-to-2D behavior; cancellation, view cache cleanup, and retained internal planar-kernel regression coverage | `rgb-bounded`, `rgb-map-collocation`, `rgb-map-chunk-aggregation`, `rgb-map-window`, `map-sampling-budget`, `rgb-missing-visibility`, `rgb-view`, `rgb-resolution`, `slice2d-resolution`, `rgb-centering`, `rgb-navigation`, `rgb-job-coalescing`, `rgb-frame-style`, `rgb-view-availability`, `rgb-3d-plane`, `figure-layout-geometry` |
| H5-DER-006 | Compatible multi-cube grouping into a root `/@h5jive/views` Derived group; product-agnostic matching of configurable product-level named RGB presets across the combined bands within tolerance; micrometre conversion; three-band ENVI/GeoTIFF RGB fallback; DIPL override loading; and malformed-metadata resilience | `spectral-presets`, `spectral-discovery`, `wavelength-match`, `malformed-wavelength` |
| H5-DER-007 | Preserved RGB coordinate axes, projected-axis geolocation, matching row/column shapes and compatible spatial coordinates for product sources, and rejection of band-varying coordinates on every source | `projected-axes`, `derived-product-coordinates` |
| H5-DER-008 | Physical comparison/arithmetic admission and explicit index-mode limits | `scientific-workflows` |
| H5-DER-009 | Layout/View/Mapping rows with contextual mappings, optional disabled choices, Plot naming with legacy keys and stable Mirror/Dual footer height; cube color with preserved source identity; pane-local choices and metadata; legacy paths, native spectra and figure export; capture readiness | `cube-presentations`, `rgb-presentation-api`, `rgb-capture-readiness` |

```sh
python3 conformance/verify.py scientific-derived
```


The data-source checks are named integration tests in
[derived.rs](../../../crates/data-source/tests/derived.rs). The app and
settings checks are named unit tests in
[settings.rs](../../../crates/h5jive/src/app/settings.rs), and the rendering
checks are named unit tests in
[core/rgb.rs](../../../crates/h5jive/src/core/rgb.rs),
[rendering/rgb.rs](../../../crates/h5jive/src/rendering/rgb.rs),
[rendering/layout.rs](../../../crates/h5jive/src/rendering/layout.rs),
[app/inspector/views/plot2d.rs](../../../crates/h5jive/src/app/inspector/views/plot2d.rs),
and [app/inspector/views/rgb.rs](../../../crates/h5jive/src/app/inspector/views/rgb.rs).
Additional regressions cover native root-group collisions (`native-root-namespace`),
joint RGB masks and retained fill/NaN/infinity classes across region/component/statistics
reads (`rgb-joint-mask-reads`), fill propagation with valid physical marker collisions
(`derived-fill-collision`), complete coordinate and validity comparisons including
differences between the former sampled positions and beyond a tile boundary
(`complete-product-coordinates`),
joint RGB map channel order, collocation, and arithmetic-mean aggregation across
chunk boundaries (`rgb-map-chunk-aggregation`), cancellation during joint RGB map
reads (`rgb-map-collocation`), windowed RGB map detail channel alignment
(`rgb-map-window`), strict spatial point budgets even below one swath scanline
(`map-sampling-budget`, including gap-free source-block coverage),
and source nodata parity between direct ENVI and EnMAP ZIP reads (`enmap-source-masks`,
in [enmap_geolocation.rs](../../../crates/data-source/tests/enmap_geolocation.rs)).
`enmap-detector-registration` rejects cross-detector recipes for independent
sensor-grid cubes even when their approximate product polygons are identical,
while retaining same-detector recipes and registered-grid product coverage.
Keyed background job coalescing is covered in
[app/background_job.rs](../../../crates/h5jive/src/app/background_job.rs).
Scalar 2D visible-window Fixed resolution, temporary-cap retention, and
Native/Overview consistency are covered by `slice2d-resolution` in
[app/inspector/views/slice2d/layout.rs](../../../crates/h5jive/src/app/inspector/views/slice2d/layout.rs).
RGB plot styling and view-availability checks are in
[app/inspector/views/slice2d/mod.rs](../../../crates/h5jive/src/app/inspector/views/slice2d/mod.rs),
[app/inspector/views/slice2d/layout.rs](../../../crates/h5jive/src/app/inspector/views/slice2d/layout.rs),
[app/tests.rs](../../../crates/h5jive/src/app/tests.rs), and
[app/inspector/views/spatial3d/tests.rs](../../../crates/h5jive/src/app/inspector/views/spatial3d/tests.rs).
The retained internal planar RGB kernel checks are in
[core/model.rs](../../../crates/h5jive/src/core/model.rs),
[rendering/volume.rs](../../../crates/h5jive/src/rendering/volume.rs),
[app/volume_raycast.rs](../../../crates/h5jive/src/app/volume_raycast.rs), and
[app/inspector/views/spatial3d/tests.rs](../../../crates/h5jive/src/app/inspector/views/spatial3d/tests.rs).

The five bundled RGB preset combinations are product configuration in
`settings/runtime/rgb.dip`, not a standard-prescribed list. H5Jive's exact
percentile interpolation, automatic reflectance detection, stretch selection,
display-transfer encoding, fill color, masks, preset list, and tolerance
settings are product choices defined here. Automatic stretch uses a fixed 0-1
physical range for metadata-declared surface reflectance and a per-channel
2%-98% percentile range otherwise. The default transfer is exact IEC 61966-2-1
sRGB encoding; `linear` is available for already display-encoded RGB, and
`gamma` applies 1/gamma for explicit power-law compatibility.

## Supported

RGB percentile evidence includes
`rendering::rgb::tests::rgb_interpolated_percentiles_keep_finite_extremes_and_display_contrast`,
which forces interpolation across the full finite `f64` range in per-channel
and shared stretches and checks both finite limits and rendered contrast.
`app::settings::settings_tests::legacy_spectral_blocks_migrate_and_load_rgb_and_spectrum_settings`
loads migrated dotted and nested legacy overrides through DIPL, checks both
new settings groups and preset values, and verifies migration is idempotent.
The companion preservation regression keeps comments, metadata, multiline
strings, array values, and unrelated paths intact.

- Numeric `[band, row, column]` cubes with a leading spectral coordinate in nm
  or micrometres and shared spatial coordinates, independent of product or file
  format (including EnMAP, AVUELO, ENVI, GeoTIFF, and general HDF5/NetCDF).
- Compatible multi-cube grouping: cubes with matching row/column dimensions and
  shared spatial coordinates contribute bands to combined `rgb_product`
  entries placed in a root `/@h5jive/views` `Derived` group; incompatible cubes
  remain separate.
  Distinct coordinate arrays are validated over their full domain in bounded
  reads, including validity masks; equality at sampled endpoints/corners is
  insufficient. Shared coordinate-variable identity is sufficient, and matching
  invalid positions are allowed. Native groups and their attributes remain
  native even when their paths resemble the virtual namespace; explicit root
  group collisions reject registration rather than shadowing native metadata.
- Registry-backed derived recipes evaluated on demand with canonical paths,
  physical source values, and existing missing markers.
- Display-only RGB composites in the 2D slice, World map, and Globe. Physical
  reads apply ENVI/EnMAP per-band gain and offset calibration. Automatic stretch
  uses fixed `0-1` when the source declares surface reflectance and a per-channel
  percentile range otherwise; explicit shared-percentile, per-channel-percentile,
  and fixed-range modes are configurable. Shared-percentile stretching uses one
  range over samples jointly valid across all channels without independent channel
  gain changes; because the lower limit can be nonzero, it is a common contrast
  mapping rather than a ratio-preserving radiometric normalization. Per-channel
  stretching maximizes contrast and can shift color balance relative to
  calibrated radiance. Percentile limits use a bounded whole-dataset overview grid
  (`viewer.rgb.stretch_sample_values`, default 65,536 pixels) cached per
  dataset version and budget, so zoom and region changes keep the same stretch
  across 2D, map, globe, and 3D views. The display transfer is exact IEC
  61966-2-1 sRGB by default, linear passthrough, or 1/gamma. ENMAP L1C is
  at-sensor radiance, so its automatic per-channel-percentile plus sRGB rendering
  is a display transform rather than atmospheric correction. The 2D slice shares
  Adaptive/Fixed resolution (Fixed is relative to the visible row/column
  window, retains the preferred percentage across temporary compiled view caps,
  and reports Native only when that window is fully sampled), the resolution bubble, plot frame
  styling, and edge-clamped horizontal ticks with scalar slices, fits the plot
  frame to the native image aspect, centers it within the available panel, and
  labels the axes with the source row and column dimensions. Missing pixels are
  transparent by default; `viewer.rgb.show_missing = true` shows the active
  data fill color in 2D without adding a figure checkbox. World map and Globe
  RGB loads read all three channels jointly in bounded row chunks, assemble
  chunked planes channel-major, verify channel collocation, and use the same
  display-cell selection and per-channel arithmetic-mean aggregation across
  chunk boundaries. Map and globe RGB views hide NaN, infinities, and fill by
  default, with independent special-value switches; scalar filter choices are
  preserved.
  `viewer.rgb.show_missing` changes the initial RGB visibility default. The
  bounded RGB view regression checks hidden/visible/hidden raster cache changes
  and unchanged valid pixels. This display choice does not affect statistics.
  Zoom and pan reloads wait for navigation to settle and coalesce replacements
  so rapid gestures cannot accumulate open file readers.
- Automatic named RGB entries from product-level `viewer.rgb` DIPL
  settings, with five bundled RGB presets, user-extensible `rgb_presets`
  entries, and the three-band ENVI/GeoTIFF RGB fallback.
  Source-cube toolbar choices and initial presentation selection use these
  configured presets and the automatic fallback. Unconfigured explicitly
  registered recipes do not become extra toolbar choices. Canonical saved
  recipes and directly selected legacy RGB-only sources retain compatibility.
  `cube_mapping_ignores_unconfigured_rgb_recipes_and_keeps_dip_presets` covers
  this deliberate removal of the unused arbitrary-recipe toolbar path;
  `color_row_direct_presets_and_disabled_choices_keep_fixed_geometry` also
  checks automatic fallback selection and fixed legacy-source display.

## Partial or deliberately limited

- Only the built-in `rgb`, `rgb_named`, and `rgb_product` operations are
  registered. There is no expression engine or dynamic plugin registry.
- RGB display stretches and transfers are presentation-only. Percentile limits
  use a bounded whole-dataset overview sample and stay fixed across zoom and
  region changes for the same dataset version and display settings; they change
  with percentiles, transfer, gamma, the active data color profile, or dataset
  contents, and the overview quantiles are approximate rather than
  full-resolution statistics. Fixed ranges and transfers follow settings, and
  missing-pixel visibility follows the active data color profile. They are not
  stored scientific values or atmospheric-correction products.
- RGB composites are not offered in the 1D profile or 3D projection views.
  Selecting an RGB composite while either view is active switches to the 2D
  slice. The internal planar RGB volume kernel and its tests remain in the
  repository for regression coverage but are not exposed through the 3D
  projection view selector.
- Band-varying latitude/longitude arrays, neighborhood filters, interpolation,
  resampling, reprojection, and gap filling are not supported.
- Derived datasets are session-scoped and read-only. No materialized or
  precalculated derived cache is implemented.
- The ENVI/GeoTIFF fallback assigns bands 0, 1, and 2 only when wavelength
  matching finds no named preset for an exactly three-band cube; it does not
  infer band order from band names.

## Out of scope

- General spectral-index libraries (NDWI, EVI, SAVI, and similar).
- Dynamic algorithms loaded from configuration or third-party code.
- On-disk persistence, provenance, or invalidation of materialized derived
  products.
- Certification of arbitrary input wavelength metadata or scientific
  comparability between bands.

Physical comparison now has a separate strict admission contract (H5-DER-008). It verifies complete coordinates and declared quantity/unit semantics; raw index arithmetic is explicit. No unit conversion or coordinate resampling is claimed.
