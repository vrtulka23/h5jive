# Examples

Examples are grouped by their purpose:

| Directory | Contents |
| --- | --- |
| [`arrays/`](arrays/) | General HDF5 arrays for inspector and visualization demos |
| [`rasters/`](rasters/README.md) | Synthetic ENVI and GeoTIFF rasters with geolocation and fill cells |
| [`scaling/`](scaling/README.md) | CF NetCDF-4 fields for testing linear and logarithmic color scales in every view |
| [`metadata/`](metadata/README.md) | HDF5 and NetCDF-4 fixtures covering ordinary and convention metadata |
| [`satellite/`](satellite/README.md) | GOME-2 NetCDF sample with a [data licence](satellite/LICENSE.md) |
| [`climate/`](climate/README.md) | GridMET two-day temperature extract with [CC0 provenance](climate/LICENSE.md) |
| [`plugins/dipl_data_pattern/`](plugins/dipl_data_pattern/README.md) | A/B HDF5 files for data pattern export, comparison, and matching flags |
| [`plugins/path_comparison/`](plugins/path_comparison/) | A/B structure and metadata comparison demo |
| [`plugins/value_comparison/`](plugins/value_comparison/) | Numeric arrays with known differences and ratios |
| [`plugins/dataset_manipulation/`](plugins/dataset_manipulation/) | Reproducible slices and arithmetic operations |
| [`plugins/spatiotemporal_subset/`](plugins/spatiotemporal_subset/README.md) | Synthetic North Sea swaths and a [real ERA5 sample](plugins/spatiotemporal_subset/era5/LICENSE.md) for NetCDF subsetting |
| [`recipes/`](recipes/README.md) | Versioned DIPL figure recipes for windowless scalar 2D, RGB, value comparison, 1D profile, 3D projection, world map, and globe plots |

Each plugin directory has its own README and generator command.

Installed releases expose a curated subset under **Files → Example files**.
The release archives keep this whole directory beside the executable and
settings tree, so the menu entries can open ordinary filesystem paths without
extracting data embedded in the executable.
