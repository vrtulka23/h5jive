# Native PRISMA L1 workflow

This is a scoped scientific reader contract, not certification against the full
ASI product specification or all HDF-EOS5 files. See [requirements](requirements.json)
and the [central methodology](../../../docs/src/methodologies.md#prisma-l1-products).

Supported: direct HE5 and single-product ZIP, HCO/HRC VNIR/SWIR and PCO/PRC PAN,
bounded band-first views, ascending acquired wavelengths with original indices,
root L1 calibration, original stored-space validity and detector-specific native
coordinate centers and optional estimated shared-corner bounds. Original HDF-EOS objects remain accessible.

Not implemented: L2 calibration, GLT/bowtie reprojection, spatial or spectral
interpolation, VNIR/SWIR joining, pan sharpening, atmospheric correction,
automatic quality-code masking, instrument field-of-view reconstruction or satellite/Sun geometry. Estimated
center-grid bounds are a separate, explicitly configured method, not measured
instrument footprints. Different detectors cannot share RGB channels unless their complete
native coordinate arrays agree. Spectrum CSV band numbers index the normalized
source view; its source_band vector records original HE5 band numbers.

Named asymmetric synthetic fixtures provide mandatory evidence, including
nonzero offsets, valid zero, missing markers, independent detector grids,
text and exact wide-integer validity on the raw hierarchy, ZIP equivalence,
cache lifetime/invalidation, inherited HDF5 chunk-cache budgets, options and native spectrum extraction.
H5JIVE_PRISMA_TEST_PRODUCT optionally exercises local real-product windows;
it is supplemental and is not the catalog's mandatory evidence.

Run `python3 conformance/verify.py scientific-prisma-l1` and
`python3 -m unittest discover -s conformance/tests -v`.

The optional ignored `benchmark_prisma_rgb_overview_and_map` exercises full
65,536-pixel stretch, 512-square RGB and map-preview reads on a local HE5/ZIP.
Its timings are supplemental performance observations, not a CI speed threshold.
