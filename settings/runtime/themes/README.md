# GUI appearance profiles

These DIPL files define named application themes, including the default
H5Jive profile. [`schemas/appearance.dip`](../schemas/appearance.dip) defines
their fields; the [runtime DIPfile](../DIPfile) registers each profile. The
Appearance menu selects among the loaded profiles under **GUI colors**.

GUI profiles own interface colors. Data colormaps and special-value colors are
defined separately in [`../data_colors/`](../data_colors/README.md) and selected
under **Appearance > Data colors**. The `heatmap_*` and special-value fields in
these profile files remain as fallback/status colors for bundled plugins; they
are not the active data palette.
