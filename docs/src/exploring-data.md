# Explore a dataset

Once a file is open, use the left tree to choose a dataset and the workspace to
read its values, metadata, and statistics. For geographic or plotted views, see
[Views and figures](views.md). For finding products in a repository, see
[Find data in the browser](dataset-browser.md).

## Dataset tree and details

Use the **File A** and **File B** tabs in the left tree, expand groups, and
select a dataset to inspect it. The details panel reports its shape, storage
size, datatype, fill value, summary statistics, and attributes. Dataset and
group markers indicate whether geographic coordinates were discovered.
EnMAP, ENVI, and GeoTIFF rasters keep the native raster array under `data` and
place reconstructed coordinate, bounds, projected-axis, and spectral arrays in
a separate virtual `Derived` group, making generated data distinct from stored
data.

Numeric `[band, row, column]` cubes with a leading wavelength coordinate also
get session-only virtual `Derived` entries for named RGB composites. The
bundled RGB presets are configurable under
`viewer.rgb`, and matching works for any spectral product without
product-specific rules. Cubes with compatible spatial grids are grouped, so
channels can come from sibling cubes such as VNIR and SWIR; multi-cube product
entries appear together in a root-level
`Derived` group at `/@h5jive/views`, while single-cube entries stay beside their
source cube. RGB composites are available in the 2D slice, World map, and
Globe; the 1D profile and 3D projection entries are disabled for RGB selections.
These entries are read-only, computed on demand from the source, never written
to the file, and removed when the source is closed. See
[Virtual derived datasets](methodologies.md#virtual-derived-datasets) for the
selection and display rules.

Hover over a dataset in the tree to see its `long_name` and `units` when
available. These metadata tooltips remain visible when Tutorial tips are off.

The **File** tab opens by default and summarizes the file's location, format,
size, and timestamps. **Attributes** lists the selected object's attributes;
**Coordinates** shows dataset dimension axes and any auxiliary coordinates
(native or derived latitude/longitude, bounds, projected axes, and grid
mapping) with role, shape, units, bounds, and CRS. Open **Statistics** or
**Distribution** to load those calculations on demand. Use the **Metadata**
view to edit attributes.

Large files open in the background. The shared activity indicator appears while
data is being loaded or scanned.

## Status and resource indicators

The upper-right stats strip summarizes the selected dataset's uncompressed size,
process RAM, process I/O, UI build time, framerate, graphics backend, and window
system. Hover over the strip for a separate explanation beside each icon. On
narrow windows, some values move into the tooltip to leave room for menus.

| Indicator | What it reports |
| --- | --- |
| Dataset size | Uncompressed size of the selected dataset |
| Process RAM | Memory used by H5Jive |
| Process I/O | Read (`R`) and write (`W`) throughput, sampled once per second from OS counters; the tooltip includes cumulative bytes since launch |
| UI build time | CPU time spent building a UI frame, separate from framerate |
| Framerate | UI frames over elapsed time, including rendering and idle waits |
| Graphics | The active adapter backend, with a CPU marker for software rendering |
| Window system | The display backend in use |

For process I/O, a dash means unavailable or waiting for the first complete
interval; zero means no counted activity. These are process counters, not drive
speed or utilization. Linux includes cached read/write syscall bytes and the
monitor's own small `/proc` reads, macOS reports attributed storage I/O, and
Windows includes file, network, and device transfers. The tooltip states the
accounting scope on the current platform.

The graphics tooltip lists the adapter, unused requested backends, and whether
the DIPL graphics settings are used or overridden by `WGPU_BACKEND`. An unused
backend has not been selected; this does not establish whether it would work.

## Data table

The data table inspects values by row and column. On opening a numeric dataset,
H5Jive first discovers the latitude/longitude or projected northing/easting
dimensions from geolocation and coordinate metadata and uses those as the
initial row and column axes. This keeps a `[band, row, column]` cube on its
spatial grid instead of showing wavelength or time against a spatial axis. If
no spatial pair is discovered and the first dimension is time, the table
initially shows the next two dimensions and pins the time index. If only one
dimension remains, it appears as a single column. Choose row and column axes,
reorder axes, and pin the remaining dimensions to selected indexes to override
the initial choice. The table reads cells for its visible region as you scroll
or page through a large dataset.

The value buttons in the figure views filter positive, zero, negative, NaN,
infinite, and fill values. The data table always shows all values. The colored
buttons also identify the special-value colors. See
[Shared figure controls](views.md#shared-figure-controls) for the value-filter
layout and color behavior.

### Physical and stored values

Numeric datasets that declare `scale_factor` or `add_offset` show a
**Physical** / **Stored** two-segment selector. Physical mode displays
`stored * scale_factor + add_offset`; fill and missing markers stay untouched.
Both options remain visible, the selected segment is highlighted, and clicking
either segment selects it directly. The data table places the encoding selector
beside **Update**; plot views place it above **Linear** / **Log** beside the
color scale. The initial mode comes from `viewer.data.value_encoding`
(`physical` by default). Cell edits, Find, and Replace require Stored mode so
writes remain exact.

### Edit values

Click a numeric HDF5 or NetCDF-4 cell, type a new value, and press Enter to
stage it. Type `Fill` or `fill` to use that dataset's `_FillValue`; type `NaN`,
`+Inf`, or `-Inf` for floating-point datasets. These names are
case-insensitive.

Staged cells have an orange highlight. The bar between the table and slice
controls shows the pending count and offers **Apply changes** and **Discard**.
Pending edits stay attached to their dataset coordinates when you change the
viewed slice. Switching datasets prompts you to apply, discard, or keep editing.
Edits are held in memory until applied; apply or discard them before closing
H5Jive. Replacing a file with pending edits is blocked. Classic NetCDF files
cannot be edited in the table. Derived datasets are read-only; edit the source
dataset instead.

## Metadata editing

Open **Metadata** to inspect attributes for the selected file, group, or
dataset. A pencil marks editable attributes and a lock marks read-only
attributes; hover over either for details.

1. Select an existing editable attribute or create a new one.
2. Enter its value and click **Apply attribute**.
3. Review the validation result. The change is written in the background, then
   the file is reopened and dependent views are refreshed.

Numeric arrays use `[value, value, ...]` syntax, while text arrays use quoted
values such as `["alpha", "beta"]`. Backslash escapes are accepted inside quoted
text. Existing arrays keep their shape and new attributes can be created as
one-dimensional arrays. Fixed-width HDF5 strings remain read-only.

Applying `_FillValue` or `missing_value` updates the marker and replaces every
stored value equal to the previous marker in that dataset; vector
`missing_value` replacements map positionally and must keep the same marker
count. NetCDF `coordinates`, `bounds`, `grid_mapping`, and `axis` are validated
before they are written. `scale_factor`, `add_offset`, and `calendar` remain
read-only until dedicated editors exist.

**Delete attribute** asks for confirmation and removes only the selected
attribute; dataset values are not changed. The
[`examples/metadata/`](https://github.com/vrtulka23/h5jive/blob/main/examples/metadata/README.md)
fixtures cover every editable scalar and array kind, read-only fixed strings,
protected NetCDF conventions, and fill-marked dataset values.

## Statistics and distribution

Open **Statistics** or **Distribution** for the selected dataset. Statistics
show counts, percentages of all dataset elements, population variance, and
standard deviation for finite, non-fill values. The Attributes tab resolves
HDF5 `DIMENSION_LIST` references to axis names when available.

The Statistics tab counts outliers outside the 1.5×IQR fences: values below
Q1 − 1.5×(Q3 − Q1) or above Q3 + 1.5×(Q3 − Q1). Fill values, NaN, and infinities
are excluded from quartiles and the outlier count. Quartiles are exact up to
`viewer.statistics.sample_values` valid values and approximate above that
limit; the outlier count still scans every valid value. The sample setting
cannot exceed the ceiling in `settings/build/resource_limits.dip`.

## Layouts and comparison

The layout toggle below the view buttons offers three modes:

- **Single** shows one pane.
- **Mirror** shows two panes that both use the active File A or File B tree,
  while each pane keeps its own selected dataset, view, and controls. Switching
  the tree tab changes the source file for both panes and restores the
  selections previously used for that file; clicking a pane only changes which
  mirrored pane is active.
- **Dual** shows File A in the left pane and File B in the right pane. Switching
  datasets in either tree changes only that pane. Clicking a pane also switches
  to its matching File A or File B tree.

In Mirror and Dual, each pane keeps its own controls, so slices, camera, and
display settings can be adjusted independently. The view buttons apply to the
active pane. Drag the splitter between the panes to change their widths. A
two-pane layout is disabled when the viewer is too narrow; narrow windows
therefore start in the single-pane view and keep the full viewer width. The
initial split is `viewer.layout.dual_split_fraction`, and each pane keeps at
least `viewer.layout.dual_min_pane_fraction` of the available width while the
splitter is dragged.

For path-by-path comparison and synchronization, open
[Plugin Lab](plugin-lab.md#ab-path-comparison).

## Related guides

- [Views and figures](views.md): profiles, 2D slices, 3D projections, maps, globes, colorbars, and export.
- [Settings reference](settings-and-formats.md): labels, colors, view defaults, and advanced controls.
- [Methodologies](methodologies.md): sampling, aggregation, interpolation, and rendering rules behind the views.
