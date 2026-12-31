# Figure recipe and windowless plotting contract 1

This self-defined scoped contract covers the versioned `h5jive.figure` DIPL
recipe format, GUI snapshot export, and the explicit windowless `h5jive plot`
command. It is not an external standard and does not claim universal figure
support, vector-native output, or pixel-identical rendering across graphics
backends.

The catalog covers the eight supported stable output identifiers: `scalar_2d`,
`rgb`, `value_comparison`, `profile_1d`, `plot_1d`, `spatial_3d`, `world_map`, and
`globe`. It verifies embedded-schema parsing and validation, full
floating-point round trips, recomputed versus frozen color limit semantics,
CIELAB special-value color validation, portable relative input resolution, GUI
readiness and pending-state explanations, staged no-overwrite publication, and
CLI argument, PUQ timeout, output, and exit-code behavior. The requirements and their named Rust regression tests are recorded in
[requirements.json](requirements.json).

World map and globe recipes produce static figures with the bundled Earth
texture and recorded camera or viewport settings; they do not claim satellite
swath animation, interactive post-render navigation, or external
high-resolution Earth background downloads.

The deterministic catalog checks run only CPU-facing unit tests. Windowless
rendering initializes the same offscreen WGPU path used by the paired GUI
regressions in `crates/h5jive/src/app/figure_consumer.rs` and the GPU-tolerant
`plot_windowless_render_publishes_and_refuses_overwrite` test in
`crates/h5jive/src/app/plot.rs`; that test is excluded from this catalog
because it may report unavailable graphics support on headless machines. To
require the offscreen render to execute, run the Rust suite with
`H5JIVE_REQUIRE_FIGURE_GPU=1` on a machine with a hardware or software adapter.

See the central [methodology reference](../../../docs/src/methodologies.md)
for defaults, scientific methods, settings, and limitations, and
`examples/recipes/` for checked-in examples of every supported plot.

```sh
python3 conformance/verify.py scientific-figure-recipes
```

H5-FIG-008 records comparison admission mode independently of value encoding. New exports write Physical or Index explicitly; old version-1 recipes lacking the mode leaf retain index semantics. Physical replay uses the same strict admission as interactive comparison.
