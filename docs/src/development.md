# Architecture

## Workspace

- `crates/data-source` (`h5jive-data`) is the backend boundary and handles file
  access, dataset discovery, attributes, mutations, copies, statistics,
  coordinate discovery, and bounded region reads. It is the only crate that
  may depend on HDF5, NetCDF, or ndarray. Storage backends live under
  `crates/data-source/src/backends/` (HDF5, NetCDF, ENVI, and GeoTIFF);
  product adapters that compose them live under
  `crates/data-source/src/products/` (EnMAP and PRISMA). Shared raster
  georeferencing and virtual coordinate routing live in
  `crates/data-source/src/raster.rs` and
  `crates/data-source/src/raster/catalog.rs`.
- `crates/h5jive/src/core/` contains GUI-independent dataset indexing,
  slice models, value classification, and profile, heatmap, volume, and
  geospatial loading routines. It may use `h5jive-data`, but not the UI or
  plugin layers. Scanners accept cancellation and progress callbacks.
- `crates/h5jive/src/rendering/` owns prepared-data rasterization and picking
  (`volume.rs`), GPU texture registration and lifetime (`textures.rs`), Earth
  background decoding and detail preparation (`earth.rs`), and figure
  composition/encoding (`figure.rs`). It may use `core` and narrow image or GPU
  APIs, but not `app`, settings, jobs, notices, or widgets.
- `crates/h5jive/src/platform/` owns native operations with explicit inputs and
  returned results: console/display and detached terminal-launch integration
  (`launch.rs`), startup dialogs (`dialogs.rs`), OS directory discovery
  (`directories.rs`), process counters (`process.rs`), window capture
  (`capture.rs`), and updater execution (`update.rs`). It must not import
  `app`, `plugins`, `rendering`, or `core`.
- `crates/h5jive/src/app/` contains the native UI, session and pane state,
  settings, notices, and background job coordination. Feature groups keep
  ownership explicit: `app/inspector/` owns views, details, labels, data
  toolkit, table reads, and pane jobs; `app/browser/` owns dataset catalog
  browsing and registration; `app/shell/` owns layout/menus, shared UI,
  notices, file pickers and drops, resource monitoring, tutorial tips, and
  startup reporting. Shared mutation admission, loaded-file slots, settings,
  and `background_job.rs` remain at the common app root. Views call core
  routines to obtain data for display. All long-running work is polled through
  `BackgroundJob` or `ProgressJob`; do not add raw channel polling. The `App`
  shell delegates state to cohesive groups in `app/view_state.rs`: session,
  workspace, dataset inspector, 2D heatmap/slice, profile, volume, and
  geospatial state. Add fields to the owning group rather than to `App`.
  `app/recipe.rs` owns the embedded `h5jive.figure` DIPL schemas, validation,
  GUI recipe snapshots, portable path resolution, and request planning;
  `app/plot.rs` owns the explicit windowless `h5jive plot` CLI mode, argument
  and PUQ timeout parsing, output resolution, no-overwrite policy, and exit
  codes. Both reuse the typed requests and drawing helpers in
  `app/figure_consumer.rs` and the headless WGPU path in `app/offscreen.rs`.
  `main.rs` treats `plot` as an explicit CLI launch mode so it stays attached
  to the terminal or parent console instead of detaching as a GUI launch.
  Keyed job slots execute at most one worker at a time and retain only the
  newest pending request. Rapid input changes coalesce instead of spawning a
  thread per replacement, preventing uncancellable setup work such as opening
  dataset files from accumulating open descriptors. Dropping a slot cancels
  its running work and discards queued requests.
- `crates/h5jive/src/plugins/` contains optional Plugin Lab tools. See
  [Plugin Lab](plugin-lab.md) for the extension contract and demo. Plugins use
  `h5jive-data` for format-specific work and the shared job and notice APIs for
  transient state.

- `settings/build/` contains compiled DIPL constants; `settings/runtime/`
  contains release-owned DIPL defaults, schemas, GUI appearance profiles, and
  data color profiles.
  `settings/user/` is the persistent local project. Its `DIPfile` applies
  `overrides.dip` and registers local sources with `code[]`; it also owns the
  dataset cache. It is composed with the runtime project at startup and must be
  preserved in packaging and upgrade paths. Installed releases use the same
  `settings/runtime/` and `settings/user/` peer layout as the source checkout.
  First-install initialization derives source visibility switches from the
  runtime catalog and writes `enabled = true` entries plus a commented root
  override example. Existing user files stay intact. The release packaging
  smoke launch creates the same starter file; an untouched starter still
  permits migration of a legacy override file.
- `examples/arrays/`, `examples/metadata/`, `examples/scaling/`,
  `examples/rasters/`, `examples/satellite/`, `examples/climate/`, and
  `examples/plugins/` keep the general, metadata-editor, scaling, synthetic
  raster, spaceborne, climate, and Plugin Lab fixtures separate.
  `examples/recipes/` contains the checked-in `h5jive.figure` examples for
  scalar 2D, RGB, Value Comparison, 1D profile, explicit XY plots/histograms,
  3D projection, world map, and
  globe windowless plotting.
  Release packaging copies this directory beside the executable and settings
  tree; **Files → Example files** resolves that copy so installed builds can
  open samples without embedding data in the executable.
- `website/` is the static Astro project page; `docs/` is this mdBook guide.
- `conformance/` owns versioned requirement inventories, links to implementation
  and named regression tests, and a shared evidence verifier. It covers external
  standards and scoped scientific contracts; it does not duplicate backend
  implementation. See [Conformance and scientific assurance](conformance.md)
  before adding or claiming standards support.

General explanations for the active browser, inspector view, or plugin belong
in **Help → Help for current section**, which opens a popup. Keep controls and
viewers focused on the task; show loading, errors, and actionable empty states
where they occur.

`app/shell/ui_style.rs` owns the shared GUI theme and spacing roles, applied once by
the app shell. Reuse its panel, compact-control, dialog, tooltip, and table
spacing instead of repeating numeric insets. The values come from the compiled
DIPL project in `settings/build/gui_spacing.dip`; edit it and rebuild to change
them. `settings/build/schemas/gui_spacing.dip` defines their defaults and bounds.
These roles retain the existing
desktop density: ordinary panels use 8 px padding, compact controls use 6/4 px
item spacing, and dialog content and tooltips use 12/10 px padding. Simple
prompts use the ordinary panel inset; do not add a second nested margin.
View-specific plot geometry and data colors remain with their existing owners.
Use the shared section titles, muted explanations and empty states, and inline
validation/error text. These helpers preserve the font and scope their colors
so neighboring controls keep the global theme. File, Attributes, and Statistics
reuse `begin_property_table`; specialized coordinate and data tables retain
their own layouts. Help popups continue through the `app/shell/ui.rs` help helpers and
`App::draw_help_popup`. Transient status still belongs in the notice stack.

Plot toolbars use `draw_segmented_toggle`/`draw_choice_button` for non-data
controls, with the global button colors, rounding, hover, pressed, and focus
states. `gui_spacing.plot_button_height` gives value, zoom, encoding, and scale
buttons the same compiled height. The Physical/Stored and Linear/Log controls
are two-segment selectors: both options stay visible, the selected segment is
highlighted, and clicking either segment selects it directly; the spectrum
bubble's Pixel/Area, Physical/Stored, and Linear/Log controls use the same
paired-segment pattern. All five figure views share a fixed-width value/control
panel. The spectrum bubble shares `SpectrumCanvas` picking/overlay helpers and
the common figure badge surface across 2D, RGB, World map, and Globe views.
Its badge is an overlay child on the main figure, so nested RGB panels cannot
obscure it; it does not reserve a right-rail slot. New successful read results
mark the stable spectrum plot for one padded axis refit, while ordinary frames
preserve user navigation.
`gui_spacing.plot_value_panel_width`
defaults to 107 px as a floor; the panel grows only to the font-derived minimum
needed for both full labels and the global button padding. The panel never
shrinks with the canvas; undersized views ask for more room. Value filters put
None/All and Zero on the first row, Positive and Negative on the second,
followed by NaN/Fill and +Inf/-Inf. Special-value filters retain their
data-profile colors. Changing encoding still reports `encoding_changed` through
the shared navigation result and invalidates caches.

Profiles omit value filters and use all finite, nonmissing samples in the
selected encoding. `ProfileViewport` owns normalized bounded X/Y navigation;
`ProfileNavigation` owns pointer/box state and the refinement deadline.
`ProfileState` retains an immutable full-domain `Arc<ProfileData>` and one
window cache. A single `ProgressJob` performs the full scan, then debounced
source-window reads; source identity includes version, selection, slice,
encoding, and window bounds. Both active and inactive panes schedule deadline
redraws. Source changes reset navigation and caches; canceling refinement
retains the full scan. See [profile methodology](methodologies.md#data-presentation).

The right value panel uses `control_frame_padding_x/y` for button interiors and
`control_inline_gap` for every horizontal and vertical gap between filter,
navigation, encoding, and scale buttons. **Zoom reset** fills one row; the map
and globe **Center** actions each occupy their own row so both labels fit the
compact panel.
`plot_nav_height` accounts for that optional row. Scientific headings wrap to
the available width; they do not widen the panel. `app/inspector/labels.rs` owns
dataset name/unit text, compact coordinate control labels and their metadata
tooltips, the tree metadata cache, and the shared `HoverValueTooltip` formatter.
It also centralizes `physical_units`, which treats blank and CF unity (`1`)
units as absent so every label, tooltip, colorbar, and comparison path agrees.
Use `HoverValueTooltip`, `DatasetLabelMetadata::hover_value`, or
`App::hover_value_tooltip` for every numeric data-value hover path in inspector
views and built-in plugins instead of composing ad-hoc `Value:` strings. Its
canonical order is optional heading, `Value:`, optional `Unit:`, structured
coordinate/position lines, and path-specific details; special values omit units.
Coordinate composition through the shared cache lives in
`app/inspector/data_toolkit.rs`. Tooltip chrome, padding, and suppression remain
in `app/shell/tutorial_tips.rs`, together with `HoverTooltipState` and
`show_hover_tip` for the `viewer.labels.hover_tooltip_delay` dwell timer.
Figure hover paths reset that state when leaving the figure or changing
selection/view; `App::frame` schedules the pending deadline for active panes,
inactive dual panes, and plugin plots. Metadata, control, and status tooltips
remain narrative and immediate. `DatasetState.coordinate_controls` is loaded from raw axis names
before figure units are appended; pane swaps and selection resets include it.
Control tooltips use cached source metadata and retain the shared Tutorial-tip
behavior. Pane state swaps the selected label metadata with its axis labels;
file writes and replacements invalidate the shared tree metadata cache.

The Metadata inspector validates and applies one typed attribute change at a
time. Scalar values use their ordinary text form. Numeric arrays use
`[value, value, ...]` syntax. Text arrays use JSON-style quoted values such as
`["alpha", "beta"]`; `\\`, `\"`, `\n`, `\r`, `\t`, and `\uXXXX` escapes are
accepted. Existing arrays keep their shape and new attributes can be created as
one-dimensional arrays. Fixed-width HDF5 strings remain read-only because they
are a separate storage type. Its worker reopens the file after writing, then
invalidates dataset and view caches.
Ordinary NetCDF attribute writes use the NetCDF API. Internal HDF5 attributes
that NetCDF hides, including `DIMENSION_LIST`, are shown read-only. Other NetCDF
convention attributes that need dedicated handling also remain read-only.
Deleting an attribute requires a confirmation prompt and a matching value from
the loaded snapshot. Deletion removes only the attribute; it never rewrites
dataset values. HDF5 deletion uses the HDF5 backend, while NetCDF deletion uses
the NetCDF API for both classic and NetCDF-4 files.

`_FillValue` and `missing_value` use a dedicated editing convention. The
replacement must keep the dataset's numeric type. Applying the edit updates the
marker and rewrites every stored cell equal to the previous marker, in bounded
chunks, so the dataset and attribute remain consistent. `_FillValue` is scalar.
`missing_value` may be scalar or a numeric vector; vector replacements map
positionally and must have the same number of markers as the previous value.
HDF5 marker rewrites and NetCDF-4 marker value rewrites use the HDF5 backend;
classic NetCDF uses the NetCDF API. NetCDF-4 `_FillValue` attribute updates also
use HDF5 because NetCDF rejects changing it after data exists, while NetCDF-4
`missing_value` attribute updates use the NetCDF API before the value rewrite.
The HDF5 dataset creation fill property still governs future unallocated
storage and is not changed by this operation.

NetCDF convention metadata is edited only when its meaning can be validated
without rewriting data. `coordinates` must name existing, compatible latitude
and longitude variables. `bounds` must reference an existing numeric variable
with the coordinate's actual dimension identities plus a trailing vertex
dimension: size two for 1D coordinates and at least three for multidimensional
coordinates. `grid_mapping` must
reference one existing scalar variable, and `axis` must be `X`, `Y`, `Z`, or
`T`. `units` and `standard_name` are ordinary nonempty text edits.
`scale_factor`, `add_offset`, and `calendar` remain read-only until dedicated
editors exist because changing them changes how stored values are interpreted.

## Build and API reference

The SNT3 runtime and build helper are pinned together at 0.12.1. DIPL data
patterns use exact array extents with `= none` when payloads are omitted.
Windows builds source `scripts/stage-snt3-sdk.sh` before Cargo. It verifies the
matching release SDK, rebuilds only the SNT3 HDF5 adapter from the crate's
source against UCRT64's shared HDF5, and stages it with the SDK archives. This
avoids the sys crate recording MinGW's `libhdf5.dll.a` import library as a
static archive, which otherwise loads a second HDF5 runtime.

The workspace uses the Dear ImGui 0.23 release train. ImPlot entry points take
`PlotUi`; axis configuration runs in the `with_plot_setup` setup closure, and
plot items and coordinate queries take the drawing closure's `PlotScope`.
Colormaps use `with_colormap` so their scope closes with the drawing callback.

`dear-app` and `dear-implot` temporarily use upstream Git `main`, with the
selected commit recorded in `Cargo.lock`. The upstream display-handle fix
merged as `3d926e83e33fdc7e4f5c867d1a3d7646f440c28b` passes the native display
connection to WGPU so Mesa can present to X11 windows. Both crates must use
the same Git source to keep their shared Dear ImGui types and native bindings
aligned. Normal builds retain the locked commit; an explicit dependency
update can advance it. Switch both dependencies back to crates.io as soon
as a published release includes this fix. Linux CI runs `graphics_smoke`
under Xvfb with Mesa software rendering to exercise native surface creation
and frame rendering, which headless data tests do not cover.

Windows CI enables Git long-path support and sets `CARGO_HOME=D:/c` after
installing the Rust toolchain, before any Cargo dependency resolution. The
upstream Git dependency recursively includes native submodules whose paths
exceed Windows' default path limit under the runner's usual Cargo cache.
Keep the short cache setup in both build/test and native-release workflows.

```sh
./scripts/check-layering.sh
cargo check --workspace
cargo doc --workspace --no-deps
./h5jive.sh --build
```

`check-layering.sh` verifies crate dependency directions, rendering and platform
boundaries, backend-import confinement, and rejection of raw channel polling
outside the shared job layer.

Production H5Jive-owned temporary directories use
`h5jive_data::TempWorkspace` rather than calling `std::env::temp_dir()`
directly. Workspaces live under the OS temporary directory in
`h5jive-tmp/<purpose>-<pid>-<id>`, are removed on drop, and are swept at
application startup when their owning process has exited. When a detached
child process continues using a workspace, the parent records the child's PID
with `TempWorkspace::keep_for_process`; stale cleanup keeps that workspace
while the child runs and removes it afterward. The same sweep also reclaims
legacy top-level `h5jive-<purpose>-<pid>-<id>` directories from older
releases, including EnMAP extraction caches.

`h5jive-data` shares prepared immutable read backends process-wide. EnMAP
archives, PRISMA ZIP extractions, ENVI rasters, and GeoTIFF rasters are prepared once and reused by
background workers while at least one live `File` owns them. Cache keys
combine the backend type, canonical source paths, and file metadata (size,
modification and creation times, plus Unix device/inode), so a changed source
is prepared again instead of reusing stale state. Entries are weak references:
dropping the last `File` releases the prepared backend and any `TempWorkspace`
it owns. HDF5 and NetCDF files are not shared because they keep mutable
per-file handles and metadata state. PRISMA shares only the immutable extracted
source and retains a separate native HDF5 handle for each reader. Product
browser choices travel through `OpenOptions.products`; product parsing stays
in the data-source adapters and viewer behavior stays in shared runtime settings.

Numeric cache keys include `DatasetVersion` (the file slot's revision and
Stored/Physical encoding). File opens and completed mutations advance the
revision, including writes that report a partial failure. Encoding changes
use the same view-cache invalidation path as selection changes, cancelling
native tile jobs as well as overviews and refinements.

`app/inspector/table_reads.rs` owns pane-local background reads for visible numeric
regions, numeric and textual scalars, text tables, coordinate values, and
native voxel hover values. Each pane admits one read per category at a time;
frames request missing keys and poll results without reading dataset values.
Table region keys cover aligned 128-row blocks instead of exact visible ranges;
recently used entries are touched as LRU, visible blocks are protected from
eviction, and one adjacent block in the scroll direction is prefetched.
The jobs participate in shared loading notices, cancellation, redraw scheduling,
and mutation invalidation, including the inactive pane. Cancellation retains
completed caches and suppresses retries for the cancelled requests until an
explicit table Update, page change, or source reset. Text limits and coordinate
cache budgets are runtime DIP settings.

Writable HDF5 opens retain backend file locking. Lock conflicts produce an
actionable error; the application never retries a write with locking disabled.
File identity checks include hard links on Unix and Windows. Copy preflight
and attribute restoration walk group graphs iteratively, visiting each object
identity once so cyclic and shared hard links do not cause recursion overflow.

`app/mutations.rs` owns shared write admission, reader suspension, reopening,
and completion. Cell, bulk, and metadata jobs reuse `FileMutation`; Plugin Lab
submits `PluginMutationRequest` values to the app-owned write job. Plugins
never release loaded file handles themselves. Writes remain active across
plugin invalidation and cannot be cancelled by navigation. The inspector is
suspended while a loaded file is being written. Completion refreshes only the
affected slot and its dependent panes, preserves valid selections, and reports
reopen errors independently of operation errors. A failed operation still
reopens and invalidates the destination because it may have partially changed.

The H5Jive build script uses `scinumtools3::format_dip_file` to check and,
when needed, format the build and runtime settings before generating compiled
settings. Formatting uses the nearest DIPfile's style options and requires no
installed `snt` CLI. All files are formatted successfully before any changes
are written. User overrides and resources are never formatted by the build.

Dataset source `path_fields` selects the optional date, time, orbit, and numeric
index metadata in the Browser. Core resolves `auto` from regex captures and
validates explicit selections. UI filters and columns share that resolved
model; sorting uses semantic columns rather than positions in a variable table.
Core compiles metadata search expressions once per filter rebuild, using the
same parser for inline UI validation. Date/time masks use fixed-width digits
with `*` wildcards; inclusive ranges ignore positions wildcarded at both ends
so recurring month/minute ranges work independently of year/hour. Numeric
filters retain prefix matching and add inclusive ranges. Filtering uses the
cached metadata without opening product files; partial metadata matches when
its known components permit a match. Search syntax and examples live in the
current-section Help popup and tooltips.
Index cache version 3 adds time and index values. Version 2 remains readable
for unchanged date/orbit-only sources; other sources require an explicit
refresh. Source regexes use parenthesized string concatenation, split at logical
path boundaries. DIPL joins the fragments without extra whitespace; no regex
extended-mode flag is needed. Dataset-format/geolocation definitions are independent.

macOS CI and release builds source `.github/scripts/build-hdf5-macos.sh`.
It builds checksum-verified HDF5 2.2.0 with the small
`hdf5-btree-modify.patch`: `H5B2_modify` must initialize the internal-node
callback's `changed` flag, just as it does for leaf nodes. Dense attribute
writes can leave that flag untouched; reading its uninitialized value causes
metadata-cache flush failures and a subsequent NetCDF close crash.
The script redirects a local copy of Homebrew NetCDF to the patched HDF5 so
Cargo, SNT3, and packaged releases use the same library. A native smoke check
updates a fresh copy of the metadata example ten times before Rust compilation.
Keep this check when moving to a future HDF5 release without the patch.

macOS release packaging removes duplicate `LC_RPATH` entries after
`dylibbundler` and before signing. The bundler can rewrite multiple original
search paths to the same bundle path, which dyld rejects. The Windows installer
smoke check launches from outside the source checkout so its runtime settings
and user-project initialization are checked in the installed directory.

Native release builds compile the source selected by the release tag. The
manual workflow's "Use workflow from" selector chooses the workflow definition
only. Release preparation rejects source with SNT3 sys older than 0.12.1,
which lacks the SDK staging path and its MinGW fixes, and records the tagged
commit. All platform jobs check out that exact commit so a later tag change
cannot make them build different sources.

Run the reproducible demo generator with:

```sh
cargo run -p h5jive --example generate_demo -- examples/arrays/space_demo.hdf5
```

Regenerate the metadata-editing fixtures, including the full set of ordinary
scalar kinds and protected NetCDF conventions, with:

```sh
cargo run -p h5jive-data --example generate_metadata_demo
```

Regenerate the synthetic ENVI and GeoTIFF examples with:

```sh
cargo run --locked -p h5jive-data --example generate_raster_examples -- examples/rasters
```

The Band 3 sample is regenerated from a local Level 1B product with:

```sh
cargo run -p h5jive --example generate_gome2_band3 -- \
  ../mock_datasets/GOME2/01/06/20130106101404Z_32260_gome.nc \
  examples/satellite/gome2_band3_20130106_gome.nc
```

The two-day GridMET sample is regenerated from an annual product with:

```sh
cargo run -p h5jive-data --example generate_gridmet_example -- \
  ../mock_datasets/issue6_scale_offset/tmmn_2025.nc \
  examples/climate/tmmn_2025.nc
```

The linear/logarithmic scaling fixture is regenerated with:

```sh
cargo run -p h5jive-data --example generate_lin_log_example -- \
  examples/scaling/lin_log_scaling.nc
```

The fixture includes `constant_2d` (every cell equals `1.0`) so the constant-data
colorbar behavior can be inspected directly in the 2D slice, flat map, and globe
views.

## Performance checks

The reproducible backend comparison and AVUELO captures share the
[`benchmarks/setup.sh`](../../benchmarks/setup.sh) launcher:

```sh
./benchmarks/setup.sh --install --run all
./benchmarks/setup.sh --list
./benchmarks/setup.sh --run chunked_btree1_no_filter_2d_slice
./benchmarks/setup.sh --screenshots --scene avuelo-true-color-globe
./benchmarks/setup.sh --test
```

See the [benchmark measurement contract](../../benchmarks/io/README.md) for
the 12 reference workloads, backend selection, timing phases, cache limits,
and interpretation of generated CSV/PNG/SVG results. These comparisons return
`f64` through all three stacks and are separate from GUI rendering timings.
Plots follow the [performance comparison methodology](methodologies.md#performance-comparison-plots).

The ignored release-mode tests measure product filtering with 70,000 rows and
world-map loading from local GOME-2 and S5P products:

```sh
cargo test -p h5jive --release benchmark_ -- --ignored --nocapture --test-threads=1
```

The map benchmarks skip themselves when their files in `../mock_datasets/`
are unavailable. The S5P preview benchmark compares the sampled first view,
radiance-plane decoding, and map rebuilding from a decoded plane. Timings
depend on the filesystem cache and storage device.

### Shared explicit plots

`app/startup.rs` parses session-only view and mapping launch choices. Both the
executable and `h5jive.sh` expose the current Table/Metadata, Plot, Plane/Map,
Space/Globe names, plot shortcuts, and `--mapping` for plot, scalar, RGB, or
enabled named RGB presets. Explicit mappings override shortcut mappings and
runtime defaults independently of argument order. Startup applies them after
source discovery using the same plot and color selection methods as the UI;
it never writes them to user overrides. Only current view names are accepted.

`h5jive-data::prepare_plot` owns masked, bounded X/Y selection and exact
histogram binning. `app/inspector/views/plots.rs` coordinates pane-local
`BackgroundJob` state and controls. `rendering/plots.rs` consumes prepared data
and explicit style inputs for geometry, drawing and picking, with no app
settings dependency. `plot_1d` recipe replay calls those same preparation and
rendering paths. The original `profile_1d` comparison/envelope path remains
available. See [Plot methodologies](methodologies.md#plot-mappings) and the
[scoped plot contract](../../conformance/scientific/plots/README.md).

All graphical views and mappings follow the shared figure contract in root
`AGENTS.md`: figure at top left, source/mapping controls below, shared value,
scale/navigation and legend/colorbar panel on the right, passive axes, and
canvas navigation bounded by the initial domain. Explicit XY mappings reuse
`ProfileViewport` and `profiles::navigate_profile_viewport` with dimension
profiles, and `ImageFigureLayout`, `plot_value_panel_width`, navigation and
segmented switches with existing views. `dear-implot-sys` uses the same pinned
Git source as `dear-implot` only to set passive native plot flags, which the
current safe wrapper does not expose. That adapter explicitly binds and
restores the owning ImPlot context. Keep it with the other graphics crates
when returning to a published release. The gallery runner is
`examples/plots/render-gallery.sh`; its generated outputs are ignored by Git.
