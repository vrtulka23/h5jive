# Native spectrum viewer contract 1

This self-defined scoped contract covers native spectrum extraction from
leading-wavelength rank-three cubes, exact finite per-band means and counts,
spatial picking, asynchronous support preflight, pane job lifetime, and CSV
publication. It is not a claim of universal spectral-product support or full CF
conformance.

The control is available over scalar 2D spatial slices, 2D RGB composites, and
geolocated World map and Globe views. In 2D, World map, and Globe it sits in the
right-hand control rail outside the figure; the geographic rail reserves its
slot above navigation and the legend, and the 2D figure picking layer remains
interactive over nested RGB panels. The bubble moves and resizes across the
whole 2D figure panel or geographic figure bounds, and its plot adds an axis
buffer so the complete curve remains visible. The bubble keeps its full
controls without a compact mode: Pixel/Area, Physical/Stored, and Linear/Log
are paired segmented selectors with the active segment highlighted in the
shared orange control color. The same right-rail layout and canvas
picking/overlay helpers serve 2D scalar, 2D RGB, World map, and Globe views.
Its configured translucent panel background (default 0.96) is drawn in the
panel's own draw list above the 2D heatmap child, so selection cannot hide it;
these behaviors are covered by the named regression tests.

The five requirements and their named Rust regression tests are recorded in
[requirements.json](requirements.json). See the central
[methodology reference](../../../docs/src/methodologies.md#native-spectrum-bubble)
for defaults, settings, scientific methods, and limitations.

```sh
python3 conformance/verify.py scientific-spectrum
```

No spectral interpolation, detector registration, per-band RPC geolocation,
physical-area weighting, arbitrary-width integer-lossless CSV, or complete
source provenance export is implemented by this workflow.
