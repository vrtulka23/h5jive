# Rendering module

`rendering/` converts explicit prepared inputs into pixels, presentation
geometry, texture resources, and encoded figures. It must not import `crate::app`
or `crate::plugins`, read source datasets, schedule jobs, show notices, or use
app settings/palette types. Callers resolve data-semantic colors and tuning
choices before constructing render requests.

Keep GPU creation, registration, and texture lifetime on the graphics thread.
CPU rasterization and figure encoding accept cancellation callbacks and return
data or errors; application adapters own job coordination and user-facing
error presentation. Existing `BackgroundJob` and `ProgressJob` remain the only
worker-polling mechanism.
