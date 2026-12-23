# User settings and DIPL resources

This directory contains all preserved user-owned H5Jive state. H5Jive creates
the directory, `DIPfile`, and `overrides.dip` on first launch, then composes the
user project with the bundled runtime project.

On a fresh install, `overrides.dip` includes an `enabled = true` switch for
every bundled dataset source. Change a source's switch to `false` to hide it.
The file also includes a commented example for changing a source's root path.
Existing override files and edited switches are preserved across upgrades.

- `overrides.dip` changes values in the bundled runtime defaults, such as
  dataset roots, source visibility, appearance choices, and file shortcuts.
  Unit-suffixed runtime parameter names from older versions are migrated to
  the current unitless names automatically when the file is loaded.
  Legacy double-quoted CSV source tags and scan-direction lists are also
  migrated to typed arrays (or `none` for unused scan-code lists). New local
  source and format files registered under `code[]` must use arrays directly.
  The Appearance menu updates `viewer.appearance.profile` and
  `viewer.data_colors.profile` here automatically. GUI colors and data colors
  are independent selections. The high-resolution Earth background download
  action also saves `viewer.views.earth_background.path` here, and the
  Appearance toggle saves `viewer.views.earth_background.enabled`.
- `DIPfile` applies that override file and registers additional local DIPL
  resources under `code[]`.
- `themes/` contains optional local GUI appearance profiles registered from
  `DIPfile`.
- `data_colors/` contains optional local data color profiles registered from
  `DIPfile`.
- `.cache/` contains generated Dataset Browser indexes, map-plane caches, and
  downloaded high-resolution Earth backgrounds under
  `.cache/earth_background/`.
- `.cache/recent_files.json` contains the automatically maintained recent-file
  list used by **Files → Recent files**. It is application state, not a DIPL
  setting.
- `dataset/sources/` contains new `dataset_sources[...]` entries.
- `dataset/formats/` contains new `dataset_formats[...]` entries.

Bundled dataset sources and formats stay in `settings/runtime/dataset/`. They
are maintained defaults that receive fixes in new releases, and existing
`overrides.dip` entries refer to them. Do not copy bundled definitions here:
installers preserve this directory, so local copies do not follow future
bundled updates.

To point a bundled source at a local dataset directory, change that source in
`overrides.dip` rather than copying its definition here. Installers preserve
this directory as a whole, so the overridden path remains unchanged while the
bundled format keeps receiving updates. Use `code[]` only when adding a new
source or format that does not exist in the runtime project.

## `DIPfile` examples

The minimum `DIPfile` applies the local override file:

```dipl
overrides[]
  file = "overrides.dip"
```

To load local formats and sources, register each file explicitly. Copy this
version after creating the referenced files:

```dipl
overrides[]
  file = "overrides.dip"

code[]
  file = "dataset/formats/my_format.dip"

code[]
  file = "dataset/sources/my_source.dip"
```

Paths in `code[]` resolve relative to `DIPfile`. Only files listed there are
loaded; an unregistered file in this directory is ignored. Missing registered
files are an error. See [local formats](dataset/formats/README.md) and
[local sources](dataset/sources/README.md) for complete file examples.

## `overrides.dip` examples

Use this file to change bundled defaults without editing release-owned files.
Edit existing switches in place and add other overrides as needed. For example:

```dipl
# Point bundled sources at machine-local repositories.
dataset_sources[gome].root = "/data/GOME"
dataset_sources[gome2].root = "/data/GOME2"

# Hide sources that are not used in this installation.
dataset_sources[s5p].enabled = false

# Change GUI colors, data colors, and tooltip guidance.
viewer.appearance.profile = "light"
viewer.data_colors.profile = "cividis_accessible"
viewer.application.tutorial_tips = false

# Configure startup update checks and the release repository.
viewer.application.update_check_on_startup = false
viewer.application.update_repository = "owner/repository"

# Add user-defined entries to Files > File shortcuts.
# Paths may be absolute or relative to settings/runtime/.
viewer.application.file_shortcuts[example_product]
  label = "Example product"
  path = "/data/example_product.h5"

# Add a named RGB preset for any spectral product with a leading wavelength
# coordinate, or disable a bundled preset without deleting it.
viewer.rgb.presets[red_edge]
  label = "Red Edge"
  red_wavelength = 842 nm
  green_wavelength = 705 nm
  blue_wavelength = 665 nm

viewer.rgb.presets[agriculture].enabled = false
```

Use forward slashes in Windows paths, such as `D:/satellite/GOME`. Dataset
source `root` values resolve from `settings/runtime/`, like bundled source
roots, in both a source checkout and an installed release. Use an absolute root
or a path relative to that directory.

Installers and packaged-app startup preserve this directory across upgrades.
The build-time DIPL formatter does not inspect this directory.
