# Building a Plugin Lab plugin

These notes apply to new modules in this directory. Read
`docs/src/plugin-lab.md` for the contributor workflow and
`path_comparison.rs` and `value_comparison.rs` for working examples. Keep
each plugin's selection, worker, and preview state independent of inspector
state. Share stateless data and drawing helpers when behavior overlaps.

1. Keep plugin analysis, UI, and state in its own module here. Register the
   plugin in `mod.rs` through `PLUGINS`, with a unique key, title, description,
   enabled setting, icon drawing function, and content drawing function. The
   registry creates its icon tab in the left rail automatically. Add state to
   `PluginLab` only when the plugin needs it. Invalidate cached results when
   files A or B change.
2. Use `PluginContext.files` for the loaded A/B files and their `tree` entries.
   For filesystem paths, draw the shared `file_path_field` control and send its
   browse request through `PluginContext.picker_request`; the app owns the file
   picker window. Keep dataset paths as ordinary text fields.
   Use `PluginContext.selection` when the current core selection matters. Reuse
   `h5jive-data` and `core` APIs for data access and analysis. For expensive
   metadata scans, use `PluginContext.file_paths` to reopen files on a worker
   and cache the result; invalidate it when A or B changes. Return a
   `Selection` from the plugin to open a dataset in the Data inspector, where
   the core visualization views remain available.
   For numeric A/B choices, use `core::numeric_datasets` and
   `core::compatible_datasets`, then `app::dataset_choice_picker`. Filter the
   shared catalog for a plugin's required rank or shape instead of walking
   each file tree and rebuilding a searchable picker. Use the shared
   `app::fit_combo` helper for text dataset or source selectors instead of a
   raw `combo_simple_string`. These helpers fit the popup width to the longest
   item, cap it to the remaining panel width, use the large popup height, and
   keep consistent popup padding. Do not add a plugin-specific scrolling child
   window around a dataset selector.
   Use `app::BackgroundJob` for keyed worker tasks: start them outside the
   frame loop, poll results during frames, and cancel stale previews when
   selection or input changes. Keep write jobs alive until they finish.
   Report start failures, completion messages (use Success), worker disconnects,
   and all other transient operation status through `PluginContext.notices`. Implement
   `active_tasks()` for every long-running plugin job so the global loading
   bubbles include it, and implement `cancel_task()` for cancellable reads.
   Do not add a plugin status/message/error field or
   render loading, progress, or completion text inline; keep only persistent
   form validation and actionable empty/error states in the plugin panel.
   For map or globe previews, use `core::MapViewport`,
   `core::GlobeProjection`, and `core::coverage_cells` for geographic geometry.
   Use `h5jive-data` geolocation discovery and `select_geographic_axes` for
   coordinate matching; do not add another set of latitude/longitude name
   and shape rules in a plugin.
   For file mutations, use `h5jive-data` for write admission, temporary
   outputs, HDF5 object paths, copies, and dataset operations. Prefer the
   path-based `copy_plan`, `copy_missing_objects`, `replace_hdf5_object`, and
   `execute_dataset_operation` APIs; use `WritableFile`, `StagedOutput`,
   `dataset_path_parts`, and `copy_hdf5_object` only for lower-level needs.
   Keep format-specific operations in `h5jive-data`, then call them from a
   plugin worker.
3. Add a central `<plugin>_enabled bool` switch in `settings/runtime/plugins.dip` and
   its declaration in `settings/runtime/schemas/viewer.dip`. Put plugin-specific
   options in `settings/runtime/plugins/<plugin>.dip` with a matching schema under
   `settings/runtime/schemas/plugins/`. Register both files in `settings/runtime/DIPfile`,
   include the plugin settings in `settings/runtime/viewer.dip`, and read them through
   `app/settings.rs`. DIPL source files need explicit types for leaf values.
4. Add a tiny reproducible fixture or generator in `examples/` and document
   how to run it. Test classifications or calculations with a meaningful
   expected result. Run `cargo fmt --all`, `cargo check -p h5jive`, and
   `cargo test -p h5jive -- --test-threads=1`. The serial test run avoids
   shared DIPL and Dear ImGui test state conflicts.
5. Update `plugins/README.md` so the catalog lists the new plugin and its
   switch. Add its help text to the plugin registry so the top Help menu can
   explain the active plugin in a popup. Keep general instructions out of the
   plugin controls and viewer. Use the shared notice stack for transient
   loading, success, warning, and error messages, and keep persistent
   validation and actionable empty/error states in place.
   Give new interactive plugin controls a short Tutorial tip and keep any
   existing normal tooltip visible when Tutorial tips are off. Follow the
   shared `app/tutorial_tips.rs` helpers for tutorial and plain tooltips.
   Keep claims about value comparison or visualization precise.
6. Comparison and operation status colors come from dedicated `Palette`
   status fields. Do not use data special-value colors (`palette.nan`,
   `palette.positive_inf`, `palette.negative_inf`, or `palette.fill`) for
   plugin status, and do not use GUI status colors for dataset value
   semantics. Data-semantic colors come from the active data color profile.

Use the plain ASCII `-` sign in plugin UI labels and buttons. The bundled font
can render the typographic minus `−` as `?`.

Plugins are compiled from source with H5Jive. This directory is not a loader
for untrusted runtime binaries.
