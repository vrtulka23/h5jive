# Screenshot scenes

This directory is a capture-only DIPL project for the README and website
screenshots. It is deliberately separate from [`../runtime/`](../runtime/README.md)
and [`../user/`](../user/README.md): the application never loads it as
configuration, and scene files are not merged into released settings.

## Layout

- `DIPfile`, `schema_scene.dip`, and `schema_pane.dip` define the validated
  scene schema.
- `scenes.dip` is the catalog of repeatable captures. Paths are relative to
  this directory, so inputs use `../../examples/...` and outputs use
  `../../assets/...`.
- `viewer.dip` contains viewer overrides shared by scenes.
- `gome2_source.dip` points the GOME-2 capture source at the multi-product
  example set in the sibling `mock_datasets/GOME2` directory used by the
  Dataset Browser and coverage-preview scenes. Adjust that root for another
  local layout.
- `quart_color_range.dip` supplies the Quart color-range override for the
  color-range feature capture.
- `statistics_wide.dip` widens the capture-only details table so every
  statistics row and long label fits without wrapping.

The runner drives the normal GUI into an offscreen texture, loads the requested
files read-only, waits for the view to settle, and writes the PNG. It does not
open a visible window or persist user preferences, recent files, or caches.

## Scene fields

Each `scenes[NAME] : screenshot_scene` entry selects a workspace (`inspector`,
`plugin_lab`, or `dataset_browser`), input files or source, view and pane
controls, canvas `width`/`height`, `gui_scale`, and an output path. `pane_a`
and `pane_b` configure single or mirrored inspector views. See the schema files
for the full set of options and ranges.

`settings_file` accepts a DIPL string array of files applied in order, for example
`settings_file = ["viewer.dip", "statistics_wide.dip"]`.
`variables` and `expanded_paths` are string arrays; pane `pinned` values are
nonnegative integer arrays such as `[0, 0, 0, 32]`. Empty arrays keep the
corresponding default or empty selection. Commas inside quoted paths remain
part of that single path.
For example, `feature-color-range` loads `viewer.dip, quart_color_range.dip` so
the shared appearance remains consistent while the colorbar starts in Quart
mode. Figure panes can set `show_fill = true` when a capture should start with
fill-value cells visible instead of the viewer's hidden-by-default state.

## Semantic regions

For focused feature images, set `region` to a logical UI region recorded by the
active views rather than cropping by hand. Available regions include `gui`,
`viewer`, `figure`, `figure_legend`, `details`, `distribution`,
`update_banner`, `help_popup`, and `coverage_popup` (plus `view_a` and `view_b`
for mirrored panes). The UI records region geometry in logical coordinates;
the runner converts `[x, y, width, height]` view rectangles into `[x0, y0, x1,
y1]` bounds before cropping.

`region = "figure"` captures the data figure together with its legend, which
keeps color-range buttons and the colorbar visible when documenting color
controls. A semantic region must be recorded by the scene; a missing region
fails the capture instead of writing a misleading image.

## Neutral paths

Before rendering, the runner replaces the current user's home directory in
displayed paths with `/home/user` on Unix and `C:\Users\user` on Windows. This
also applies to picker summaries, tooltips, and notices captured in the GUI.
Never put a personal name, home directory, or local path in a scene file;
repository paths must remain the generic `../../examples/...` form.

## Capturing

From the repository root, capture the full catalog with the release build:

```sh
./scripts/capture-screenshots.sh
```

Reuse an existing executable with:

```sh
H5JIVE_BIN=target/debug/h5jive ./scripts/capture-screenshots.sh
```

Capture selected scenes by passing their names. The script invokes the binary
once per scene in subprocess batch mode, which keeps scene setup isolated and
makes a single failure easy to reproduce:

```sh
H5JIVE_BIN=target/debug/h5jive ./scripts/capture-screenshots.sh \
  feature-color-range feature-coverage-preview
```

Validate the project before changing scenes:

```sh
snt dip validate --project settings/scenes/DIPfile
```

After a successful capture, sync the PNGs to the website with
`./scripts/sync-website-images.sh` and update any changed `imageWidth` and
`imageHeight` values in `website/src/data/`.

## Manual feature captures

Scenes that depend on transient pointer, tutorial, or editor state are not in
the automated catalog yet: `feature-hover-values`, `feature-process-stats`,
`feature-quick-file-select`, `feature-resolution`, `feature-tutorial-help`,
and `feature-value-edit`. Keep their existing assets until equivalent
deterministic scene controls are added.
