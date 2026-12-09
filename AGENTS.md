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
8. Whenever a new feature is implemented, expose its genuinely useful user
   tuning choices through the runtime DIP settings and schemas. Do not
   hard-code behavior, limits, or presentation choices that users may
   reasonably need to adjust. Keep only internal invariants and deliberate
   compiled safety ceilings out of user settings.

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
