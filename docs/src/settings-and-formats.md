# Settings and data formats

## DIPL settings

The [settings tree](https://github.com/vrtulka23/h5jive/blob/main/settings/README.md) has a README in each source
directory, connecting the DIPL projects, their schemas, and their values.
`settings/runtime/` is the release-owned bundled project.
[`settings/user/`](https://github.com/vrtulka23/h5jive/blob/main/settings/user/README.md) is the preserved local
project: its `DIPfile` applies `overrides.dip` and registers new local files
under `code[]`. The app creates the user project on first launch and composes it
with the runtime project. Installers preserve the whole user directory during
upgrades. Bundled dataset sources and formats remain in the runtime project:
they receive fixes in new releases while local roots and other overrides remain
in `settings/user/overrides.dip`.

Fresh installs populate `overrides.dip` with one `enabled = true` switch per
bundled dataset source and a commented root-path example:

```dipl
# Change this switch to false to hide the source.
dataset_sources[gome].enabled = true

# Uncomment and edit to use your own dataset directory.
# dataset_sources[gome].root = "/data/GOME"
```

Edit the existing switch rather than adding a duplicate. Existing override
files are preserved when upgrading or restarting the app.

**Tutorial tips** are on by default for new installations. They add short
instructions to tooltips on interactive controls. Use **Help → Tutorial tips**
to turn them off or on; the choice is saved in `settings/user/overrides.dip`.
Normal tooltips remain when tutorial tips are off. You can also set
`viewer.application.tutorial_tips = false` in that override file.

The **Appearance** menu also writes its selections to
`settings/user/overrides.dip`, so the chosen color profiles are restored on the
next launch. Its high-resolution Earth background action saves the downloaded
background path there as well. Once the background is available, the menu
shows **High-resolution Earth background** as a checkable switch that saves
`viewer.views.earth_background.enabled`; disabling it keeps the cached file but
uses the bundled texture again.

File pickers hide files and folders whose names start with a dot by default.
Set `viewer.application.show_hidden_files = true` in the override file to show
them.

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

The bundled project is `settings/runtime/DIPfile`; local changes belong in
`settings/user/`. The runtime project loads the viewer configuration, appearance
profiles, PICS catalog, and their schemas. Values such as map zoom, point limits,
color ranges, and view defaults live in DIPL. Constraints that DIPL can express
belong in schemas rather than duplicated Rust checks. The dataset-format schema
checks scan direction options and the syntax and required presence of scan flag
lists.
Rust still converts those lists to integers and checks that forward and
backward codes do not overlap.

`settings/build/DIPfile` holds values compiled into the executable, including
Plugin Lab icon rail dimensions and notice bubble timing and geometry.
`settings/build/resource_limits.dip` sets ceilings for file tree depth and
object count, statistics sampling, 2D slice sampling, and 3D preview sampling.
The corresponding runtime values can be overridden through
`settings/user/overrides.dip` up to those ceilings; exceeding one produces a
startup error. Notice accent colors stay in runtime appearance profiles so each
theme can preserve contrast. Build settings never read the user project;
release packages contain the same `runtime/` and `user/` directories as a
source checkout.

The main files are:

- `settings/runtime/viewer.dip` and `settings/runtime/schemas/viewer.dip`
- `settings/runtime/pics/*.dip` and the PICS schemas
- `settings/runtime/dataset/formats/*.dip` and `settings/runtime/schemas/dataset_format.dip`
- `settings/runtime/dataset/sources/*.dip` and `settings/runtime/schemas/dataset_source.dip`
- `settings/runtime/themes/*.dip` and `settings/runtime/schemas/appearance.dip`
- `settings/user/DIPfile` and the local resources it registers
- `settings/user/overrides.dip` for local value changes and dataset roots
- `settings/user/.cache/datasets/` for generated Dataset Browser indexes

PICS source pages use DIPL's `?url` metadata on each `pics[...]` entry, rather
than a `source_url` value. If an older local override sets `source_url`, remove
that assignment; each catalog URL is attached to its site entry under
`settings/runtime/pics/`. The directory has four catalog files for CEOS
reference sites, other USGS catalog sites, desert PICS, and reference stations.
Each file is registered in `settings/runtime/DIPfile`.
The six CEOS reference sites have published CEOS and CNES regions. Other USGS
catalog sites use published CNES and SDSU regions, whose catalog centers may
lie outside the regions. A labelled regional or station search window helps
find overpasses but does not define calibration pixels.
The PICS schemas declare latitude, longitude, and region bounds in `deg`,
usable distances in `km`, and altitude in `m`. Values without an explicit unit
in a site entry use the unit declared by its schema.
Use `h5jive --settings-help 'dataset_sources[gome].product_regex'` to read a
setting's DIPL description. The same command accepts other DIPL paths, such as
`pics[algeria_3]`, and shows source URLs where available. The schema also
provides DIPL `?example` metadata for product regexes and scan flag lists.

The `h5jive` appearance profile matches the project's static page: deep
charcoal backgrounds, sage text, and orange/copper accents. It is the
startup default; other profiles remain available from **Appearance > GUI
colors**. GUI appearance profiles own interface colors only, so changing one
never changes how data values are rendered.

**Appearance > Data colors** selects an independent data color profile. Each
profile bundles one continuous colormap with the four special-value colors for
NaN, positive infinity, negative infinity, and fill values. Bundled profiles
use Viridis, Plasma, RdBu, Spectral, Greys, and colorblind-safe Cividis.
The selected profile is stored as `viewer.data_colors.profile` in
`settings/user/overrides.dip`.

Data color profiles are validated at startup. Every special-value color is
compared against 256 samples of its colormap in CIELAB space and against the
other three special colors. A bundled or user-provided profile whose colors
are too close to the colormap or to each other fails to load with a clear
error instead of silently producing low-contrast cells.
Use **Help > Appearances...** for copy-ready examples of overriding bundled
profiles and registering new GUI or data color profiles in `settings/user/`.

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
remains in control and voxel tooltips and the data-value legend keeps dataset
units. Missing, blank, and unity (`1`) units are treated as absent and are not
displayed as unit suffixes or `Unit:` lines.
Coordinate values in parentheses are shown only when they differ from the source
index; identity coordinates display as the index alone in table labels, plot
ticks, 3D axes, and hover lines. Hover coordinate lines retain the value and
unit when a non-unity physical unit is displayed.
Dimension selectors and
slice controls use coordinate names alone; their hover tooltips retain the
coordinate long name and units even when figure-label preferences or Tutorial
tips are disabled.
The file-tree tooltip also shows dataset long names and units, independently of
Tutorial tips. Configure these choices in `settings/user/overrides.dip`:

```dipl
viewer.labels.show_value_units = true
viewer.labels.show_axis_units = true
viewer.labels.show_long_name = true
viewer.labels.tree_metadata_tooltips = true
viewer.labels.hover_tooltip_delay_ms = 250
```

`hover_tooltip_delay_ms` is the wait in milliseconds before a figure data-value
hover tooltip appears; `0` shows it immediately and the schema accepts values
from 0 to 2000. Moving within the same figure updates a visible tooltip without
restarting the delay, and leaving the figure resets the timer. Metadata and
control tooltips are not delayed.

Missing or blank long names fall back to **Data values**; missing units add no
parentheses. Disabling long names uses the same fallback. These are source
metadata labels, with whitespace normalized for display. H5Jive does not infer
units from a filename or file-global attribute, convert them, or validate their
scientific meaning. Stored/Physical selection and logarithmic scaling retain
their existing numeric behavior. See [Methodologies](methodologies.md).

## Dataset browser

A `dataset_sources[...]` entry registers one local repository in its own DIP
file. Its `root` is the directory to scan, `format` links to a
`dataset_formats[...]` entry, and `product_regex` matches paths relative to
the root. Several sources may use the same format or point to the same
directory with different product rules. Named regex captures fill the product
table. Captures can come from folder names, file names, or both. For example,
a repository organized by date can use
`^(?P<year>[0-9]{4})/(?P<month>[0-9]{2})/(?P<day>[0-9]{2})/` at the start of
its regex. Product metadata can be read on demand when a field is missing.
The `tags` setting is a comma-separated list used by the dataset tag picker
and tag search. Name/path search is always available. The metadata search
fields and table columns follow each source's `path_fields` setting. Set
`version` on the source when its
products share a release version that should appear in the source summary.

### Available path metadata

`path_fields = "auto"` is the default and is used by the bundled sources.
It infers available metadata from the named captures in `product_regex`:

| Field | Named captures | Example display |
| --- | --- | --- |
| `date` | `year`, optionally `month` and `day` | `2026`, `2026/11`, `2026/11/30` |
| `time` | `hour`, optionally `minute` and `second` | `08`, `08:30`, `08:30:15` |
| `orbit` | `orbit` | `0042` |
| `index` | `index` | `0009` |

Any combination is supported, including time-only or index-only collections.
To select fields explicitly, list them in `date,time,orbit,index` order, keeping
only those you want: for example, `"date,time"`, `"orbit,index"`, or `"index"`.
Use `"none"` for name/path and size alone. An explicitly requested field must
have its corresponding capture (`year` for date, `hour` for time).

The form shows only the enabled searches and columns, even before a scan.
Hidden filters are ignored when switching sources. Partial dates and times
display only the captured components. Search dates as `YYYY/MM/DD` and times
as `HH:MM:SS`, replacing each unrestricted digit with `*`:

| Field | Search | Meaning |
| --- | --- | --- |
| Date | `2026/07/15` | One date |
| Date | `2026/**/**` | All of 2026 |
| Date | `2026/07/**` | All of July 2026 |
| Date | `****/07/**` | July in every year |
| Date | `****/07/** - ****/08/**` | July and August in every year |
| Date | `2026/07/15 - 2026/08/05` | July 15 through August 5, inclusive |
| Time | `08:**:**` | The whole 08 hour |
| Time | `**:30:**` | Minute 30 in every hour |
| Time | `08:30:** - 10:15:**` | 08:30:00 through 10:15:59 |
| Time | `**:30:** - **:40:**` | Minutes 30 through 40 in every hour |
| Orbit / index | `100-200` | Inclusive numeric range |
| Orbit / index | `100-100` | Exact numeric match |

Wildcards at the same digit positions in both endpoints stay unrestricted,
so recurring ranges do not turn into a single interval across years or hours.
Wildcards at only one endpoint expand that boundary to its earliest (start)
or latest (stop) value. Ranges also accept `..` instead of `-`.
Use `..stop` or `start..` for open ranges, for example `..2026/07/**` or
`100..`. Invalid patterns and reversed ranges show a validation message;
time ranges do not wrap across midnight.

Empty filters include all values. Date and time filters combine independently:
July plus `08:**:**` selects that hour on every matching day. Products with
partial metadata match when their known components permit a match; absent
components are not interpreted as zeros. Times retain the path's clock/time
zone; no conversion is applied. Existing compact and partial search inputs
remain accepted for compatibility. The same examples are available in
**Help → Help for current section** and the search tooltips.

Single orbit/index numbers remain prefix searches, with leading zeros optional.
Both columns sort numerically, preserving the original text; an index-only
collection initially sorts by its index.

Long regexes can use DIPL's parenthesized string concatenation: put each logical
path component in a separate quoted fragment inside `(...)`. DIPL joins them
without inserting spaces or line breaks. No `(?x)` flag is needed; literal
spaces and `#` inside a fragment retain their normal regex meaning.

For example, `settings/user/dataset/sources/my_data.dip` can describe products
with a date, time, and sequence number:

```dipl
dataset_sources[my_data] : dataset_source
  name = "My data"
  root = "/data/my_data"
  format link = {?dataset_formats[era5_single_levels]}
  tags = "local, example"
  path_fields = "date,time,index"
  product_regex = (
    "^"
    "(?P<year>[0-9]{4})(?P<month>[0-9]{2})(?P<day>[0-9]{2})"
    "T(?P<hour>[0-9]{2})(?P<minute>[0-9]{2})(?P<second>[0-9]{2})"
    "_(?P<index>[0-9]+)"
    "[.]nc$"
  )
```

This matches `20261130T083015_0009.nc`. For an index-only collection, use
`path_fields = "index"` and a pattern such as `"^frame_(?P<index>[0-9]+)[.]nc$"`.
For date and orbit without time, keep the existing `year/month/day` and `orbit`
captures and use `"auto"` or `"date,orbit"`. Existing dataset-format definitions
remain unchanged.

Refresh indexes after changing the regex or enabling new time/index captures.
Existing date/orbit caches are reusable when the regex is unchanged and no
new fields are needed. Scanning extracts metadata from paths without opening
product files. **Read product metadata** can fill missing enabled date, time,
or orbit values from file attributes; a partial date is not treated as missing
simply because the path does not include a month or day.

Each source declares its own format link, for example
`format link = {?dataset_formats[gome_l1b]}`. The source schema requires the
`format` node; the link target is declared in the source because different
repositories can use different formats.

The bundled source definitions are examples of DIPL settings for supported
product formats. Most use `root = "./"` as a portable default; the source
checkout's ERA5 example points to its bundled sample directory. Put your local
dataset roots in `settings/user/overrides.dip`; the app creates this Git-ignored
file on first launch if it is missing. Relative roots are resolved from
`settings/runtime/` in both a source checkout and an installed release. The
installer preserves local edits when upgrading.

To hide a bundled source without changing the runtime project, set
`dataset_sources[<id>].enabled = false` in `settings/user/overrides.dip`. A
disabled source is omitted from the Dataset Browser and plugin source lists.

Put a new `dataset_sources[...]` entry in a `.dip` file under
`settings/user/dataset/sources/`. Put a custom `dataset_formats[...]` entry under
`settings/user/dataset/formats/` and link the source to it. Then register both
files in `settings/user/DIPfile`:

```text
code[]
  file = "dataset/formats/my_format.dip"

code[]
  file = "dataset/sources/my_source.dip"
```

Paths resolve relative to the manifest. Only files registered under `code[]` are
loaded; other DIPL files in `settings/user/` are ignored unless `DIPfile`
registers them. H5Jive creates an example manifest and override on first launch.
No user resource is listed in the runtime `DIPfile`.
If an older override uses a `mock_` source ID, remove that prefix. For example,
use `dataset_sources[gome].root` instead of
`dataset_sources[mock_gome].root`.

The browser stores one index per source under
`settings/user/.cache/datasets/` and loads a cached index on startup. If no
cache exists, select the source and click **Refresh index** to start a
background scan. **Cancel scan** stops it. Scanning reads directory
entries and file metadata without opening every product. Missing mounts are
marked red while their cached products remain listed. The table supports
searching, sorting, and column resizing. **Open as A** and **Open as B** assign
the selected product to the inspector file slots; the panel below the table
shows loaded, loading, and queued products.

Each source index is a JSON file named after its source ID. A completed refresh
replaces it; closing the app does not delete it. When the configured root or
product regex changes, the old index is ignored until the next refresh. You can
delete `.cache/datasets/` to clear all saved indexes; scans will recreate them.

## Supported dataset formats

H5Jive registers these mission and collection layouts in DIPL. A format entry
describes how measurements relate to geographic coordinates; a source entry
points to a repository of files. Ordinary numeric HDF5 and NetCDF arrays can be
inspected without either entry.

| Format class | How H5Jive locates geography |
| --- | --- |
| [GOME Level 1B](https://github.com/vrtulka23/h5jive/blob/main/settings/runtime/dataset/formats/gome_l1b.dip) | Band observations with sibling geodata; mode groups identify forward/backward scans |
| [SCIAMACHY Level 1C](https://github.com/vrtulka23/h5jive/blob/main/settings/runtime/dataset/formats/sciamachy_l1c.dip) | Band observations with sibling geodata and a backscan flag |
| [GOME-2 Level 1B](https://github.com/vrtulka23/h5jive/blob/main/settings/runtime/dataset/formats/gome2_l1b.dip) | One layout for MetOp-A/B/C; sibling geodata and per-pixel scan flags |
| [FDR4ATMOS UVN](https://github.com/vrtulka23/h5jive/blob/main/settings/runtime/dataset/formats/fdr_atmos_uvn.dip) | One layout for Level 1A/1B, with GOME and SCIAMACHY groups |
| [Sentinel-5P TROPOMI](https://github.com/vrtulka23/h5jive/blob/main/settings/runtime/dataset/formats/s5p_tropomi.dip) | Radiance bands use sibling `OBSERVATIONS`/`GEODATA`; Level-2 gas, aerosol, and cloud swaths use `PRODUCT` coordinates |
| [NASA OB.DAAC Ocean Color Level 2](https://github.com/vrtulka23/h5jive/blob/main/settings/runtime/dataset/formats/obpg_ocean_l2.dip) | MODIS, VIIRS, and PACE OCI swaths with pixel-matched `navigation_data` |
| [VIIRS Dark Target aerosol Level 2](https://github.com/vrtulka23/h5jive/blob/main/settings/runtime/dataset/formats/viirs_dark_target_l2.dip) | Geophysical observations with sibling `geolocation_data` |
| [ERA5 single levels](https://github.com/vrtulka23/h5jive/blob/main/settings/runtime/dataset/formats/era5_single_levels.dip) | CF regular grid with `valid_time` |
| [GridMET annual climate grids](https://github.com/vrtulka23/h5jive/blob/main/settings/runtime/dataset/formats/gridmet.dip) | CF regular grid with `day`, `lat`, and `lon` |
| [NASA Ocean Color Level 3 SMI](https://github.com/vrtulka23/h5jive/blob/main/settings/runtime/dataset/formats/obpg_ocean_l3_smi.dip) | Regular mapped ocean-color grid |

Bundled source entries are examples. You can register several repositories with
the same format, such as separate GOME-1 processing releases, by giving each
source its own ID and root. Grouped products require coordinate arrays that
match the observation pixels. Multi-file packages and subsampled navigation
control points need additional handling before they can be mapped.

When a mission has multiple group arrangements, its format can declare
`layouts[]` entries with a filename glob and the coordinate-group relationship
for each arrangement. TROPOMI uses this for Level-1B radiance and Level-2
retrievals. This is a structural distinction: NO₂, ozone, methane, and other
Level-2 variables share the `PRODUCT` geolocation rule when their coordinate
arrays match the selected observation.

To request support for another layout, [open a GitHub issue](https://github.com/vrtulka23/h5jive/issues/new)
and include a representative file or the product format specification. New
format definitions can then be added to DIPL without duplicating an existing
mission class.

## Supported data

The data-source crate reads HDF5/NetCDF-4 and classic NetCDF. Numeric datasets
can be viewed directly. For map discovery, datasets should reference auxiliary
latitude and longitude coordinates with CF style `coordinates` or descriptive
names/attributes. Latitude and longitude should match the dataset shape, or
share its spatial dimensions.

Pixel footprint bounds should have the spatial dimensions followed by a corner
axis of length four. The renderer interprets each pixel's four corners in
sequence and clips geometry to the map canvas.

For NetCDF, use CF references to make these links explicit: the observation
variable's `coordinates` attribute names its latitude and longitude variables
(for example, `coordinates = "latitude longitude"`), and each coordinate
variable's `bounds` attribute names its corresponding bounds variable. The
viewer follows these references first. It checks coordinate shapes to confirm
they can be indexed with the observation data; shape compatibility is a
validation step, not the link between variables. Conventional coordinate and
bounds names remain a fallback for older files without those attributes.

NetCDF groups can put observations and geolocation in sibling groups. The
bundled GOME, SCIAMACHY, GOME-2, and Sentinel-5P TROPOMI formats use
`OBSERVATIONS` and sibling `GEODATA` groups under each band. Each format has
its own DIPL entry in `settings/runtime/dataset/formats/` for bundled formats or
`settings/user/dataset/formats/` for local formats. Its `identification`
subnode specifies patterns for root `platform`, `sensor`, and `product_type`
attributes, plus a fallback filename glob. Two matching metadata attributes
identify a format even if the filename is damaged. With fewer available
attributes, the filename provides a fallback. A conflicting attribute rejects
the format. The bundled GOME-2 rule covers MetOp-A/B/C, whose filenames share
a pattern and whose geolocation layout is the same. Format settings are
independent of repository
paths and dates. The viewer checks coordinate shapes before applying a format.
Explicit coordinate paths need no format entry.

The optional `time_coordinate` field names the one-dimensional CF time
variable for an observation's leading dimension. It can differ from the
dimension name: ERA5 uses `valid_time`, while Sentinel-5P radiance uses `time`.
The reader checks that the coordinate uses the observation's first dimension.
When the field is empty or that variable is absent, it looks for a coordinate
named after the first dimension. If no numeric CF time coordinate is available,
combined export uses its configured index dimension instead. The bundled
GOME-2 Band 3 sample is an example: it has a leading time dimension but no
time coordinate values.

Formats can also define a `scan_direction` subnode for a per-pixel flag. Set
`group` to `coordinate`, `observation`, or another sibling group path. Set
`variable` to the flag name, and
`forward_values` and `backward_values` to comma-separated integer codes. The
`default_filter` setting chooses the initial world/globe selection (`forward`,
`backward`, or `both`); bundled GOME-2 and SCIAMACHY formats start on `forward`.
The flag must share the observation's spatial dimensions. GOME-2 uses
`GEODATA/scan_direction` (1 forward, 2 backward); SCIAMACHY uses
`OBSERVATIONS/backscan_flag` (0 forward, 1 backward). The world map and globe
then offer icon buttons for both, forward, and backward scans. They filter the
loaded pixels immediately; the both-directions setting also includes pixels
with unknown flag codes. The Spatiotemporal subset plugin uses the same format
metadata for its **Scan direction** selector and applies the selected filter to
its coverage preview and to Native products, Combined time series, and Gridded
mosaic exports. Use one direction for statistics and aggregated quantities;
mixing forward and backward pixels can bias means and counts.

When direction is encoded by the surrounding group instead of a pixel flag,
list its ancestor names in `forward_groups` and `backward_groups`. GOME-1 uses
this layout for separate scan-mode groups. The same general fields can describe
other products that divide forward and backward observations into groups.

Geolocated three- and four-dimensional datasets open on one spatial plane. For
a 3D array, the leading non-spatial axis (for example time, wavelength, band,
or level) is reduced to one slice. For a 4D array, the first three axes provide
the leading slice and spatial grid, and the fourth axis is pinned as the channel
index. The world map and globe have separate `pinned_default` settings under
`viewer.views.world_map` and `viewer.views.globe`; each accepts `start`,
`middle`, or `end` and supplies the default index for the leading slice and, in
4D data, the pinned fourth axis. A positive format or layout `default_time`
overrides the leading-axis default with an explicit one-based index. Selecting
`0` in the slice control loads all leading-axis slices. Axis names come from
NetCDF or HDF5 dimension metadata, with units appended when enabled. Synthetic
dimension scales are omitted from value labels. Data display controls apply
when **Update** is clicked.

The bundled GOME-2 Band 3 sample contains radiance channels, pixel centers,
four footprint corners, and scan direction copied from a Level 1B product.
The bundled Sentinel-5P source can index TROPOMI Level 1B radiance bands after
you set its `root` to a local product directory. Their radiance arrays have
time, scanline, ground-pixel, and spectral axes; the sibling `GEODATA` arrays
provide pixel centers and four corners. These products do not contain a
per-pixel forward/backward flag, so the scan-direction controls are unavailable.

For any geolocated dataset with four-corner pixel bounds, the map and globe
combine neighboring source pixels into display cells when the pixel count
exceeds the current display budget. Each cell uses the source block's outer
geographic corners and the mean of its valid values. The corner directions are
derived from nearby pixel centers, so formats can use different corner orders.
Cells containing multiple scan directions are marked mixed and appear when both
directions are shown; zooming in separates them into smaller cells.
As zoom increases, the cells shrink; at full detail, each source pixel is drawn
with its own bounds. Datasets without bounds keep point sampling. Set
`viewer.views.world_map.max_points` in `settings/runtime/viewers/world_map.dip` to
control the whole-world cell count and `zoom_detail_factor` to control how
quickly detail grows with zoom. Both settings apply to map and globe views.
`viewer.views.world_map.auto_fit` and `viewer.views.globe.auto_fit` (both `true`
by default) frame the selected dataset when it opens or when **Center** is
clicked. The flat map's `max_zoom` defaults to 4096 and the globe's `zoom_max`
defaults to 1024.

The optional `viewer.views.earth_background` settings draw local detail over the
bundled 4096 × 2048 Earth background at high magnification without bundling a
larger asset. `enabled` (default `true`) controls whether the configured image
is used; set it to `false` to keep the file cached while using only the bundled
texture. Set `path` in `settings/user/overrides.dip` to a local
equirectangular 2:1 PNG, JPEG, BMP, or TIFF image; values may be absolute, use
`~/`, or resolve relative to the user home folder. For example, the official
Natural Earth 1:10m Natural Earth II raster is a 21600 × 10800 TIFF. At high
magnification H5Jive loads only the visible longitude/latitude region plus
`detail_buffer` (0.25 of the visible span on each side by default), not the
whole world. Striped RGB/RGBA TIFF regions are read directly from the required
strips; other formats decode the whole image within the 2 GiB transient budget.
`max_width` (8192 by default) caps the uploaded region's width or height and is
further clipped to the GPU texture limit. `map_zoom` (8 by default) and
`globe_zoom` (2 by default) are the magnifications at which local detail becomes
eligible to load; a region is requested only when the view needs more
resolution than the bundled texture provides. Below the threshold, while
loading, or after an error, the bundled texture remains in use.

`download_url` defaults to the public-domain Natural Earth II 1:10m archive at
`https://naciscdn.org/naturalearth/10m/raster/NE2_HR_LC_SR_W_DR.zip`. H5Jive
never downloads this archive automatically. When no local `path` is configured,
crossing the zoom threshold opens a one-time confirmation prompt, and the same
dialog is available from **Appearance > Download high-resolution Earth background...**.
After confirmation H5Jive downloads the ZIP with `curl` on a cancellable
background worker, extracts the largest TIFF entry to
`settings/user/.cache/earth_background/`, validates its 2:1 dimensions, and
persists the selected path and enables it in `settings/user/overrides.dip`.
After a background is available, **Appearance > High-resolution Earth background**
is a checkable switch rather than a download button; unchecking it saves
`enabled = false` without deleting the cache. An existing valid cache is reused
without downloading again. Network, extraction, and validation failures appear
as error notices and keep the bundled texture active. Set `download_url = ""`
to disable the download action.

Globe background geometry uses `viewer.views.globe.texture_error_pixels`
(default 0.5 physical pixels, range 0.1 to 4); smaller values increase mesh
density. This is a geometric display tolerance and does not change scientific
statistics. Projected grid footprints use declared interval bounds first.
Without bounds, the default is points; set the format/layout `deduce_bounds =
true` only when midpoint-derived cells are appropriate. Disconnected or
overlapping interval cells retain native sampled footprints rather than
becoming rectangular aggregate cells. See [Methodologies](methodologies.md).

The colorbar range selector shared by the 2D slice, 3D projection, flat map,
and globe uses `viewer.views.slice_2d.range_mode` (`auto`, `quart`, or `fixed`)
and the stored custom bounds in `value_min` and `value_max`. `quart` reuses the
same whole-dataset statistics as the Statistics tab and may be approximate for
large datasets; `fixed` uses the configured custom numeric bounds. Dragging
the colorbar handles is controlled by `viewer.views.slice_2d.colorbar_range_drag`
(default `true`). Mode choices are local to each view and reset to **Auto** when
the selected dataset changes, is reloaded, or is cleared. See
[Methodologies](methodologies.md).

3D ticks use a constant inward screen-space length, controlled by
`viewer.views.spatial_3d.axis_tick_length` (7 logical pixels by default). Tick
labels stay immediately on the outward side of their projected axis,
without sliding across long-thin projections to the opposite silhouette edge,
and relax outward so origin and crowded tick labels clear each other and axis
names. All three scene axes share the camera-facing corner as their origin and
flip to the user-facing side as the view rotates, so the shared origin can be
the minimum or maximum end of an axis; an edge-on axis in a planar projection
stays on the camera-facing face. Scene axes are drawn above the volume raster
so they remain visible.
Axis names clear measured tick-label and other name rectangles by at least
`viewer.views.spatial_3d.axis_label_gap` (6 logical pixels by default).
See [Methodologies](methodologies.md) for annotation placement details.
