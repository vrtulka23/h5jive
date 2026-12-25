# Find data in the browser

The **Dataset Browser** indexes local folders of data products so you can
search, filter, sort, and open them as File A or File B without navigating the
filesystem every time. You do not need the browser to open a single file; use
**Files**, a file-tree tab, or drag and drop from [Getting started](getting-started.md#open-files).
Use the browser when you routinely work with a repository of indexed products.

## Can H5Jive open my data?

| Data or layout | What H5Jive provides | Setup |
| --- | --- | --- |
| Numeric HDF5, NetCDF-4, and classic NetCDF datasets | File tree, table, statistics, profiles, 2D slices, and 3D projections | None; open the file directly |
| EnMAP ZIP products, PRISMA L1 ZIP/HE5 products, standalone ENVI BSQ/BIL/BIP rasters, and GeoTIFF images | File tree, table, statistics, profiles, slices, 3D projections, and map/globe views when the raster carries a supported georeference | None; open the ZIP, ENVI header/data file, or GeoTIFF directly |
| CF grids such as ERA5, GridMET, and NASA Ocean Color Level 3 | Map and globe views using latitude and longitude coordinates; bounds enable footprints | None beyond usable CF coordinates; add a source for the browser |
| Swaths with sibling geolocation such as GOME, SCIAMACHY, GOME-2, FDR4ATMOS UVN, TROPOMI radiance, OB.DAAC Ocean Color Level 2, and VIIRS Dark Target | Geolocated map and globe views, with scan-direction controls where the format defines a flag | Bundled format entry; register a source pointing at your products |
| TROPOMI Level-2 gas, aerosol, and cloud swaths | Geolocation from the shared `PRODUCT` group | Bundled TROPOMI format entry |
| Another NetCDF/HDF5 group layout | Custom format definitions in DIPL | Add a format entry or request support with a sample file |
| Multi-file packages or subsampled navigation control points | Not supported as one geolocated product yet | Convert or request support |

Ordinary numeric arrays need no format entry. A format entry only describes how
measurements relate to geographic coordinates. Table cell editing is limited to
HDF5 and NetCDF-4; classic NetCDF, EnMAP, PRISMA, ENVI, and GeoTIFF files remain
read-only for value edits.

## Add a dataset source

A `dataset_sources[...]` entry registers one local repository in its own DIP
file. Its `root` is the directory to scan, `format` links to a
`dataset_formats[...]` entry, and `product_regex` matches paths relative to the
root. Several sources may use the same format or point to the same directory
with different product rules.

- `tags` is a DIPL string array used by the tag picker and tag search.
- Name/path search is always available.
- Metadata search fields and table columns follow the source's `path_fields` setting.
- Set `version` when products share a release version that should appear in the source summary.

Most bundled sources use `root = "./"` as a portable default; the source
checkout's ERA5 example points to its bundled sample directory. Put your local
dataset roots in `settings/user/overrides.dip`; the app creates this file on
first launch if it is missing. Relative roots resolve from `settings/runtime/`
in both source checkouts and installed releases. Installers preserve the whole
`settings/user/` directory during upgrades.

To hide a bundled source without changing the release-owned project, set:

```text
dataset_sources[<id>].enabled = false
```

Disabled sources are omitted from the Dataset Browser and plugin source lists.
If an older override uses a `mock_` source ID, remove that prefix; for example,
use `dataset_sources[gome].root` instead of `dataset_sources[mock_gome].root`.

### Register a custom source or format

Put a new `dataset_sources[...]` entry in a `.dip` file under
`settings/user/dataset/sources/`. Put a custom `dataset_formats[...]` entry
under `settings/user/dataset/formats/` and link the source to it. Then register
both files in `settings/user/DIPfile`:

```text
code[]
  file = "dataset/formats/my_format.dip"

code[]
  file = "dataset/sources/my_source.dip"
```

Paths resolve relative to the manifest. Only files registered under `code[]`
are loaded; other DIPL files in `settings/user/` are ignored. H5Jive creates an
example manifest and override on first launch. No user resource is listed in
the runtime `DIPfile`.

For example, `settings/user/dataset/sources/my_data.dip` can describe products
with a date, time, and sequence number:

```dipl
dataset_sources[my_data] : dataset_source
  name = "My data"
  root = "/data/my_data"
  format link = {?dataset_formats[era5_single_levels]}
  tags = ["local", "example"]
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
For date and orbit without time, keep the `year/month/day` and `orbit` captures
and use `"auto"` or `"date,orbit"`.

Each source declares its own format link, for example
`format link = {?dataset_formats[gome_l1b]}`. The source schema requires the
`format` node because different repositories can use different formats.

Refresh indexes after changing the regex or enabling new time/index captures.
Existing date/orbit caches are reusable when the regex is unchanged and no new
fields are needed.

## Browse and open products

The browser stores one index per source under `settings/user/.cache/datasets/`
and loads a cached index on startup. If no cache exists, select the source and
click **Refresh index** to start a background scan. **Cancel scan** stops it.
Scanning reads directory entries and file metadata without opening every
product. Missing mounts are marked red while their cached products remain
listed.

The table supports searching, sorting, and column resizing. **Open as A** and
**Open as B** assign the selected product to the inspector file slots; the panel
below the table shows loaded, loading, and queued products.

Each source index is a JSON file named after its source ID. A completed refresh
replaces it; closing the app does not delete it. When the configured root or
product regex changes, the old index is ignored until the next refresh. Delete
`settings/user/.cache/datasets/` to clear all saved indexes; scans recreate
them.

## Path metadata and search

`path_fields = "auto"` is the default and is used by the bundled sources. It
infers available metadata from named captures in `product_regex`:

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
display only the captured components. Search dates as `YYYY/MM/DD` and times as
`HH:MM:SS`, replacing each unrestricted digit with `*`:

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

Wildcards at the same digit positions in both endpoints stay unrestricted, so
recurring ranges do not turn into a single interval across years or hours.
Wildcards at only one endpoint expand that boundary to its earliest (start) or
latest (stop) value. Ranges also accept `..` instead of `-`. Use `..stop` or
`start..` for open ranges, for example `..2026/07/**` or `100..`. Invalid
patterns and reversed ranges show a validation message; time ranges do not wrap
across midnight.

Empty filters include all values. Date and time filters combine independently:
July plus `08:**:**` selects that hour on every matching day. Products with
partial metadata match when their known components permit a match; absent
components are not interpreted as zeros. Times retain the path's clock/time
zone; no conversion is applied. Existing compact and partial search inputs
remain accepted for compatibility. The same examples are available in
**Help → Help for current section** and in search tooltips.

Single orbit/index numbers remain prefix searches, with leading zeros optional.
Both columns sort numerically while preserving the original text; an
index-only collection initially sorts by its index.

Long regexes can use DIPL's parenthesized string concatenation: put each logical
path component in a separate quoted fragment inside `(...)`. DIPL joins them
without inserting spaces or line breaks. No `(?x)` flag is needed; literal
spaces and `#` inside a fragment retain their normal regex meaning.

Scanning extracts metadata from paths without opening product files.
**Read product metadata** can fill missing enabled date, time, or orbit values
from file attributes; a partial date is not treated as missing simply because
the path does not include a month or day.

## Supported dataset formats

H5Jive registers these mission and collection layouts in DIPL. A format entry
describes how measurements relate to geographic coordinates; a source entry
points to a repository of files.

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

## Coordinate requirements and geography

The data-source layer reads HDF5/NetCDF-4, classic NetCDF, ENVI, GeoTIFF, and
EnMAP ZIP products. Numeric datasets can be viewed directly. For map discovery,
datasets should reference auxiliary latitude and longitude coordinates with CF
style `coordinates` or descriptive names/attributes. Latitude and longitude
should match the dataset shape, or share its spatial dimensions.

For EnMAP, ENVI, and GeoTIFF rasters, reconstructed arrays appear in a separate
virtual `Derived` group beside the native `data` dataset. Depending on the
metadata, `Derived` contains latitude/longitude centers and bounds, axis-aligned
projected easting/northing axes, and wavelength/FWHM vectors. Derived arrays are
read-only views rather than stored datasets. Rotated or sheared projected
transforms omit independent one-dimensional projected axes while retaining
per-pixel geographic coordinates.

Numeric `[band, row, column]` cubes with a leading spectral wavelength
coordinate can also receive automatic virtual `Derived` RGB entries. RGB
entries come from the named presets in
`viewer.rgb.presets` when all three target wavelengths match within the
configured tolerance (30 nm by default); the five bundled presets are True
Color, False Color Vegetation, Agriculture, SWIR Geology, and Moisture False
Color. Matching depends only on the leading wavelength axis, so it is
product-agnostic and applies to EnMAP, AVUELO, and other spectral cubes without
product-specific code. Cubes whose spatial dimensions and coordinates are
compatible are grouped, so a product such as EnMAP VNIR plus SWIR can combine
bands across cubes; those multi-cube RGB entries are placed in one root-level
`Derived` group at `/@h5jive/views`. Cubes with
incompatible spatial grids remain separate. ENVI and GeoTIFF three-band cubes
without a matching preset fall back to bands 0, 1, and 2 for generic RGB only.
These datasets are read-only, evaluated on demand, session-scoped, and never
written to the file. RGB composites are available in the 2D slice, World
map, and Globe; the 1D profile and 3D projection views are disabled for RGB
selections. See
[Methodologies](methodologies.md#virtual-derived-datasets) for the selection,
display, and limitation rules.

Pixel footprint bounds should have the spatial dimensions followed by a corner
axis of length four. The renderer interprets each pixel's four corners in
sequence and clips geometry to the map canvas.

For NetCDF, make these links explicit with CF references: the observation
variable's `coordinates` attribute names its latitude and longitude variables
(for example, `coordinates = "latitude longitude"`), and each coordinate
variable's `bounds` attribute names its corresponding bounds variable. The
viewer follows these references first. It checks coordinate shapes to confirm
they can be indexed with the observation data; shape compatibility is a
validation step, not the link between variables. Conventional coordinate and
bounds names remain a fallback for older files without those attributes.

NetCDF groups can put observations and geolocation in sibling groups. The
bundled GOME, SCIAMACHY, GOME-2, and Sentinel-5P TROPOMI formats use
`OBSERVATIONS` and sibling `GEODATA` groups under each band. Each format has its
own DIPL entry in `settings/runtime/dataset/formats/` for bundled formats or
`settings/user/dataset/formats/` for local formats. Its `identification` subnode
specifies patterns for root `platform`, `sensor`, and `product_type` attributes,
plus a fallback filename glob. Two matching metadata attributes identify a
format even if the filename is damaged. With fewer available attributes, the
filename provides a fallback. A conflicting attribute rejects the format. The
bundled GOME-2 rule covers MetOp-A/B/C, whose filenames share a pattern and
whose geolocation layout is the same. Format settings are independent of
repository paths and dates. The viewer checks coordinate shapes before applying
a format. Explicit coordinate paths need no format entry.

The optional `time_coordinate` field names the one-dimensional CF time variable
for an observation's leading dimension. It can differ from the dimension name:
ERA5 uses `valid_time`, while Sentinel-5P radiance uses `time`. The reader
checks that the coordinate uses the observation's first dimension. When the
field is empty or that variable is absent, it looks for a coordinate named
after the first dimension. If no numeric CF time coordinate is available,
combined export uses its configured index dimension instead. The bundled GOME-2
Band 3 sample is an example: it has a leading time dimension but no time
coordinate values.

Formats can also define a `scan_direction` subnode for a per-pixel flag. Set
`group` to `coordinate`, `observation`, or another sibling group path. Set
`variable` to the flag name, and `forward_values` and `backward_values` to
integer arrays such as `[1, 3]` and `[2, 4]`. A named flag variable requires
both arrays to be nonempty; use `none` when no flag variable is configured.
The `default_filter` setting chooses the initial
map/globe selection (`forward`, `backward`, or `both`); bundled GOME-2 and
SCIAMACHY formats start on `forward`. The flag must share the observation's
spatial dimensions. GOME-2 uses `GEODATA/scan_direction` (1 forward,
2 backward); SCIAMACHY uses `OBSERVATIONS/backscan_flag` (0 forward,
1 backward). The world map and globe then offer icon buttons for both, forward,
and backward scans. They filter loaded pixels immediately; the both-directions
setting also includes pixels with unknown flag codes. The Spatiotemporal subset
plugin uses the same metadata for its **Scan direction** selector and applies
the selected filter to its coverage preview and all export modes. Use one
direction for statistics and aggregated quantities; mixing forward and backward
pixels can bias means and counts.

Formats can also declare an optional `satellite` subnode for the Globe's swath
animation. The required fields are `delta_time`, `subsatellite_latitude`,
`subsatellite_longitude`, and `altitude`; optional fields add `scanner_angle`,
`solar_zenith_angle`, `solar_azimuth_angle`, `satellite_zenith_angle`, and
`satellite_azimuth_angle`. `group` and `time_group` accept `coordinate`,
`observation`, or another sibling group path. Variables must be numeric and may
match the observation's spatial dimensions (per pixel), store one value per
scanline (broadcast across the scanline's pixels), or store one value per column
(broadcast across scanlines). Angle variables may add one trailing sample
dimension selected by `angle_sample_index` (zero-based). The elapsed-time
`units` attribute uses its leading unit token (`seconds`, `minutes`, `hours`,
`days`, `milliseconds`, `microseconds`, or `nanoseconds`) to convert elapsed
time to seconds for playback and UTC timestamps.
`time_reference_attribute`, `coverage_start_attribute`, and
`coverage_end_attribute` name optional root attributes used for UTC timestamps
and coverage text. The bundled GOME-2 rule maps the sample's `GEODATA` and
`OBSERVATIONS` arrays, including `angle_sample_index = 1`. The Sentinel-5P
TROPOMI rule maps scanline-level `delta_time`, `satellite_latitude`,
`satellite_longitude`, and `satellite_altitude` together with full-swath solar
and viewing angles.

When direction is encoded by the surrounding group instead of a pixel flag,
list its ancestor names in `forward_groups` and `backward_groups` as string
arrays such as `forward_groups = ["MODE_NADIR", "MODE_STATIC_VIEW"]`.
GOME-1 uses this layout for separate scan-mode groups. The same fields can describe other
products that divide forward and backward observations into groups.

Geolocated three- and four-dimensional datasets open on one spatial plane. For
a 3D array, the leading non-spatial axis (for example time, wavelength, band, or
level) is reduced to one slice. For a 4D array, the first three axes provide the
leading slice and spatial grid, and the fourth axis is pinned as the channel
index. The world map and globe have separate `pinned_default` settings under
`viewer.views.world_map` and `viewer.views.globe`; each accepts `start`,
`middle`, or `end` and supplies the default index for the leading slice and, in
4D data, the pinned fourth axis. A positive format or layout `default_time`
overrides the leading-axis default with an explicit one-based index. Selecting
`0` in the slice control loads all leading-axis slices. Axis names come from
NetCDF or HDF5 dimension metadata, with units appended when enabled. Synthetic
dimension scales are omitted from value labels. Data display controls apply
when **Update** is clicked.

The bundled GOME-2 Band 3 sample contains radiance channels, pixel centers, four
footprint corners, scan direction, per-pixel elapsed time, sub-satellite
position, satellite altitude, and scanner and solar/satellite viewing angles
copied from a Level 1B product. The bundled Sentinel-5P source can index TROPOMI
Level 1B radiance bands after you set its `root` to a local product directory.
Their radiance arrays have time, scanline, ground-pixel, and spectral axes; the
sibling `GEODATA` arrays provide pixel centers and four corners. These products
do not contain a per-pixel forward/backward flag, so scan-direction controls are
unavailable.

## Current limits

- Grouped products require coordinate arrays that match the observation pixels.
- Multi-file packages and subsampled navigation control points need additional handling before mapping.
- Static latitude and longitude are required within each product used for subset export; time-varying coordinates are rejected before publishing output.
- Ordinary numeric arrays work without a format, but geographic views need usable coordinates or a matching format.
- Classic NetCDF files cannot be edited in the data table.
