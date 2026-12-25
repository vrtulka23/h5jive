# Plugin Lab

Plugin Lab is H5Jive's collection of optional, source-level extensions. Plugins
use the same File A and File B slots, file trees, and dataset access as the
inspector, so a plugin result can be opened in the core views or used as the
next selection.

Open **Plugin Lab** in the top mode bar. Choose a plugin using its icon in the
vertical tab rail on the left. Use **Help → Help for current section** for the
active plugin's instructions. The help is grouped into broad task-focused
sections, and plugin-specific colors and icons are explained there.

## Bundled tools

- [A/B path comparison](#ab-path-comparison): align two files by path, inspect differences, verify values, and copy selected content.
- [Dataset value comparison](#dataset-value-comparison): compare matching numeric arrays as a difference or ratio heatmap.
- [Dataset manipulation](#dataset-manipulation): slice an array or combine two compatible arrays into a new dataset.
- [Spatiotemporal subset](#spatiotemporal-subset): select indexed products, preview coverage, and export a smaller NetCDF-4 file.
- [DIPL data pattern](#dipl-data-pattern): export a strict structural pattern and compare a file against it.

## A/B path comparison

The path comparison plugin compares paths in the loaded files A and B. It labels a
path **Same metadata** when object kind, dataset shape and datatype, and
displayed attribute values match, **Different metadata** when they do not, and
**Only A/B** when the path is absent from one file. The path status never reads
dataset payloads. Attribute comparison uses the values exposed by H5Jive's
metadata reader; large or unsupported attribute values may be summarized.
The file root `/` is compared as well: it is shown when it has attributes (and
whenever groups are shown), so file-level global attributes are not skipped
even when ordinary groups are hidden.
A metadata-identical dataset path shows a grey tick until its values are checked.
Click that tick to compare values in bounded chunks. The check reads bounded
chunks from both files, compares a 128-bit hash per chunk, and stops at the first
differing chunk, so it does not load either dataset in full. The tick turns green
when the values match and red when they differ. Double-click a dataset in either
column to open it in the Data inspector; compatible datasets can then use the
other core views. Expanding a dataset shows one **Dataset** row with separate
inline **Shape**, **Datatype**, and **Values** status icons. The center icon
shows the combined state: use it to compare unchecked values or to resolve a
difference by replacing the whole object. An equal value check adds a compact
content hash beside Values; hover it for the full hash.

### Try the A/B demo

From the repository root:

```sh
cargo run -p h5jive --example generate_plugin_demo
cargo run -p h5jive -- examples/plugins/path_comparison/plugin_demo_a.hdf5 examples/plugins/path_comparison/plugin_demo_b.hdf5
```

When fewer than two files are loaded, the path comparison panel's **Load
example files A and B** button loads both demo files into the A and B slots.

The A and B panels share one scrollable row grid, keeping matching paths aligned
as you scroll. Status icons indicate a match, a metadata difference, a path
present on only one side, or metadata that could not be read. Hover an icon for
the fields that differ. Use the count buttons to filter paths by status. Path
details start collapsed; click a path or chevron on either side to reveal
compact property rows on both sides. Path icons distinguish groups from
datasets. Path filters remain metadata-only: a grey tick means matching metadata
with values still unchecked; green means the values were checked and match, while
red means they differ. The combined Dataset row gives Shape, Datatype, and Values
their own inline status icons, while each attribute keeps its own aligned row.
Attribute rows show compact values inline and their fuller values in tooltips.
The metadata scan runs in the background.

The path comparison plugin can copy missing groups and datasets in either
direction. Choose **Copy missing A → B** or **Copy missing B → A**, then review
the count in the confirmation window. Click a missing-path status icon to copy
one path instead. The copy runs in the background and reloads the destination
file afterward. Existing paths, including paths with different metadata, are
left untouched. A copied group includes its children and attributes. HDF5
object copying preserves links as links and includes referenced objects needed
by the copy. Copying is refused before the destination is changed when a source
object's attributes contain HDF5 object references (for example NetCDF-4
dimension scales), because those references cannot be remapped safely. Check
external links before relying on a synchronized file as a standalone copy. When
copying one nested dataset, any missing parent groups
are created without their source attributes; copy the parent group to preserve
those attributes.

Click an individual attribute status icon to review that attribute and copy it
in either direction. Attribute copying preserves the source type and shape. It
leaves dataset values, dataset shape and datatype, unrelated attributes, and
sibling/group contents unchanged. Missing destination attributes are created.
The confirmation step checks both snapshots so a change made after the scan is
rejected instead of silently overwritten. Attribute copies require two
different writable files. Unsupported fixed-width/reference types,
NetCDF-managed or convention-protected attributes, and `_FillValue` or
`missing_value` are not copied individually; the prompt explains why. Use the
metadata editor for convention-specific edits, or whole-object replacement when
the broader change is intended.

Click a path-level **Different** status icon to resolve that path by replacing
the whole object in either direction. The prompt shows the path and differing
metadata.
The file root `/` cannot be copied or replaced as a whole because it has no
parent object. Expand it and click an individual root attribute status icon to
copy global file metadata in either direction.
For datasets, replacement also changes values, even though this plugin does
not compare values during the metadata scan. Click the path tick when a content
check is needed. Replacing a group removes destination-only children. The
new object is staged before the destination link is changed; the app attempts
to restore the old link if the swap fails. This replaces the whole object
rather than merging individual attributes. Use the per-attribute status icons
for attribute-only resolution. References elsewhere in the destination file to
the old object may need review.

## Dataset value comparison

The second plugin compares numerical datasets from either loaded file: A/B,
A/A, and B/B are all supported. It shows only datasets with the same shape as
the first selection in the second picker. The switch button beside both
selectors swaps the Left and Right datasets, reversing the operand order for
either operation. Choose **Left − Right** or
**Left ÷ Right**, then select two displayed dimensions; every other dimension
gets a pinned index. The 2D view uses the same bounded sampling and heatmap
drawing components as the inspector while keeping its own selection and cache.
Fill, NaN, and infinite inputs retain separate special-value display classes;
ratios with a zero denominator appear as NaN. Only ordinary finite results
contribute to the numeric color range. For large planes, the preview samples matching positions from both
datasets, up to `plugins.value_comparison.preview_max_cells` in DIPL.
The buttons beside the heatmap filter positive, zero, and negative finite
results, as well as NaN, fill, and infinite values.

The comparison mode defaults to **Physical comparison**, which requires matching
quantity identifiers, identical recognized units, and complete matching
coordinates/calendars and supported geographic references. Unit conversion is
not implemented. Select **Index arithmetic (unverified)** explicitly for raw
array positions; its Left axes do not assert collocation. The mode default is
`plugins.value_comparison.mode`. See the central
[methodology reference](methodologies.md#visualizations-and-color).

The left (primary) dataset supplies the figure metadata: its axis names,
coordinate values, and coordinate units label the plot and hover coordinates,
and its long name and units name the value badge and result. A **Physical** /
**Stored** selector appears when either dataset declares CF packing; both
inputs are read with the selected encoding, initially from
`viewer.data.value_encoding`. Zoom controls and a shared **Linear** / **Log**
selector sit below the value buttons. The vertical colorbar provides the same
preferred **Full** / **2%-98%** / **Q1-Q3** button and **Custom** control as the
inspector. The first button applies the saved preferred range when clicked, and
hovering opens a popup for choosing the preference; selecting an option
immediately applies it and saves the shared preference. **Full** uses the
finite comparison result (symmetric around zero for **Left − Right**, the
finite range for **Left ÷ Right**, and positive finite results only in
Logarithmic mode). **2%-98%** uses the 2nd and 98th percentiles from the finite
comparison preview results, and **Q1-Q3** uses the preview Q1 and Q3 values;
both fall back to the automatic range when unavailable or unusable on the
selected scale. **Custom** opens the Vmin/Vmax editor or activates when a
colorbar handle is dragged. Switching **Linear** / **Log** resets the active
range to the automatic **Full** range while keeping the saved preference.

Each hovered comparison cell uses the shared structured value layout. Its
heading distinguishes native, sampled, and excluded cells. It reports the result
under `Value:`, the common result unit under `Unit:` for `Left - Right` when
an admitted Physical comparison establishes common units (only admitted physical ratios are dimensionless), the primary
dataset's row and column coordinate names with source indexes and coordinate
values as `X` and `Y`, and `Left`, `Right`, and `Operation` detail lines with
input units when enabled. Coordinate values equal to their source index are
omitted, as are unity (`1`) units. The shared figure hover delay applies to
this comparison plot.
Comparison heatmaps follow the active **Data colors** profile. Difference
ranges remain centered on zero; choose an RdBu profile for a diverging color
presentation. See [Visualizations and color](methodologies.md#visualizations-and-color)
for the shared mapping and special-value validation rules.

The [value comparison demo](https://github.com/vrtulka23/h5jive/blob/main/examples/plugins/value_comparison/README.md)
contains smooth peaks that shift between files, visible special-value patches,
a 3D array for pinning, and an incompatible shape. Generate it with:

```sh
cargo run -p h5jive --example generate_value_comparison_demo
cargo run -p h5jive -- examples/plugins/value_comparison/value_demo_a.hdf5 examples/plugins/value_comparison/value_demo_b.hdf5
```

When fewer than two files are loaded, the value comparison panel's **Load
example files A and B** button loads both demo files into the A and B slots.

## DIPL data pattern

The DIPL data pattern plugin exports a strict view of an HDF5, NetCDF-4, or
classic NetCDF file. HDF5 and NetCDF-4 extraction and comparison use the pinned
SNT3 data-pattern engine; classic NetCDF keeps H5Jive's native fallback reader.
Primitive patterns use SNT3 profile 1: groups, primitive datatypes, exact
shapes, attributes, NetCDF dimensions, and optional dataset and attribute
values. SNT3 profile 2 descriptors for compound records, fixed-array types, and
variable-length element metadata are exported and checked, while the
interactive preview currently parses profile 1 only. Groups and datasets use
their full dotted object path at the top level, while their `__attrs`, `__dims`,
and `__flags` children remain nested. For example:

```dipl
entry
entry.temperature float32[2,2] = [[1, 2], [3, 4]]
  __dims
    0 link = {?__dims.time}
  __attrs
    units str = "K"
```

Native DIPL source metadata records the title, authors, H5Jive version, creation
and modification times, and canonical source path through `?url`. A typed
`__data_pattern` header group stores the data pattern schema version, format,
and enabled export switches. Pattern files without that header, including the
old comment-header format, are rejected. Comparison ignores provenance and
rejects extra paths unless the data pattern opts in with matching flags.

The plugin uses a two-panel split layout. The left panel is a scrollable,
path-style content table for the selected file. Groups and datasets appear with
normal HDF5 object paths such as `/group/dataset`. Expand an object row to show
its attributes, NetCDF dimensions, dataset dimension links, and group flags.
The right panel selects the source file and contains all export and comparison
controls. After a comparison, matching object and detail rows are marked
`Same`, changed rows are marked `Different`, and comparison paths absent from
the preview are appended as `Difference` rows in the same table. There is no
separate bottom result panel.

Arrays with exported values use their exact extents, for example
`temperature float32[2,2] = [[1, 2], [3, 4]]`. Arrays whose payload is omitted
also keep their exact extents and use `= none`, for example
`temperature float32[2,2] = none`.

Zero-length datasets and attributes keep their exact shape in the declaration,
for example `empty float32[0,3] = none`.

NetCDF unlimited flags are optional and off by default. Enable **Unlimited
dimension flags** when a data pattern must compare which dimensions are
growable; only growable dimensions then emit `unlimited bool = true`.

Use `!tags` on a dataset or attribute to make one node optional or to ignore
its value or attributes. Use a `__flags` group for group-scoped controls such
as allowing extra child groups and datasets. The parser rejects flags on the
wrong node type and conflicting `optional`/`required` pairs.

The [data pattern demo](https://github.com/vrtulka23/h5jive/blob/main/examples/plugins/dipl_data_pattern/README.md)
generates two HDF5 files with changed values and an extra dataset:

```sh
cargo run -p h5jive --example generate_dipl_data_pattern_demo
cargo run -p h5jive -- examples/plugins/dipl_data_pattern/data_pattern_demo_a.hdf5 examples/plugins/dipl_data_pattern/data_pattern_demo_b.hdf5
```

## Dataset manipulation

The Dataset manipulation plugin has its own dataset selection and slice controls.
Choose **Slice** and set a start (inclusive), stop (exclusive), and step for
each dimension, or choose **Add**, **Subtract**, **Multiply**, or **Divide** for two datasets
of identical shape. The result is written under a new dataset path in file A or
B, or in a new HDF5 file. Existing datasets and files are not overwritten.
Scientific mode defaults to physical arithmetic and preserves supported metadata
and one-dimensional coordinate/bounds subsets for slices. It verifies quantities,
identical recognized units and full coordinate alignment for arithmetic. Outputs
record provenance; stale packing and source quantity metadata are removed from
physical arithmetic. Missing and nonfinite arithmetic is NaN. Unsupported
auxiliary grids or relationships fail before publication.

Select **Raw index array (unverified)** for an explicitly unannotated array, and
choose Physical values or Stored numbers separately for arithmetic. Raw slices
retain the exact native datatype and sample bits. Stored integer arithmetic
without numeric metadata uses checked i64 results; overflow is an error. Defaults
are `plugins.dataset_manipulation.mode` and `.encoding`; chunk size remains
`.chunk_elements`. See [Dataset manipulation and scientific metadata](methodologies.md#dataset-manipulation-and-scientific-metadata)
for supported metadata, precision, missing-value policy and limitations. Inputs
remain HDF5 or NetCDF-4; classic NetCDF requires conversion first.

The [dataset manipulation demo](https://github.com/vrtulka23/h5jive/blob/main/examples/plugins/dataset_manipulation/README.md)
shows reproducible slices and arithmetic operations.

## Spatiotemporal subset

The Spatiotemporal subset plugin uses Dataset Browser's indexed products. Select
a source, product date or orbit range, geographic bounds, and numeric variables.
Its coverage preview opens in a popup with a static world map and two opposite
globe hemispheres. Enter the spatial bounds in the input fields. **Native products**
exports cropped swaths in separate groups of one NetCDF-4 file, keeping their
coordinates, numeric time axis, variable attributes, and available pixel bounds
and scan direction. **Combined time series** joins compatible grids or swaths
along a shared leading dimension. Swaths keep latitude, longitude, pixel bounds,
and scan direction per sample; differing scan lengths are padded with missing
values and recorded in `row_count` and `column_count`. A CF time coordinate is reused and normalized
to seconds since 1970-01-01; products are ordered by time, and overlaps are
rejected. When there is no time coordinate, name the leading index dimension
(for example, `product`). The optional group name places the series under one
NetCDF group; leaving it blank writes variables at the root. Regular grid
coordinates, selected variable units and quantity metadata, and calendars must
match. Different packing (`scale_factor` and `add_offset`) is supported: native,
combined-series, and mosaic exports decode physical values and write doubles,
with compatible validity metadata and without stale packing attributes. **Gridded mosaic**
combines valid samples on one regular grid using Mean, Newest, Oldest, Minimum,
or Maximum. Mean uses overlap-area weights with **Footprint overlap**, or equal
weights with **Pixel centers**. Newest and Oldest follow Dataset Browser date/orbit order
and CF time within each product. The companion count records all valid samples,
and the output includes grid cell bounds. For 4D mosaic variables such as radiance,
the **Channels** field accepts one 1-based channel (`12`) or an inclusive range
(`480-543`); leaving it empty exports every channel. Only selected channels are
read, mosaicked, counted, and written. Where the product format defines a
per-pixel scan flag, the **Scan direction** selector applies to the coverage
preview and all three export modes. **Both** includes forward and backward
pixels; **Forward** or **Backward** masks pixels whose flag does not match.
The initial value follows the format default, usually **Forward**. Products
without a scan flag are unchanged. Prefer one scan direction for statistics and
aggregated quantities; mixing forward and backward pixels can bias means and
counts. All three modes read spatial rows in bounded chunks and create a new
file without overwriting an existing one.

**Pixel mapping** controls how source samples reach target cells. The default,
**Footprint overlap**, uses per-pixel corner bounds when the format provides
them and otherwise deduces half-cell edges from 1D regular latitude and
longitude axes. Each overlapping target cell receives the sample weighted by
overlap area, with a cosine latitude factor, so finer grids are not left empty
between coarse pixel centers. **Pixel centers** assigns each sample to exactly
one cell and is faster but can produce NaNs in fine target grids. If no usable
footprint is available, or a footprint would span an excessive number of cells,
the exporter falls back to pixel-center mapping for that sample.

See [Methodologies](methodologies.md#sampling-and-aggregation) for the shared
sampling, aggregation, and interpolation policy behind these choices.

The mosaic methods do not apply quality flags or uncertainty weights. For
satellite radiance, use scientifically comparable channels and observation
conditions; a quality-based pixel choice is a separate method.

Gridded mosaics have two memory safety ceilings under
`plugins.spatiotemporal_subset`: `mosaic_max_cells` limits latitude × longitude
cells (default 8,000,000), and `mosaic_max_values` limits cells × spectral
channels for each selected variable (default 32,000,000). The defaults can be
lowered or raised in `settings/user/overrides.dip` when a machine has less or
more memory. GOME-2 radiance with 64 channels therefore needs a coarser grid or
narrower bounds than a single-channel variable. While Gridded mosaic is
selected, the plugin shows a live width × height, cell, and per-variable value
budget using the current bounds, resolution, variables, channels, and limits. It
shows the gridded mosaic shape, the per-variable final-array shape, and the
used/available value count. A count at or above its limit is highlighted before
export.

The plugin supports NetCDF products with 2D swath coordinates or 1D
regular latitude and longitude axes, numeric 2D fields, and 3D fields with a
leading CF time coordinate. Latitude and longitude coordinates must remain
static within each product; time-varying coordinates are rejected before an
output is published. Native and combined-series exports keep every channel of 4D
geolocated fields such as GOME-2 radiance, while mosaic export averages each
channel separately. Native and mosaic outputs can be reopened in World map and
Globe view.
Mosaic cells have new footprints and do not carry source scan direction; the
scan selector only masks source pixels before they are accumulated. The plugin
does not reproject curvilinear grids, preserve source numeric
storage types, or write into existing A/B files. See the
[subset demo](https://github.com/vrtulka23/h5jive/blob/main/examples/plugins/spatiotemporal_subset/README.md) for a
reproducible source and export.

Filesystem paths throughout H5Jive use the same text field with an attached
folder button. Typing remains available; the button opens the Files picker.
For output paths, the picker chooses a folder and filename and returns to the
calling tool before saving.

## Build a plugin

Coding agents should also read the [plugin agent notes](https://github.com/vrtulka23/h5jive/blob/main/crates/h5jive/src/plugins/AGENTS.md)
before editing the plugin registry or adding a module.

1. Download or clone [the source code](https://github.com/vrtulka23/h5jive).
2. Create a module under `crates/h5jive/src/plugins/`. Read data through
   `PluginContext.files`, inspect `PluginContext.selection` when needed, and
   return a `Selection` to open a dataset in the core
   inspector. Keep plugin UI and analysis state in the module.
3. Register it in `crates/h5jive/src/plugins/mod.rs` with a unique key, icon,
   title, enabled setting, and draw function. The icon appears in the left tab
   rail when the plugin is enabled.
4. Give it a dedicated schema in `settings/runtime/schemas/plugins/` and a settings
   file in `settings/runtime/plugins/`. Add its `enabled` switch to the central
   `settings/runtime/plugins.dip` and wire the values through `Settings`.
5. Add a reproducible demo in `examples/`, run `cargo test -p h5jive`, and
   submit a pull request with a short description and screenshot. The
   [Plugin Lab catalog](https://github.com/vrtulka23/h5jive/tree/main/plugins)
   is the project's small app store for shared source plugins.

The current design compiles plugins with H5Jive. It is a source extension
point, not a runtime loader for external binaries.

### A prompt for an AI coding agent

If you are a scientist new to Rust, start with a precise task and a small
sample file. For example:

> In H5Jive's Plugin Lab, add a plugin that computes the mean of the selected
> numeric HDF5 dataset and shows the result beside its path. Use the existing
> file and bounded region APIs; keep the code in `crates/h5jive/src/plugins/`. Add a separate
> DIPL schema and settings file, a central enabled switch, a tiny example in
> `examples/`, and a test. Explain how to run the demo.

Check the output on a dataset whose mean you know, and review the code before
submitting it.
