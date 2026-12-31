# Explicit plots contract 1

This scoped H5Jive product contract covers Line, Histogram and Scatter:
masked bounded reads, source selection and identity, coordinate/index pairing,
deterministic valid-pair sampling, exact bin counts and normalization, pane
isolation, shared drawing, and version-1 `plot_1d` recipe replay. It retains the
existing dimension-profile workflow and does not claim general statistical or
mesh software support. The pinned NetCDF attribute-convention reference is
reused for mask-before-decode behavior; plotting choices are H5Jive methods.

[requirements.json](requirements.json) records stable IDs, implementation links
and named regressions. Tests use synthetic HDF5/NetCDF fixtures and an in-memory
ImGui/ImPlot context. GPU availability is not required for these checks;
windowless raster output is also exercised manually through the example recipes.

See the [central methodology](../../../docs/src/methodologies.md#plot-mappings)
for defaults, settings, sampling, normalization, log scales and limitations.

```sh
python3 conformance/verify.py scientific-plots
```
