# User dataset formats

Add local `dataset_formats[...]` entries here as `.dip` files, then register the
file under `code[]` in `settings/user/DIPfile`:

```dipl
code[]
  file = "dataset/formats/my_format.dip"
```

Use the bundled `dataset_format` schema for custom product layouts. A source
under `../sources/` can then link to the format with
`format link = {?dataset_formats[my_format]}`.
