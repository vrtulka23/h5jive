# Figure recipe schemas

This directory owns the versioned DIPL schema for `h5jive.figure` recipes. It
is not part of the runtime settings tree: the recipe parser embeds the schema
files and never imports persistent user overrides or machine-local settings
catalogs.

The schema supports three stable output identifiers:

- `scalar_2d` for a 2D numeric slice with a scalar colormap.
- `rgb` for a three-channel `[3, rows, columns]` composite.
- `value_comparison` for a difference or ratio between two same-shaped numeric
  datasets.

All filesystem input paths resolve from the recipe file's directory. Object
paths such as `/observations/swath_2d` remain dataset identifiers and are not
filesystem paths. Every dimensional leaf declares a PUEL unit; source-index
coordinates, sampling counts, fractions, and dataset-defined display limits
remain unitless.

The checked-in examples live under `examples/recipes/`. Validate a recipe with
the same parser used by the application with `h5jive plot`; the schema can also
be inspected by DIPL tooling using `settings/recipes/DIPfile` as a project
skeleton.
