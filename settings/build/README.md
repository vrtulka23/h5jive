# Build settings

This independent DIPL project defines constants generated during compilation.
[DIPfile](DIPfile) registers the [schemas](schemas/README.md) and the concrete
`plugin_layout.dip`, `resource_limits.dip`, `notice_display.dip`, and
[`gui_spacing.dip`](gui_spacing.dip) values. The Rust build script at
[`crates/h5jive/build.rs`](../../crates/h5jive/build.rs) reads this project and
generates Rust constants in `OUT_DIR`.

These values are not user overrides. Editable application settings belong in
the [user project](../user/README.md); the [runtime project](../runtime/README.md)
provides release-owned bundled defaults.

Notice bubble lifetimes and geometry are compiled here because they describe
application behavior rather than user preferences. Notice accent colors remain
in runtime appearance profiles so each theme can keep readable contrast.

Shared panel, table-cell, browser, control-frame, compact-form, dialog/tooltip,
and help-example insets are compiled from `gui_spacing.dip`. Edit those values
and rebuild with `cargo build -p h5jive --release`; Cargo regenerates the Rust
constants automatically. Existing visual defaults are preserved. For example:

```dip
gui_spacing : gui_spacing_settings
  panel_gap = 10.0
  panel_padding_x = 10.0
  content_padding_y = 12.0
```

`panel_gap` also sets ordinary item spacing and half-gap control-table insets.
Compact item spacing also supplies inner control spacing. `content_padding_x`
and `content_padding_y` are shared by dialogs and tooltips. Zero-padding layout
wrappers remain fixed because they join adjoining surfaces, rather than adding
visual density. These parameters are independent of runtime GUI and data color
profiles and cannot be changed through `settings/user/overrides.dip`.

`plot_button_height` (26 px by default) sets the common height of plot value
filters, zoom actions, and the Physical/Stored and Linear/Log selectors. Each
selector occupies one row with two visible segments; the selected segment is
highlighted and clicking either segment selects it directly.

`plot_value_panel_width` (107 px by default) is the minimum width of the
value/control/legend panel shared across 1D, 2D, 3D, world-map, and globe views.
It does not scale with the available canvas width. The panel is enlarged when
the font or control padding requires more room for both full labels of the
Physical/Stored selector, which is the wider of the two segmented controls.
Legacy runtime `viewer.views.slice_2d.legend_width` and `legend_fraction`
overrides remain accepted for compatibility and no longer control figure layout.
