# Repository conventions

H5Jive is a two-crate workspace with deliberately narrow dependency
directions. Preserve them when adding code.

1. `crates/data-source` (`h5jive-data`) is the only crate allowed to depend on
   HDF5, NetCDF, or ndarray backends directly. It owns file opening, dataset
   discovery, reads, mutations, copies, statistics, and export. Format-specific
   logic belongs here; expose path-based, format-neutral operations to callers.
2. `crates/h5jive/src/core/` is GUI-independent analysis and indexing logic.
   It may use `h5jive-data`; it must not depend on `app`, `plugins`, or UI
   libraries. Scanning and loading routines accept cancellation and progress
   callbacks instead of exposing channels.
3. `crates/h5jive/src/app/` owns the UI, view state, settings, and job polling.
   `crates/h5jive/src/plugins/` owns Plugin Lab tools. Neither may import
   HDF5, NetCDF, or ndarray APIs in production code. Tests may use the
   `hdf5-metno` dev-dependency for fixtures and verification.
4. Long-running app and plugin work uses `BackgroundJob` or `ProgressJob` from
   `app/background_job.rs`. Do not add direct `mpsc` receivers, `try_recv`
   loops, or ad-hoc worker polling outside that module. Surface every job
   failure through the shared notice stack. Core code should accept callbacks
   so plugins can wrap it in the same job types.
5. Transient status uses `NoticeCenter`/`App::show_notice` and the top-center
   bubble stack. Follow `crates/h5jive/src/app/AGENTS.md` and
   `crates/h5jive/src/plugins/AGENTS.md` for notice semantics. Help popups use
   the help-popup creation contract and shared heading, explanatory text, and
   framed code-example hierarchy defined in `crates/h5jive/src/app/AGENTS.md`.
   All buttons, including modal popup and dialog buttons, use the shared global
   button theme. Do not add popup-specific button color overrides or reintroduce
   accent-orange dialog buttons; use `draw_dialog_button` for sized dialog
   actions.
6. Run `./scripts/check-layering.sh` after structural changes. The full
   validation sequence is `cargo fmt --all`, `cargo check --workspace
   --all-targets`, `cargo test -p h5jive-data -- --test-threads=1`, and
   `cargo test -p h5jive -- --test-threads=1`.
7. All user-visible filesystem paths must be canonicalized. Use
   `h5jive_data::canonical_path` when resolving or storing paths and
   `h5jive_data::display_path` for path text in labels, tooltips, notices,
   errors, exports, and picker summaries. Do not render user-supplied or
   constructed filesystem paths with `Path::display()` directly. Dataset
   object paths such as `/observations/swath_2d` are not filesystem paths and
   remain unchanged. Keep path formatting platform-native: preserve Windows
   drive and UNC syntax and separators, and use `dunce` through these helpers
   so verbatim `\\?\` prefixes never reach the UI. All file pickers must
   default to the user's home directory when the current path is empty,
   relative, invalid, or the filesystem root; never default to the process
   working directory or the system root.
8. Never commit user-specific or sensitive information. This includes
   usernames, account names, home-directory paths, personal directory
   layouts, hostnames, credentials, tokens, and machine-specific identifiers.
   Documentation, fixtures, examples, screenshots, and generated assets must
   use neutral or repository-relative paths. Screenshot generation must
   replace detected home-directory prefixes with a neutral placeholder before
   writing or committing outputs.
9. Whenever a new feature is implemented, expose its genuinely useful user
   tuning choices through the runtime DIP settings and schemas. Do not
   hard-code behavior, limits, or presentation choices that users may
   reasonably need to adjust. Keep only internal invariants and deliberate
   compiled safety ceilings out of user settings.
10. Data colors are a separate appearance category from GUI colors. GUI
   appearance profiles own interface chrome and non-data status colors. Data
   color profiles own every data-semantic color: continuous colormaps,
   colorbars, heatmap/volume/geospatial data rendering, data-value table and
   statistics tinting, and the NaN, positive-infinity, negative-infinity, and
   fill colors used by data views and their visibility controls. Do not use
   GUI palette colors for data semantics, and do not use data special colors
   for chrome or plugin status. Add dedicated `Palette` fields for non-data
   statuses. Special-value colors must be validated in CIELAB space against
   the sampled active colormap and against each other before a data color
   profile is accepted.
11. H5Jive must launch as a normal desktop executable. Double-clicking the
    binary and using Start-menu or desktop shortcuts must open the GUI with no
    attached or visible terminal, and the app must keep running after the
    launching terminal closes. Attach to a parent console only for explicit
    CLI modes (`update`, `--version`/`-v`, `--help`/`-h`, `--settings-help`,
    `--inspect`); never make a GUI launch depend on, block on, or stay attached
    to a terminal. This launch behavior is a product requirement and takes
    precedence over convenience in CLI output or diagnostics.
12. In DIP schemas, `!options` already rejects values outside its list. Do not
    duplicate enum membership with an `!condition` made only of `==`
    comparisons against the same options. Reserve `!condition` for ranges,
    cross-field invariants, and other constraints that `!options` cannot
    express.
13. User-visible scientific and presentation methods are collected in
    `docs/src/methodologies.md`. Any change to coordinate or footprint
    handling, sampling, aggregation, interpolation (or its deliberate absence),
    map/globe/3D previews, color mapping, or figure export must update that
    page in the same change. Record the actual default, selectable
    alternatives, relevant DIP settings, effect on derived statistics,
    limitations, and main implementation location. Do not leave methodology
    only in plugin-specific documentation or help text; link those pages to
    the central reference. If a method is not implemented, state that
    explicitly instead of implying that it exists.
14. All relevant code changes must comply with the applicable pinned standard
    versions and scientific requirements registered in `conformance/registry.json`.
    Read the affected catalogs, their pinned sources, and their implementation
    and test links before changing covered behavior. Update requirement
    traceability and add or update meaningful named regression tests in the same
    change; update `docs/src/methodologies.md` when scientific methods change.
    Run `python3 -m unittest discover -s conformance/tests -v` and the affected
    `python3 conformance/verify.py <catalog-id>` checks. Preserve all implemented
    guarantees. Incomplete coverage must remain explicitly INCOMPLETE; passing
    existing tests does not establish full standards compliance. Do not weaken
    requirements, delete evidence, change pinned versions, or add applicability
    exemptions merely to make a change pass. Standards upgrades require an
    explicit versioned catalog update and reviewed evidence. Use
    `--check-implemented` only for regression checking of a catalog already
    documented as incomplete, never as proof of full compliance.
    CF coverage is scoped to scientific workflows H5Jive actually provides;
    do not add unrelated workflows merely to implement the entire CF standard.
    Keep supported, partially supported, and unsupported behavior explicit in
    `conformance/standards/cf-1.13/README.md`. Before adding a workflow, extend
    its applicable requirements and tests. Do not equate opening a file with
    interpreting all its CF constructs or certifying that the file conforms.
15. Every DIPL setting with a physical or spatial dimension must declare an
    explicit DIPL/PUEL unit in its schema declaration. Use `s` or `ms` for
    time, `Hz` for rates, `deg` or `rad` for angles, `m` or `km` for
    distances, `%` for percentages, and the project custom unit `px` for
    logical pixel geometry. Register custom units in each `DIPfile` that uses
    them and give matching units to numeric literals in `!condition`
    comparisons. Keep counts, indices, fractions, magnification factors,
    opacities, and dataset-defined numeric color limits unitless.
16. Do not encode units in DIPL parameter names. Prefer unitless quantity
    names such as `timeout`, `delay`, `fixed_resolution`, `box_zoom_min`, or
    `texture_error`, and declare the unit on the DIPL leaf instead of adding
    suffixes such as `_ms`, `_secs`, `_px`, `_pixels`, `_hz`, `_percent`,
    `_km`, `_m`, `_deg`, or `_rad`. Keep existing user overrides working when
    such a name changes.
17. Production temporary directories and extraction caches must use
    `h5jive_data::TempWorkspace` instead of calling `std::env::temp_dir()` or
    creating ad-hoc temporary directory schemes. Workspaces use the
    `h5jive-tmp/<purpose>-<pid>-<id>` layout, are removed on drop, and are
    swept for dead owner processes at startup and when new workspaces are
    created. When handing a workspace to a detached child process, retain it
    with `TempWorkspace::keep_for_process(child.id())` so the child PID is
    recorded and cleanup does not remove an active workspace. Any legacy
    top-level H5Jive temporary path must keep the
    `h5jive-<purpose>-<pid>-<id>` tail so the same sweep can reclaim it.

18. All new graphical views and figure mappings must follow the shared figure
    layout and interaction contract used across existing views and mappings.
    Place the figure at the top left, dataset/axis and
    mapping controls below it, and shared value/encoding switches, zoom
    controls, scale switches, and the applicable colorbar or series legend in
    a consistent right-hand panel. Group bottom controls into compact responsive
    columns by data/selection, mapping, and appearance, following the 2D/3D
    controls; size the footer to its content and reserve scrolling for narrow
    panes or expanded options. Mapping toolbar buttons use icons with name
    tooltips. Axes are labels and ticks, not clickable controls: disable native
    axis menus, highlights, dragging, and alternative plot context menus.
    Navigate through the plot canvas and shared zoom controls; clamp pan and
    zoom to the full initial domain, so zooming out never exposes an unbounded
    empty view and Zoom reset restores that domain. Reuse shared layout,
    navigation, styling, and control helpers rather than creating a separate
    interaction scheme for each mapping. Keep controls out of figure exports,
    retain scientific labels and applicable legends/colorbars, and preserve
    equivalent GUI and DIPL recipe rendering. This is the default contract for
    future mappings unless the user explicitly requests a different behavior.

Windows/MSYS2 builds have several recurring traps:

- The Windows GNU jobs use MSYS2 UCRT64 packages whose dependencies can change
  independently of `Cargo.lock`. After a package update, read past the first
  linker error and check both the imported libraries and HDF5 runtime behavior.
  HDF5 2.x uses transitive zlib-ng, SZ, and AEC dependencies; when a sys crate
  links only `-lhdf5`, pass the required static archives explicitly with
  `RUSTFLAGS` and `-C link-arg=-l:lib*.a`.
- Keep Windows builds on `--target-dir target/${matrix.target}` without
  `--target`. Cargo omits host `RUSTFLAGS` from build-script links when
  `--target` is set, which can reintroduce missing native symbols.
- Follow HDF5 API contracts strictly rather than relying on older libraries'
  leniency. Call `H5Dvlen_reclaim` only for variable-length datatypes or
  variable-length strings; fixed-size attributes need no reclamation. Create
  legacy object references from an object location such as a group, not from a
  file identifier.
- HDF5 2.3 requires `hdf5-metno` 0.15.4 or newer and `hdf5-metno-sys` 0.12.8
  or newer. Its legacy `ObjectReference1` creation path is unreliable; use
  `ObjectReference2` for new references when the bindings expose it. Copy
  variable-length ASCII and Unicode attributes through the typed
  `VarLenAscii`/`VarLenUnicode` readers and writers instead of manual
  `H5Aread` plus `H5Dvlen_reclaim`; the latter can fail during reclamation even
  after a successful write.
- Diagnose Windows failures with `gh run view <run-id> --log-failed`. Fix the
  underlying portability issue; do not silently skip the test or disable the
  platform job merely because the failure is Windows-specific.

`dear-app` and `dear-implot` temporarily use upstream Git `main` for the WGPU
native-display-handle fix. Keep both on the same Git source and preserve the
commit in `Cargo.lock`; CI builds use `--locked`. As soon as a published release
includes the fix, switch both dependencies back to crates.io in the same change,
update the lockfile and documentation, and verify Linux software-OpenGL window
rendering with the `graphics_smoke` example under Xvfb. Do not retain the Git
dependency after adopting the fixed published release.

Read `docs/src/development.md` before changing a cross-cutting flow. Deferred
until a concrete need appears: extracting `h5jive-core`, a separate config
crate, merging core into `h5jive-data`, and per-plugin crates.
