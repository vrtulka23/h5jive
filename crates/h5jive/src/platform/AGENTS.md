# Platform module

`platform/` performs native OS operations with explicit inputs and returned
results. It covers console and display-environment integration, native startup
dialogs, OS directory discovery, process counters, window capture, and updater
execution.

Keep application state, settings, job scheduling, notices, scientific
interpretation, and rendering policy out of this module. Long-running work is
wrapped by app or plugin `BackgroundJob`/`ProgressJob`; platform code must not
start another job framework. Keep GUI and window-handle work on the thread the
native API requires, and return errors to the caller for presentation.

`platform` must not import `crate::app`, `crate::plugins`, `crate::rendering`,
or `crate::core`, and must not access HDF5, NetCDF, or ndarray APIs. Paths
returned to the UI use the shared `h5jive-data` canonical/display helpers.
