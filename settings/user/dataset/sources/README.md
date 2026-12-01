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
  tags = "local, example"
  product_regex = "^(?P<year>[0-9]{4})_(?P<month>[0-9]{2})[.]nc$"
```

Use a unique source ID and link to a bundled format or a custom format under
`../../formats/`. The root may be absolute or relative to `settings/runtime/`
in both an installed app and a source checkout.
