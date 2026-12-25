# Native spectrum viewer contract 1

This self-defined scoped contract covers native spectrum extraction from
leading-wavelength rank-three cubes, exact finite per-band means and counts,
spatial picking, asynchronous support preflight, pane job lifetime, and CSV
publication. It is not a claim of universal spectral-product support or full CF
conformance.

The control is available over scalar 2D spatial slices, 2D RGB composites, and
geolocated World map and Globe views. Its shared rounded badge overlays the
main figure, bottom right by default, with selectable corner placement. An
overlay child preserves clickability above nested RGB panels; navigation and
the legend retain their normal right-rail positions. The bubble moves and resizes across the
whole 2D figure panel or geographic figure bounds, and its plot adds an axis
buffer so the complete curve remains visible. Both axes refit on every completed
selection and scale change, preserving padding even after an old-data loading
frame; ordinary frames retain user navigation. The bubble keeps its full
controls without a compact mode: Pixel/Area, Physical/Stored, and Linear/Log
are paired segmented selectors with the active segment highlighted in the
shared orange control color. The same figure badge and canvas picking/overlay helpers serve 2D scalar, 2D RGB, World map, and Globe views.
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
