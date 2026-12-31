# Figure recipe examples

Each example is a versioned `h5jive.figure` DIPL recipe that can be exported
from **Files → Export figure recipe...** in the GUI or rendered without a
window:

```sh
cargo run -p h5jive -- plot examples/recipes/scalar_2d_tmmn.dip
cargo run -p h5jive -- plot examples/recipes/rgb_value_demo.dip --output /tmp/rgb_value_demo.png
cargo run -p h5jive -- plot examples/recipes/value_comparison_demo.dip --timeout "2 min"
cargo run -p h5jive -- plot examples/recipes/profile_1d_tmmn.dip
cargo run -p h5jive -- plot examples/recipes/spatial_3d_tmmn.dip
cargo run -p h5jive -- plot examples/recipes/world_map_tmmn.dip
cargo run -p h5jive -- plot examples/recipes/globe_tmmn.dip
```

| Recipe | Kind | Inputs |
| --- | --- | --- |
| [`scalar_2d_tmmn.dip`](scalar_2d_tmmn.dip) | Scalar 2D slice | [`../climate/tmmn_2025.nc`](../climate/tmmn_2025.nc), `/air_temperature` |
| [`rgb_value_demo.dip`](rgb_value_demo.dip) | RGB composite | [`../plugins/value_comparison/value_demo_a.hdf5`](../plugins/value_comparison/value_demo_a.hdf5), `/field/cube` |
| [`value_comparison_demo.dip`](value_comparison_demo.dip) | Value comparison | A and B `/field/plane` from the value comparison demo files |
| [`profile_1d_tmmn.dip`](profile_1d_tmmn.dip) | 1D profile | [`../climate/tmmn_2025.nc`](../climate/tmmn_2025.nc), `/air_temperature` at three latitudes |
| [`spatial_3d_tmmn.dip`](spatial_3d_tmmn.dip) | 3D projection | [`../climate/tmmn_2025.nc`](../climate/tmmn_2025.nc), `/air_temperature` cropped and axis-remapped |
| [`world_map_tmmn.dip`](world_map_tmmn.dip) | Static world map | [`../climate/tmmn_2025.nc`](../climate/tmmn_2025.nc), `/air_temperature` day 1 |
| [`globe_tmmn.dip`](globe_tmmn.dip) | Static globe | [`../climate/tmmn_2025.nc`](../climate/tmmn_2025.nc), `/air_temperature` day 1 |

Input paths resolve relative to the recipe file, so the examples work from any
working directory. Output paths in the recipes resolve from the recipe
directory; `--output` resolves from the current working directory. Relative to
a recipe, an existing output file is never overwritten.

The examples rely on the schema defaults described in
[`settings/recipes/README.md`](../../settings/recipes/README.md). Dimensional
values use DIPL/PUEL units where applicable: canvas geometry is declared in
`px`, RGB percentile limits in `%`, and `--timeout` accepts PUQ durations such
as `30 s`, `2 min`, or `45*s`. A bare number passed to `--timeout` is read as
seconds. The default timeout is `viewer.export.plot_timeout` (120 s). Output
format is selected by the output extension (`.png`, `.jpg`, `.jpeg`, or
`.pdf`); a missing extension uses `viewer.export.format`. Windowless rendering
requires a working offscreen GPU backend, including a software adapter where
no hardware GPU is available.

## Explicit plot mappings

The synthetic HDF5 fixture is included and can be regenerated with
`cargo run -p h5jive-data --example create_plot_demo`.

| Recipe | Mapping | Selection |
| --- | --- | --- |
| [line_xy_demo.dip](line_xy_demo.dip) | Line | Temperature against irregular numeric time |
| [histogram_demo.dip](histogram_demo.dip) | Histogram | Exact temperature counts, 24 bins |
| [scatter_demo.dip](scatter_demo.dip) | Scatter | Temperature against pressure |

Run, for example:

```sh
cargo run -p h5jive -- plot examples/recipes/scatter_demo.dip
```

All three use the shared `plot_1d` schema with their own `mapping` value.
Inputs are relative to the recipe, outputs are never overwritten, and the same
controls are available in the GUI. See the
[scientific methodology](../../docs/src/methodologies.md#plot-mappings).

Render all three examples in one run with
`./examples/plots/render-gallery.sh [output-folder]`. See the
[plot gallery guide](../plots/README.md) for the corresponding interactive
checks and CPU regression command.
