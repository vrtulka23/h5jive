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
| H5-DER-004 | Joint-valid independent percentile stretch, midpoint constant channels, overflow-safe clamping, gamma, caller-selected missing-pixel RGBA, and unchanged source samples | `rgb-stretch` |
| H5-DER-005 | Bounded 2D RGB loads with shared Adaptive/Fixed resolution, centered native pixel-aspect plot fitting, transparent missing pixels by default through runtime settings, right-side zoom/reset controls with full-extent zoom-out clamping, debounced/coalesced navigation loading, source row/column axis labels, plot frame styling, and edge-clamped ticks; map/globe channel collocation and independent RGB visibility with NaN, infinities, and fill hidden by default; 1D/3D RGB view restrictions and switch-to-2D behavior; cancellation, view cache cleanup, and retained internal planar-kernel regression coverage | `rgb-bounded`, `rgb-map-collocation`, `rgb-missing-visibility`, `rgb-view`, `rgb-resolution`, `rgb-centering`, `rgb-navigation`, `rgb-job-coalescing`, `rgb-frame-style`, `rgb-view-availability`, `rgb-3d-plane` |
| H5-DER-006 | Overflow-safe normalized difference `(A - B)/(A + B)` with single- and cross-source product operands, missing/nonfinite/zero-denominator masking, units, and map coordinates | `normalized-difference`, `normalized-map`, `spectral-discovery`, `derived-product-coordinates` |
| H5-DER-007 | Compatible multi-cube grouping into a root `/@h5jive/views` Derived group; product-agnostic matching of configurable product-level named RGB presets and normalized-difference wavelengths across the combined bands within tolerance; micrometre conversion; three-band ENVI/GeoTIFF RGB fallback; DIPL override loading; and malformed-metadata resilience | `spectral-presets`, `spectral-discovery`, `wavelength-match`, `malformed-wavelength` |
| H5-DER-008 | Leading-axis removal, preserved coordinate and projected-axis geolocation, matching row/column shapes and compatible spatial coordinates for product sources, and rejection of band-varying coordinates on every source | `projected-axes`, `derived-product-coordinates` |

```sh
python3 conformance/verify.py scientific-derived
```

The data-source checks are named integration tests in
[derived.rs](../../../crates/data-source/tests/derived.rs). The app and
settings checks are named unit tests in
[settings.rs](../../../crates/h5jive/src/app/settings.rs), and the rendering
checks are named unit tests in
[core/spectral.rs](../../../crates/h5jive/src/core/spectral.rs),
[rendering/rgb.rs](../../../crates/h5jive/src/rendering/rgb.rs), and
[app/inspector/views/spectral.rs](../../../crates/h5jive/src/app/inspector/views/spectral.rs).
Additional regressions cover native root-group collisions (`native-root-namespace`),
joint RGB masks and retained fill/NaN/infinity classes across region/component/statistics
reads (`rgb-joint-mask-reads`), fill propagation with valid physical marker collisions
(`derived-fill-collision`), normalized-difference fill propagation with genuine NaNs
and zero denominators (`normalized-fill-propagation`),
complete coordinate and validity comparisons including differences between the
former sampled positions and beyond a tile boundary (`complete-product-coordinates`),
and source nodata parity between direct ENVI and EnMAP ZIP reads (`enmap-source-masks`,
in [enmap_geolocation.rs](../../../crates/data-source/tests/enmap_geolocation.rs)).
`enmap-detector-registration` rejects cross-detector recipes for independent
sensor-grid cubes even when their approximate product polygons are identical,
while retaining same-detector recipes and registered-grid product coverage.
Keyed background job coalescing is covered in
[app/background_job.rs](../../../crates/h5jive/src/app/background_job.rs).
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

The pinned EnMAP-Box tutorial snapshot in
[source/enmap-box-biomass.html](source/enmap-box-biomass.html) is background
reference for the 2-98% contrast stretch, the NDVI formula, and the red 658 nm /
NIR 847 nm band pair. The five bundled RGB preset combinations are product
configuration in `settings/runtime/spectral.dip`, not a standard-prescribed
list. H5Jive's exact percentile interpolation, gamma handling, display fill
color, masks, preset list, and tolerance settings are product choices defined
here, not claims that the tutorial specifies those implementation details.

## Supported

- Numeric `[band, row, column]` cubes with a leading spectral coordinate in nm
  or micrometres and shared spatial coordinates, independent of product or file
  format (including EnMAP, AVUELO, ENVI, GeoTIFF, and general HDF5/NetCDF).
- Compatible multi-cube grouping: cubes with matching row/column dimensions and
  shared spatial coordinates contribute bands to combined `rgb_product` and
  `normalized_difference_product` entries placed in a root `/@h5jive/views`
  `Derived` group; incompatible cubes remain separate.
  Distinct coordinate arrays are validated over their full domain in bounded
  reads, including validity masks; equality at sampled endpoints/corners is
  insufficient. Shared coordinate-variable identity is sufficient, and matching
  invalid positions are allowed. Native groups and their attributes remain
  native even when their paths resemble the virtual namespace; explicit root
  group collisions reject registration rather than shadowing native metadata.
- Registry-backed derived recipes evaluated on demand with canonical paths,
  physical source values, and existing missing markers.
- Display-only RGB composites in the 2D slice, World map, and Globe with
  independent per-channel percentile stretches over jointly valid samples; the
  2D slice shares Adaptive/Fixed resolution, the resolution bubble, plot frame
  styling, and edge-clamped horizontal ticks with scalar slices, fits the plot
  frame to the native image aspect, centers it within the available panel, and
  labels the axes with the source row and column dimensions. Missing pixels are
  transparent by default; `viewer.spectral.show_missing = true` shows the active
  data fill color in 2D without adding a figure checkbox. Map and globe RGB views also hide NaN, infinities, and fill by default,
  with independent special-value switches; scalar filter choices are preserved.
  `viewer.spectral.show_missing` changes the initial RGB visibility default. The
  bounded RGB view regression checks hidden/visible/hidden raster cache changes
  and unchanged valid pixels. This display choice does not affect statistics.
  Zoom and pan reloads wait for navigation to settle and coalesce replacements
  so rapid gestures cannot accumulate open file readers.
- Normalized difference with overflow-safe arithmetic and zero-denominator
  masking, including cross-cube product operands, available in Data, Statistics,
  2D, World map, and Globe.
- Automatic named RGB and normalized-difference entries from product-level
  `viewer.spectral` DIPL settings, with five bundled RGB presets, user-extensible
  `rgb_presets` entries, and the three-band ENVI/GeoTIFF RGB fallback.

## Partial or deliberately limited

- Only the built-in `rgb`, `rgb_named`, `rgb_product`, `normalized_difference`,
  and `normalized_difference_product` operations are registered. There is no
  expression engine or dynamic plugin registry.
- RGB display stretches are presentation-only and can change with zoom, region,
  percentiles, gamma, and the active data color profile. They are not stored
  scientific values.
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
