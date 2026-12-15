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
Special-value filter buttons share these data colors across views and plugins.
Their full-color lower edge always identifies the plotted color; hidden filters
keep a darker version of the same hue, and zero-count filters keep their color
while interaction is disabled.

The Cividis continuous colormap is colorblind-safe. Categorical series colors
are configurable and are not checked for color-vision accessibility.
All data profiles, including custom ones, are checked at load time. Each
special color must remain at least 30 CIELAB dE76 from 256 samples of the active
colormap and from the other special colors. The runtime profile field
`min_special_chroma` defaults to 30 (range 20–100) and rejects grey, white,
black, and near-neutral special colors. Raising it requires more chromatic
colors; it does not change the dE76 separation requirement. These checks do not
guarantee color-vision accessibility for the four categorical special colors.

| Data profile | NaN | +Inf | -Inf | Fill |
| --- | --- | --- | --- | --- |
| Viridis (default) | `#FF00D4` | `#FF9800` | `#125BFF` | `#FFB3A1` |
| Plasma | `#00E5FF` | `#00FF88` | `#408040` | `#80A0FF` |
| Cividis | `#FF0000` | `#00E000` | `#FF00D4` | `#00E5FF` |
| RdBu | `#00C853` | `#FFCC00` | `#FF00D4` | `#00D4A8` |
| Spectral | `#00E000` | `#4040FF` | `#FF00FF` | `#00FFFF` |
| Greys | `#FF00D4` | `#00FF00` | `#0033FF` | `#FF8000` |
