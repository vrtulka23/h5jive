# Lin/log scaling fixture

`lin_log_scaling.nc` is a synthetic NetCDF-4 file for exercising the shared
`Lin | Log` color-scale control in every visual view. The data are CC0 1.0.

Use these datasets:

| Dataset | View | What it shows |
| --- | --- | --- |
| `lin_log_1d` | 1D profiles | 256 positive values spanning nine decades |
| `lin_log_2d` | 2D slice | A geolocated field spanning nine decades |
| `lin_log_2d` | World map / globe | The same CF lat/lon grid on the geospatial views |
| `constant_2d` | 2D / map / globe | Every cell equals `1.0`, producing a finite zero-span range |
| `lin_log_3d` | 3D | A 24-level volume spanning nine decades |
| `mixed_specials_2d` | 2D / map / globe | Fill, zero, negative, NaN, and ±Inf cells |

The `lin_log_*` fields are strictly positive, so linear and logarithmic ranges
should both reach from `1e-3` to `1e6`. In `mixed_specials_2d`, the linear
colorbar must ignore fill, NaN, and infinities; the logarithmic colorbar must
also ignore zero and negative values.

`constant_2d` is a finite constant dataset: every cell is `1.0`. Its automatic
range is the zero-span pair `(1, 1)`. Linear and logarithmic colorbars should
remain visible as a solid middle-color bar with one exact value label rather
than reporting "No finite values" or "No positive finite values".

The bundled `lin_log_scaling` dataset format sets `deduce_bounds = true`, so
world map and globe views derive per-cell footprints from the regular one-
dimensional `lat` and `lon` axes even though the file has no explicit bounds
variables.

Regenerate the fixture with:

```sh
cargo run -p h5jive-data --example generate_lin_log_example -- \
  examples/scaling/lin_log_scaling.nc
```
