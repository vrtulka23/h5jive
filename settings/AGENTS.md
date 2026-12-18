# Settings conventions

`build/` is evaluated by `crates/h5jive/build.rs`; `runtime/` is loaded by
`app/settings.rs`. Keep each schema, source, and Rust consumer in agreement.

1. `runtime/DIPfile` registers schemas and named sources, includes the viewer,
   dataset formats and sources, and themes. Register new bundled files there;
   do not rely on a file merely existing on disk or apply user overrides here.
2. Define runtime defaults, types, descriptions, and validation in `runtime/schemas/`.
   Use the established `name type = default` syntax for leaf values and add
   `!condition`, `!options`, and `!setup` where they clarify valid choices.
   Keep source values typed as well; an untyped new leaf can fail while DIPL
   loads a named source.
3. Keep the runtime instance hierarchy in `runtime/viewer.dip`. View options
   live in `runtime/schemas/views/` and `runtime/viewers/`. Theme values live
   under `runtime/themes/` and follow `runtime/schemas/appearance.dip`.
4. Put each Plugin Lab plugin's runtime options in `runtime/schemas/plugins/`
   and `runtime/plugins/`. Put its typed `<plugin>_enabled bool` switch in
   `runtime/plugins.dip`, declare it in `runtime/schemas/viewer.dip`, and wire
   the plugin source under `runtime/viewer.dip`. Read new values in
   `crates/h5jive/src/app/settings.rs` and connect the switch to the plugin
   registry.
5. Treat `user/overrides.dip` as the local user override, not a place for project
   defaults. Preserve existing setting names and defaults unless a migration
   is intentional, since users may already have overrides. Legacy overrides
   beside the runtime project are migrated into `user/` at startup.
6. Keep `build/DIPfile` independent of local overrides. Its compiled fields
   are consumed through generated Rust code in `OUT_DIR`. Do not duplicate a
   parameter between build and runtime projects without a documented reason.
7. Validate a change by loading the project without starting the GUI, for
   example `cargo run -p h5jive -- --inspect examples/plugins/path_comparison/plugin_demo_a.hdf5`.
   Run relevant Rust tests; the full suite uses
   `cargo test -p h5jive -- --test-threads=1` because DIPL tests share state.
8. `user/` is the persistent local project. Its `DIPfile` applies
   `overrides.dip` and registers local files under `code[]`; it is composed with
   the runtime project at startup and must not contain application defaults.
   Keep local sources, formats, and caches there, preserve the whole directory
   across startup copies and upgrades, and never register those files in
   `runtime/DIPfile`. Bundled sources and formats stay in `runtime/dataset/`:
   they receive release updates and are the targets of user overrides.
9. Every dimensional setting declares its DIPL/PUEL unit in the schema:
   `s`/`ms` for time, `Hz` for rates, `deg`/`rad` for angles, `m`/`km` for
   distances, `%` for percentages, and the custom `px` unit for logical pixel
   geometry. Register `px` in each bundled `DIPfile` that uses it and include
   compatible units in `!condition` literals. Leave counts, indices such as
   `default_time`, fractions, magnification factors, opacities, and
   dataset-defined color limits unitless. Source values inherit the schema
   units unless they specify a compatible unit explicitly.
10. Do not put units in DIPL parameter names. Use quantity names such as
    `timeout`, `delay`, `fixed_resolution`, or `texture_error` and declare the
    unit on the leaf. When renaming an existing runtime parameter, preserve
    compatibility by migrating the old path in `user/overrides.dip`.
