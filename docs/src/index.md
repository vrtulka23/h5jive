# H5Jive Guide

H5Jive is a native desktop application for exploring scientific datasets.
It combines a navigable file tree, dataset details, and linked views for tables,
profiles, 2D slices, 3D projections, and geolocated data.

Use this guide to install and run the application, inspect datasets, configure
the viewer, or work on the Rust codebase. For project overview and current
capabilities, see the [root README](https://github.com/vrtulka23/h5jive#readme).
For generated Rust API documentation, run `cargo doc --workspace --open`.
Sampling, aggregation, interpolation policy, visualization methods, and figure
export are collected in [Methodologies](methodologies.md).
Requirement inventories, implementation links, and executable verification are
collected in [Conformance and scientific assurance](conformance.md).

## At a glance

- Open HDF5, NetCDF-4, and classic NetCDF files.
- Inspect dataset shape, type, statistics, attributes, and coordinate axes.
- Explore numeric arrays as tables, profiles, 2D slices, and 3D voxel previews.
- Map datasets with CF style latitude and longitude coordinates, including
  pixel footprints when bounds are provided or deduced by the format.
- Customize the interface and view defaults through DIPL settings.
- Compare files in Dual or inspect two selections from one file in Mirror.
- Edit attributes in Metadata and stage stored numeric cell edits in the table.
- Use Plugin Lab for path and value comparisons, dataset manipulation,
  spatiotemporal exports, and DIPL data patterns.
