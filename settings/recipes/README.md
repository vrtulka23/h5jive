# Figure recipe schemas

This directory owns the versioned DIPL schema for `h5jive.figure` recipes. It
is not part of the runtime settings tree: the recipe parser embeds the schema
files and never imports persistent user overrides or machine-local settings
catalogs.

The schema supports seven stable output identifiers:

- `scalar_2d` for a 2D numeric slice with a scalar colormap.
- `rgb` for a three-channel `[3, rows, columns]` composite.
- `value_comparison` for a difference or ratio between two same-shaped numeric
  datasets.
- `profile_1d` for one or more 1D profile lines from a numeric dataset,
  including a single line when `y_axis = -1`.
- `spatial_3d` for a scalar volume projection with axis selection, crop,
  hidden-dimension pin, camera orientation, opacity, and color scale.
- `world_map` for a static flat geographic map with time/pin selection,
  resolution and pixel style, scan filter, opacity, PICS and grid overlays,
  auto-fit or manual center and zoom, color range, and visibility.
- `globe` for a static rotatable-globe camera view with the same common map
  options and automatic or manual yaw, pitch, and zoom.

All filesystem input paths resolve from the recipe file's directory. Object
paths such as `/observations/swath_2d` remain dataset identifiers and are not
filesystem paths. Every dimensional leaf declares a PUEL unit; source-index
coordinates, sampling counts, fractions, and dataset-defined display limits
remain unitless.

Angle leaves (`center_longitude`, `center_latitude`, `yaw`, `pitch`) use
`deg`; percentage leaves (`fixed_resolution`) use `%`. Map and globe recipes
render with the bundled Earth texture and are static figures without
interactive navigation, satellite animation, or external Earth background
downloads.

The checked-in examples live under `examples/recipes/`. Validate a recipe with
the same parser used by the application with `h5jive plot`; the schema can also
be inspected by DIPL tooling using `settings/recipes/DIPfile` as a project
skeleton.
