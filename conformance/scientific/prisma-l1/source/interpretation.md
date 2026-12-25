# PRISMA L1 interpretation references

Pinned scope: H5Jive PRISMA L1 reader contract 1, reference snapshot 2026-12-25.
This is a factual summary, not a copy of the full product specification.

CNR-IREA prismaread 1.0.0 (rdrr build 2022-02-15), pr_create_vnir.R, pr_create_swir.R, pr_create_pan.R,
pr_get_geoloc.R and pr_convert.R, web documentation snapshot:
https://rdrr.io/github/IREA-CNR-MI/prismaread/src/R/pr_create_vnir.R
https://rdrr.io/github/IREA-CNR-MI/prismaread/src/R/pr_create_swir.R
https://rdrr.io/github/IREA-CNR-MI/prismaread/src/R/pr_get_geoloc.R
https://rdrr.io/github/IREA-CNR-MI/prismaread/src/R/pr_create_pan.R
https://rdrr.io/github/IREA-CNR-MI/prismaread/src/R/pr_convert.R

For L1, root ScaleFactor and Offset metadata decode spectral and PAN samples
as DN / ScaleFactor - Offset. Spectral centers are supplied in nm; slots with
zero wavelength are unacquired. Wavelength sorting must carry the samples and
FWHM together. L1 geolocation uses the supplied detector-specific VNIR/SWIR
latitude/longitude fields, or PAN fields for the panchromatic image. No L2
coordinate substitution is part of H5Jive's reader.

CNR-IREA prismaread, output format/naming, web snapshot:
https://irea-cnr-mi.github.io/prismaread/articles/Output-Format-and-Naming.html
L1 physical radiance units are W/m^2/sr/um.

EnMAP-Box 3.14 documentation, Import PRISMA L1 product:
https://enmap-box.readthedocs.io/en/latest/usr_section/usr_manual/processing_algorithms/import_data/import_prisma_l1_product.html

The HE5 product contains hyperspectral cubes, a PAN image, quality/error
arrays, and geolocation fields. Spectral cubes and their error matrices need
an interleave permutation for band-first visualization. H5Jive preserves the
native rows and samples and does not adopt the converter's reprojection.

Reference implementations describe additional optional processing. This catalog
covers only the explicitly implemented native L1 workflow, not official ASI
certification, all HDF-EOS variants, atmospheric correction or registration.
