# Inspector conventions

This group owns dataset inspection views, details, labels, data toolkit logic,
table reads, and pane job workflows. Keep shared mutation admission, loaded-file
slots, settings, and `background_job.rs` at the common app root.

- Call `core`, `rendering`, `platform`, and `h5jive-data` through their narrow
  interfaces; never import HDF5, NetCDF, or ndarray APIs directly.
- Start long-running reads and refinements through `BackgroundJob` or
  `ProgressJob`, preserve pane-local cache identity, and surface failures through
  the shared notice stack.
- Keep GUI-independent calculations in `core` and prepared-data rendering in
  `rendering`. Return explicit actions to the app for shared session mutations.
