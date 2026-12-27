# AVUELO reading and visualization check

Refreshed on 2026-12-27 with the current H5Jive 0.4.0 release build. The local
product was reopened, its projected-coordinate and map-reading regressions
were rerun, and all three screenshots were regenerated through the offscreen
Metal renderer.

Input: `AV320250228t154201_000_L2A_OE_5988d8f5_RFL_ORT_enhanced_v1.nc`,
the AVUELO file identified in the HDF Forum request.

| Verified property | Value |
| --- | --- |
| File size | 1,299,831,251 bytes |
| File SHA-256 | `9c33b2887a3197456ded0fefb12074debcd18a0b93b705651a8f67ddda90dcf4` |
| Reflectance dataset | `/reflectance` |
| Stored type | float32, little endian |
| Shape | 284 × 1,563 × 1,743 |
| Axes | wavelength, northing, easting |
| Chunk shape | 2 × 256 × 256 |
| Compression | deflate, level 4 |
| Projected CRS | WGS 84 / UTM zone 16N, EPSG:32616 |
| RGB selection | `/reflectance/@h5jive/rgb_named/True Color/37/23/14` |

The native HDF5 tools independently confirmed the reflectance type, shape,
chunk shape, and compression. H5Jive's real-file regressions confirmed the
projected CRS, wavelength-axis metadata, and populated map previews/loads
with geographic footprints in the expected area. The fixture existed during
these tests, so their optional-fixture checks actually exercised the product.

```sh
cargo test --locked -p h5jive-data --test geolocation \
  avuelo_mock_product_discovers_projected_utm_geolocation_when_available \
  -- --exact --test-threads=1
cargo test --locked -p h5jive avuelo_ -- --test-threads=1
./benchmarks/setup.sh --screenshots
```

The input location, output files, RGB selection, dimensions, and GUI scale
are recorded in [scenes.dip](scenes.dip). Settings files and pinned indices
use the current array-based scene format. [camera.dip](camera.dip) caps map
auto-fit at 96× and globe auto-fit at 48×, keeping surrounding coastlines and
terrain visible while retaining the AVUELO tile near the center. The captures
use the bundled Earth background. These limits apply to this screenshot
project; normal viewer defaults are documented in the central methodology.

The [2D](avuelo-true-color-2d.png),
[world-map](avuelo-true-color-world-map.png), and
[globe](avuelo-true-color-globe.png) captures are 2,546 × 1,430 pixels and use
adaptive previews. Their badges identify overview/sampled presentation.
Home-directory prefixes are replaced with a neutral placeholder by H5Jive
before paths are rendered into the images.

These are functional reading/rendering checks. They do not measure AVUELO
read latency or compare this product with hdf5-pure or PureHDF. The numerical
comparison uses the separate [generated HDF5 workloads](../io/README.md).
See the [central methodology reference](../../docs/src/methodologies.md)
for coordinate interpretation, sampling, and RGB presentation methods.
