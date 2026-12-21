# EnMAP Level 1C geometric-correction reference

- Title: EnMAP Ground Segment, Level 1C Processor (Geometric Correction) ATBD
- Document ID: EN-PCV-TN-5006
- Issue: 1.7
- Publication date: 2024-10-07
- Retrieved: 2026-12-21
- Source: https://www.enmap.org/data/doc/EN-PCV-TN-5006_Level_1C_Processor_Geometric_Correction.pdf
- Original PDF SHA-256: aff0c61678a68c63c9009b590f91856af5842ddcef95c271ab60455e8ae29da0
- Relevant location: section 4.5, page 19

This scoped reference pins the source identity and a short excerpt; the full
copyrighted document is available from the source URL and is not redistributed.

> After orthorectification the two image tiles are co-registered

The processor independently orthorectifies the VNIR and SWIR tiles before
combining them into a geometrically consistent spectral product. H5Jive does
not implement those processing steps. Identical product-corner previews do not
establish pixel correspondence between independent sensor images. The scoped
regression therefore rejects cross-detector derived recipes when an EnMAP cube
has no supported map georeference, while retaining same-detector recipes and
registered-grid products. See the central methodology reference in
`docs/src/methodologies.md`.
