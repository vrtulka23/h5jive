# Dataset formats

Each `.dip` file defines one `dataset_formats[...]` mission or collection class.
A format describes observation and coordinate layout, bounds, optional
`time_coordinate`, scan direction flags or group names, and an optional
`satellite` mapping for Globe swath animation. A class with more than one group
arrangement can declare `layouts[]` entries, each selected by a filename glob.
The collection applies `dataset_layout` to every item, so items inherit its
defaults and constraints without repeating `: dataset_layout`.
The schema is
[`schemas/dataset_format.dip`](../../schemas/dataset_format.dip).

The parent [dataset metadata](../README.md) links these formats to repository
sources. A file merely present here is not loaded; register project defaults in
the [runtime DIPfile](../../DIPfile). Put a local format in
`settings/user/dataset/formats/` and register it in `settings/user/DIPfile`
instead. An empty `time_coordinate` keeps automatic first-dimension coordinate
discovery.

The registered classes cover these additional structures:

| Format | Observation group | Coordinate group | Scope |
| --- | --- | --- | --- |
| [NASA OB.DAAC Ocean Color](obpg_ocean_l2.dip) | `geophysical_data` | `navigation_data` | MODIS, VIIRS, and PACE OCI swaths with pixel-matched navigation arrays |
| [VIIRS Dark Target aerosol](viirs_dark_target_l2.dip) | `geophysical_data` | `geolocation_data` | NASA AERDT Level-2 swaths |
| [Sentinel-5P TROPOMI](s5p_tropomi.dip) | `OBSERVATIONS` or `PRODUCT` | `GEODATA` or `PRODUCT` | One mission class with radiance and Level-2 gas, aerosol, and cloud layouts |
| [GridMET](gridmet.dip) | root | root | Annual CF grids with `day`, `lat`, and `lon` |
| [NASA Ocean Color Level 3 SMI](obpg_ocean_l3_smi.dip) | root | root | Regular mapped ocean-color fields |

Root-level CF grids use the standard coordinate discovery. The format entries
record their axes and time names for the Dataset Browser and subset selection.
The GOME Level-1B rule also describes forward and backward scans by ancestor
group name; any format may use the same schema fields or a pixel flag in a
sibling group.

Use string arrays for scan-mode group names and integer arrays for pixel flag
codes. For example, `forward_groups = ["MODE_NADIR", "MODE_STATIC_VIEW"]`
or `forward_values = [1, 3]`. Pixel flag arrays default to `none` and must
contain at least one integer when `scan_direction.variable` is nonempty.
Forward and backward classifications must remain disjoint. These are native
DIPL values, not comma-separated strings inside quotes.

The bundled GOME-2 rule also maps `delta_time` from `OBSERVATIONS` and
sub-satellite latitude/longitude, altitude, scanner angle, and solar and
satellite zenith/azimuth angles from `GEODATA`, using angle sample index `1`.
The Sentinel-5P TROPOMI rule maps `delta_time` from the observation group and
scanline-level sub-satellite latitude/longitude and altitude from the coordinate
group, plus full-swath solar and viewing zenith/azimuth angles; the product has
no scanner-angle variable.

Satellite geometry arrays may match the observation's spatial shape, provide one
value per scanline, or provide one value per column. Per-scanline and per-column
values are broadcast to the displayed pixels by the data-source reader. Elapsed
time uses the leading unit token of the configured variable's `units` attribute
for conversion to seconds, including CF-style `since` strings and millisecond or
microsecond units.

The `satellite` block names only product variables and optional root time
attributes; H5Jive resolves the paths relative to the selected band group and
keeps the animation's orbit distance illustrative while displaying the real
stored readouts.

These rules use the product filename when the file does not carry matching root
identity attributes. They apply to numeric observation arrays whose latitude
and longitude shapes match the displayed pixels. OB.DAAC products with
subsampled navigation control points need interpolation before geospatial
display. Sentinel-5P NO2 corner bounds live in a nested support group and are
used only when the product's coordinate metadata resolves them. A multi-file
package such as Sentinel-3 OLCI needs cross-file geolocation support before a
format entry can make its measurements geographic.
