# Virtual derived-dataset methodology contract

This is a scoped, self-defined H5Jive contract for read-only derived datasets,
not an external standard, certification, or a claim that arbitrary spectral
indexes are supported. [requirements.json](requirements.json) links each
requirement to repository implementation files and named tests:

| ID | In-scope behavior | Checks |
| --- | --- | --- |
| H5-DER-001 | Canonical `/<source>/@h5jive/<operation>/<args>` recipes; unknown, noncanonical, and derived-of-derived recipes rejected; native names preserved | `derived-registry`, `native-namespace` |
| H5-DER-002 | On-demand physical values, masks, statistics, attributes, axes, and geolocation; read-only; no file writes | `virtual-reads`, `native-namespace` |
| H5-DER-003 | RGB and named-preset RGB `[3, row, column]` plans, channel order, canonical labels, region bounds, and invalid recipe rejection | `rgb-shape-order` |
| H5-DER-004 | Joint-valid independent percentile stretch, midpoint constant channels, overflow-safe clamping, gamma, fill color, and unchanged source samples | `rgb-stretch` |
| H5-DER-005 | Bounded 2D RGB loads, fixed planar 3D true-color rendering and picking, map/globe channel collocation, cancellation, and view cache cleanup | `rgb-bounded`, `rgb-map-collocation`, `rgb-view`, `rgb-3d-plane` |
| H5-DER-006 | Overflow-safe normalized difference `(A - B)/(A + B)`, missing/nonfinite/zero-denominator masking, units, and map coordinates | `normalized-difference`, `normalized-map` |
| H5-DER-007 | Product-agnostic matching of configurable product-level named RGB presets and normalized-difference wavelengths within tolerance, micrometre conversion, three-band ENVI/GeoTIFF RGB fallback, DIPL override loading, and malformed-metadata resilience | `spectral-presets`, `spectral-discovery`, `wavelength-match`, `malformed-wavelength` |
| H5-DER-008 | Leading-axis removal, preserved coordinate and projected-axis geolocation, and rejection of band-varying coordinates | `projected-axes` |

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
The 3D RGB checks are in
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
- Registry-backed derived recipes evaluated on demand with canonical paths,
  physical source values, and existing missing markers.
- Display-only RGB composites in 2D, 3D projection, World map, and Globe with
  independent per-channel percentile stretches over jointly valid samples.
- Normalized difference with overflow-safe arithmetic and zero-denominator
  masking, available in Data, Statistics, 2D, World map, and Globe.
- Automatic named RGB and normalized-difference entries from product-level
  `viewer.spectral` DIPL settings, with five bundled RGB presets, user-extensible
  `rgb_presets` entries, and the three-band ENVI/GeoTIFF RGB fallback.

## Partial or deliberately limited

- Only the built-in `rgb`, `rgb_named`, and `normalized_difference` operations
  are registered. There is no expression engine, dynamic plugin registry, or
  cross-file band selection.
- RGB display stretches are presentation-only and can change with zoom, region,
  percentiles, gamma, and the active data color profile. They are not stored
  scientific values.
- 3D RGB composites are fixed planar row/column images, not color volumes: the
  channel axis is hidden and cannot be remapped, and scalar colormap, colorbar,
  opacity, visibility, and depth-shading controls do not apply.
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
