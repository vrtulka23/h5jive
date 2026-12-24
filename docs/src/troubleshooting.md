# Troubleshooting

## Startup errors

If H5Jive cannot load its DIPL settings or start the main window, it shows a
native error dialog with the full error chain. Startup diagnostics are also
written to standard error where available. Windows GUI launches do not attach
to the launching terminal, and Linux GUI launches start in a new session and
detach from it. Explicit CLI modes such as `plot`, `--inspect`, and `--version`
remain attached to their terminal or parent console. For DIPL errors, check
`settings/runtime/DIPfile` and the machine-local `settings/user/` project.

## `h5jive plot` fails with an offscreen graphics error

`h5jive plot` renders figure recipes without opening a window, but it still
needs a working offscreen WGPU graphics adapter. If it exits with status `1`
and reports **No offscreen graphics adapter is available** or **Could not create
an offscreen graphics device**, no usable hardware or software adapter is
visible to the process. Check the graphics driver or install a software Vulkan
or OpenGL implementation such as Mesa llvmpipe, and make sure the process can
access the required device nodes or display-independent libraries. Running
under a remote or headless session may require configuring the vendor's
offscreen device instead of a display server.

`h5jive plot` uses release runtime settings only and ignores
`settings/user/overrides.dip`. Exit status `2` indicates a command-line usage
error or a recipe with no output path and no `--output`; an unsupported output
extension is also reported as usage when given through `--output`. Exit status
`1` indicates an input, preparation, rendering, timeout, or output failure. An
existing output file is never overwritten.

## Linux application-menu entry or icon is missing

The Linux installer writes
`${XDG_DATA_HOME:-~/.local/share}/applications/h5jive.desktop` and installs the
icon to
`${XDG_DATA_HOME:-~/.local/share}/icons/hicolor/512x512/apps/h5jive.png`,
referencing it as `Icon=h5jive`. Check that both files exist and that
`XDG_DATA_HOME` points to the same directory used during installation. Some
desktop environments cache application menus; log out and back in, or refresh
the menu, if an older installation had no entry. Ad-hoc AppImage launches may
need AppImage desktop integration before the menu entry and pin persist.

## `h5jive update` reports an I/O error

If `h5jive update` fails with `I/O error: No such file or directory`, the
installed launcher and executable predate the self-updater. Older releases treat
`update` as a data-file path instead of a command. Reinstall once with the
one-line installer from [Getting started](getting-started.md), then verify with
`h5jive --version`. Subsequent updates work in place on Linux, macOS, and
Windows.

If H5Jive was installed with a custom `H5JIVE_BIN_DIR`, the launcher records that
directory and reuses it for updates. For a direct executable invocation, set
`H5JIVE_BIN_DIR` to the same absolute directory used during installation.

On Windows, close every H5Jive window before updating. The updater waits for
running H5Jive processes, and the installer retries the directory replacement,
but Windows cannot replace an executable that is still loaded.

## Build cannot find HDF5

Install the HDF5 development library and make it visible to `pkg-config`. If
SNT3's build cannot find a nonstandard HDF5 installation, set
`SNT3_HDF5_LIB_DIR` and, if needed, `SNT3_HDF5_LIB_NAME`.

## Native SNT3 mismatch

The workspace pins `scinumtools3` 0.12.1, whose `scinumtools3-sys` crate uses
the matching release SDK and rebuilds the DIP HDF5 adapter against the local
HDF5. Check that `SNT3_PREFIX` or `SNT3_BUILD_DIR` is not forcing an older
installation. On Windows, source `scripts/stage-snt3-sdk.sh` from an MSYS2 shell
before Cargo if Cargo reports an HDF5 identifier or runtime mismatch.

## World map has no pixels

Select a numeric dataset with discoverable latitude and longitude coordinates.
If you choose **Pixel edges** or **Filled pixels**, the dataset needs corner
bounds arrays, declared projected interval bounds, or a format/layout with
`deduce_bounds = true`. The bundled GOME-2 Band 3 sample is at
`MODE_NADIR/BAND_3/OBSERVATIONS/radiance`.

See [Coordinate requirements and geography](dataset-browser.md#coordinate-requirements-and-geography)
for how coordinates and footprints are discovered, and [World map](views.md#world-map)
for the view controls.

## Generate API documentation

```sh
cargo doc --workspace --no-deps --open
```

The app's internal modules are not all public API; use this guide and the source
tree for implementation details.
