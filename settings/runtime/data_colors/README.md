# Data color profiles

These DIPL files define named data appearance profiles. Each profile combines
one continuous colormap with the four special-value colors used for NaN,
positive infinity, negative infinity, and dataset fill values. The `series_1`
through `series_6` fields define categorical profile-line and legend colors;
their schema defaults repeat after six series and can be overridden per profile.
[`schemas/data_color_profile.dip`](../schemas/data_color_profile.dip) defines
their fields; the [runtime DIPfile](../DIPfile) registers each profile.

The Appearance menu displays these profiles under **Data colors**. GUI
appearance profiles under **GUI colors** remain independent, so changing the
interface theme does not change the data colormap, series colors, or special-value
colors. Inspector and value-comparison heatmaps use the same active colormap.

The Cividis continuous colormap is colorblind-safe. Categorical series colors
are configurable and are not checked for color-vision accessibility.
Every bundled profile is checked at
load time: each special color must remain perceptually distinct from the
sampled colormap and from the other special colors.
