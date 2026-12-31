# Settings reference

This page covers DIPL settings, labels, appearance, and view defaults. Dataset
sources, format layouts, coordinate requirements, and product search are in
[Find data in the browser](dataset-browser.md).

## DIPL settings

The [settings tree](https://github.com/vrtulka23/h5jive/blob/main/settings/README.md)
has a README in each source directory connecting the DIPL projects, their
schemas, and their values. `settings/runtime/` is the release-owned bundled
project. [`settings/user/`](https://github.com/vrtulka23/h5jive/blob/main/settings/user/README.md)
is the preserved local project: its `DIPfile` applies `overrides.dip` and
registers new local files under `code[]`.

The app creates the user project on first launch and composes it with the
runtime project. Installers preserve the whole user directory during upgrades.
Bundled dataset sources and formats remain in the runtime project so they
receive fixes in new releases, while local roots and other overrides remain in
`settings/user/overrides.dip`.

Fresh installs populate `overrides.dip` with one `enabled = true` switch per
bundled dataset source and a commented root-path example. Edit the existing
switch rather than adding a duplicate. Existing override files are preserved
when upgrading or restarting the app. For example:

```dipl
dataset_sources[gome].enabled = true
# dataset_sources[gome].root = "/data/GOME"
```

Use `h5jive --settings-help 'dataset_sources[gome].product_regex'` to read a
setting's DIPL description. The same command accepts other DIPL paths, such as
`pics[algeria_3]`, and shows source URLs where available. Schemas also provide
`?example` metadata for product regexes and scan flag lists.

Dimensional settings declare explicit DIPL/PUEL units in their schemas. Time
uses `s` or `ms`, rates use `Hz`, angles use `deg` or `rad`, distances use `m`
or `km`, and percentages use `%`. Logical pixel geometry uses the bundled
custom unit `px`. Counts, indices such as `default_time`, fractions,
magnification factors, opacities, and dataset-defined numeric color limits
remain unitless. The generated settings report displays each evaluated value
with its unit; overrides without a unit use the unit declared by the schema.
Parameter names omit unit suffixes, so use `timeout`, `delay`,
`fixed_resolution`, and `texture_error` rather than embedding `_secs`, `_ms`,
`_percent`, or `_pixels` in the name. Renamed paths in an existing
`settings/user/overrides.dip` are migrated automatically at startup.
Legacy `viewer.spectral` settings migrate to `viewer.rgb` for RGB discovery
and display, and to `viewer.spectrum` for spectrum-bubble controls. This
includes fully qualified paths and indented blocks, including the older
`viewer.views.slice_2d.spectral` hierarchy. Mixed blocks are split between
their new parents while retaining values and comments.

Collection-valued settings use DIPL arrays: dataset-source `tags`, scan-direction
`forward_groups`/`backward_groups`, and screenshot path and index selections.
Pixel scan codes use optional nonempty integer arrays, for example
`forward_values = [1, 3]` and `backward_values = [2, 4]`. When no flag variable
is configured, leave the code arrays as `none`. Naming a flag variable requires
both code arrays. Normal startup migrates legacy double-quoted CSV values in
`overrides.dip` for source tags, scan groups, and scan codes. Custom resources
registered through `code[]` and standalone screenshot scenes must use the new
array declarations; edit those source files when upgrading from CSV values.

The guided `snt dip setup settings/runtime/DIPfile` command uses `!setup`
annotations to offer dataset-source visibility and roots, GUI appearance,
and RGB discovery, stretch, and transfer choices alongside the existing viewer
controls. Deprecated slice-colormap controls are excluded from guided setup.
Use the resulting override values in `settings/user/overrides.dip`.

## Application and file behavior

**Tutorial tips** are on by default for new installations. They add short
instructions to tooltips on interactive controls. Use **Help → Tutorial tips**
to turn them off or on; the choice is saved in `settings/user/overrides.dip`.
Normal tooltips remain when tutorial tips are off. You can also set
`viewer.application.tutorial_tips = false`.

The **Appearance** menu also writes its selections to
`settings/user/overrides.dip`, so the chosen color profiles are restored on the
next launch. Its high-resolution Earth background action saves the downloaded
background path there as well. Once the background is available, the menu shows
**High-resolution Earth background** as a checkable switch that saves
`viewer.views.earth_background.enabled`; disabling it keeps the cached file but
uses the bundled texture again.

File pickers hide files and folders whose names start with a dot by default.
Use the **Show hidden files** toggle inside any file picker to show or hide
them; the choice applies to every file picker and is saved in
`settings/user/overrides.dip`. You can also set
`viewer.application.show_hidden_files = true` directly in the override file.

**Update checks** run once at startup in the background when
`viewer.application.update_check_on_startup` is true. Use **H5Jive → Check
automatically at startup** to change the saved choice, or set it directly in
`settings/user/overrides.dip`. The **H5Jive** menu and the welcome page expose
available releases; the welcome notice wraps to fit narrow windows and links to
the GitHub release notes. The repository defaults to `vrtulka23/h5jive` and
accepts a GitHub owner/repository or URL:

```dipl
viewer.application.update_check_on_startup = false
viewer.application.update_repository = "owner/repository"
```

The **Files** menu keeps an automatic **Recent files** list. This list is
application state stored in `settings/user/.cache/recent_files.json`; it is not
written into the DIPL project. Successful opens move a file to the top of a
bounded internal history.

**Files → File shortcuts** is user-defined: add map items in
`settings/user/overrides.dip`, for example:

```dipl
viewer.application.file_shortcuts[example_product]
  label = "Example product"
  path = "/data/example_product.h5"
```

Shortcut paths may be absolute or relative to `settings/runtime/`. Selecting a
recent file or shortcut opens it in the active pane; in a single-pane layout it
replaces file A. Missing files remain visible but are disabled in the menus.

## Scientific labels

Dataset `long_name` and `units` are shown in plot value labels and exported
colorbars by default. Numeric data-value hover tooltips in tables, 2D slices,
3D voxels, maps, globes, and plugin comparison plots use the shared structured
layout: an optional sample-class heading, `Value:`, an optional `Unit:`, axis
lines with source indexes and cached coordinate values, and path-specific detail
lines. Fill, NaN, and infinity labels omit units. `show_value_units` controls the
dataset `Unit:` line and inline comparison-detail units; `show_axis_units`
controls coordinate units in axis lines and 2D/profile figure axis names. 3D
scene axes use short coordinate names (also in exported figures); full metadata
remains in control and voxel tooltips, and the data-value legend keeps dataset
units.

Missing, blank, and unity (`1`) units are treated as absent and are not
displayed as unit suffixes or `Unit:` lines. Coordinate values in parentheses are
shown only when they differ from the source index; identity coordinates display
as the index alone in table labels, plot ticks, 3D axes, and hover lines. Hover
coordinate lines retain the value and unit when a non-unity physical unit is
displayed. Dimension selectors and slice controls use coordinate names alone;
their hover tooltips retain the coordinate long name and units even when
figure-label preferences or Tutorial tips are disabled.

The file-tree tooltip also shows dataset long names and units, independently of
Tutorial tips. Configure these choices in `settings/user/overrides.dip`:

```dipl
viewer.labels.show_value_units = true
viewer.labels.show_axis_units = true
viewer.labels.show_long_name = true
viewer.labels.tree_metadata_tooltips = true
viewer.labels.hover_tooltip_delay = 250 ms
```

`show_long_name` also controls descriptive file-tree labels prepared by source adapters,
such as EnMAP radiance and reflectance quantities; original dataset paths are preserved.

`hover_tooltip_delay` is the wait before a figure data-value hover tooltip
appears; `0 ms` shows it immediately and the schema accepts values from 0 to
2000 ms. Moving within the same figure updates a visible tooltip without
restarting the delay, and leaving the figure resets the timer. Metadata and
control tooltips are not delayed.

Missing or blank long names fall back to **Data values**; missing units add no
parentheses. Disabling long names uses the same fallback. These are source
metadata labels, with whitespace normalized for display. H5Jive does not infer
units from a filename or file-global attribute, convert them, or validate their
scientific meaning. Stored/Physical selection and logarithmic scaling retain
their numeric behavior. See [Methodologies](methodologies.md).

## Appearance and data colors

The `h5jive` appearance profile matches the project's static page: deep charcoal
backgrounds, sage text, and orange/copper accents. It is the startup default;
other profiles remain available from **Appearance > GUI colors**. GUI appearance
profiles own interface colors only, so changing one never changes how data
values are rendered.
`viewer.appearance.profile` accepts the key of any registered GUI theme,
including a local theme loaded through `settings/user/DIPfile`; unknown keys
produce an application settings error.

**Appearance > Data colors** selects an independent data color profile. Each
profile bundles one continuous colormap with the four special-value colors for
NaN, positive infinity, negative infinity, and fill values. Bundled profiles
use Viridis, Plasma, RdBu, Spectral, Greys, and colorblind-safe Cividis. The
selected profile is stored as `viewer.data_colors.profile` in
`settings/user/overrides.dip`.

Data color profiles are validated at startup. Every special-value color is
compared against 256 samples of its colormap in CIELAB space and against the
other three special colors. A bundled or user-provided profile whose colors are
too close to the colormap or to each other fails to load with a clear error
instead of silently producing low-contrast cells. Use **Help > Appearances...**
for copy-ready examples of overriding bundled profiles and registering new GUI
or data color profiles in `settings/user/`.

## Layout and view defaults

View controls are described in [Views and figures](views.md). The following
settings change their initial state or advanced behavior. Controls follow
Layout -> View -> Mapping. The Plot view retains the `profiles_1d` settings key.

| Setting | Default | Effect |
| --- | --- | --- |
| `viewer.layout.dual_split_fraction` | `0.5` | Initial share of the viewer width used by the left pane |
| `viewer.layout.dual_min_pane_fraction` | `0.12` | Minimum share kept by each pane while dragging the splitter |
| `viewer.data.value_encoding` | `physical` | Initial Physical/Stored encoding for packed numeric datasets in inspector views and plugins |
| `viewer.statistics.sample_values` | schema default | Number of valid values used for exact quartiles; above it quartiles are approximate, while the outlier count still scans every valid value |
| `viewer.views.profiles_1d.invert_value_axis` | `false` | Draw profile values from top to bottom instead of bottom-left origin |
| `viewer.views.profiles_1d.hover_tooltip` | `true` | Show shared value and coordinate tooltips near profile lines, using `viewer.labels.hover_tooltip_delay` |
| `viewer.views.profiles_1d.hover_radius` | `6 px` | Maximum distance to a rendered profile line or sample for hover selection; range 1–32 logical pixels |
| `viewer.views.slice_2d.invert_row_axis` | `true` | Row 0 at the top; set `false` for a bottom-left origin |
| `viewer.views.slice_2d.range_mode` | `auto` | Preferred color-range preset: `auto` for Full, `quart` for 2%-98% or Q1-Q3, or `fixed` for saved custom bounds |
| `viewer.views.slice_2d.quartile_range` | `q1_q3` | Preferred span when `range_mode` is `quart`: `q1_q3` or `p2_p98` |
| `viewer.views.slice_2d.colorbar_range_drag` | `true` | Show draggable colorbar range handles; set `false` to hide them |
| `viewer.layout.show_unavailable_mappings` | `false` | Show unavailable mappings disabled as well as compatible choices; the Mapping row always retains its height |
| `viewer.layout.view_disabled_opacity` | `0.22` | Relative opacity of unavailable Layout/View/Mapping controls; usable unselected icons retain normal contrast |
| `viewer.rgb.enabled` | `true` | Discover RGB color presets for supported spectral cubes, grouping compatible cubes into cross-cube products |
| `viewer.rgb.default_color` | `scalar` | Initial cube color presentation: `scalar` or `rgb`; source inspection and scalar Space volumes are unaffected |
| `viewer.rgb.default_preset` | `True Color` | Preferred RGB preset label; falls back to the first compatible preset |
| `viewer.rgb.show_derived_entries` | `false` | Also expose legacy RGB recipe entries in the tree; saved recipe paths work either way |
| `viewer.rgb.wavelength_tolerance` | `30 nm` | Maximum difference between a target wavelength and an available band center |
| `viewer.rgb.presets[key]` | five bundled presets | Named RGB target wavelengths; add entries in `settings/user/overrides.dip` without Rust changes |
| `viewer.rgb.presets[key].enabled` / `label` | `true` / map key | Enable or disable one preset and set its RGB selector label; an empty label uses the map key |
| `viewer.rgb.stretch` | `auto` | RGB stretch mode: automatic (`fixed` 0-1 when surface reflectance is declared, per-channel percentile otherwise), `shared_percentile`, `per_channel_percentile`, or `fixed` |
| `viewer.rgb.lower_percentile` / `upper_percentile` | `2 %` / `98 %` | RGB percentile stretch bounds over jointly valid samples in the whole-dataset overview for automatic non-reflectance, shared-percentile, and per-channel-percentile modes |
| `viewer.rgb.stretch_sample_values` | `65536` | Whole-dataset RGB pixels sampled on a bounded grid for percentile stretch limits; cached and reused across zoom levels and views so colors stay stable |
| `viewer.rgb.fixed_lower` / `fixed_upper` | `0.0` / `1.0` | Physical RGB display range for `fixed` and automatic declared-reflectance stretches |
| `viewer.rgb.transfer` | `srgb` | Display transfer after stretching: exact IEC 61966-2-1 `srgb`, `linear` for already display-encoded RGB, or `gamma` |
| `viewer.rgb.gamma` | `2.2` | Power-law display exponent (`1/gamma`) used only when `transfer = gamma`; sRGB and linear do not use it |
| `viewer.spectrum.width` / `viewer.spectrum.height` | `480 px` / `340 px` | Initial spectrum bubble dimensions; drag its header or lower-right corner to move or resize it |
| `viewer.spectrum.opacity` | `0.96` | Panel background opacity of the spectrum bubble from `0.1` (mostly transparent) to `1` (opaque); controls and plot marks remain opaque and the plot background stays transparent |
| `viewer.spectrum.max_cells` | `1000000` | Maximum selected native pixels for a spectrum mean; no spatial subsampling |
| `viewer.spectrum.max_bands` | `8192` | Maximum source bands per spectrum curve |
| `viewer.spectrum.pick_radius` | `12 px` | Maximum screen distance to a native pixel center for map/globe spectrum picking |
| `viewer.spectrum.hover_radius` | `6 px` | Maximum pointer distance from a rendered spectrum point or curve for the value tooltip |
| `viewer.views.spatial_3d.preview_max_voxels` | schema default | Scalar voxel preview budget, subject to the compiled resource ceiling |
| `viewer.views.spatial_3d.hover_tooltip` | `true` | Show the structured voxel hover tooltip |
| `viewer.views.spatial_3d.axis_tick_length` | `7` | Inward screen-space tick length in logical pixels |
| `viewer.views.spatial_3d.axis_label_gap` | `6` | Minimum gap between axis names and measured labels in logical pixels |
| `viewer.views.world_map.grid_labels` | `true` | Show visible latitude/longitude grid labels |
| `viewer.views.world_map.auto_fit` | `true` | Frame the selected dataset when the map opens or **Center** is clicked |
| `viewer.views.globe.auto_fit` | `true` | Frame the selected dataset when the globe opens or **Center** is clicked |
| `viewer.views.world_map.max_points` | `30000` | Base display budget and whole-dataset overview budget for map and globe |
| `viewer.views.world_map.zoom_detail_factor` | `4.0` | How quickly display detail grows with zoom; applies to map and globe |
| `viewer.views.world_map.screen_samples` | `4` | Maximum display samples per screen pixel in map and globe views; lower values aggregate more aggressively when data covers few screen pixels |
| `viewer.views.world_map.max_zoom` | `4096` | Flat-map maximum magnification |
| `viewer.views.globe.zoom_max` | `1024` | Globe maximum magnification |
| `viewer.views.globe.texture_error` | `0.5 px` | Maximum background mesh interpolation error; smaller values increase mesh density |
| `viewer.views.world_map.pinned_default` / `viewer.views.globe.pinned_default` | `middle` | Default leading-axis index (`start`, `middle`, or `end`) for geolocated 3D/4D datasets |
| `viewer.views.globe.satellite_radius_factor` | `1.14` | Illustrative orbit radius as a multiple of globe radius; real altitude is shown in the readout |
| `viewer.views.globe.satellite_playback_duration` | `20 s` | Wall-clock duration of one complete satellite swath playback |
| `viewer.views.globe.satellite_loop` | `false` | Restart satellite playback from the beginning after reaching the end; also controlled by the **Loop** checkbox |
| `viewer.views.globe.satellite_max_samples` | `20000` | Maximum valid satellite samples retained; larger swaths use deterministic uniform reservoir subsampling across the whole track |
| `viewer.views.globe.satellite_marker_radius` | `5 px` | Satellite icon reference radius in logical pixels |
| `viewer.export.format` | schema default | Default figure format for **Save current view...**, **Export figure recipe...**, and `h5jive plot` output without an extension |
| `viewer.export.white_background` | schema default | Default background choice for exported figures |
| `viewer.export.include_title` | schema default | Default title inclusion for exported figures |
| `viewer.export.figure_directory` | empty | Destination for exported figures; empty uses the system Pictures folder, falling back to your home folder |
| `viewer.export.plot_timeout` | `120 s` | Default maximum time for `h5jive plot` data preparation, offscreen rendering, and encoding, from `1 s` to `3600 s`; `--timeout` overrides it per invocation |
| `viewer.export.recipe_width` | `1200 px` | Logical canvas width recorded by **Export figure recipe...**, from `180 px` to `8192 px` |
| `viewer.export.recipe_height` | `800 px` | Logical canvas height recorded by **Export figure recipe...**, from `150 px` to `8192 px` |
| `viewer.export.recipe_pixel_ratio` | `1` | Integer output density multiplier recorded by **Export figure recipe...**, from `1` to `4`; a compiled 64-megapixel ceiling bounds the framebuffer |

Each graphical view also has `resolution_mode` (`adaptive` by default) and
`fixed_resolution` (`100 %` by default) under its own view settings.
Adaptive follows zoom; Fixed keeps a chosen percentage of native detail and
does not adapt that percentage with zoom.
`profile_1d` figure recipes expose the same resolution fields together with
`logarithmic`, a normalized `viewport`, and `invert_value_axis`. Adaptive uses
`viewer.views.profiles_1d.max_bins`; Fixed uses the requested percentage up to
the compiled 65,536-bin ceiling. When exporting from the profile view,
`invert_value_axis` comes from `viewer.views.profiles_1d.invert_value_axis` and
`x_inverted` is recorded from the source coordinate order.
`spatial_3d` figure recipes expose the same resolution fields together with
axis selection, crop, hidden-axis pin, encoding, opacity, camera and pan, color
range, and visibility. Adaptive uses
`viewer.views.spatial_3d.preview_max_voxels`; Fixed requests a percentage of
the cropped volume up to the compiled `volume_preview_max_voxels` ceiling.
Camera zoom is also bounded by `viewer.views.spatial_3d.max_zoom`, and the
inward axis tick and label-gap presentation uses
`viewer.views.spatial_3d.axis_tick_length` and
`viewer.views.spatial_3d.axis_label_gap` as in the interactive view.
`world_map` and `globe` figure recipes expose the time and pinned selection,
encoding, resolution mode and percentage, pixel style (`filled`, `outline`, or
`points`), scan filter (`both`, `forward`, or `backward`), opacity (`0`–`1`),
PICS and grid-label visibility, automatic or manual framing, color range, and
value visibility. Fine map and globe display budgets come from
`viewer.views.world_map.max_points`, `zoom_detail_factor`, and
`screen_samples`; Fixed requests a percentage of the native geolocated samples
in the visible source window, bounded by the compiled `map_render_max_points`
ceiling and the screen-coverage cap. Manual map zoom is bounded by
`viewer.views.world_map.max_zoom`; manual globe zoom is bounded by
`viewer.views.globe.zoom_min` and `zoom_max`. These static recipes always draw
the bundled Earth texture and do not read the interactive
`viewer.views.earth_background` override.
For the 2D slice, flat map, and globe, the percentage is relative to the native
cells or samples in the visible window, and the slider allows 100%. A compiled
view ceiling and, for map and globe, the current screen-coverage cap
(`viewer.views.world_map.screen_samples`) may temporarily reduce the effective
percentage; the cap is reported in the badge and the preferred percentage
restores when zooming in makes it achievable again. Profiles and 3D volumes
use the full profile or volume as the reference, so a compiled ceiling stops
the slider at the highest available percentage and notes that lifting the
ceiling is required for 100%.

Virtual derived datasets are read-only and session-scoped; they are never
written to the file. Automatic RGB entries use the
`viewer.rgb` settings above, and RGB display stretches are
presentation-only. The bundled RGB presets are `true_color` (`665`/`560`/`490`
nm), `false_color_vegetation` (`842`/`665`/`560` nm), `agriculture`
(`842`/`560`/`490` nm), `swir_geology` (`2200`/`1650`/`1200` nm), and
`moisture_false_color` (`1600`/`842`/`665` nm). Matching is product-agnostic:
any supported spectral cube with a leading wavelength coordinate can use the
same presets; cubes with compatible spatial grids are grouped so channels can
come from sibling cubes, with multi-cube products placed in the root `Derived`
group. RGB composites are available in the 2D slice, World map, and Globe. The
1D profile and 3D projection entries are disabled for RGB selections, and
selecting one while either view is active switches to the 2D slice. The 2D RGB
slice uses the same Adaptive/Fixed resolution controls and resolution bubble as
scalar slices (`viewer.views.slice_2d`), while the map and globe use their
normal display point budgets. See
[Virtual derived datasets](methodologies.md#virtual-derived-datasets) for the
matching rules, limitations, and on-demand evaluation policy.

The colorbar control shared by the 2D slice, 3D projection, flat map, and globe
for scalar datasets has a preferred-range button plus **Custom**. The first
button shows the preferred **Full**, **2%-98%**, or **Q1-Q3** preset and applies
it when clicked; hovering opens a popup where the preference can be changed.
Selecting a popup option applies it immediately and stores the preference in
`viewer.views.slice_2d.range_mode` (`auto` for Full or `quart` for the quantile
presets) and `viewer.views.slice_2d.quartile_range` (`p2_p98` or `q1_q3`).
`2%-98%` and `Q1-Q3` reuse the same whole-dataset statistics sample as the
Statistics and Distribution tabs and may be approximate for large datasets.
The legacy `fixed` mode and the stored custom bounds in `value_min` and
`value_max` remain accepted for configured Custom ranges. Active ranges are
local to each view and reset to the automatic **Full** range when the selected
dataset changes, is reloaded, or is cleared; the saved preferred preset remains
available from the first button. Dragging colorbar handles is controlled by
`viewer.views.slice_2d.colorbar_range_drag`. Virtual RGB composites omit the
scalar colorbar and use the configured RGB stretch and transfer; their 2D slice
shares the Adaptive/Fixed resolution bubble with scalar slices. See
[Methodologies](methodologies.md).

3D ticks use a constant inward screen-space length, controlled by
`viewer.views.spatial_3d.axis_tick_length`. Tick labels stay immediately on the
outward side of their projected axis, without sliding across long-thin
projections to the opposite silhouette edge, and relax outward so origin and
crowded tick labels clear each other and axis names. All three scene axes share
the camera-facing corner as their origin and flip to the user-facing side as the
view rotates, so the shared origin can be the minimum or maximum end of an axis;
an edge-on axis in a planar projection stays on the camera-facing face. Scene
axes are drawn above the volume raster so they remain visible. Axis names clear
measured tick-label and other name rectangles by at least
`viewer.views.spatial_3d.axis_label_gap`. See [Methodologies](methodologies.md)
for annotation placement details.

The optional `viewer.views.earth_background` settings draw local detail over the
bundled 4096 × 2048 Earth background at high magnification without bundling a
larger asset. `enabled` (default `true`) controls whether the configured image is
used; set it to `false` to keep the file cached while using only the bundled
texture. Set `path` in `settings/user/overrides.dip` to a local equirectangular
2:1 PNG, JPEG, BMP, or TIFF image; values may be absolute, use `~/`, or resolve
relative to the user home folder. For example, the official Natural Earth 1:10m
Natural Earth II raster is a 21600 × 10800 TIFF.

At high magnification H5Jive loads only the visible longitude/latitude region
plus `detail_buffer` (0.25 of the visible span on each side by default), not the
whole world. Striped RGB/RGBA TIFF regions are read directly from the required
strips; other formats decode the whole image within the 2 GiB transient budget.
`max_width` (8192 by default) caps the uploaded region's width or height and is
further clipped to the GPU texture limit. `map_zoom` (8 by default) and
`globe_zoom` (2 by default) are the magnifications at which local detail becomes
eligible to load; a region is requested only when the view needs more resolution
than the bundled texture provides. Below the threshold, while loading, or after
an error, the bundled texture remains in use.

`download_url` defaults to the public-domain Natural Earth II 1:10m archive at
`https://naciscdn.org/naturalearth/10m/raster/NE2_HR_LC_SR_W_DR.zip`. H5Jive
never downloads this archive automatically. When no local `path` is configured,
crossing the zoom threshold opens a one-time confirmation prompt, and the same
dialog is available from **Appearance > Download high-resolution Earth
background...**. After confirmation H5Jive downloads the ZIP with `curl` on a
cancellable background worker, extracts the largest TIFF entry to
`settings/user/.cache/earth_background/`, validates its 2:1 dimensions, and
persists the selected path and enables it in `settings/user/overrides.dip`.
After a background is available, **Appearance > High-resolution Earth
background** is a checkable switch rather than a download button; unchecking it
saves `enabled = false` without deleting the cache. An existing valid cache is
reused without downloading again. Network, extraction, and validation failures
appear as error notices and keep the bundled texture active. Set
`download_url = ""` to disable the download action.

Zoom changes reuse the decoded radiance plane in memory; selecting a different
dataset releases that plane. A local disk cache also speeds up later visits to
the same source, time, and spectral channel. It is limited to 512 MiB, stores
decoded planes up to 4,000,000 cells, and is invalidated when the source file
changes. Set `H5JIVE_MAP_CACHE=off` to disable it, or set `H5JIVE_MAP_CACHE_DIR`
to choose its location. The 3D view uses its own separate in-memory overview and
refinement caches.

## Map reference sites (PICS)

PICS source pages use DIPL's `?url` metadata on each `pics[...]` entry, rather
than a `source_url` value. If an older local override sets `source_url`, remove
that assignment; each catalog URL is attached to its site entry under
`settings/runtime/pics/`. The directory has four catalog files for CEOS
reference sites, other USGS catalog sites, desert PICS, and reference stations.
Each file is registered in `settings/runtime/DIPfile`.

The six CEOS reference sites have published CEOS and CNES regions. Other USGS
catalog sites use published CNES and SDSU regions, whose catalog centers may lie
outside the regions. A labelled regional or station search window helps find
overpasses but does not define calibration pixels. The PICS schemas declare
latitude, longitude, and region bounds in `deg`, usable distances in `km`, and
altitude in `m`. Values without an explicit unit in a site entry use the unit
declared by its schema.

## Settings project and build limits

The bundled project is `settings/runtime/DIPfile`; local changes belong in
`settings/user/`. The runtime project loads the viewer configuration, appearance
profiles, PICS catalog, and their schemas. Values such as map zoom, point
limits, color ranges, and view defaults live in DIPL. Constraints that DIPL can
express belong in schemas rather than duplicated Rust checks. The dataset
format schema checks scan direction options and the syntax and required
presence of scan flag lists; Rust converts those lists to integers and checks
that forward and backward codes do not overlap.

`settings/build/DIPfile` holds values compiled into the executable, including
Plugin Lab icon rail dimensions and notice bubble timing and geometry.
`settings/build/resource_limits.dip` sets ceilings for file tree depth and
object count, statistics sampling, 2D slice sampling, and 3D preview sampling.
Runtime values can be overridden through `settings/user/overrides.dip` up to
those ceilings; exceeding one produces a startup error. Notice accent colors
stay in runtime appearance profiles so each theme can preserve contrast. Build
settings never read the user project; release packages contain the same
`runtime/` and `user/` directories as a source checkout.

The main files are:

- `settings/runtime/viewer.dip` and `settings/runtime/schemas/viewer.dip`
- `settings/runtime/pics/*.dip` and the PICS schemas
- `settings/runtime/dataset/formats/*.dip` and `settings/runtime/schemas/dataset_format.dip`
- `settings/runtime/dataset/sources/*.dip` and `settings/runtime/schemas/dataset_source.dip`
- `settings/runtime/themes/*.dip` and `settings/runtime/schemas/appearance.dip`
- `settings/user/DIPfile` and the local resources it registers
- `settings/user/overrides.dip` for local value changes and dataset roots
- `settings/user/.cache/datasets/` for generated Dataset Browser indexes

Satellite product adapters use `viewer.products` in `products.dip` for browser
choices. EnMAP can hide TIFF quality layers; PRISMA can select listed swaths,
normalized quality arrays and the native HDF-EOS hierarchy. These apply when
reopening a file and leave scientific interpretation unchanged. RGB presets,
stretch, spectrum behavior and sampling use the shared settings. See
[product methodology](methodologies.md#prisma-l1-products).

### Plot mappings and recipes

`viewer.views.profiles_1d.plot` holds the shared plot startup defaults:
`mapping = "line"`, `x_mode = "index"`, `point_budget = 50000`, `bins = 64`,
`normalization = "count"`, linear X/Y, vertical histograms, `bar_width = 0.8`,
`marker_radius = 3.0 px`, `line_width = 1.5 px`, and
`controls_height = 220 px` (maximum), and `column_min_width = 240 px`.
The footer measures its compact grouped controls and shrinks to fit; group
width selects three columns, two columns, or a stack in very narrow panes.
Marker and line widths are logical pixels.
Sources, pins, coordinate pairing, fixed bin ranges and axis limits are selected
in the view and serialized into `kind = "plot_1d"` recipes. Every Line,
Histogram and Scatter mapping has a runnable example in
[`examples/recipes`](../../examples/recipes/README.md). Existing `profile_1d`
recipes retain their dimension-profile behavior. Scientific details and limits
are recorded in [Plot mappings](methodologies.md#plot-mappings).
