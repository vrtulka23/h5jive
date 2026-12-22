# EnMAP product quantities and encoding reference

- Source: EnMAP HSI Level 1 / Level 2 Product Specification Document
- Document: EN-PCV-ICD-2009-2, issue 1.9, 2024-10-04
- URL: https://www.enmap.org/data/doc/EN-PCV-ICD-2009-2_HSI_Product_Specification_Level1_Level2.pdf
- Retrieved: 2026-12-22
- Scope: section 4, Table 4-1 (page 14), and bandCharacterisation (pages 26-27)

> The spectral images contain scaled pixel values

L1B and L1C represent at-sensor radiance with physical units W/m^2/sr/nm.
L2A reflectance is an absolute, dimensionless quantity. Band metadata provides
the gain and offset required to interpret the scaled pixels; background pixels
are identified separately. H5Jive retains those stored markers and the original
dataset paths. Product labels describe the supplied quantity and processing
level; they do not imply that H5Jive performs geometric or atmospheric correction.

This scoped reference records the source identity and a short excerpt. The
copyrighted full specification is available at the source URL.
