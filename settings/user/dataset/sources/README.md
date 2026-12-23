# User dataset sources

Add local `dataset_sources[...]` entries here as `.dip` files, then register the
file under `code[]` in `settings/user/DIPfile`:

```dipl
code[]
  file = "dataset/sources/my_data.dip"
```

Example:

```dip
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

Use a unique source ID and link to a bundled format or a custom format under
`../../formats/`. The root may be absolute or relative to `settings/runtime/`
in both an installed app and a source checkout.

This example matches `20261130T083015_0009.nc`. `path_fields = "auto"` instead
infers fields from named captures. You can select any combination of
`date,time,orbit,index` in that order, or `"none"` for name/path and size alone.
For an index-only source, use `path_fields = "index"` with
`product_regex = "^frame_(?P<index>[0-9]+)[.]nc$"`. The Browser adapts its search
form and columns to the selected source. Explicit fields require captures;
date requires `year`, time requires `hour`, and finer components are optional.
Search dates/times with `YYYY/MM/DD` / `HH:MM:SS` masks and `*` for any digit;
`****/07/** - ****/08/**` includes July and August in every year. Orbit/index
also accept inclusive numeric ranges. Examples are in the app's Help menu.
Parenthesized adjacent string fragments join without extra whitespace, so
`(?x)` is unnecessary. Split fragments at meaningful directory, date, time,
identifier, and suffix boundaries. Single-line regex strings remain supported.
