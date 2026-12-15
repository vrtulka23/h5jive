# Independent real-product reference verifier

This adapter provides independent evidence for the `scientific-reference-validation`
and `scientific-reproducibility` catalogs. It runs H5Jive on committed real
example products and recomputes expected values from `ncdump` output with the
Python standard library. It does not call H5Jive code to calculate expected
statistics or exported arrays.

## Requirements

The adapter requires `cargo` and the Unidata NetCDF command-line tools
`ncdump` and `nc-config` on `PATH`. It uses the committed examples:

- `examples/plugins/spatiotemporal_subset/era5/ERA5_2026_04.nc`
- `examples/climate/tmmn_2025.nc`
- `examples/satellite/gome2_band3_20130106_gome.nc`

## Run

From the repository root:

```sh
python3 conformance/independent/real-products/run.py
```

The standard conformance command runs this adapter automatically:

```sh
python3 conformance/verify.py scientific-reference-validation
python3 conformance/verify.py scientific-reproducibility
```

The adapter builds and runs the `real_product_reference` example, then verifies
seven fixtures: `provenance`, `era5_statistics`, `gridmet_statistics`,
`era5_native`, `era5_series`, `era5_mosaic`, and `gridmet_native`.

## Precision and limits

- The adapter requests `ncdump -p 9,17` for higher decimal precision when
  reading data values and applies explicit float32 round-tripping to ERA5
  float32 source values before comparing statistics.
- GridMET stored values are independently decoded with the source
  `scale_factor`, `add_offset`, and fill metadata before comparison.
- Raw ncdump logs, `h5jive_results.json`, tool versions, and `summary.json` are
  written to `conformance/results/independent-real-products/` by default. Set
  `H5JIVE_REAL_PRODUCTS_REPORT_DIR` to override the directory.
- This verifies only the committed sample products and the exercised native,
  series, and mosaic exports. It is not a universal scientific certification.
