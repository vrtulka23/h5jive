# AVUELO independent reading checks

Status: **PASS**

Validated 27 backend/workload/timing series against h5py. Every measured and warmup output matched the reference digest; each series' final result also matched element by element.

Checked 9 coordinate positions against pyproj/PROJ: maximum component error 1.42109e-14 deg; maximum geodesic difference 1.58234e-09 m. Acceptance tolerance: 1e-07 deg.

The value reference shares native HDF5 with the native baseline; PROJ provides an independent coordinate implementation. This checks stored reads and selected center coordinates, rather than CF conformance, RGB rendering, or all footprints. See verification.json for full evidence.
