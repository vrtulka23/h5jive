"""NumPy expectations from separately generated native ENVI samples."""
import csv
import json
import os
import sys
import numpy as np
from common import Check, ROOT, array_check, execute, sha256, summary

FIXTURES = ["native_pixel_spectra", "native_area_spectra", "spectrum_csv"]


def fixture(directory):
    columns = 16403  # Cross the spectrum reader's bounded-I/O boundary.
    values = (np.arange(5 * 2 * columns, dtype=np.float64).reshape(5, 2, columns) % 211) / 8
    values[0, 1, 17] = 0.5  # Valid physical value collides with stored -999 marker.
    values[1, 0, ::7] = -999
    values[2] = -999
    values[3, 0, ::11] = np.nan
    values[4, 0, ::13] = np.inf
    values[4, 1, ::17] = -np.inf
    gains = np.array([2, .125, 1, -3, .5])
    offsets = np.array([-1000, 1, 0, 20, -2])
    path = directory / "independent.bsq"
    values.astype("<f8").tofile(path)
    path.with_suffix(".hdr").write_text(f"ENVI\nsamples = {columns}\nlines = 2\nbands = 5\ndata type = 5\ninterleave = bsq\nbyte order = 0\ndata ignore value = -999\nwavelength = {{0.45,0.55,0.65,0.85,1.6}}\nwavelength units = um\ndata gain values = {{2,0.125,1,-3,0.5}}\ndata offset values = {{-1000,1,0,20,-2}}\n")
    selections = [dict(bounds=b, encoding=e) for b in [[1,2,17,18], [0,2,0,columns], [0,1,16380,columns]] for e in ["physical", "stored"]]
    return path, values, gains, offsets, selections


def expected(values, gains, offsets, selection):
    r0, r1, c0, c1 = selection["bounds"]
    v = values[:, r0:r1, c0:c1]
    mask = (v == -999) | ~np.isfinite(v)
    if selection["encoding"] == "physical":
        v = v * gains[:,None,None] + offsets[:,None,None]
    masked = np.ma.array(v, mask=mask)
    counts = masked.count(axis=(1,2))
    means = masked.mean(axis=(1,2))
    return [None if np.ma.is_masked(v) else float(v) for v in means], counts.tolist()


def verify(results, directory, values, gains, offsets, selections):
    checks = {name: Check() for name in FIXTURES}
    if len(results) != len(selections):
        raise ValueError("Spectrum reader returned incomplete evidence")
    for i, (result, selection) in enumerate(zip(results, selections)):
        name = "native_pixel_spectra" if selection["bounds"] == [1,2,17,18] else "native_area_spectra"
        c = checks[name]
        curves = result["curves"]
        c.check(f"selection {i}: exactly one native source", len(curves) == 1)
        means, counts = expected(values, gains, offsets, selection)
        curve = curves[0]
        array_check(c, f"selection {i}: wavelengths in nm", curve["wavelengths"], [450,550,650,850,1600])
        c.check(f"selection {i}: exact per-band valid counts", curve["counts"] == counts)
        array_check(c, f"selection {i}: masked native means", curve["values"], means)
        rows = list(csv.DictReader((directory / f"spectrum.{i}.csv").open()))
        csv_check = checks["spectrum_csv"]
        csv_check.check(f"selection {i}: complete CSV and encoding", len(rows) == 5 and all(r["encoding"] == selection["encoding"] for r in rows))
        csv_check.check(f"selection {i}: native band indices", [int(r["band"]) for r in rows] == list(range(5)))
        csv_check.check(f"selection {i}: CSV counts", [int(r["valid_count"]) for r in rows] == counts)
        array_check(csv_check, f"selection {i}: CSV wavelengths", [float(r["wavelength_nm"]) for r in rows], [450,550,650,850,1600])
        array_check(csv_check, f"selection {i}: CSV values", [float(r["value"]) if r["value"] else None for r in rows], means)
    return checks


def run(_reader, directory, _args):
    path, values, gains, offsets, selections = fixture(directory)
    before = sha256(path)
    plan = dict(input=str(path), path="/independent/data", output=str(directory / "spectrum.json"), selections=selections)
    plan_path = directory / "spectrum-plan.json"
    plan_path.write_text(json.dumps(plan))
    env = dict(os.environ, H5JIVE_NUMPY_SPECTRUM_PLAN=str(plan_path))
    test = "core::independent_spectrum_reference::export_numpy_spectrum_evidence"
    output = execute(["cargo", "test", "--locked", "-p", "h5jive", test, "--", "--exact", "--ignored", "--test-threads=1"], env=env, log=directory / "spectrum-reader.log")
    if f"test {test} ... ok" not in output:
        raise ValueError("Native spectrum exporter test did not actually execute")
    actual = json.loads((directory / "spectrum.json").read_text())["results"]
    checks = verify(actual, directory, values, gains, offsets, selections)
    checks["native_pixel_spectra"].check("source bytes unchanged", before == sha256(path))
    return summary("numpy-spectrum-json", {"python":sys.version.split()[0], "numpy":np.__version__}, checks,
                   scope="Actual core native pixel/area reads and public CSV export; per-band masks and ENVI calibration; no geographic picking or area-weighted means claim.")
