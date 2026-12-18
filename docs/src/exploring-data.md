# Exploring data

## Resource and graphics stats

The upper-right stats strip uses icons for the selected dataset's uncompressed
size, process RAM, process I/O, UI build time, framerate, graphics backend, and
window system.
Hover over the strip for a separate explanation beside each icon. On narrow
windows, some values move into the tooltip to leave room for the menus.

The disk icon shows process read (`R`) and write (`W`) throughput, sampled once
per second from OS counters. Its tooltip line includes cumulative bytes since
launch. A dash means unavailable or waiting for the first complete interval;
zero means no counted activity. These are process counters, not drive speed or
utilization: Linux includes cached read/write syscall bytes and the monitor's
own small `/proc` reads, macOS reports attributed storage I/O, and Windows
includes file, network, and device transfers.
The tooltip states the accounting scope on the current platform.

Framerate counts UI frames over elapsed time, including rendering and idle
waits; it is separate from the CPU time spent building a UI frame. Graphics
reports the actual adapter backend, with a CPU marker for software rendering.
The tooltip lists the adapter, unused requested backends, and whether the DIPL
graphics settings are used or overridden by `WGPU_BACKEND`. An unused backend
has not been selected; this does not establish whether it would work.

## Dataset tree and details

Use the File A and File B tabs in the left tree, expand groups, and select a
dataset to inspect it. The details panel reports its shape, storage size,
datatype, fill value, summary statistics, and attributes. Dataset and group
markers indicate whether geographic coordinates were discovered.
Hover over a dataset in the tree to see its `long_name` and `units` when
available. These metadata tooltips remain visible when Tutorial tips are off.

The **File** tab opens by default and summarizes the file's location, format,
size, and timestamps. **Attributes** lists the selected object's attributes;
**Coordinates** shows dataset axis metadata. Open **Statistics** or
**Distribution** to load those calculations. Use the **Metadata** view to edit
attributes.

The Statistics tab shows population variance and standard deviation for finite,
non-fill values. Count rows include each count's percentage of all dataset
elements. The Attributes tab resolves HDF5 `DIMENSION_LIST` references to axis
names when available.

The Statistics tab counts outliers outside the 1.5×IQR fences: values below
Q1 − 1.5×(Q3 − Q1) or above Q3 + 1.5×(Q3 − Q1). Fill values, NaN, and infinities
are excluded from quartiles and the outlier count. Quartiles are exact up to
`viewer.statistics.sample_values` valid values and approximate above that
limit; the outlier count still scans every valid value. The sample setting
cannot exceed the ceiling in `settings/build/resource_limits.dip`.

Large files open in the background. The shared activity indicator appears while
data is being loaded or scanned.

The value buttons in the right panel filter positive, zero, negative, NaN,
infinite, and fill values in plot views. They sit above the zoom and legend
controls. The first row contains **None/All** on the left and **Zero** on
the right; the second contains **Positive** and **Negative**. **All** shows
every value class, then changes to **None** to hide them all. The data table always shows all values. The colored buttons also identify
the special-value colors.

Numeric datasets that declare `scale_factor` or `add_offset` also show a
**Physical** / **Stored** two-segment selector. Physical mode displays
`stored * scale_factor + add_offset`; fill and missing markers stay untouched.
Both options remain visible, the selected segment is highlighted, and clicking
either segment selects it directly. Plot views place it immediately above the
**Linear** / **Log** selector beside the color scale. All five figure views
share a compact fixed-width value panel. The data table places the encoding
selector beside **Update**. The initial mode comes from
`viewer.data.value_encoding` (`physical` by default). Cell edits, Find, and
Replace require Stored mode so writes remain exact.

## Views

The sampling, aggregation, interpolation, and rendering methods behind the
views are summarized in [Methodologies](methodologies.md).

Colorbar headings use the dataset's `long_name`, falling back to **Data values**,
and append available units in parentheses. Profiles use the same value label.
Discovered coordinate units appear beside 2D/profile axis names, for example
**distance (km)**. 3D axes use short labels such as **X: day**, **Y: lat**,
and **Z: lon**. Dimension selectors and slice controls use short coordinate
names such as **day**, **lat**, and **lon**. Hover over these controls to see
the full coordinate long name and units, including long time-unit definitions.
These metadata tooltips remain available with Tutorial tips turned off. Saved figures retain these names and units;
long labels wrap within the compact legend. Logarithmic scaling is shown by the
**Linear / Log** selector without adding a suffix to the heading. See
[label settings](settings-and-formats.md#scientific-labels) to adjust visibility.
Numeric data-value hover tooltips use one structured layout across table cells,
2D slices, 3D voxels, the world map and globe, and plugin comparison plots. A
short heading identifies the sample class where relevant, for example
**Pixel**, **Sampled voxel**, or **Mean map cell**; it is omitted for table cells
because the cell supplies context. The remaining lines use `Value:`, an optional
`Unit:`, coordinate lines with the axis name, source index, and cached coordinate
value where available, and any path-specific details:

```text
Sampled pixel
Value: 283.15
Unit: K
X: scanline 42 (17.5)
Y: latitude 12 (52.100 degrees_north)
```

Coordinate values in parentheses are displayed only when they add information:
an identity coordinate whose value equals the source index appears as the index
alone in tables, plot ticks, 3D axes, and tooltip lines. A hover coordinate line
with a non-unity physical unit keeps the value and unit so the unit is not lost.

Special-value labels such as Fill, NaN, +Inf, and -Inf remain unchanged and omit
the `Unit:` line. A missing, blank, or unity (`1`) unit is treated as no unit
everywhere: value labels, hover `Unit:` lines, coordinate units, colorbar
details, and comparison details omit it. `show_value_units` hides dataset
units; `show_axis_units` controls coordinate units in axis lines and figure
axis names. Colorbar range tooltips append available dataset units to both
endpoints.

Figure data-value tooltips wait briefly after the pointer enters the figure so
slow mouse movement does not flash them. The default delay is 250 ms; set
`viewer.labels.hover_tooltip_delay_ms = 0` to show them immediately. Once a
tooltip is visible, moving within the same figure updates its values without
restarting the delay; leaving the figure resets it. Metadata and control
tooltips remain immediate.

The layout toggle below the view buttons offers three modes. **Single** shows
one pane. **Mirror** shows two panes that both use the active File A or File B
tree, while each pane keeps its own selected dataset, view, and controls.
Switching the tree tab changes the source file for both panes and restores the
selections previously used for that file; clicking a pane only changes which
mirrored pane is active. **Dual** shows File A in the left pane and File B in
the right pane. Switching datasets in either tree changes only that pane.

In Mirror and Dual, each pane keeps its own controls, so slices, camera, and
display settings can be adjusted independently. The view buttons apply to the
active pane. In Dual, clicking a pane also switches to its matching File A or
File B tree; in Mirror, clicking a pane only changes which pane is active.
Drag the splitter between the panes to change their widths. A two-pane layout
is disabled when the viewer is too narrow; narrow windows therefore start in
the single-pane view and keep the full viewer width.
The initial split is `viewer.layout.dual_split_fraction`, and each pane keeps
at least `viewer.layout.dual_min_pane_fraction` of the available width while
the splitter is dragged.

- **Data table:** inspect values by row and column, reorder axes, and pin the
  remaining dimensions to selected indexes. When the first dimension is time,
  the table initially shows the next two dimensions and pins the time index.
  If only one dimension remains, it appears as a single column. Click a
  numeric HDF5 or NetCDF-4 cell, type a new value, and press Enter to stage it.
  Type `Fill` or `fill` to use that dataset's `_FillValue`; type `NaN`, `+Inf`,
  or `-Inf` for floating-point datasets. These names are case-insensitive.
  Staged cells have an orange highlight. The bar between the table and
  slice controls shows the pending count and offers **Apply
  changes** and **Discard**. Pending edits stay attached to their dataset
  coordinates when you change the viewed slice. Switching datasets prompts
  you to apply, discard, or keep editing. They are held in memory until
  applied; apply or discard them before closing H5Jive. Replacing a file with
  pending edits is blocked. Classic NetCDF files cannot be edited in the table.
- **Metadata:** inspect attributes for the selected file, group, or dataset.
  A pencil marks editable attributes and a lock marks read-only attributes;
  hover over either for details. Select an existing editable attribute or
  create a new one, enter its value, and click **Apply attribute**. Numeric
  arrays use `[value, value, ...]` syntax, while text arrays use quoted values
  such as `["alpha", "beta"]`. Backslash escapes are accepted inside quoted
  text. Existing arrays keep their shape and new attributes can be created as
  one-dimensional arrays. Fixed-width HDF5 strings remain read-only. The change
  is validated and written in the background, then the file is reopened and
  dependent views are refreshed. Applying `_FillValue` or `missing_value`
  updates the marker and replaces every stored value equal to the previous
  marker in that dataset; vector `missing_value` replacements map positionally
  and must keep the same marker count. NetCDF `coordinates`, `bounds`,
  `grid_mapping`, and `axis` are validated before they are written.
  `scale_factor`, `add_offset`, and `calendar` remain read-only until dedicated
  editors exist. **Delete attribute** asks for confirmation and removes only the
  selected attribute; dataset values are not changed. The
  [`examples/metadata/`](https://github.com/vrtulka23/h5jive/blob/main/examples/metadata/README.md) fixtures cover every
  editable scalar and array kind, read-only fixed strings, protected NetCDF
  conventions, and fill-marked dataset values.
- **Profiles:** plot a single line from the selected dataset against an index
  axis while every other dimension is pinned. Choose a comparison axis and
  indexes to plot multiple lines from that same dataset. When the first
  dimension is time, the initial plot axis is the second dimension and time
  starts pinned. Long profiles first show sampled source positions while the
  full line loads. The plot badge shows the sample count per line and changes
  from **Overview** to **Envelope** (binned extrema) or **Settled** (native
  samples). Scroll over the graph to zoom at the pointer, drag left to pan,
  or drag right to select a zoom rectangle. Both axes stay inside the full
  domain; **Zoom reset** restores it. After navigation stops, the visible
  region reloads at finer detail. Profiles always include valid finite values,
  independently of the value filters in other views. See the
  [methodology](methodologies.md#data-presentation) for sampling and limits. The
  **Linear** / **Log** selector above the line legend changes the value-axis scaling;
  logarithmic mode uses positive finite values. The value origin is at the
  bottom-left by default; set `viewer.views.profiles_1d.invert_value_axis` to
  `true` in DIPL to draw values from top to bottom instead. Descending
  coordinate axes are still drawn in increasing coordinate order.
- **2D slice:** choose the displayed axes and pinned dimensions; adjust the
  value range, and select the colormap and special-value colors from
  **Appearance > Data colors**. Large arrays first show a sampled overview; visible
  zoom tiles load in the background. Automatic colors use the overview range
  for these arrays, avoiding a second full-plane read. The **Linear** / **Log** selector
  above the colorbar changes the color scale; logarithmic mode uses positive
  finite values and limits. Below it, **Auto**, **Quart**, and **Custom** select
  the color range: **Auto** uses the data-derived range, **Quart** uses
  whole-dataset Q1-Q3 quartiles from the shared statistics calculation, and
  **Custom** opens the Vmin/Vmax editor. Dragging the upper or lower colorbar
  handle also sets a custom range; the colormap stretches between the handles,
  so values outside that range clamp to the endpoint colors and features inside
  it gain contrast. Switching **Linear** / **Log** resets to **Auto** for the
  newly selected scale. Set `viewer.views.slice_2d.colorbar_range_drag` to
  `false` to hide the handles.
  Row 0 is shown at the top by default so the image
  matches the data table; set `viewer.views.slice_2d.invert_row_axis` to
  `false` in DIPL for a conventional bottom-left origin. Tick labels show the
  index first and the coordinate value below it only when it differs from the
  index. Zooming out stops at the full
  slice extent; zoom in further to inspect individual cells. Fill values start
  hidden; use the value buttons to show them.
- **3D projection:** view voxel data with axis remapping, index ranges, opacity,
  logarithmic coloring, and preset orientations. Left drag rotates the object;
  right or middle drag, or Shift+left drag, moves it. Use **Center object** to
  reset its position. A perspective camera makes near faces appear larger than
  distant faces. The displayed side lengths follow each axis's pixel count.
  The last sharp image stays visible while a new angle renders, and the
  completed image uses native voxel values when the selected volume fits the
  exact loader. Larger selections use a bounded sampled preview, labeled in
  the view; crop the axis ranges to inspect native voxels. The preview limit is
  `viewer.views.spatial_3d.preview_max_voxels` in DIPL, subject to the compiled
  ceiling in `settings/build/resource_limits.dip`. Use the **Linear** / **Log** selector
  above the colorbar to change the color scale. Linear automatic colors use
  the central 5–95% of ordinary voxel values so rare extremes do not flatten
  the colors; logarithmic colors use the positive finite range. The colorbar
  shows the selected display range. Use **Auto**, **Quart**, or **Custom** above
  it: Quart uses whole-dataset Q1-Q3 statistics from the shared calculation,
  and Custom opens the Vmin/Vmax editor. Dragging its handles also selects
  Custom and stretches the colormap between them; switching **Linear** / **Log**
  resets to **Auto**. Fill values start hidden in this view; NaN
  and infinite values start visible. Use the value buttons to change their
  visibility. Special values occupy their native voxels and keep their own
  alpha when ordinary values are made transparent. Near voxels keep their full
  color, while distant voxels are dimmed for depth. Lower opacity to see
  special values behind ordinary data.
  Hover without pressing a mouse button to inspect the outermost visible voxel
  under the pointer. The tooltip uses the shared structured value layout:
  **Outer voxel** or **Sampled outer voxel**, `Value:`, an optional `Unit:`, then
  X/Y/Z lines with source indexes, coordinate labels, and cached coordinate
  values where available, followed by pinned coordinates. Parenthesized values
  that duplicate the source index are omitted unless a physical coordinate unit
  is shown. It is hidden
  immediately on a click and throughout rotation, translation, or zoom, and
  waits for the current image before returning. Sampled previews identify the
  picked source sample. The tooltip uses the shared figure hover delay; set
  `viewer.labels.hover_tooltip_delay_ms = 0` to show it immediately.
  Set `viewer.views.spatial_3d.hover_tooltip = false` to disable it.
- **Flat world map:** view geolocated samples as point locations, pixel edges,
  or filled pixel footprints. Footprint modes require geographic bounds, declared projected interval bounds,
  or explicitly enabled coordinate-edge deduction. Filled footprints and 80% opacity are the initial settings when bounds
  are available. Fill values start hidden; use the value buttons to show them.
  Three- and four-dimensional datasets open on one leading-axis
  slice (for example time or wavelength); the slider label follows the dimension
  metadata and `0` loads every slice. In 4D data the fourth-axis channel is also
  pinned. Icon buttons to the left of **Update** switch pixel styles
  immediately. Wheel zoom is centered on the pointer; drag to pan. Use the zoom
  arrows or select a PICS site to zoom in, or select **Center** to refit the
  selected observations. Latitude and longitude labels mark the visible grid
  lines in both the flat map and globe, with crowded labels omitted
  automatically; disable them with `viewer.views.world_map.grid_labels`.
  **Data opacity** lets the Earth image show through the observations. The
  **Linear** / **Log** selector above the colorbar changes the color scale;
  logarithmic mode uses positive finite values. **Auto**, **Quart**, and
  **Custom** select the data range; Quart uses whole-dataset Q1-Q3 statistics
  from the shared calculation, and dragging the colorbar handles also selects
  Custom. Switching **Linear** / **Log** resets to **Auto**. Press
  **Update** to apply color, opacity, PICS visibility, and the selected
  leading-axis slice (and, for 4D data, the pinned fourth-axis channel).
- **Globe:** rotate the geolocated samples and PICS regions on a sphere by
  dragging, and zoom with the wheel or zoom arrows. Select a PICS site to center
  it, or use **Center** to rotate and fit zoom to the selected observations.
  Three- and four-dimensional datasets open on one leading-axis slice (plus the
  pinned fourth-axis channel for 4D). Filled footprints and 80% opacity are the
  initial settings when bounds are available. Fill values start hidden; use the
  value buttons to show them. **Data opacity** controls the
  transparency of the observations.
  Latitude and longitude labels follow the visible graticule; when zoomed in
  beyond the globe edge, they snap to the viewport border at the grid crossings.
  Grid lines outside the visible viewport are not labeled.
  Pixel style buttons apply immediately; color, opacity, PICS, and data
  controls apply when **Update** is clicked. Observation colors follow the active
  **Appearance > Data colors** profile. The **Linear** / **Log** selector above
  the colorbar changes the color scale; logarithmic mode uses positive finite
  values. **Auto**, **Quart**, and **Custom** select the data range; Quart uses
  whole-dataset Q1-Q3 statistics from the shared calculation, and dragging the
  colorbar handles also selects Custom. Switching **Linear** / **Log** resets
  to **Auto**.

For large geolocated datasets, the map and globe first show a labeled sampled
preview, then replace it with the full map. At reduced detail, bounded pixels
are grouped into display cells using the arithmetic mean of valid source
values; this display mean is not weighted by footprint area.
Both views auto-fit the selected dataset when it opens or when **Center** is
clicked; disable initial auto-fit with `viewer.views.world_map.auto_fit` or
`viewer.views.globe.auto_fit`.
At high magnification the bundled 4096 × 2048 Earth texture becomes visibly
enlarged. Crossing the default thresholds (flat-map zoom 8, globe zoom 2)
opens a one-time prompt when no higher-resolution background is configured.
Choose **Download and use** to fetch the public-domain Natural Earth II 1:10m
archive on request; H5Jive caches the extracted 21600 × 10800 TIFF under
`settings/user/.cache/earth_background/` and remembers it in
`settings/user/overrides.dip`. The same action is available later from
**Appearance > Download high-resolution Earth background...** until a background
is available. Afterward, **Appearance > High-resolution Earth background** is a
checkable switch: uncheck it to return to the bundled texture while keeping the
downloaded file cached. No download starts automatically, and the loading
bubble can cancel it. To use your own image
instead, set `viewer.views.earth_background.path` in
`settings/user/overrides.dip` to a local equirectangular 2:1 PNG, JPEG, BMP,
or TIFF image. The image is loaded asynchronously at that threshold and
draws over the bundled texture in the visible view; only the viewed region plus
a configurable buffer is decoded, `max_width` caps the uploaded region's width
or height at 8192 pixels by default, and `detail_buffer` controls the panning
margin.
Zoom changes reuse
the decoded radiance plane in memory; selecting a different dataset releases
that plane. A local disk cache also speeds up later visits to the same source,
time, and spectral channel. It is limited to 512 MiB, stores decoded planes up
to 4,000,000 cells, and is invalidated when the source file changes. Set
`H5JIVE_MAP_CACHE=off` to disable it, or set `H5JIVE_MAP_CACHE_DIR` to choose
its location. The 3D view uses its own separate in-memory overview and
refinement caches.

Each plot view has **Zoom reset** and zoom controls below the value buttons and above
its legend. They act immediately. **Zoom reset** restores the initial plot limits or
camera position and orientation. The map and globe also provide **Center** to
refit the selected dataset extent.

Each graphical view (profiles, 2D slice, 3D projection, flat map, and globe)
shows a status badge in its upper-right corner. Hovering the badge expands a
control that switches between **Adaptive** (default) and **Fixed** resolution
and sets a fixed percentage of native resolution from 1% to 100%; the choice
applies immediately when a mode button is clicked and when the slider is
released, and the displayed data reloads. Adaptive follows zoom and uses coarse
overview data while finer detail loads. Fixed keeps the requested share of
native detail regardless of zoom, which can sharpen a zoomed-out view at the
cost of wait time. When a compiled resource ceiling caps full native
resolution, the fixed slider stops at the highest available percentage and the
expanded control notes that the ceiling must be lifted to allow 100%. Initial
values come from `resolution_mode` and `fixed_resolution_percent` under each
view in DIPL.

In the 2D slice, 3D projection, flat map, and globe views, choose **Auto**,
**Quart**, or **Custom** above the colorbar. Auto uses the data-derived range,
Quart uses whole-dataset Q1-Q3 quartiles from the shared statistics calculation
(large datasets may use approximate quartiles), and Custom opens a compact
editor for exact **Vmin** and **Vmax** values. Clicking the upper or lower
numeric limit beside the colorbar opens the same editor; **Apply** or Enter
commits the custom range, **Auto** returns to the automatic range, and Esc or
clicking outside closes the editor without applying changes. This works even
when the colorbar drag handles are hidden. A finite dataset whose values are all
equal keeps its colorbar: in Linear and (for positive values) Log it is drawn as
a solid middle-color swatch with one exact value label. The missing-value
messages appear only when there are no finite values, or no positive finite
values in Log. Opening Custom on a constant range seeds centered `Vmin`/`Vmax`
bounds around that value. Changing the selected dataset,
reloading it, or clearing the selection resets every graphical colorbar to
**Auto**.

Choose **Files > Save current view...** to save the displayed view as PNG, JPEG,
or PDF. The dialog also chooses a background that matches the rendered figure
or is white, and whether to include the title. These defaults come from
`viewer.export.format`, `viewer.export.white_background`, and
`viewer.export.include_title`. The exported figure is composed separately from
the application chrome: it contains the plot, its colorbar or legend, an
optional title, and a caption with the source file and dataset path on their
own lines, followed by one consolidated line containing the dataset shape,
relevant axes or map settings, and the UTC export time. Menus, navigation
buttons, visibility switches, and other controls are omitted.

Figures are saved in `viewer.export.figure_directory`. When that setting is
empty, H5Jive uses the system Pictures folder, falling back to your home folder
if Pictures is unavailable. Relative setting values and relative filenames in
the save dialog resolve from your home folder and the configured export folder,
respectively.

Special values such as NaN, infinities, and fill values use the colors shared
with the 2D view. In the bundled Band 3 sample, select
`MODE_NADIR/BAND_3/OBSERVATIONS/radiance`. The map and globe use the accompanying
latitude, longitude, four-corner bounds, and scan direction datasets.

Projected grids preserve their X/Y dimension order. They use declared cell
bounds when present and otherwise show centers as points; midpoint footprints
require the format/layout `deduce_bounds` switch. See the central
[methodology reference](methodologies.md) for projection validation and footprint
limitations.
