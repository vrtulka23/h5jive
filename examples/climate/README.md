# GridMET two-day sample

`gridmet_tmmn_2025-01-01_02.nc` contains the first two days of GridMET daily
minimum 2 m temperature from the annual `tmmn_2025.nc` product: 1 January and
2 January 2025. The full contiguous-US 1/24-degree grid is retained at
585 latitudes by 1386 longitudes, so the sample keeps the original CONUS
coverage and the surrounding fill cells.

The extract preserves the source CF packing and presentation:

- `air_temperature` remains a packed unsigned 16-bit variable.
- `scale_factor = 0.1` and `add_offset = 210.0` allow switching between stored
  and physical values.
- `_FillValue` and `missing_value` remain `32767`.
- Latitude stays descending from 49.4 to 25.0667 degrees north, exercising the
  inverted-axis path in the 2D view.
- The CRS, geospatial bounds, day coordinate, and source global attributes are
  retained, with explicit CC0 provenance attributes added.

The source annual file has SHA-256
`62b0a40cf97a8112ee96b6968a62471e77231a697d57b4809049691b4e00b417`.
See the adjacent [data licence and citation](LICENSE.md).

Regenerate the extract from the annual product with:

```sh
cargo run -p h5jive-data --example generate_gridmet_example -- \
  ../mock_datasets/issue6_scale_offset/tmmn_2025.nc \
  examples/climate/gridmet_tmmn_2025-01-01_02.nc
```
