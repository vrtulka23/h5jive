# Browser conventions

This group owns the dataset catalog browser and source registration UI. Keep it
distinct from the shell's filesystem picker.

- Use `core` catalog indexing, filtering, and query APIs; do not add format
  detection or direct HDF5, NetCDF, or ndarray access here.
- Run scans and registration work through `BackgroundJob` or `ProgressJob`, and
  report failures through the shared notice stack.
- Keep browser state and actions explicit rather than growing `App` with
  browser-specific fields.
