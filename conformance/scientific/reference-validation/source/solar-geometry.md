# Satellite solar and viewing geometry convention

- Source: Sentinel-5P/TROPOMI KNMI and SRON Level 2 Input Output Data Definition
- Document: S5P-KNMI-L2-0009-SD, issue 18.0.0, 2023-09-01
- URL: https://sentinels.copernicus.eu/documents/d/sentinel/s5p-knmi-l2-0009-sd-s5p_level_2_input_output_data_definition-18-0-0-20230901
- Retrieved: 2026-12-25
- Scope: solar/viewing zenith and azimuth definitions, printed pages 162-163

Solar and viewing angles describe directions at the ground observation on the
reference ellipsoid. Zenith measures departure from the local vertical.
Azimuth increases clockwise from north: east is 90 degrees, south is 180 or
-180 degrees, and west is -90 degrees. The document identifies the same azimuth
convention for OMI and GOME-2 Level 1B. Its radiative-transfer relative-azimuth
convention is distinct from a signed geometric azimuth difference.

H5Jive draws ground-to-Sun and ground-to-satellite vectors using these stored
angles. Its diagram's dAz is the signed geometric difference of their azimuths;
its 3D angle is the angle between the two outward vectors, not a radiative-
transfer scattering angle. Neither is used in scientific retrievals. The
viewing-plane sketch projects the Sun when the vectors are not coplanar and
shows the actual azimuths in a compass. It does not reconstruct the instrument
scanner plane or calculate an ephemeris. Unknown units suppress directions.

This scoped paraphrase records the reference identity and interpretation. The
complete specification remains at the source URL. Cartesian-vector and
projection formulas are independently checked against analytic cardinal cases
and vector dot products in core::satellite::tests.
