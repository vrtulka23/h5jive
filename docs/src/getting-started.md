# Getting started

## Install a native release

The [release archives](https://github.com/vrtulka23/h5jive/releases)
contain the executable and a `settings/` tree. The installers verify the archive
checksum and place the files in a user-owned directory.
Installed and source-checkout layouts both place bundled settings under
`settings/runtime/` and preserved user state under `settings/user/`. Installers
preserve the whole `settings/user/` directory when upgrading.

The macOS DMGs are currently ad hoc signed and not Apple notarized. If macOS
shows “Apple could not verify H5Jive is free of malware,” confirm that the DMG
came from the [official release](https://github.com/vrtulka23/h5jive/releases/latest).
After trying to open the app once, go to **System Settings → Privacy & Security**
and select **Open Anyway**. This allows this app without disabling Gatekeeper
system-wide. See [Apple's instructions](https://support.apple.com/en-us/102445).

macOS releases require Apple Silicon. `v0.2.5` is the final release with Intel
macOS binaries; newer releases do not include Intel builds.

On macOS or Linux:

```sh
curl -fsSL https://raw.githubusercontent.com/vrtulka23/h5jive/main/install.sh | sh
```

On Windows, run these commands in PowerShell:

```powershell
curl.exe -fsSL https://raw.githubusercontent.com/vrtulka23/h5jive/main/install.ps1 -o "$env:TEMP\h5jive-install.ps1"
powershell -NoProfile -ExecutionPolicy Bypass -File "$env:TEMP\h5jive-install.ps1"
```

The Unix command puts a launcher in `~/.local/bin`; add that directory to
`PATH` if your shell does not already include it. The Windows installer adds
its directory to the user `PATH`; open a new terminal to pick up the change.
On macOS, the installer also creates `H5Jive.app` beside the bundled settings so
the Dock and application switcher use the H5Jive icon.
On Linux, the installer also registers a desktop entry at
`${XDG_DATA_HOME:-~/.local/share}/applications/h5jive.desktop` and installs the
H5Jive icon with it. H5Jive then appears in the application menu and can be
pinned there. GUI launches from a terminal detach and return the shell prompt,
so closing the terminal does not close the viewer. Explicit CLI modes such as
`update`, `plot`, `--inspect`, `--version`, `--help`, `--settings-help`, and
`--screenshots` stay attached to the terminal.
No administrator permission is needed for either installer. A specific release
can be selected on macOS or Linux with:

```sh
curl -fsSL https://raw.githubusercontent.com/vrtulka23/h5jive/main/install.sh | sh -s -- --version vX.Y.Z
```

On Windows, download `install.ps1` and run it with `-Version vX.Y.Z`.

## Update a native installation

An installation created by either release installer can update itself:

```sh
h5jive update
h5jive update --version vX.Y.Z
```

The command streams the official installer directly into the shell, without
writing a temporary script, and lets it verify the release checksum before
replacing the program files. The complete `settings/user/` directory is
preserved. On Windows, the running executable starts a deferred update that
completes after H5Jive exits.

The **H5Jive** menu offers **Check for updates...** and installs an available
release through the same installer. It also contains **About H5Jive**. H5Jive
checks for updates once at startup by default and shows an available release at
the top of the welcome page in a wrapped, non-scrolling notice with a GitHub
release-notes link and an **Update now** button. Change the startup check or
repository in `settings/user/overrides.dip`:

```text
viewer.application.update_check_on_startup = false
viewer.application.update_repository = "owner/repository"
```

The repository may be a GitHub `owner/repository` or URL.

The self-updater supports native installations only. To update an AppImage,
download the latest AppImage from the
[releases page](https://github.com/vrtulka23/h5jive/releases/latest). Source
checkouts should be updated with Git and rebuilt with Cargo instead.

Releases before the self-updater treat `update` as a data-file path and report
an I/O error. If that happens, run the one-line installer once to replace the
old launcher and executable; later updates then work normally.

Uninstall on macOS or Linux with:

```sh
curl -fsSL https://raw.githubusercontent.com/vrtulka23/h5jive/main/install.sh | sh -s -- --uninstall
```

On Windows, download `install.ps1` as above and run:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File "$env:TEMP\h5jive-install.ps1" -Uninstall
```

Uninstall removes the program, bundled libraries, launcher, and Linux
application-menu entry, removes the Windows user `PATH` entry, and retains
`settings/user/` for a later reinstall.

The runtime DIPL project is composed with the preserved user project every time
the application starts. Edit `settings/user/overrides.dip` to change existing
values such as local dataset roots. Add new sources and formats under
`settings/user/dataset/` and register them under `code[]` in
`settings/user/DIPfile`. See the [settings reference](settings-and-formats.md)
and [Find data in the browser](dataset-browser.md) for both workflows.

## Open files

Use **Files** to enter a path or open a file picker, or pass one or two paths on
the command line. Both file trees remain available in the sidebar, and clicking
the file name under **File A** or **File B** opens the picker for that tab.

Supported inputs are HDF5, NetCDF-4, classic NetCDF, EnMAP ZIP archives, PRISMA L1 ZIP/HE5 products,
standalone ENVI rasters (a `.hdr` header with matching BSQ, BIL, or BIP data),
and GeoTIFF images (`.tif` or `.tiff`). HDF5 and NetCDF-4 support cell and
attribute editing; classic NetCDF, EnMAP, PRISMA, ENVI, and GeoTIFF inputs are
read-only. ENVI and GeoTIFF geography is read from their headers and GeoKeys,
so georeferenced rasters appear in the world map and globe views without a
separate DIPL format entry.

You can also drag one local file at a time over the H5Jive window. Two drop
panels appear: drop on the left for File A or on the right for File B. If File A
is empty, a file dropped on B waits until A is loaded. Native file drops are
supported on macOS, Windows, and Linux X11. The current window library does not
deliver file-drop events on Wayland; use the file picker there. For an H5Jive
window forwarded over SSH, the dropped path must exist on the remote machine;
dragging a file that exists only on your local computer does not transfer its
contents. See [File drops on Linux](#file-drops-on-linux) for display details.

### Try the examples

Installed releases include the general, metadata, raster, satellite, climate,
and Plugin Lab fixtures. Open them from **Files → Example files**. Single-file
examples load into A and clear B; comparison examples fill both A and B.

The bundled `examples/arrays/space_demo.hdf5` contains 1D–4D datasets. The
bundled `examples/satellite/gome2_band3_20130106_gome.nc` contains a sample
extracted from a real GOME-2 Level 1B product. Select
`MODE_NADIR/BAND_3/OBSERVATIONS/radiance` and open the world map or globe to
inspect its geolocated pixels. The sample retains all 625 scan lines, 32 ground
pixels, four-corner bounds, scan direction, 64 radiance channels, per-pixel
elapsed time, sub-satellite position, satellite altitude, and scanner and
sun/satellite viewing angles. In the Globe view, click the compact
**Satellite swath** bubble in the bottom-left corner of the figure to play the
swath over time and inspect the real values while the satellite icon follows a
compressed, presentable orbit. The globe stays interactive for rotation and
zoom while the animation runs or is paused. See its
[data attribution and licence](https://github.com/vrtulka23/h5jive/blob/main/examples/satellite/LICENSE.md).

The bundled `examples/climate/tmmn_2025.nc` contains two consecutive full-CONUS
days of GridMET daily minimum temperature. It preserves the packed `ushort`
storage, scale factor, offset, fill values, and descending latitude, so it
exercises both physical/stored value switching and fill handling. See its
[data licence and citation](https://github.com/vrtulka23/h5jive/blob/main/examples/climate/LICENSE.md).

The bundled `examples/rasters/envi_geographic.bsq` finds its sibling `.hdr`
header and contains a synthetic three-band WGS 84 geographic scene with fill
cells. The bundled `examples/rasters/geotiff_utm.tif` contains a synthetic
single-band WGS 84 / UTM zone 32N scene with nodata cells. Both open in the 2D,
world map, and globe views. See their
[data licence](https://github.com/vrtulka23/h5jive/blob/main/examples/rasters/LICENSE.md).

Versioned figure recipes can be saved with **Files → Export figure recipe...**
and rendered without a window through the explicit `h5jive plot` CLI mode, for
example `h5jive plot examples/recipes/scalar_2d_tmmn.dip`. See
[Export a figure](views.md#export-a-figure) and `examples/recipes/README.md` for
supported outputs, output formats, overwrite policy, and timeout units.

## Requirements

Builds need Rust/Cargo 1.95 or newer, CMake, a C++ compiler, and the HDF5 and
NetCDF C libraries. The
SNT3 0.12.1 Rust binding uses the matching release SDK and rebuilds its HDF5
adapter against the local HDF5. On macOS, the launch script uses the system
graphics backend; Linux also needs a working graphics backend to run the app. On
Ubuntu 22.04, install build dependencies with:

```sh
sudo apt-get update
sudo apt-get install -y build-essential ca-certificates clang cmake curl git \
  pkg-config libhdf5-dev libnetcdf-dev libclang-dev libxcb1-dev libxrandr-dev \
  libdbus-1-dev libx11-dev libwayland-dev libegl-dev libxkbcommon-dev \
  libxkbcommon-x11-dev libgl1-mesa-dev libvulkan-dev
```

Prebuilt Linux releases bundle HDF5 and its compression helpers. They still
need a compatible Linux graphics stack on the host.

### Linux graphics on SUSE

The Linux archive is built on Ubuntu and intended for openSUSE Leap. Its
bundled HDF5 is built without the unused S3 driver, so it does not require
Ubuntu's versioned libcurl symbols from the host. This applies to releases
built with the updated workflow; an already installed release is unchanged
until it is upgraded.

If startup reports `AdapterUnavailable`, the executable has started but no
usable graphics adapter was found for the current display. In a local desktop
session, install or enable your distribution's Vulkan or OpenGL driver. You can
try Vulkan with an existing installation using `WGPU_BACKEND=vulkan h5jive`.
For a forwarded X11 display, you can try both
backends by adding this line to
`~/.local/share/h5jive/settings/user/overrides.dip`:

```text
viewer.graphics.forwarded_x11_backend = "vulkan,gl"
```

If the display exposes neither backend, the window cannot render through that
session; a graphical login or a remote desktop with graphics support is needed.
With automatic graphics selection on Linux, H5Jive tries both backends with the
window surface. If graphics initialization fails, it restarts once with OpenGL
alone. An explicit `WGPU_BACKEND` or `viewer.graphics.backend` setting is
respected and does not trigger this retry.

### File drops on Linux

The winit 0.30 Wayland backend does not deliver file drag-and-drop events to
H5Jive. When an X11 display is available, H5Jive automatically selects X11;
on a Wayland desktop this uses XWayland if the compositor provides it. This
applies to Ubuntu 22.04 and openSUSE Leap as well.
Start it normally with `h5jive`; no display variables need to be changed in
the shell. If X11 is unavailable, H5Jive uses native Wayland and file drops
remain unavailable; click the file name in the File A or File B tree tab to
open the file picker. To request a native Wayland window even when XWayland is
available, run:

```sh
H5JIVE_WINDOW_BACKEND=wayland h5jive
```

On X11, H5Jive reads the pointer position relative to its window while a file
is hovered, then uses the same position to choose A or B on drop. Winit 0.30
does not expose XDND drag-motion coordinates, so a compositor that does not
update the X11 pointer during a Wayland-to-XWayland drag may still leave the
highlight stationary. If no position is available, H5Jive leaves both drop
regions unselected and asks you to choose a file for A or B instead.

### Run over SSH with X11 forwarding

The Linux app can display its window through SSH X11 forwarding. Connect from a
machine running an X server, then launch H5Jive on the remote host:

```sh
ssh -Y user@host
echo "$DISPLAY"
h5jive
```

The remote `DISPLAY` must be set, and the X server must expose a usable
graphics adapter for the window to render. With the default
`viewer.graphics.backend = "auto"`, H5Jive detects a forwarded X11 display
and tries Vulkan and OpenGL. This is set by
`viewer.graphics.forwarded_x11_backend = "vulkan,gl"` in DIPL. If neither
backend can create an adapter for the forwarded display, run H5Jive in a local
desktop session on the Linux machine or use a remote desktop with graphics
support. You can also run
`./h5jive.sh --run` from a source checkout after building it. Building alone
does not require an X11 session.

H5Jive also recognizes forwarded X11 from a loopback `DISPLAY` or an SSH
session. In that mode it redraws on events instead of continuously, caps
animation and job updates at 10 Hz by default, and avoids waiting for display
synchronization when presenting frames. Set
`viewer.graphics.forwarded_x11_redraw_rate` in `settings/user/overrides.dip` to
tune that cap between 1 and 60 Hz; lower values reduce traffic further on slow
links. This keeps an idle forwarded window from generating traffic and reduces
latency during interaction. Raw X11 forwarding is still sensitive to network
latency; over a VPN or other high-latency link, prefer `ssh -C -Y` and a
compressed remote display such as Xpra, NX, or VNC.

If the remote host provides Mesa software rendering, you can try:

```sh
LIBGL_ALWAYS_SOFTWARE=1 WGPU_BACKEND=gl h5jive
```

`glxinfo -B` checks GLX rendering, while H5Jive's OpenGL backend uses EGL.
Successful `glxinfo` output alone does not verify EGL window support. Builds
with the native-display-handle fix pass the X11 display connection to EGL;
older binaries can report `incompatible_surface_backends: Backends(GL)` even
with working Mesa llvmpipe. Upgrade or rebuild those binaries before repeating
the software-rendering test. The display still needs EGL window support.

## Build and launch from source

From the repository root:

```sh
./h5jive.sh --build
./h5jive.sh --run
./h5jive.sh --build --run path/to/data.h5 path/to/other.nc
./h5jive.sh --run path/to/data.nc:/group/radiance
```

With no files, `./h5jive.sh --run` starts the viewer with file slots A and B
unassigned. Pass file paths to open them at launch. Append `:/dataset/path` to
select a dataset immediately; with two files, the first specified dataset is
selected.
`./h5jive.sh --help` lists the
available options. `SNT3_PREFIX` and `SNT3_BUILD_DIR` can select an external
native SNT3 build. On Windows, source `scripts/stage-snt3-sdk.sh` from an MSYS2
shell before Cargo to build the HDF5 adapter against the same shared HDF5 used by
the rest of the application. For workspace structure and validation commands,
see [Architecture and development](development.md).
