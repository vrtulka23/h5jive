# Metadata editing fixtures

Generate both files from the repository root:

```sh
cargo run -p h5jive-data --example generate_metadata_demo
```

`hdf5_metadata.hdf5` contains `/measurements/scaled_values`, with one scalar
attribute for every editable HDF5 metadata kind: text, i8, u8, i16, u16, i32,
u32, i64, u64, f32, and f64. It also includes a variable-length ASCII text
attribute and a matching numeric array for every numeric kind. The i32 array
has a 2×3 shape to demonstrate that edits preserve the original dimensions.
Array values use `[value, value, ...]` syntax and must contain the original
number of values. A variable-length text array demonstrates quoted string
syntax such as `["alpha", "beta"]`; a fixed-length string remains read-only.
The dataset has a `_FillValue` of `-9999` and several stored `-9999` cells,
plus a vector `missing_value` of `[-8888, -7777]` with one stored cell for each
marker. Changing either marker attribute updates its metadata and the matching
cells together.

`netcdf4_metadata.nc` contains `/values` with the same ordinary scalar types
and editable numeric arrays, plus the NetCDF conventions used by the editor:

| Attribute | Where to inspect it | Editor behavior |
| --- | --- | --- |
| `_FillValue`, `missing_value` | `/values` | Marker-rewrite editors update stored matching cells |
| `coordinates`, `grid_mapping` | `/values` | Validated references to existing variables |
| `bounds`, `axis` | `/time` | Validated reference and axis code |
| `scale_factor`, `add_offset`, `calendar` | `/values`, `/time` | Read-only until dedicated editors exist |
| `units`, `standard_name` | `/time`, `/lat`, `/lon`, and `/values` | Ordinary nonempty text edits |
| `array_text_value` | `/values` | Quoted text-array edits that preserve shape |
| `DIMENSION_LIST` | `/values` | NetCDF-managed internal HDF5 attribute, read-only |
| `REFERENCE_LIST` | `/time`, `/lat`, and `/lon` when present | NetCDF-managed internal HDF5 attribute, read-only |

The NetCDF file also contains an editable quoted text array, `/time_bnds` for
the `bounds` reference, and a scalar `/crs` variable referenced by
`grid_mapping`. Its `/values` dataset stores `-9999` fill cells and one `-8888`
missing-value cell, so changing either marker demonstrates the
coordinate-preserving rewrite for an actual multidimensional variable.
