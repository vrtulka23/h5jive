<h1><img src="website/public/h5jive.png" alt="H5Jive layered data logo" width="44" height="44" align="absmiddle" /> H5Jive</h1>

**Dig into your data.**

[![Build and test](https://github.com/vrtulka23/h5jive/actions/workflows/build-test.yml/badge.svg)](https://github.com/vrtulka23/h5jive/actions/workflows/build-test.yml)
[![Native release builds](https://github.com/vrtulka23/h5jive/actions/workflows/native-release.yml/badge.svg?event=release)](https://github.com/vrtulka23/h5jive/actions/workflows/native-release.yml)
[![Latest release](https://img.shields.io/github/v/release/vrtulka23/h5jive)](https://github.com/vrtulka23/h5jive/releases)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![Guide](https://img.shields.io/badge/docs-project%20guide-orange.svg)](docs/README.md)

H5Jive is a native desktop explorer for HDF5, NetCDF, ENVI, and GeoTIFF data.
**Browse local products**, inspect dataset metadata and statistics, and view
tables, profiles, 2D slices, 3D projections, and geolocated satellite swaths on
a map or globe. HDF5 and NetCDF are the editable formats; standalone ENVI
BSQ/BIL/BIP rasters and GeoTIFF images are read-only.
**Compare two products side by side** in any view. The Rust UI uses Dear ImGui. On
Linux, H5Jive supports X11, including
[SSH X11 forwarding](docs/src/getting-started.md#run-over-ssh-with-x11-forwarding)
when the forwarded X server supports OpenGL.

**Plugin Lab** is the third workspace mode. It hosts optional tools that reuse
H5Jive's file access and visualizations. Try the bundled
[Plugin Lab demos](examples/README.md), or use the
[contributor guide](docs/src/plugin-lab.md) to build and share a plugin through
the [Plugin Lab catalog](plugins/README.md).

<p align="center">
  <a href="assets/readme-dual-view.png"><img src="assets/readme-dual-view.png" width="900" alt="H5Jive Mirror layout showing the same GOME-2 dataset as a data table and a globe side by side, alongside the dataset tree and independent display controls" /></a>
</p>
<p align="center"><small>H5Jive Mirror layout · <a href="#screenshot-credit">data credit</a></small></p>

## Install

The recommended install scripts download the latest
[release](https://github.com/vrtulka23/h5jive/releases/latest), check its
SHA-256 checksum, and install H5Jive for your account. They need no
administrator rights and preserve local settings when you upgrade.

### macOS and Linux

Install:

```sh
curl -fsSL https://raw.githubusercontent.com/vrtulka23/h5jive/main/install.sh | sh
```

This requires `curl` and `tar`. It places the launcher at
`~/.local/bin/h5jive`; add `~/.local/bin` to your `PATH` if needed.
On macOS it also creates `H5Jive.app` in the installation directory so the
Dock and application switcher use the H5Jive icon.
On Linux it registers `h5jive.desktop` and the H5Jive icon in the user's
application menu, so H5Jive can be launched and pinned from there. GUI launches
from a terminal detach from the terminal instead of keeping it attached.
The installer prints the downloaded version, both SHA-256 values, and the
temporary archive path; it removes the archive when installation finishes.
The same Linux archive is intended for Ubuntu and openSUSE. A desktop session
still needs a usable Vulkan or OpenGL driver. See the
[Linux graphics notes](docs/src/getting-started.md#linux-graphics-on-suse)
if the window reports `AdapterUnavailable`.

To uninstall later:

```sh
curl -fsSL https://raw.githubusercontent.com/vrtulka23/h5jive/main/install.sh | sh -s -- --uninstall
```

Uninstall removes the executable, bundled libraries, launcher, and Linux
application-menu entry while keeping `settings/user/`, so your dataset paths
remain available if you reinstall.

### Windows PowerShell

Install:

```powershell
curl.exe -fsSL https://raw.githubusercontent.com/vrtulka23/h5jive/main/install.ps1 -o "$env:TEMP\h5jive-install.ps1"
powershell -NoProfile -ExecutionPolicy Bypass -File "$env:TEMP\h5jive-install.ps1"
```

This installs to `%LOCALAPPDATA%\Programs\H5Jive` and adds that directory to
your user `PATH`. Open a new terminal after installing. To start H5Jive
without a terminal, open `%LOCALAPPDATA%\Programs\H5Jive` in File Explorer and
double-click `h5jive.exe`. The running icon can be pinned for later launches;
see [Run](#run).

To uninstall later:

```powershell
curl.exe -fsSL https://raw.githubusercontent.com/vrtulka23/h5jive/main/install.ps1 -o "$env:TEMP\h5jive-install.ps1"
powershell -NoProfile -ExecutionPolicy Bypass -File "$env:TEMP\h5jive-install.ps1" -Uninstall
```

Uninstall removes the executable and bundled libraries while keeping
`settings/user/`, so your dataset paths remain available if you reinstall.

### Update a native installation

Native installs can update in place with the same checksum-verifying installer:

```sh
h5jive update          # macOS and Linux
./h5jive.exe update    # Windows PowerShell, from the install directory
```

Use `h5jive update --version vX.Y.Z` (or
`./h5jive.exe update --version vX.Y.Z` on Windows PowerShell from the install
directory) to select a specific release. The update streams the installer
directly into the shell without staging a temporary script, keeps
`settings/user/`, and replaces the program files. On Windows the current
executable starts a deferred update that finishes after it exits. AppImage
users should download the latest AppImage, and source checkouts should be
updated with Git and Cargo rather than the self-updater.

The **H5Jive** menu provides **Check for updates...**, installs an
available release through the same installer, and contains **About H5Jive**.
Automatic startup checks are enabled by default; an
available release is shown at the top of the welcome page in a wrapped,
non-scrolling notice with a GitHub release-notes link and an **Update now**
button. Configure this in `settings/user/overrides.dip`:

```text
viewer.application.update_check_on_startup = false
viewer.application.update_repository = "owner/repository"
```

The repository value accepts a GitHub `owner/repository` or URL.

For version selection and other options, see the
[getting started guide](docs/src/getting-started.md).

### Manual packages

Prefer to install manually? Download a package from the same release:

| System | Installer or app image | Portable archive |
| --- | --- | --- |
| Windows x86-64 | [Setup .exe](https://github.com/vrtulka23/h5jive/releases/latest/download/h5jive-windows-x86_64-setup.exe) | [ZIP](https://github.com/vrtulka23/h5jive/releases/latest/download/h5jive-windows-x86_64.zip) |
| Linux x86-64 | [AppImage](https://github.com/vrtulka23/h5jive/releases/latest/download/h5jive-linux-x86_64.AppImage) | [tar.gz](https://github.com/vrtulka23/h5jive/releases/latest/download/h5jive-linux-x86_64.tar.gz) |
| macOS Apple Silicon | [DMG](https://github.com/vrtulka23/h5jive/releases/latest/download/h5jive-macos-aarch64.dmg) | [tar.gz](https://github.com/vrtulka23/h5jive/releases/latest/download/h5jive-macos-aarch64.tar.gz) |

Use [SHA256SUMS](https://github.com/vrtulka23/h5jive/releases/latest/download/SHA256SUMS)
to check a manual download. On macOS, drag `H5Jive.app` from the DMG into
`~/Applications`. On Linux, mark the AppImage executable before running it;
if FUSE is unavailable, use `--appimage-extract-and-run`.

macOS releases require Apple Silicon. `v0.2.5` is the final release with Intel
macOS binaries; newer releases do not include Intel builds.

The Windows Setup creates a Start Menu shortcut and an optional desktop
shortcut; the portable ZIP does not. For the ZIP, extract the complete archive
and run `h5jive.exe` with `settings\` kept beside it.

**First launch and signing:** The Windows installer and executable and the
Linux AppImage are currently unsigned. The macOS builds have ad hoc signatures
but are not Developer ID signed or notarized. Windows may show SmartScreen or
"Unknown publisher"; macOS may require **Open Anyway** in Privacy & Security on
first launch. Download only from the official release linked above.

Windows and macOS publisher registration, code signing, and notarization are
not currently supported: H5Jive has no budget for the required annual developer
and signing fees. Support to cover these fees is welcome.

## Run

Launch `h5jive` (or `h5jive.exe` on Windows). Choose files from the
**Files** menu or pass one or two paths on the command line:

```sh
h5jive path/to/product_A.h5 path/to/product_B.nc
h5jive path/to/product.nc:/group/radiance
```

Once H5Jive is running, pin it for one-click launches: right-click the taskbar
icon and choose **Pin to taskbar** on Windows; right-click the Dock icon and
choose **Options > Keep in Dock** on macOS; on Linux, use your desktop
environment's pin action (for example **Add to Favorites** in GNOME/Ubuntu or
**Pin to Task Manager** in KDE Plasma). Native Linux installations register an
application-menu entry automatically, while AppImage launchers may need desktop
integration before the menu entry and pin persist.

On Linux, running `h5jive` or `./h5jive.sh --run` from a terminal starts the GUI
in its own session and returns the shell prompt; closing the terminal does not
close the viewer. CLI commands such as `h5jive update`, `h5jive --inspect`,
`h5jive --version`, `h5jive --help`, and `h5jive --screenshots` remain attached
so their output stays in the terminal. Windows GUI launches use the GUI
subsystem without a console, and macOS uses the `H5Jive.app` bundle opened with
`open -n`.

Append `:/dataset/path` to a file path to select that dataset when the viewer
opens. With two files, the first specified dataset is selected initially. To
compare both files, switch the layout toggle below the view buttons from
**Single** to **Dual**. **Mirror** places two independently controlled panes on
the active File A or File B tree. Each pane keeps independent controls and can
display a different view; click either pane to make it active.

The top mode bar offers a dataset browser, a data inspector, and Plugin Lab.
The [Plugin Lab guide](docs/src/plugin-lab.md) covers A/B path comparison,
dataset value comparison, dataset manipulation, spatiotemporal subsetting,
and DIPL data pattern export and comparison.
The [Explore a dataset guide](docs/src/exploring-data.md) covers the tree,
table, metadata, statistics, and layouts, while [Views and figures](docs/src/views.md)
explains profiles, slices, 3D projections, maps, globes, and export.

## Configure data sources

DIPL composes the release-owned `settings/runtime/` project with the preserved
`settings/user/` project at startup. Edit `settings/user/overrides.dip` to point
registered datasets at directories on your machine; the installer preserves
this file during upgrades. For example:

```text
dataset_sources[gome].root = "/data/GOME"
dataset_sources[gome2].root = "/data/GOME2"
```

Use forward slashes in Windows paths, such as `D:/satellite/GOME`. Dataset
sources with missing roots remain visible and are marked unavailable. See
[Find data in the browser](docs/src/dataset-browser.md) for adding sources,
formats, tags, product discovery rules, and supported coordinate layouts.

To hide a bundled source without editing the release-owned defaults, add
`dataset_sources[<id>].enabled = false` to `settings/user/overrides.dip`.

To add a new source or format without changing the bundled defaults, place its
`.dip` file under `settings/user/dataset/sources/` or
`settings/user/dataset/formats/`, then register it with a `code[]` entry in
`settings/user/DIPfile`. H5Jive creates the manifest and override file on first
launch. The installer preserves the whole `settings/user/` directory during
upgrades.

## Build from source

Install Rust/Cargo 1.95 or newer, CMake, a C/C++ toolchain, and the HDF5 and
NetCDF C libraries. On Linux, also install the graphics development libraries
listed in the [getting started guide](docs/src/getting-started.md).

```sh
./h5jive.sh --build
./h5jive.sh --run
./h5jive.sh --run examples/satellite/gome2_band3_20130106_gome.nc:/MODE_NADIR/BAND_3/OBSERVATIONS/radiance
./h5jive.sh --website
target/release/h5jive --view-globe examples/satellite/gome2_band3_20130106_gome.nc:/MODE_NADIR/BAND_3/OBSERVATIONS/radiance
```

Both the script and executable accept these launch choices with a
`FILE:/DATASET` selection:

| View | Flags |
| --- | --- |
| Table / Metadata | `--view-table`, `--view-metadata` |
| Plot | `--view-plot` (configured default), `--view-line`, `--view-histogram`, `--view-scatter` |
| Dimension profiles | `--view-profiles` |
| Plane / Map | `--view-plane`, `--view-map` |
| Space / Globe | `--view-space`, `--view-globe` |

`--mapping line|histogram|scatter|profiles` selects a Plot mapping;
`--mapping scalar|rgb|preset:KEY` selects an image mapping with a compatible
view. RGB applies to Plane, Map, and Globe; Scalar also applies to Space.
`KEY` is an enabled `viewer.rgb.presets` key (such as `true_color`) or its full
display label. `rgb` uses the preferred available composite; an explicit
preset must be compatible with the source or startup reports an error.
Explicit `--mapping` takes precedence over a view shortcut regardless of
argument order, and launch choices override runtime defaults for that session
without changing saved settings. Without overrides, runtime defaults apply.

```sh
./h5jive.sh -b -r examples/plots/plot_demo.hdf5:/temperature --view-histogram
./h5jive.sh -r examples/plots/plot_demo.hdf5:/temperature --view-scatter
./h5jive.sh -r examples/rasters/envi_geographic.bsq:/envi_geographic/data --view-plane --mapping rgb
```

The repository includes a deterministic [HDF5 demo](examples/arrays/space_demo.hdf5),
a [GOME-2 Band 3 sample](examples/satellite/gome2_band3_20130106_gome.nc)
extracted from a real Level 1B product, a
[GridMET two-day temperature sample](examples/climate/tmmn_2025.nc) on the
full-CONUS 1/24-degree grid, and synthetic
[ENVI and GeoTIFF rasters](examples/rasters/README.md) covering geographic and
UTM georeferencing with fill cells. The [GOME-2](examples/satellite/LICENSE.md),
[GridMET](examples/climate/LICENSE.md), and
[raster](examples/rasters/LICENSE.md) data and licence notes are separate from
the software's MIT licence. Installed releases list these and the metadata and
Plugin Lab fixtures under **Files → Example files**; the empty inspector also
offers them as one-click start buttons. You can inspect a file tree without
opening a window:

```sh
cargo run -p h5jive -- --inspect examples/arrays/space_demo.hdf5
```

## Documentation

- [Getting started](docs/src/getting-started.md): install, update, launch, and examples
- [Find data in the browser](docs/src/dataset-browser.md): sources, product search, formats, and coordinate requirements
- [Explore a dataset](docs/src/exploring-data.md): tree, table, editing, statistics, and layouts
- [Views and figures](docs/src/views.md): profiles, slices, 3D projections, maps, globes, and export
- [Methodologies](docs/src/methodologies.md): numeric interpretation, coordinates, sampling, aggregation, color mapping, and figure export
- [Plugin Lab](docs/src/plugin-lab.md): bundled tools and source extensions
- [View contracts](contracts/README.md): expected behavior and regression sequences for every view
- [Conformance and scientific assurance](conformance/README.md): versioned requirements, implementation links, named tests, and verification reports
- [Settings reference](docs/src/settings-and-formats.md): DIPL, labels, appearance, and view defaults
- [Architecture](docs/src/development.md): crates, core logic, UI, and performance checks
- [Troubleshooting](docs/src/troubleshooting.md): common build and data issues

The guide is built with mdBook; see [docs/README.md](docs/README.md). The
[project page](website/README.md) and guide are deployed together by the
[Pages workflow](.github/workflows/pages.yml). Publishing a
GitHub release or running the [native release workflow](.github/workflows/native-release.yml)
for an existing tag creates the platform archives and checksum manifest.

## Conformance and scientific assurance

H5Jive records versioned standards and scientific requirements in a shared
[conformance framework](conformance/README.md). Each catalog states its scope,
links requirements to implementation and named regression tests, and produces
verification reports, including independent checker runs where available.
Supported, partial, and unsupported behavior are documented explicitly; opening
a dataset does not certify its conformance.

| Area | Coverage and evidence |
| --- | --- |
| CF 1.13 interpretation for supported workflows | [CF coverage, limitations, implementation, and tests](conformance/standards/cf-1.13/README.md) |
| HDF5 backend interpretation for supported workflows | [HDF5 coverage, limitations, implementation, tests, and independent tool check](conformance/standards/hdf5-backend-1/README.md) |
| NetCDF data-model interpretation for supported workflows | [NetCDF coverage, limitations, implementation, tests, and independent tool check](conformance/standards/netcdf-model-1/README.md) |
| GeoTIFF/TIFF interpretation for supported workflows | [GeoTIFF coverage, limitations, implementation, tests, and independent GDAL/libtiff check](conformance/standards/geotiff-1/README.md) |
| ENVI raster interpretation for supported workflows | [ENVI coverage, limitations, implementation, tests, and independent GDAL check](conformance/standards/envi-raster-1/README.md) |
| Scientific numeric correctness | [Numeric interpretation and export contracts](conformance/scientific/numeric/README.md) |
| Reproducible subset-export provenance | [Export provenance contract, source hashing, and independent real-product check](conformance/scientific/reproducibility/README.md) |
| Independent numerical and real-product validation | [Statistics reference behavior and independent ncdump recomputation](conformance/scientific/reference-validation/README.md) |

See the [conformance guide](docs/src/conformance.md) for an overview,
[verification instructions](conformance/README.md#verify-a-checkout) to reproduce
the evidence, and the [catalog format](conformance/FORMAT.md) to add another
standard or scientific contract. The complete current set is registered in the
[registry](conformance/registry.json).

The Natural Earth map background uses
[public-domain Natural Earth data](https://www.naturalearthdata.com/about/terms-of-use/).

### Screenshot credit

<small>The globe screenshot contains a modified excerpt of EUMETSAT Metop-B GOME-2 Level 1B data (2013). © EUMETSAT 2013. Data: <a href="https://creativecommons.org/licenses/by/4.0/">CC BY 4.0</a> (<a href="examples/satellite/LICENSE.md">sample licence details</a>). Map background: <a href="https://www.naturalearthdata.com/about/terms-of-use/">Natural Earth</a>.</small>

H5Jive is maintained and released under the
[MIT license](LICENSE).

<small>H5Jive was developed with AI-assisted tooling. Design decisions, integration, testing, and maintenance remain the responsibility of the project maintainer.</small>
