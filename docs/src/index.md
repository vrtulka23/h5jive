# H5Jive Guide

H5Jive is a native desktop application for exploring HDF5, NetCDF, ENVI, and
GeoTIFF data.
This guide is organized around the task you want to complete: install or update
the app, find products in a data repository, inspect values, visualize arrays,
export results, or configure the viewer.

## Choose a task

| I want to... | Start here |
| --- | --- |
| Install, update, or launch H5Jive | [Getting started](getting-started.md) |
| Find products in local repositories | [Find data in the browser](dataset-browser.md) |
| Inspect a dataset, table, statistics, or metadata | [Explore a dataset](exploring-data.md) |
| Plot a profile, slice, 3D volume, map, or globe | [Views and figures](views.md) |
| Compare files, create datasets, or export subsets | [Plugin Lab](plugin-lab.md) |
| Change themes, labels, shortcuts, or view defaults | [Settings reference](settings-and-formats.md) |
| Diagnose a startup, graphics, or build problem | [Troubleshooting](troubleshooting.md) |

## Reference and project

- [Methodologies](methodologies.md) explains numeric interpretation, coordinates,
  sampling, aggregation, interpolation policy, color mapping, and figure export.
- [Conformance and scientific assurance](conformance.md) links versioned
  requirements, implementation evidence, and named regression tests.
- [Architecture and development](development.md) describes the Rust workspace,
  build checks, and internal module boundaries.
- The [root README](https://github.com/vrtulka23/h5jive#readme) gives the project
  overview, release download links, and source build commands.

Generated Rust API documentation is available with `cargo doc --workspace --open`.
