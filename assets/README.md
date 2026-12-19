# Repository assets

## Screenshots

The PNG files in this directory are captured from the running app and used by
the README and website. The repeatable capture catalog lives in
[`settings/scenes/`](../settings/scenes/README.md); run
`./scripts/capture-screenshots.sh` from the repository root to refresh the
scenes recorded there. Screenshot recipes are capture-only DIPL and are not
runtime settings; user overrides belong in `settings/user/overrides.dip`.

## Earth background texture

`h5jive.icns` and `h5jive.ico` are the platform application icons derived from
`website/public/h5jive.png`. They are used by the macOS app bundle, the Windows
executable and installer, and the runtime window icon. Linux release bundles
include `website/public/h5jive.png` for the application-menu desktop entry.

`dipl-cheatsheet.pdf` is the source copy of the DIPL cheatsheet appended to
`settings/settings-report.pdf` by `generate-settings-report.sh`.

`earth_natural_earth_2_relief_water_4096.bmp` is a 4096 × 2048 rendering of
Natural Earth II with shaded relief, water, and drainages, 1:10m raster. Natural
Earth data is free for use in any type of project. The source download is hosted
by Natural Earth/NACIS:

<https://www.naturalearthdata.com/downloads/10m-raster-data/10m-natural-earth-2/>

The cartographic Natural Earth texture is used for the flat map and globe.
It remains the bundled 4096 × 2048 fallback; no high-resolution raster is
bundled with H5Jive. Users can supply a local equirectangular 2:1 image through
`viewer.views.earth_background.path`. The official 1:10m Natural Earth II
raster at the source link above is a 21600 × 10800 TIFF. H5Jive can also
download the official ZIP archive on explicit user request from the default
`viewer.views.earth_background.download_url`, extract the TIFF into the user
cache, and remember its path in `settings/user/overrides.dip`.

`coastline_110m.txt` is a simplified coordinate rendering of Natural Earth's
1:110m coastline vector data, used to draw coastlines in the map and globe.
Natural Earth's [terms of use](https://www.naturalearthdata.com/about/terms-of-use/)
place its raster and vector data in the public domain; attribution is optional.
The source dataset is available from the
[1:110m coastline page](https://www.naturalearthdata.com/downloads/110m-physical-vectors/110m-coastline/).
