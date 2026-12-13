# GUI appearance profiles

These DIPL files define named application themes, including the default
H5Jive profile. [`schemas/appearance.dip`](../schemas/appearance.dip) defines
their fields; the [runtime DIPfile](../DIPfile) registers each profile. The
Appearance menu selects among the loaded profiles under **GUI colors**.

GUI profiles own interface colors. Data colormaps and special-value colors are
defined separately in [`../data_colors/`](../data_colors/README.md) and selected
under **Appearance > Data colors**. Comparison results use dedicated `status_same` (green) and `status_different`
(red) fields, with readable shades in every bundled GUI profile. They do not
inherit the heatmap midpoint or special-value colors. Override these fields
under `themes[<name>]` to customize comparison statuses independently of data.
The legacy `heatmap_*` and special-value fields remain for fallback/overlay
colors; they are not the active data palette.
