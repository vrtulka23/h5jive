# Synthetic raster examples

These small deterministic files exercise H5Jive's standalone ENVI and GeoTIFF
readers, georeferencing, fill handling, and raster views without bundling a
third-party dataset. They are synthetic data dedicated to CC0 1.0; see the
adjacent [data licence](LICENSE.md).

| Example | Format | Shape | Georeference | Features |
| --- | --- | --- | --- | --- |
| `envi_geographic.hdr` + `.bsq` | ENVI BSQ, float32, 3 bands | 3 x 64 x 96 | WGS 84 geographic | Band selection, map/globe views, `data ignore value = -9999` fill cells |
| `geotiff_utm.tif` | GeoTIFF, float32, 1 band | 64 x 80 | WGS 84 / UTM zone 32N, 500 m pixels | Map/globe views, `GdalNodata = -9999` cells, projected-to-geographic coordinates |

The ENVI scene spans 46-56 degrees north and -6-9 degrees east. It stores three
analytic bands (coastal plain, marine gradient, and highland ridge) with an
elliptical missing-data patch.

The GeoTIFF scene covers a 40 km by 32 km area in UTM zone 32N. It stores one
analytic elevation-like field with an elliptical nodata patch.

Open either example through **Files → Example files**, or directly. H5Jive
finds the sibling `.hdr` sidecar automatically when the `.bsq` data file is
opened (selecting the `.hdr` file also works):

```sh
./h5jive.sh -r examples/rasters/envi_geographic.bsq
./h5jive.sh -r examples/rasters/geotiff_utm.tif
```

Regenerate both files with:

```sh
cargo run --locked -p h5jive-data --example generate_raster_examples -- examples/rasters
```
