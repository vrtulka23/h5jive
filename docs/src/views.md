# Views and figures

Each view keeps the selected dataset in reach while changing how it is
displayed. Use [Explore a dataset](exploring-data.md) for the tree, data table,
metadata, statistics, and Single/Mirror/Dual layouts. Sampling, aggregation, and
rendering rules live in [Methodologies](methodologies.md).

## Choose a view

The sidebar follows **Layout -> View -> Mapping**, in three permanent rows.

- **Layout:** Single / Mirror / Dual.
- **View:** Table, Metadata | Plot | Plane, Map | Space, Globe. Hover an icon
  for its name and explanation. Unsupported views stay visible and disabled.
- **Mapping:** choices appropriate to the active dataset and view. Plane, Map,
  and Globe offer Scalar plus compatible RGB presets; Plot offers
  Line/Histogram/Scatter; Space offers Scalar. Metadata, Table, unsupported
  sources, and empty selections show a
  disabled **No mapping** placeholder. RGB-only sources offer their fixed
  composite.

Preset buttons show initials; hover for their full name and matched source band
indices. Selecting a preset activates it directly. Generic RGB handles the
automatic bands 0, 1, and 2 fallback for three-band ENVI/GeoTIFF images.
Source-cube choices come from `viewer.rgb.presets` and that automatic fallback;
registering an extra arbitrary RGB recipe does not add a toolbar choice. Add
named combinations through the DIP presets. Explicit legacy RGB-only sources
retain their fixed composite indicator and saved recipe compatibility.
The row keeps its height when choices change, including active-pane changes in
Mirror/Dual. Set `viewer.layout.show_unavailable_mappings = true` to retain all
configured mappings as disabled buttons when they are unavailable (default false).
`viewer.rgb.presets` controls the named RGB choices.

`viewer.layout.view_disabled_opacity` controls disabled-control contrast
(default 0.22); usable unselected icons retain full contrast. Map and Globe
require supported georeferencing. Plot is the broader navigation name for the
line-profile and explicit XY workflow, with Line, Histogram and Scatter
mappings. Physical mesh probes remain unsupported. The existing
`profiles_1d` settings and recipe identifiers remain compatible.

| Group | Destination | Best for |
| --- | --- | --- |
| Inspect | [Table](exploring-data.md#data-table) | Exact source values and editing where supported |
| Inspect | [Metadata](exploring-data.md#metadata-editing) | File, group, and dataset attributes; typed editing on native HDF5/NetCDF, read-only on product and virtual objects |
| Plot | [Plot](#plot) | Lines, distributions, X/Y scatter |
| 2D | [Plane](#2d-slice) | Array planes and RGB images |
| 2D | [Map](#world-map) | Georeferenced observations on a map |
| 3D | [Space](#3d-projection) | Array volumes |
| 3D | [Globe](#globe) | Geographic context on Earth |

For cubes with discovered RGB presets, the compatible color buttons are enabled
in Plane, Map, and Globe. Scalar remains the initial choice
(`viewer.rgb.default_color`); `viewer.rgb.default_preset` prefers True Color and falls back to the first compatible preset. Color and preset
choices are retained per source in each pane for the session. Metadata, Table,
Plot, and Space still inspect the source cube. RGB-only legacy sources offer
their matching preset (or generic RGB), and cannot produce scalar profiles or
volumes.

RGB recipe entries are hidden in the tree by default; enable
`viewer.rgb.show_derived_entries` to show the legacy entries. Saved recipe paths
and explicit derived registration remain supported. Mesh interpretation and
physical mesh probes are not implemented by this navigation change.

## Shared figure controls

### Value filters and encodings

The value buttons in the right panel filter positive, zero, negative, NaN,
infinite, and fill values in plot views and the Dataset value comparison
plugin. They sit above the zoom and legend controls. The first row contains
**None/All** on the left and **Zero** on the right; the second contains
**Positive** and **Negative**. **All** shows every value class, then changes to
**None** to hide them all. The data table always shows all values. The colored
buttons also identify the special-value colors.

Numeric datasets that declare `scale_factor` or `add_offset` also show a
**Physical** / **Stored** two-segment selector. Physical mode displays
`stored * scale_factor + add_offset`; fill and missing markers stay untouched.
Both options remain visible, the selected segment is highlighted, and clicking
either segment selects it directly. Plot views place it immediately above the
**Linear** / **Log** selector beside the color scale. The data table places the
encoding selector beside **Update**. The initial mode comes from
`viewer.data.value_encoding` (`physical` by default). Cell edits, Find, and
Replace require Stored mode so writes remain exact. The Dataset value
comparison plugin shows the selector when either input declares CF packing and
applies it to both datasets.

### Linear and logarithmic scales

The **Linear** / **Log** selector above the legend or colorbar changes the value
scale. Logarithmic mode uses positive finite values. Changing the scale resets
the active color range to the automatic **Full** range for the newly selected
scale.

### Color ranges

In the 2D slice, 3D projection, flat map, globe, and Dataset value comparison
plugin, two controls sit above the colorbar. The first button shows the
preferred range and applies it immediately when clicked; hovering opens a
popup that lets you choose another preferred range. The second button,
**Custom**, opens a compact editor for exact **Vmin** and **Vmax** values.

- **Full** uses the data-derived range.
- **2%-98%** uses the whole-dataset 2nd and 98th percentiles from the shared
  statistics sample.
- **Q1-Q3** uses whole-dataset first and third quartiles from the same shared
  calculation. Large datasets may use approximate percentiles.
- **Custom** uses exact numeric limits and is also activated by dragging a
  colorbar handle.

Choosing **Full**, **2%-98%**, or **Q1-Q3** from the hover popup applies it
immediately and saves it as the shared preferred range. The saved preference
is written to `settings/user/overrides.dip` as
`viewer.views.slice_2d.range_mode` (`auto` or `quart`) plus
`viewer.views.slice_2d.quartile_range` (`q1_q3` or `p2_p98`). A normal click on
the first button always applies the saved preference; it does not cycle through
the options.

Clicking the upper or lower numeric limit beside the colorbar opens the same
editor; **Apply** or Enter commits, **Auto** returns the active range to the
automatic **Full** range, and Esc or clicking outside closes without applying
changes. This works even when the colorbar drag handles are hidden. Dragging a
handle also sets a custom range and stretches the colormap between the handles,
so values outside clamp to the endpoint colors and features inside gain
contrast.

A finite dataset whose values are all equal keeps its colorbar: in Linear and
(for positive values) Log it is drawn as a solid middle-color swatch with one
exact value label. Missing-value messages appear only when there are no finite
values, or no positive finite values in Log. Opening Custom on a constant range
seeds centered `Vmin`/`Vmax` bounds around that value. Changing the selected
dataset, reloading it, or clearing the selection resets every graphical colorbar
to the automatic **Full** range while keeping the saved preferred range for the
first button.

### Resolution

Each graphical view (profiles, 2D slice, 3D projection, flat map, and globe)
shows a status badge in its upper-right corner. Hovering the badge expands a
control that switches between **Adaptive** (default) and **Fixed** resolution
and sets a fixed percentage of native resolution from 1% to 100%. The choice
applies immediately when a mode button is clicked and when the slider is
released, and the displayed data reloads.

Adaptive follows zoom and uses coarse overview data for new areas while finer
detail loads; the previously focused detail stays on top so already viewed
cells do not blur while panning or zooming. Fixed uses the requested share of
the visible native detail and keeps that percentage fixed as you zoom, which
can sharpen a zoomed-out view at the cost of wait time. For the 2D slice, flat
map, and globe, the
percentage is relative to the native cells or samples in the visible window;
the slider allows 100%, and a temporary view cap is shown in the badge and
expanded control without overwriting the preferred percentage. The preference
restores when zooming in reduces the visible native count enough, and the
badge reports **Native** only when the visible window is displayed at full
sampling. A 2D slice at Fixed 36% therefore shows a sampled overview, not
**Native**, and a zoomed-in window displayed natively shows **Fixed 100%**. For
profiles and 3D volumes, where the budget covers the full profile or volume,
the fixed slider stops at the highest percentage allowed by the compiled
ceiling and notes that the ceiling must be lifted to allow 100%. On the flat
map and globe, overview data drives
auto-fit, auto-center, and the automatic **Full** color range, and detail is
loaded for the visible geographic window. Initial values come from
`resolution_mode` and `fixed_resolution` under each view in DIPL.

### Zoom and centering

Each plot view has **Zoom reset** and zoom controls below the value buttons and
above its legend. They act immediately. **Zoom reset** restores the initial plot
limits or camera position and orientation. The map and globe also provide
**Center** to refit the selected dataset extent.

### Labels and hover values

Colorbar headings use the dataset's `long_name`, falling back to **Data
values**, and append available units in parentheses. Profiles use the same
value label. Discovered coordinate units appear beside 2D/profile axis names,
for example **distance (km)**. 3D axes use short labels such as **X: day**,
**Y: lat**, and **Z: lon**. Dimension selectors and slice controls use short
coordinate names such as **day**, **lat**, and **lon**. Hover over these
controls to see the full coordinate long name and units, including long
time-unit definitions. These metadata tooltips remain available with Tutorial
tips turned off. Saved figures retain these names and units; long labels wrap
within the compact legend. Logarithmic scaling is shown by the **Linear / Log**
selector without adding a suffix to the heading.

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
details, and comparison details omit it. `show_value_units` hides dataset units;
`show_axis_units` controls coordinate units in axis lines and figure axis names.
Colorbar range tooltips append available dataset units to both endpoints. See
[Scientific labels](settings-and-formats.md#scientific-labels) for the label
settings.

Figure data-value tooltips wait briefly after the pointer enters the figure so
slow mouse movement does not flash them. The default delay is 250 ms; set
`viewer.labels.hover_tooltip_delay = 0 ms` to show them immediately. Once a
tooltip is visible, moving within the same figure updates its values without
restarting the delay; leaving the figure resets it. Metadata and control
tooltips remain immediate.

## 3D projection

View numeric voxel data with axis remapping, index ranges, opacity, logarithmic
coloring, and preset orientations. The displayed side lengths follow each
axis's pixel count, and a perspective camera makes near faces appear larger
than distant faces. RGB composites are display-only images and are not offered
in this view; selecting one while the 3D projection is active switches to the
2D slice.

### Move and inspect

- Left drag rotates the object.
- Right or middle drag, or Shift+left drag, moves it.
- Use **Center object** to reset its position.
- Rotate, zoom, or narrow the axis ranges to inspect a region.

The last sharp image stays visible while a new angle renders. The completed
image uses native voxel values when the selected volume fits the exact loader.
Larger selections use a bounded sampled preview, labeled in the view; crop the
axis ranges to inspect native voxels. The preview limit is
`viewer.views.spatial_3d.preview_max_voxels` in DIPL, subject to the compiled
ceiling in `settings/build/resource_limits.dip`.

### Color and visibility

Linear automatic colors use the central 5–95% of ordinary voxel values so rare
extremes do not flatten the colors; logarithmic colors use the positive finite
range. The colorbar shows the selected display range and shares the
[color-range controls](#color-ranges).

Fill values start hidden in this view; NaN and infinite values start visible.
Use the value buttons to change their visibility. Special values occupy their
native voxels and keep their own alpha when ordinary values are made
transparent. Near voxels keep their full color, while distant voxels are dimmed
for depth. Lower opacity to see special values behind ordinary data.

These color, visibility, opacity, colorbar, and depth-shading rules apply to
scalar volumes.

### Axes and annotations

All three scene axes share the camera-facing corner as their origin and flip to
the user-facing side as the view rotates, so the shared origin can be the
minimum or maximum end of an axis. An edge-on axis in a planar projection stays
on the camera-facing face. Tick lines point inward toward the voxel volume,
while labels stay immediately on the outward side of their projected axis and
relax so crowded labels, origin values, and axis names do not overlap. Scene
axes are drawn above the volume raster so they remain visible. See
[3D annotation settings](settings-and-formats.md#layout-and-view-defaults) for
tick length, label spacing, and axis-label gap.

### Hover values

Hover without pressing a mouse button to inspect the outermost visible voxel
under the pointer. The tooltip uses the shared structured value layout:
**Outer voxel** or **Sampled outer voxel**, `Value:`, an optional `Unit:`, then
X/Y/Z lines with source indexes, coordinate labels, and cached coordinate values
where available, followed by pinned coordinates. Parenthesized values that
duplicate the source index are omitted unless a physical coordinate unit is
shown. The tooltip is hidden immediately on a click and throughout rotation,
translation, or zoom, and waits for the current image before returning. Sampled
previews identify the picked source sample. It uses the shared figure hover
delay; set `viewer.views.spatial_3d.hover_tooltip = false` to disable it.

## 2D slice

Turn two dimensions of a numeric array into a color image while keeping source
indexes and values in reach. When H5Jive discovers latitude/longitude or
projected northing/easting dimensions, the initial plane uses those spatial
axes (easting/longitude horizontal, northing/latitude vertical) ahead of
leading time, wavelength, or band defaults; the row and column selectors can
still override them. Choose the displayed horizontal and vertical axes and pin
the remaining dimensions.

Large arrays first show a sampled overview; visible zoom tiles load in the
background. Automatic colors use the overview range for these arrays, avoiding
a second full-plane read.

The **Linear** / **Log** selector and shared color-range controls follow
[Shared figure controls](#shared-figure-controls). Set
`viewer.views.slice_2d.colorbar_range_drag` to `false` to hide the colorbar
handles.

Row 0 is shown at the top by default so the image matches the data table; set
`viewer.views.slice_2d.invert_row_axis` to `false` in DIPL for a conventional
bottom-left origin. Tick labels show the index first and the coordinate value
below it only when it differs from the index; the physical right-edge
horizontal label is clamped inside the plot and aligned with the table end.
Zooming out stops at the full slice extent; zoom in further to inspect
individual cells. Fill values start hidden; use the value buttons to show them.

Choose Color -> RGB on a supported source cube to display a composite here. Legacy virtual RGB entries remain usable.

The view loads bounded physical channel regions and applies the configured
RGB stretch followed by display transfer (sRGB by default). The RGB stretch and automatic preset list are shared through
`viewer.rgb`, not a slice-only setting. RGB slices use the same passive
axes, palette-background plot frame, edge-clamped horizontal tick labels, and
top-right resolution bubble as scalar slices; Adaptive and Fixed resolution
reload the channel samples with the displayed sample or cell dimensions. The
plot frame is fitted to the source row/column aspect ratio, accounting for axis
insets and centered within the available panel, so pixels are not stretched
when the panel is wider or taller than the image and the unconstrained axis
keeps equal margins. Zoom and pan reloads wait until navigation settles, and
rapid input changes coalesce so a continuous gesture does not open a new file
reader per frame. The vertical and horizontal axes use the source row and
column labels rather than the leading `RGB channel` dimension. A right-hand
column provides the scalar 2D zoom controls: `Zoom reset` plus `<`/`>` zoom-out
and zoom-in buttons around the current magnification. Wheel and button
zoom-out clamp at the complete source extent, matching scalar 2D slices.
RGB-only legacy composites are available in the 2D slice, World map, and Globe; their 1D
profile and 3D projection entries are disabled, and selecting one while either
view is active switches to the 2D slice. See
[Virtual derived datasets](methodologies.md#virtual-derived-datasets).
In the 2D slice, an RGB composite places a **Spectrum** badge on the main
figure when spectral support preflight succeeds; clicking the composite reads the original participating source cubes
rather than the displayed RGB channels.

Use the **Spectrum** badge on the main image, map, or globe to open a movable
bubble. It defaults to the bottom-right corner and uses the Satellite swath
badge style. The 2D bubble can be
dragged and resized across the whole figure panel. The button appears when Rows
and Columns are the two spatial axes (for example axes 1 and 2), and 2D RGB
composites always use their spatial row/column grid; wavelength-displayed slices
do not show it. H5Jive checks support asynchronously: the button is disabled
while checking and shows the reason in its tooltip when the source is
unsupported. Click a pixel, or use the paired Pixel/Area selector and drag a
rectangle, to read its full native spectrum. The paired Physical/Stored and
Linear/Log selectors choose the value encoding and scale, with the active
segment highlighted in the standard orange control color. The bubble's `x`
closes it, and its panel
background opacity is controlled by `viewer.spectrum.opacity` (default
`0.96`) while controls and plot marks remain opaque; the translucent background
stays above the 2D heatmap. The spectrum plot adds a small buffer around the
wavelength and value limits so the complete curve remains visible. Both axes
refit with that padding for every newly selected pixel or area, including after
large changes in amplitude. Its controls include paired Linear/Log and CSV
export. The World map and Globe use the same on-figure badge and support native
geolocation. See
[Native spectrum bubble](methodologies.md#native-spectrum-bubble) for sampling,
limits, and supported cube layouts.

## Plot

<a id="1d-profiles"></a>

The Mapping row offers icon buttons for **Line**, **Histogram**, and
**Scatter**. Hover an icon to see its name.
Line starts with dimension profiles; **Data and axes...** opens its explicit
X/Y controls. **Dimension profiles** returns to comparison lines.

For explicit mappings, choose a Y dataset, a dimension and pins or **All values**,
then X as **Index**, **Dimension coordinate**, or **Dataset**. X/Y datasets may
come from different loaded files. Dataset pairing uses selected indexes by
default; **Verify shared coordinates** requires strict coordinate alignment.
Choose stored/physical encoding, independent log axes, a point budget, or
histogram bins, range and Count/Probability/Density heights. Histograms
can be horizontal; width, marker size, line width and exact axis
limits are available where applicable. Press **Update** to apply changes;
**Zoom reset** restores the full initial domain. The figure is at the top
left; compact dataset/axis, mapping and appearance controls sit below it in
three columns, or two in narrower panes. The footer shrinks to fit; only small
panes or expanded advanced options need scrolling. Shared zoom,
Physical/Stored and X/Y scale switches and the series key are on the right.
These switches apply immediately. Axes are passive; use the canvas to wheel
zoom, left-drag pan or right-drag box zoom. Navigation stops at the full view.

Histograms count every selected value. Lines/scatter use a bounded,
deterministic sample of jointly valid pairs and preserve source identity.
Hover shows source coordinates or exact histogram bin counts. Export the
applied mapping as an image or a replayable DIPL `plot_1d` recipe; runnable
examples are in [`examples/recipes`](../../examples/recipes/README.md).
See [Plot methodologies](methodologies.md#plot-mappings) for exact defaults,
normalization, sampling and limitations.

The original dimension-profile workflow follows:

Plot a single line from the selected dataset against an index axis while every
other dimension is pinned. Choose a comparison axis and indexes to plot multiple
lines from that same dataset. When the first dimension is time, the initial plot
axis is the second dimension and time starts pinned.

Long profiles first show sampled source positions while the full line loads.
The plot badge shows the sample count per line and changes from **Overview** to
**Envelope** (binned extrema) or **Settled** (native samples). Scroll over the
graph to zoom at the pointer, drag left to pan, or drag right to select a zoom
rectangle. Both axes stay inside the full domain; **Zoom reset** restores it.
After navigation stops, the visible region reloads at finer detail.

Hover near a line to see its value, units, source index, and available coordinate
values in the shared value tooltip. The closest line is selected when multiple
profiles are visible. Sampled overview points are labeled; envelope tooltips
show the source-index range, valid-sample count, minimum, and maximum. Visual
connections report a stored endpoint value, never an interpolated measurement.
Tooltips pause during navigation and are omitted from exports. Configure them
with `viewer.views.profiles_1d.hover_tooltip` (default `true`), `hover_radius`
(default `6 px`), and the shared `viewer.labels.hover_tooltip_delay`.

Profiles always include valid finite values, independently of the value filters
in other views. See the [methodology](methodologies.md#data-presentation) for
sampling and limits. The **Linear** / **Log** selector above the line legend
changes the value-axis scaling; logarithmic mode uses positive finite values.
The value origin is at the bottom-left by default; set
`viewer.views.profiles_1d.invert_value_axis` to `true` in DIPL to draw values
from top to bottom instead. Descending coordinate axes are still drawn in
increasing coordinate order.

## World map

View geolocated samples as point locations, pixel edges, or filled pixel
footprints. Footprint modes require geographic bounds, declared projected
interval bounds, or explicitly enabled coordinate-edge deduction. Filled
footprints and 80% opacity are the initial settings when bounds are available.
Fill values start hidden; use the value buttons to show them.

Three- and four-dimensional datasets open on one leading-axis slice (for example
time or wavelength); the slider label follows the dimension metadata and `0`
loads every slice. In 4D data the fourth-axis channel is also pinned. Icon
buttons to the left of **Update** switch pixel styles immediately.

RGB color presentations of spectral cubes can be mapped when the source
has usable coordinates. RGB channels must share the same point layout and
special-value mask; the composite uses the configured RGB display stretch.

Wheel zoom is centered on the pointer; drag to pan. Use the zoom arrows or
select a PICS site to zoom in, or select **Center** to refit the selected
observations. Latitude and longitude labels mark the visible grid lines, with
crowded labels omitted automatically; disable them with
`viewer.views.world_map.grid_labels`.

When the dataset format defines a scan direction, icon buttons switch between
both, forward, and backward scans and filter loaded pixels immediately. The
both-directions setting also includes pixels with unknown flag codes. Use one
direction for statistics and aggregated quantities; mixing forward and backward
pixels can bias means and counts.

**Data opacity** lets the Earth image show through the observations. The
**Linear** / **Log** and shared color-range controls follow
[Shared figure controls](#shared-figure-controls). Press **Update** to apply
color, opacity, PICS visibility, and the selected leading-axis slice (and, for
4D data, the pinned fourth-axis channel).

## Globe

Rotate geolocated samples and PICS regions on a sphere by dragging, and zoom
with the wheel or zoom arrows. Select a PICS site to center it, or use
**Center** to rotate and fit zoom to the selected observations.

Three- and four-dimensional datasets open on one leading-axis slice (plus the
pinned fourth-axis channel for 4D). Filled footprints and 80% opacity are the
initial settings when bounds are available. Fill values start hidden; use the
value buttons to show them. **Data opacity** controls the transparency of the
observations.

RGB color presentations follow the same globe behavior; RGB channels must
be collocated and use the configured RGB display stretch.

Latitude and longitude labels follow the visible graticule; when zoomed in
beyond the globe edge, they snap to the viewport border at the grid crossings.
Labels for graticule lines that stay inside the clipped view remain on the
globe: latitude labels on the visible silhouette where a parallel meets it, and
longitude labels on the visible equator for meridians that do not reach the
viewport border. This keeps labels on the visible curvature for both top/bottom
and left/right clipping. Grid lines outside the visible viewport are not labeled. Pixel-style buttons
apply immediately; color, opacity, PICS, and data controls apply when **Update**
is clicked. Observation colors follow the active **Appearance > Data colors**
profile. The **Linear** / **Log** and shared color-range controls follow
[Shared figure controls](#shared-figure-controls). Scan-direction buttons work
as on the [world map](#world-map).

When the dataset has a satellite mapping in DIPL—as the bundled GOME-2 example
and Sentinel-5P TROPOMI products do—a compact **Satellite swath** bubble appears
in the bottom-left corner of the globe figure. Click it to expand a compact,
semi-transparent control bubble with **Pause**/**Play**, **Restart**, **Close**,
a sampled progress slider, **Loop** checkbox, and **Speed** menu. Choose **0.5x**
for half speed or **0.25x** for quarter speed; the saved speed applies without
resetting the current position or resuming paused playback. The default preview sweeps
left-to-right across source pixel indices, distributing points across nearby
scanlines. Labelled **Scanline** and **Pixel** inputs show the current zero-based
indices directly. Editing pauses playback; **Inspect** reads the entered source
observation, even one omitted from the preview. Play, Restart, or scrubbing
returns the inputs to the live preview indices.

A small cross-track sketch shows the horizon, selected ground point, satellite,
and Sun. Its orientation follows nearby satellite ground-track motion so the
satellite can cross through nadir without flipping the Sun's drawing axis. Both
vectors are projected; the compass and numeric SZA/VZA/3D angle retain the true
geometry. A geographic slice is selectable, with an explicit east-right fallback
when motion cannot be inferred. **Details** exposes source values, positions, units, and
angles. A local ground-to-Sun vector also appears on the globe when the source
has usable solar angles; below-horizon directions are dashed and labelled.
Playback stops at the end unless **Loop** is enabled. The globe remains
interactive while the bubble is open, and the bubble adapts to small figures.
The satellite orbit and vector lengths are illustrative; numeric values retain
real source geometry. Interactive annotations are omitted from figure exports.
Sampling, sweep spacing, playback, diagram size, and Sun appearance can be tuned
under `viewer.views.globe`; see
[Methodologies](methodologies.md#satellite-swath-animation).

## Large geospatial data

For large geolocated datasets, the map and globe first show a labeled sampled
preview, then replace it with the full map. At reduced detail, bounded pixels
are grouped into display cells using the arithmetic mean of valid source values;
this display mean is not weighted by footprint area. As zoom increases, cells
shrink; at full detail, each source pixel is drawn with its own bounds. Datasets
without bounds keep point sampling.

Both views auto-fit the selected dataset when it opens or when **Center** is
clicked; disable initial auto-fit with `viewer.views.world_map.auto_fit` or
`viewer.views.globe.auto_fit`.

At high magnification the bundled 4096 × 2048 Earth texture becomes visibly
enlarged. Crossing the default thresholds (flat-map zoom 8, globe zoom 2) opens
a one-time prompt when no higher-resolution background is configured. Choose
**Download and use** to fetch the public-domain Natural Earth II 1:10m archive
on request; H5Jive caches the extracted 21600 × 10800 TIFF under
`settings/user/.cache/earth_background/` and remembers it in
`settings/user/overrides.dip`. The same action is available later from
**Appearance > Download high-resolution Earth background...** until a background
is available. Afterward, **Appearance > High-resolution Earth background** is a
checkable switch: uncheck it to return to the bundled texture while keeping the
downloaded file cached. No download starts automatically, and the loading bubble
can cancel it. You can also configure your own equirectangular 2:1 image; see
[Layout and view defaults](settings-and-formats.md#layout-and-view-defaults) for
the path and cache settings.

## Export a figure

Choose **Files > Save current view...** to save the displayed view as PNG, JPEG,
or PDF. The dialog also chooses a background that matches the rendered figure
or is white, and whether to include the title. These defaults come from
`viewer.export.format`, `viewer.export.white_background`, and
`viewer.export.include_title`.

The exported figure is composed separately from the application chrome: it
contains the plot, its colorbar or legend, an optional title, and a caption with
the source file and dataset path on their own lines, followed by one consolidated
line containing the dataset shape, relevant axes or map settings, and the UTC
export time. Menus, navigation buttons, visibility switches, and other controls
are omitted.

Figures are saved in `viewer.export.figure_directory`. When that setting is
empty, H5Jive uses the system Pictures folder, falling back to your home folder
if Pictures is unavailable. Relative setting values and relative filenames in
the save dialog resolve from your home folder and the configured export folder,
respectively.

### Figure recipes and windowless plotting

Choose **Files > Export figure recipe...** to save the active figure as a
versioned `h5jive.figure` DIPL recipe instead of an image. The action supports
scalar 2D slices, RGB composites, ready 1D profiles, ready 3D projections,
ready world maps, ready globes, and a ready Value Comparison preview. It
snapshots the applied scientific selection, viewport, visibility, color range,
resolved data colors, and composition without changing the current selection,
controls, caches, or persistent settings. Auto and quartile ranges are written
as recomputed; Custom limits are written as frozen effective values. A 1D
profile snapshot records the x and comparison axes, pinned indexes, selected y
indexes, encoding, resolution mode and percentage, logarithmic value axis, and
normalized viewport with x and value-axis orientation. A 3D projection snapshot
records the visible axes, hidden axis and pin, crop, encoding, resolution mode
and percentage, opacity, camera preset and yaw/pitch/roll, zoom and pan, color
range, and value visibility. A world map snapshot records the time and pinned
selection, encoding, resolution mode and percentage, pixel style, scan filter,
opacity, PICS visibility, grid labels, manual center longitude and latitude,
zoom, color range, and value visibility. A globe snapshot records the same
common options with yaw, pitch, and zoom in place of the map center.

The action stays disabled while the selected view is not ready, while a figure
export or screenshot is pending, in dual view, or outside the supported 2D
slice, Plot (dimension profiles or explicit mappings), 3D projection, world map,
globe, and Value Comparison views.
Its tooltip explains what to finish first; no partial recipe is written while a
profile, volume, map, or globe is still loading or settling.
The recipe defaults use `viewer.export.recipe_width`
(`1200 px`), `viewer.export.recipe_height` (`800 px`), and
`viewer.export.recipe_pixel_ratio` (`1`), together with the existing export
format, title, and background choices.
The default recipe filename is `h5jive-<dataset>-<kind>-recipe.dip`. The image
format is specified inside the recipe by the `output` extension (for example
`output = "figure.png"`).

Render an exported or hand-written recipe without opening a window with:

```sh
h5jive plot my_figure.dip
h5jive plot my_figure.dip --output figures/revised.pdf --timeout "2 min"
```

`h5jive plot` selects PNG, JPEG, or PDF from the output extension, refuses to
overwrite an existing file, and writes a staged output only after successful
rendering and encoding. Relative recipe output paths resolve from the recipe
directory; `--output` resolves from the shell working directory. The default
timeout is `viewer.export.plot_timeout` (`120 s`), and `--timeout` accepts PUQ
time quantities. Exit codes are `0` for success, `1` for input, rendering, or
output failure, and `2` for usage errors. The command reads release settings
only and does not change recent files, user settings, caches, or downloads.
It prints the resolved recipe, input files and datasets, output path and
format, canvas dimensions, effective appearance and data settings, and
timeout, then reports the final saved path.

Windowless plotting requires a working offscreen GPU adapter (hardware or
software); it does not open or depend on a desktop window. See the example
recipes under `examples/recipes/` for scalar 2D, RGB, Value Comparison, 1D
profile, 3D projection, world map, and globe starting points.

World map and globe recipes render a static figure from the recorded view and
camera using the bundled Earth texture. They do not reproduce interactive
navigation, satellite swath animation, screen-space detail refinement after
the figure is composed, or an external high-resolution Earth background.

## Colors, samples, and scientific notes

Special values such as NaN, infinities, and fill values use the colors shared
with the 2D view. In the bundled Band 3 sample, select
`MODE_NADIR/BAND_3/OBSERVATIONS/radiance`. The map and globe use the accompanying
latitude, longitude, four-corner bounds, and scan direction datasets.

Projected grids preserve their X/Y dimension order. They use declared cell
bounds when present and otherwise show centers as points; midpoint footprints
require the format/layout `deduce_bounds` switch. See the central
[methodology reference](methodologies.md) for projection validation and
footprint limitations.
