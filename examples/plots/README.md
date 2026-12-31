# Synthetic plot data

`plot_demo.hdf5` contains synthetic temperature, pressure, and irregular numeric time arrays. These are demonstration values, not observations.
Recreate the file from the repository root:

```sh
cargo run -p h5jive-data --example create_plot_demo
```

The Line, Histogram, and Scatter DIPL examples live in `../recipes/`.
Their `plot_1d` blocks share the same selection and rendering contract. Scientific
methods and limitations are documented in `../../docs/src/methodologies.md`.

## Render and test the gallery

From the repository root, render all three mappings with one command:

```sh
./examples/plots/render-gallery.sh
```

This produces `plot-gallery/line_xy.png`, `histogram.png`, and `scatter.png`. Supply a directory argument to choose another output folder.
Existing images are never overwritten; use a new folder for another run.
A working desktop or offscreen graphics adapter is required.

Open each interactive mapping directly from the repository root:

```sh
./h5jive.sh -b -r examples/plots/plot_demo.hdf5:/temperature --view-line
./h5jive.sh -r examples/plots/plot_demo.hdf5:/temperature --view-histogram
./h5jive.sh -r examples/plots/plot_demo.hdf5:/temperature --view-scatter
```

`--view-plot --mapping histogram` is equivalent to `--view-histogram`.
`--view-profiles` selects dimension profiles;
`--view-line` opens explicit XY Line. Explicit choices override runtime
defaults for this launch without saving them. Scatter initially pairs the
selected dataset with itself; choose `/pressure` as X for a different quantity.

You can also open `examples/plots/plot_demo.hdf5` in H5Jive,
or load **Plot mappings (HDF5)** from the welcome screen or
**Files → Example files**. Then
select `/temperature`, choose **Plot**, and try each mapping icon. Use **Data
and axes...** for explicit XY Line. Choose `/time` for irregular X spacing or
`/pressure` for the scatter X dataset. The figure stays above its controls, with shared navigation,
Physical/Stored and scale switches, and the series key on the right. Try wheel
zoom, left-drag pan, right-drag box zoom, and **Zoom reset**; zooming out stops
at the full view and axes do not open menus or move the plot.

Run the CPU regression checks without a graphics adapter:

```sh
cargo test -p h5jive plot_1d_ -- --test-threads=1
python3 conformance/verify.py scientific-plots
```

These check recipes, masks/counts, shared rendering, the figure/control layout,
passive axes, and bounded navigation using in-memory UI contexts.
