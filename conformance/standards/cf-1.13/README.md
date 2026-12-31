# CF coverage for H5Jive's supported workflows

H5Jive targets **CF 1.13 interpretation for the workflows it provides**. It is
not a universal CF implementation or a general CF file validator. CF conformance
is a property of a dataset; an application can implement particular CF features
without supporting every construct permitted by the standard.

The enforceable [product requirements](requirements.json) link supported
behavior to code and exact tests. The [full reference inventory](reference-inventory.json)
retains 216 imported requirement/recommendation records, including the delegated
UGRID dependency. It is unreviewed reference material, not the product backlog
or a requirement to add unsupported scientific workflows.

## Coverage

| Feature / workflow | Status | Boundary of the claim |
| --- | --- | --- |
| Numeric packing and explicit missing markers / validity limits | Tested in backend reads, statistics, and subset exports | Missingness is evaluated before unpacking; all vector markers are considered |
| Explicit numeric XY plots and exact histograms | Tested for shared backend masks, numeric coordinates and strict coordinate pairing | Stored-space masks precede decoding; irregular numeric spacing and quantity units are retained; no calendar/date tick or unit conversion, categorical coordinates, implicit joins or mesh interpretation |
| NetCDF default fills and implicit validity | Tested for backend interpretation | Type-specific NUG rules, floating-point spacing, signed-byte exception; plain HDF5 remains unaffected |
| Exact 64-bit missing markers / validity | Tested in CF region API and statistics | Masking occurs before f64 conversion; returned numeric values remain f64 and may be rounded |
| Wide integer subset exports | Restricted and tested | Masks are compared as integers. Valid 64-bit values not exactly representable as doubles are rejected before publication |
| Scientific figure labels | Tested for existing inspector and comparison workflows | Available long names, dataset units, and discovered axis units are displayed and retained in figures; unity (`1`) and blank units are treated as absent; coordinate values equal to their source index are omitted from table, plot, 3D-axis, and hover labels; the shared structured data-value hover layout, delayed figure hover dwell/reset behavior, tree metadata tooltips, wrapping, pane isolation, and reloads are covered. The Dataset value comparison plugin uses the primary dataset's coordinate metadata, long name, and units, offers Physical/Stored encoding for packed inputs, and provides zoom, Linear/Log, and the shared preferred Full/2%-98%/Q1-Q3 range button plus Custom; comparison 2%-98% and Q1-Q3 use preview quantiles with fallback, and operation-specific Full ranges and result units are covered. Figure colorbars use the shared preferred-range button with persisted Full/2%-98%/Q1-Q3 preference and Custom; finite constant ranges remain visible as a solid labeled bar and map to the middle colormap color; inspector quantiles reuse the Statistics/Distribution cache, and the control spacing and bottom alignment apply to all figure views, including 3D. No unit conversion or validation |
| GUI missing-value classification | Tested | Tables/scalars, profiles, heatmaps, volumes, and shared world/globe data use explicit validity. Sampling, profile zoom-window reads, aggregation, and map caches preserve it |
| Map and globe viewport resolution | Supported, with focused tests | A whole-dataset overview drives auto-fit, auto-center, and colorbar auto-range. Detail loads refine the visible source-cell window for projected grids, regular latitude/longitude grids, and swaths when aggregated overview footprints cover every source block; sampled centers, native-pixel footprints, missing block footprints, or omitted slices instead retain the full source window while preserving full-plane coordinates, footprints, gaps, and aggregation. Adaptive detail is bounded by zoom and by the projected, viewport-clipped screen coverage of overview footprints times `viewer.views.world_map.screen_samples` (power-of-two buckets, compiled render ceiling), so subpixel cells aggregate instead of appearing as sparse points. Swath rows and columns are grouped when one scanline exceeds the budget. The budget is shared across selected leading-axis slices, uniformly sampling stored slice indices when necessary without temporal interpolation or averaging. While a new detail loads, the last completed detail layer remains on top so already focused cells stay sharp, with overview or preview covering newly exposed cells; filled area footprints are never stride-thinned, fixed mode retains its preferred percentage across temporary view and screen caps, and the badge reports Updating until detail matches and Native only when the visible window is fully sampled |
| Regular 1D geographic axes and static geolocated swaths | Supported, with focused tests | Generic NetCDF/CF dimension coordinates, geographic aliases and explicit / ancestor references take precedence; DIPL fills nonstandard metadata. Discovered geographic or projected spatial dimensions become the initial table rows/columns and 2D-slice axes ahead of leading-time or leading-dimension defaults. Native and derived auxiliary coordinates, their bounds, and grid mappings are listed in the Coordinates tab with source, role, shape, units, bounds, and CRS. No dimension-aware lateral lookup |
| Globe satellite swath animation | Supported when a DIPL mapping resolves geometry and time variables | Accepts per-pixel, per-scanline, and per-column geometry variables, broadcasts scanline and column arrays to pixels, interprets CF-style elapsed-time unit prefixes including milliseconds, microseconds, minutes, hours, and days into seconds, reads bounded tiles, filters fill/non-finite/out-of-range positions and non-positive altitude, preserves real elapsed time, altitude, positions, and angles with declared units, uses deterministic uniform reservoir sampling when the sample budget is exceeded, selects the nearest stored sample without interpolation, expands a compact figure-clamped bottom-left Satellite swath bubble on click, draws the orbit trail, scan ray, satellite icon, and pixel target with paired dark/light contrast rendering, keeps all readout values in that expandable bubble with no second moving readout, keeps the globe interactive during playback and pause without dismissing the bubble, and uses an illustrative compressed orbit radius while real values remain in the readout. Interactive-only; no orbit propagation or altitude/angle unit conversion |
| Native spectra | Supported for leading-wavelength rank-three cubes | Physical/Stored sampling preserves exact missing masks and calibrated fill collisions; per-band means and counts use finite nonmissing native pixels. Wavelengths in nm/um are normalized to nm; long names and physical units label curves. Spatial image, map, and globe picking is explicit. No arbitrary axis layouts, per-band RPC geolocation, spectral interpolation, detector registration, or physical-area weighting. See [spectrum methods](../../../docs/src/methodologies.md#native-spectrum-bubble) and the separate scoped spectrum contract |
| Projected Transverse Mercator / UTM grids | Supported for map and globe geolocation | Reads CF `grid_mapping` WKT or CF Transverse Mercator parameters and 1D projected x/y axes, then converts cell centers and corners to longitude/latitude. Both spatial orders use dimension identity. Declared bounds take precedence; midpoint deduction requires `deduce_bounds = true`, and gaps are not aggregated into rectangles. Axis units must be metres or kilometres; CF offsets follow each axis's units. WKT uses metres/degrees, WGS 84 and Greenwich. Other datums, units, ellipsoids and projections are rejected rather than transformed |
| Paired geographic coordinate reads | Tested for geographic and UTM ENVI rasters; shared by GeoTIFF and EnMAP rasters | Matching virtual latitude/longitude center or corner-bound pairs are evaluated in one geolocation traversal and match independent masked reads. Non-paired requests, non-raster backends, and mismatched paths fall back to independent reads; values, masks, and statistics are unchanged |
| Footprints and bounds | Partial | Rendering uses explicit quadrilaterals or configured regular-grid deduction. Bounds editing validates dimension identities and interval/polygon vertex counts; arbitrary polygons are not rendered |
| Satellite swath preview and inspection | Supported for configured geometry | Default repeated source-column sweeps with even display cadence; alternate reservoir/time mode; exact scanline/pixel reads; Sun annotation and stable cross-track/geographic projection use stored angles with recognized units; true angles remain separate from projected vectors. No ephemeris, scanner-plane reconstruction or scientific retrieval is implied |
| Time filtering and combined-series time conversion | Supported for six calendar families | Standard/Gregorian, proleptic Gregorian, Julian, 365-day, 366-day, 360-day; series retain the calendar and require strictly increasing per-product time |
| Native / series / mosaic numeric export encoding | Tested | Physical doubles; packing applied once, validity limits transformed, stale actual_range omitted; products can have different packing |
| Retained export metadata dependencies | Tested within existing export layouts | Native/series exports include ancillary and cell-measure fields on the same grid, preserve scalar CRS containers and unit-length dimensioned CRS/grid-mapping variables as scalar outputs, and rewrite references. Retained links and real dimension identities are checked before publication. Incompatible, missing, or unsupported dependencies stop the export |
| H5Jive-generated export metadata | Tested | Native, series, and mosaic exports declare CF-1.13, add CF geographic/time/channel metadata for generated variables, drop placeholder `standard_name` values (`unknown` or empty), and keep grouped references local. Other source variable metadata is copied without controlled-vocabulary validation |
| Independent CF-1.13 certification | Not available | No CF 1.13 checker suite exists. The pinned IOOS compliance-checker provides its latest suite, `cf:1.12`, and is run independently across 14 export layouts with documented version, dimension-order, and grouped-check limitations |
| Legacy `_Unsigned` reinterpretation | Not implemented | Native unsigned NetCDF types are supported; reinterpreting a signed variable through the legacy attribute is not |
| General unit conversion and controlled-vocabulary validation | Not provided | Unit labels and geographic aliases are supported; there is no complete UDUNITS converter or standard-name-table validator |
| UTC / TAI / leap-second / custom calendars / calendar=none | Not interpreted | Time interpretation reports unsupported calendars; unknown calendars never silently fall back to Gregorian |
| Rotated grids, other projections, and parametric vertical coordinates | Not interpreted as those coordinate systems | Raw arrays remain inspectable where the storage type is supported. Map and globe views require geographic coordinates or a supported projected Transverse Mercator/UTM grid. Subset discovery and export still require geographic latitude/longitude coordinates |
| Meshes / UGRID, ragged discrete sampling, general geometries, CF aggregation and gathering | No semantic decoder | Opening underlying NetCDF objects does not establish interpretation of their scientific topology or compression conventions |
| SGRID, ACDD and other conventions | Outside this CF interpretation contract | Add separately versioned catalogs when corresponding functionality is provided |

**The supported-workflow contract has executable evidence for all 17 registered requirements.**
Run the verifier to establish PASS/FAIL for a checkout. This does not certify
arbitrary files or imply support for the excluded features below.

## Run and inspect the evidence

```sh
python3 conformance/verify.py cf-1.13
```

The independent checker environment is pinned in
[requirements.txt](../../independent/ioos/requirements.txt). Create it once with
Python 3.11 or newer (CI uses 3.12):

```sh
python3 -m venv conformance/independent/ioos/.venv
conformance/independent/ioos/.venv/bin/python -m pip install \
  -r conformance/independent/ioos/requirements.txt
```

The JSON catalog contains every exact Rust check command and
implementation link. Tests create deterministic local fixtures and include
classic NetCDF, NetCDF-4 and CDF-5 where relevant. A passing test is evidence
for its assertions, not proof of every clause in the referenced CF chapter.

| Check | Implementation | Exact test name |
| --- | --- | --- |
| Explicit validity | [numeric.rs](../../../crates/data-source/src/numeric.rs) | `cf_numeric_masks_before_unpacking_and_excludes_all_markers` |
| Malformed metadata | [numeric.rs](../../../crates/data-source/src/numeric.rs) | `cf_numeric_rejects_conflicting_or_malformed_validity_attributes` |
| Physical fill collision | [lib.rs](../../../crates/data-source/src/lib.rs), [statistics.rs](../../../crates/data-source/src/statistics.rs) | `scientific_validity_mask_survives_decoded_fill_collision` |
| Default fills | [numeric.rs](../../../crates/data-source/src/numeric.rs) | `cf_netcdf_default_fill_and_implicit_limits_respect_storage_precision` |
| Implicit limits | [numeric.rs](../../../crates/data-source/src/numeric.rs) | `cf_explicit_integer_fill_defines_implicit_range_unless_limits_are_declared` |
| Exact integer masks | [integer.rs](../../../crates/data-source/src/numeric/integer.rs) | `scientific_integer_masks_keep_adjacent_64_bit_values_distinct` |
| Geospatial special-value colors | [geospatial.rs](../../../crates/h5jive/src/app/inspector/views/geospatial.rs) | `app::inspector::views::geospatial::tests::geospatial_observation_colors_preserve_explicit_special_classes` |
| Calendar arithmetic | [cf/time.rs](../../../crates/data-source/src/cf/time.rs) | `cf_calendar_dates_keep_their_calendar_and_reform_rules` |
| Calendar policy | [cf/time.rs](../../../crates/data-source/src/cf/time.rs) | `cf_calendar_date_filters_support_model_dates_and_reject_unknown_calendars` |
| Group scope | [cf/mod.rs](../../../crates/data-source/src/cf/mod.rs) | `cf_references_obey_group_scope_and_explicit_paths` |
| Geographic units | [geolocation.rs](../../../crates/data-source/src/geolocation.rs) | `cf_geographic_unit_aliases_do_not_turn_rotated_axes_into_geographic_axes` |
| Projected grid mapping | [crs.rs](../../../crates/data-source/src/crs.rs), [geolocation.rs](../../../crates/data-source/src/geolocation.rs) | `cf_projected_grid_mapping_geolocates_transverse_mercator_axes` |
| Projected map loading | [geospatial.rs](../../../crates/h5jive/src/core/geospatial.rs) | `app::inspector::views::world_map::tests::projected_utm_grid_geolocates_derives_footprints_and_aggregates_on_map` |
| Paired geographic coordinate reads | [raster/catalog.rs](../../../crates/data-source/src/raster/catalog.rs), [file.rs](../../../crates/data-source/src/file.rs), [envi/mod.rs](../../../crates/data-source/src/backends/envi/mod.rs), [geotiff/mod.rs](../../../crates/data-source/src/backends/geotiff/mod.rs), [enmap/mod.rs](../../../crates/data-source/src/products/enmap/mod.rs) | `geographic_coordinate_pair_matches_separate_reads_for_geographic_and_utm_rasters` |
| Projected axis units and CF datum rejection | [geolocation.rs](../../../crates/data-source/src/geolocation.rs) | `cf_projected_geolocation_normalizes_units_and_rejects_unsupported_crs` |
| WKT datum and unit rejection | [crs.rs](../../../crates/data-source/src/crs.rs) | `crs::tests::rejects_non_wgs84_datums_and_non_metre_degree_wkt` |
| Date-line flat-map fit | [geospatial.rs](../../../crates/h5jive/src/core/geospatial.rs) | `core::geospatial::cell_tests::flat_map_fit_keeps_dateline_samples_and_footprints_visible` |
| Visible source-window selection | [geospatial.rs](../../../crates/h5jive/src/core/geospatial.rs) | `core::geospatial::cell_tests::visible_source_window_tracks_wrapped_dateline_bounds`, `core::geospatial::cell_tests::visible_source_window_keeps_footprints_whose_center_is_outside`, `core::geospatial::cell_tests::visible_source_window_keeps_unsampled_points_between_overview_centers`, `core::geospatial::cell_tests::visible_source_window_refines_complete_aggregated_footprints` |
| Windowed projected and geographic loads | [geospatial.rs](../../../crates/h5jive/src/core/geospatial.rs), [world_map/tests.rs](../../../crates/h5jive/src/app/inspector/views/world_map/tests.rs) | `app::inspector::views::world_map::tests::projected_window_matches_full_native_loading_and_aggregation`, `app::inspector::views::world_map::tests::geographic_window_reads_absolute_cells_and_aggregates_window_values`, `app::inspector::views::world_map::tests::swath_window_matches_full_loading_and_keeps_bounds_absolute` |
| Map resolution badge, retained detail, and view caps | [geo_figure.rs](../../../crates/h5jive/src/app/inspector/views/geo_figure.rs), [resolution.rs](../../../crates/h5jive/src/app/resolution.rs) | `app::inspector::views::geo_figure::tests::render_badge_reports_updating_until_detail_matches`, `app::inspector::views::geo_figure::tests::visible_geo_data_keeps_focused_detail_while_new_detail_loads`, `app::resolution::tests::temporary_view_cap_keeps_the_preferred_percent` |
| Strict map/globe point budgets | [geospatial.rs](../../../crates/h5jive/src/core/geospatial.rs), [world_map/tests.rs](../../../crates/h5jive/src/app/inspector/views/world_map/tests.rs) | `core::geospatial::cell_tests::swath_sampling_respects_budgets_smaller_than_one_scanline`, `core::geospatial::cell_tests::map_budget_is_shared_across_selected_times`, `app::inspector::views::world_map::tests::geographic_window_small_budget_covers_cells_and_preserves_means`, `app::inspector::views::world_map::tests::projected_window_budget_bounds_all_times_without_temporal_averaging` |
| Close-up globe detail coverage | [globe/mod.rs](../../../crates/h5jive/src/app/inspector/views/globe/mod.rs) | `app::inspector::views::globe::centering_tests::close_zoom_texture_mesh_covers_the_entire_detail_window` |
| GOME-2 satellite geometry | [satellite.rs](../../../crates/data-source/src/satellite.rs), [geolocation.rs](../../../crates/data-source/src/geolocation.rs) | `gome2_satellite_track_matches_real_geolocation_and_metadata` |
| Satellite broadcast layouts and time units | [satellite.rs](../../../crates/data-source/src/satellite.rs) | `scanline_broadcast_satellite_track_resolves_rule_and_milliseconds` |
| Globe satellite overlay | [globe/satellite.rs](../../../crates/h5jive/src/app/inspector/views/globe/satellite.rs) | `app::inspector::views::globe::satellite::tests::satellite_readout_uses_real_values_and_declared_units` |
| Globe satellite playback | [core/satellite.rs](../../../crates/h5jive/src/core/satellite.rs) | `core::satellite::tests::satellite_progress_selects_nearest_stored_sample_by_time` |
| Globe satellite reset | [view_state.rs](../../../crates/h5jive/src/app/view_state.rs) | `app::view_state::tests::satellite_animation_reset_invalidates_track_and_playback` |
| Globe satellite settings | [app/tests.rs](../../../crates/h5jive/src/app/tests.rs) | `app::tests::satellite_animation_settings_load_with_presentable_defaults` |
| Model-calendar export | [subset/](../../../crates/data-source/src/subset/) | `cf_native_and_series_exports_exclude_vector_missing_values_and_keep_model_calendar` |
| Physical export representation | [subset/](../../../crates/data-source/src/subset/) | `cf_all_subset_exports_write_physical_values_and_compatible_metadata` |
| CF-1.13 declaration and generated metadata | [subset/](../../../crates/data-source/src/subset/) | `cf_exports_declare_cf_1_13_and_required_coordinate_metadata` |
| Group-local references | [subset/dependencies.rs](../../../crates/data-source/src/subset/dependencies.rs) | `cf_exports_keep_group_references_local` |
| Unit-length CRS containers | [subset/dependencies.rs](../../../crates/data-source/src/subset/dependencies.rs) | `cf_exports_preserve_unit_length_grid_mapping_containers` |
| Lossy export rejection | [subset/](../../../crates/data-source/src/subset/) | `cf_subset_exports_reject_lossy_wide_integers_before_publication` |
| Bounds editing | [metadata.rs](../../../crates/data-source/src/metadata.rs), [dimensions.rs](../../../crates/data-source/src/cf/dimensions.rs) | `cf_bounds_editor_validates_vertices_and_dimension_identity` |
| Placeholder standard names | [subset/](../../../crates/data-source/src/subset/) | `cf_exports_drop_placeholder_standard_names` |

### Independent IOOS checker

The independent check runs
`ioos/compliance-checker@d07d07732538f11d5def03931edfc956b88ecb09`
(`6.1.1.dev169+gd07d07732`) with `-t cf:1.12 -c strict`. This is the latest
available suite: at pinning time, PyPI release `6.1.0` did not include
`cf:1.12`, and no `cf:1.13` suite existed in the upstream repository. It is
therefore independent `cf:1.12` evidence for files declaring `CF-1.13`, not
official CF 1.13 certification.

The adapter rejects unexpected failures, zero-check runs, and malformed JSON;
exit codes alone are never treated as proof. It accepts only these documented
limitations:

- `§2.6.1` reports that `Conventions` does not contain `"CF-1.12"` because the
  exports correctly declare `CF-1.13`.
- `§2.4` flags `row`/`column` auxiliary dimensions as `(A)` in root-level series
  and flags trailing spectral channels in 4-D exports. CF 1.13 makes this
  ordering a recommendation, while H5Jive preserves its established 4-D
  channel-trailing layout.
- For multi-group files, the checker's
  `check_invalid_same_named_dimension_across_groups` check is skipped because
  its `cf:1.12` implementation assumes every group has a local `time` dimension
  and compares Python `Dimension` object identity across sibling groups. It
  does not test the section 2.7.1 rule for out-of-group references. The
  `cf_exports_keep_group_references_local` test covers local references and
  root-only `Conventions`/`external_variables` directly.

See [the independent checker guide](../../independent/ioos/README.md) for exact
invocation and raw-report locations.

## Export and discovery boundaries

The `gui-format-config-contracts` check covers DIPL fallback-rule validation:
layout items inherit the registered schema without per-item annotations, scan
codes use nonempty integer arrays when a flag variable is named, and legacy
CSV overrides preserve the same rule values after migration. This is evidence
for H5Jive's configuration of supported discovery workflows, not an additional
CF file-format requirement. Scientific coordinate and filtering methods remain
those in the [central methodology](../../../docs/src/methodologies.md#geolocation).

Common-grid dependencies are automatically included in native and series
exports. Scalar CRS definitions are retained, and a unit-length dimensioned
CRS or grid-mapping container is written as a scalar output so its references
remain valid; series reject differing relationship
metadata or CRS definitions. Ancillary or cell-measure arrays with different
layouts, integer bit-mask exports, and unsupported retained bounds/climatology
layouts produce explicit errors before publication. Uncopied regular-axis bounds
references are omitted. These are export capability limits, not silently dangling
references. Mosaics replace source ancillary links with their generated count
field and omit source CRS/cell-measure/formula/bounds relationships that no longer
describe the new grid. This does not add a CRS transformation to subset export or
quality-flag aggregation; map and globe geolocation converts supported projected
grids to geographic coordinates for display, while subset discovery and export
still require geographic latitude/longitude coordinates.

New exact tests supplement the table above:

- `cf_exports_reconcile_crs_ancillary_and_cell_measure_dependencies`
- `cf_exports_preserve_unit_length_grid_mapping_containers`
- `cf_exports_declare_cf_1_13_and_required_coordinate_metadata`
- `cf_exports_keep_group_references_local`
- `cf_exports_drop_placeholder_standard_names`
- `cf_generic_dimension_coordinates_take_precedence_over_dipl_fallback`
- `cf_projected_grid_mapping_geolocates_transverse_mercator_axes`
- `geographic_coordinate_pair_matches_separate_reads_for_geographic_and_utm_rasters`
- `auxiliary_coordinates_discover_cf_coordinates_bounds_and_grid_mapping`
- `spatial_axes_follow_discovered_latitude_and_longitude_dimensions`
- `enmap_cube_exposes_swath_geolocation`
- `app::tests::table_and_heatmap_prefer_discovered_spatial_axes`
- `app::tests::table_and_2d_slice_open_on_discovered_spatial_axes`
- `app::inspector::details::coordinates::tests::auxiliary_coordinate_rows_mark_derived_paths_and_omit_unity_units`
- `app::inspector::views::geo_figure::tests::geo_tooltip_respects_coordinate_units`
- `app::inspector::views::geo_figure::tests::degree_aliases_and_unity_units_are_handled_for_geo_coordinates`
- `app::inspector::views::world_map::tests::projected_utm_grid_geolocates_derives_footprints_and_aggregates_on_map`
- `app::inspector::views::world_map::tests::projected_window_matches_full_native_loading_and_aggregation`
- `app::inspector::views::world_map::tests::geographic_window_reads_absolute_cells_and_aggregates_window_values`
- `app::inspector::views::world_map::tests::swath_window_matches_full_loading_and_keeps_bounds_absolute`
- `core::geospatial::cell_tests::visible_source_window_tracks_wrapped_dateline_bounds`
- `app::inspector::views::geo_figure::tests::render_badge_reports_updating_until_detail_matches`
- `app::inspector::views::geo_figure::tests::visible_geo_data_keeps_focused_detail_while_new_detail_loads`
- `app::inspector::views::geo_figure::tests::screen_budget_limits_adaptive_samples_to_visible_output_pixels`
- `app::inspector::views::geo_figure::tests::projected_screen_area_clips_footprints_to_the_viewport`
- `app::inspector::views::geospatial::tests::area_footprint_stride_preserves_cell_coverage_for_retained_layers`
- `app::resolution::tests::temporary_view_cap_keeps_the_preferred_percent`
- `core::cf_conformance::tests::cf_gui_consumers_preserve_valid_decoded_fill_collisions`
- `core::cf_conformance::tests::cf_gui_consumers_preserve_adjacent_64_bit_integer_masks`
- `core::cf_conformance::tests::cf_geographic_aggregation_keeps_averages_equal_to_stored_fill`
- `core::map_plane_cache::tests::plane_cache_preserves_explicit_validity_for_fill_collisions`

GUI consumer tests are in
[core/cf_conformance.rs](../../../crates/h5jive/src/core/cf_conformance.rs),
cache tests in [map_plane_cache.rs](../../../crates/h5jive/src/core/map_plane_cache.rs),
and dependency handling in [subset/dependencies.rs](../../../crates/data-source/src/subset/dependencies.rs).

## Pinned references

The [CF 1.13 specification](https://cfconventions.org/Data/cf-conventions/cf-conventions-1.13/cf-conventions.html)
is the versioned scientific reference. Its
[official conformance summary](source/conformance.html) is pinned locally
with the original URL and SHA-256 in the catalog, retrieved 2026-12-14. CF
publishes its documents under CC0. Local requirement IDs are H5Jive IDs.

The [NetCDF attribute-convention snapshot](source/netcdf-attribute-conventions.html)
is from Unidata's NetCDF-C 4.10.1 documentation, retrieved 2026-12-14. It supplies
the NUG default-fill and implicit-validity rules; its original URL and hash are
also pinned in the catalog. It is a separate Unidata document, not a CF-authored
CC0 document. Source snapshots retain their original notices.

The independent checker revision is pinned in
[requirements.txt](../../independent/ioos/requirements.txt), and the adapter is
[run.py](../../independent/ioos/run.py). Both files are hashed as evidence in
the conformance report.

Useful future GUI changes require separate discussion. This evidence work adds
no GUI controls or appearance changes.

Projection accuracy uses pinned `proj4rs = 0.3.1` with Poder/Engsager, without native PROJ or datum shifts. The hashed [PROJ 9.8.1 reference coordinates](reference/tmerc-proj-9.8.1.csv) test both directions independently, including high latitudes, nonzero origins/offsets and wide meridian offsets. Bounds, dimension-identity, global-fit and background-alignment regressions are registered in the same catalog. These reference samples establish the asserted tolerances at those samples, not universal CRS certification.

`gridmet_controls_use_coordinate_names_and_keep_full_metadata_on_hover` checks
that compact selectors and 3D scene axes use coordinate names, including
GridMET's day/lat/lon,
while hover metadata and figure units remain available. Pane/reload regressions
also check these compact labels. This changes presentation only.

Explicit Line, Histogram and Scatter use the same compact dimension and
pin labels for the chosen Y source, including another loaded file. Quantity
axis titles preserve available long names under the existing label preference
and otherwise use short dataset names; complete source paths remain in hover
details and provenance. `plot_1d_axis_controls_follow_y_source_metadata`,
`plot_axis_labels_use_dataset_names_and_preserve_full_source_paths`, and
`plot_axis_titles_respect_label_preferences_without_full_paths` cover source
changes, metadata tooltips, fallbacks and label preferences. These labels do
not alter scientific interpretation or statistics.

`hover_value_tooltip_renders_a_consistent_structured_layout`,
`geo_nearest_tooltip_uses_the_shared_hover_layout`, and
`comparison_hover_tooltip_uses_the_shared_structured_layout` check the shared
heading, `Value:`, `Unit:`, coordinate, and plugin-detail organization for
data-value hover tooltips. They verify that special values omit units while
numeric text and source indexes remain unchanged.
`unity_units_are_treated_as_no_unit_everywhere` checks that unity (`1`) and
blank units are absent from labels, hover `Unit:` and coordinate lines,
colorbars, and comparison details.
`geo_tooltip_respects_coordinate_units` and
`degree_aliases_and_unity_units_are_handled_for_geo_coordinates` check that
map and globe positions use declared coordinate units without conversion,
render CF degree aliases as `°`, omit unity, and retain the degree default when
units are missing or blank.
`coordinate_labels_omit_values_equal_to_the_index` checks that identity
coordinates display as the source index alone across coordinate labels and
hover lines, while distinct values and physical units remain visible.
`auxiliary_coordinates_discover_cf_coordinates_bounds_and_grid_mapping` and
`auxiliary_coordinate_rows_mark_derived_paths_and_omit_unity_units` check
explicit `coordinates`, `bounds`, and `grid_mapping` discovery and the
Native/Derived distinction in the Coordinates tab.
`hover_tip_waits_for_the_configured_delay`,
`hover_tip_resets_when_the_pointer_leaves_the_figure`, and
`zero_delay_shows_the_hover_tip_immediately` check the shared dwell timer;
`hover_tooltip_delay_defaults_to_250_ms` and
`viewer_schema_bounds_hover_tooltip_delay` check the DIPL default and 0–2000
range.
Dataset value comparison evidence includes
`comparison_uses_primary_coordinate_value_and_unit_metadata`,
`comparison_physical_and_stored_modes_use_packed_values`, and
`comparison_auto_quantile_ranges_and_result_units`, which check primary axis and
unit labels, packed-input encoding, operation-specific Full ranges, preview
2%-98% and Q1-Q3 fallback, and result-unit rules. `comparison_visibility_controls_stay_anchored_in_the_right_rail`
keeps the comparison value-class controls in the side panel rather than
overlaying the plot. Comparison 2%-98% and Q1-Q3 calculate percentiles from
finite preview results rather than reusing the Statistics tab cache.

Colorbar range-mode evidence includes
`colorbar_preferred_button_activates_preferred_range_without_cycling`,
`colorbar_range_hover_popup_switches_preferred_range`,
`colorbar_custom_button_opens_and_commits_exact_limit_editor`,
`quartile_color_range_uses_configured_quantiles_and_falls_back_while_pending`,
`switching_linear_and_log_resets_fixed_colorbar_limits`, and
`colorbar_handles_drag_independently_and_scale_the_colormap`.
`quartile_range_reuses_the_shared_statistics_cache` and
`quartile_cache_isolates_dual_selections_and_invalidates` check that 2%-98% and
Q1-Q3 reuse the Statistics tab analysis, isolate dual-pane selections, and
invalidate with the dataset version and value encoding.
`changing_dataset_resets_all_colorbar_ranges_to_auto` and
`reloading_or_clearing_the_dataset_resets_colorbar_ranges_to_auto` check reset
behavior. `colorbar_controls_keep_padding_and_align_with_the_figure_bottom`
checks the shared control padding and bottom alignment used by the 3D view,
and `colorbar_range_mode_accepts_quart_via_dipl` checks the `quart` and
`p2_p98` schema values. `color_range_choice_persists_preferred_mode_and_quartile_span`
checks that selecting a preference writes both DIPL keys while preserving other
overrides. `constant_colorbar_range_stays_visible_in_linear_and_log_modes`,
`constant_color_range_maps_to_midpoint_and_seeds_centered_editor`,
`constant_color_scale_maps_constant_heatmaps_to_the_midpoint`, and
`constant_color_volume_scale_keeps_middle_color_and_range` check that finite
zero-span ranges render a solid middle-color bar and matching view colors
instead of reporting missing data, while preserving samples and statistics.
The bundled scaling fixture includes `constant_2d` for manual inspection. These
controls change presentation only.

Profile navigation evidence includes
`profile_zoom_window_recovers_native_samples_and_preserves_cf_masks`, the three
named `core::profile_view::tests` regressions,
`profile_mouse_navigation_zooms_pans_selects_and_bounds_the_domain`, and
`profile_navigation_preserves_full_cache_and_ignores_shared_value_filters`.
These check source-window detail and missingness, bounded navigation, actual
mouse input, cache retention after cancellation, and independence from other
views' sign filters. Zoom changes display only, not dataset statistics.

Profile value-hover evidence covers the shared value/unit and coordinate layout,
source-index ranges for envelopes, nearest cached endpoint picking without
interpolation, logarithmic and inverted axes, missing-bin gaps, dwell-state
reset during navigation, export suppression, and the runtime defaults. Named
checks are `gui-profile-hover`, `gui-profile-hover-picking`, and
`gui-profile-hover-settings`; implementation is in
[profiles.rs](../../../crates/h5jive/src/app/inspector/views/profiles.rs) and
[core/profile_view.rs](../../../crates/h5jive/src/core/profile_view.rs).
See the [central methodology](../../../docs/src/methodologies.md#data-presentation).

EnMAP quantity labels are covered by `gui-enmap-quantity-labels`: prepared
descriptions identify radiance and reflectance in the tree and shared value
labels, preserve original object names and paths, obey the long-name preference,
and treat absolute-reflectance unity units as absent in displayed unit lines.
The data-source `enmap-quantity-metadata` check in the ENVI catalog independently
covers levels, explicit units, calibration and masks.

Scientific corrections: mosaics decode each coordinate/bounds/time variable with its own packing and validity rules. Unsupported footprints and resource exhaustion are refused without center fallback; individual invalid footprints are excluded and reported. Physical comparison does not imply general CF or UDUNITS support: unequal units, unsupported calendars/CRSs and unverifiable alignment are refused. Scientific HDF5 dataset operations support one-dimensional coordinate/bounds dependencies; auxiliary-grid and CRS export remains with the existing subset workflows. See the central methodology reference for the spherical straight-coordinate-edge area model and its limitations.

PRISMA L1 normalized views use the same explicit coordinate/bounds association
for optional estimated two-dimensional center-grid cells. Arrays have a trailing
four-vertex dimension, matching units and complete missing-cell masks; they carry
estimated-boundary provenance and do not replace native source centers. The
method is enabled by the explicit PRISMA runtime inference policy, with a
center-only alternative; it does not enable automatic inference for arbitrary
CF swaths. See [the method](../../../docs/src/methodologies.md#prisma-l1-products)
and the [scoped PRISMA contract](../../scientific/prisma-l1/README.md).

### Reference-time normalization

Supported calendar decoding also accepts `ms`, `millisecond`, and `milliseconds`
and explicit reference offsets `Z`, signed H/HH or H:MM/HH:MM. Hours are bounded
to 0–23 and minutes to 0–59; offsets require a reference time. Reference offsets
are subtracted once using the source calendar. No timezone database, daylight
saving, UTC/TAI calendar or leap-second support is inferred. Named negative and
calendar-boundary tests and the independent cftime comparison trace this behavior;
see the [central methodology](../../../docs/src/methodologies.md).
