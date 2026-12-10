# Runtime settings

This DIPL project configures the running application. [DIPfile](DIPfile)
registers [schemas](schemas/README.md), named view and plugin sources, dataset
formats, dataset sources, themes, and calibration sites. [viewer.dip](viewer.dip)
assembles the application tree from the named sources. The app loads the
evaluated project in `crates/h5jive/src/app/settings.rs`.

- [View values](viewers/README.md) and [plugin values](plugins/README.md)
  supply defaults used by `viewer.dip`.
- [Dataset metadata](dataset/README.md) connects product recognition to the
  Dataset Browser and geospatial export.
- [GUI themes](themes/README.md), [data colors](data_colors/README.md), and
  [PICS sites](pics/README.md) provide catalogs.

This directory is release-owned. It is replaced on upgrade so bundled defaults,
schemas, dataset formats, and fixes stay current. The app loads the sibling
[`user/`](../user/README.md) project after it; that project contains local
overrides under `overrides.dip`, generated caches, and additional resources
registered under `code[]`. Installers preserve the whole user project.
