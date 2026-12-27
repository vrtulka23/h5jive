#!/usr/bin/env python3
"""AVUELO workflow measurements with isolated Rust workers and independent checks."""
import argparse
import hashlib
import json
import math
import os
import platform
import subprocess
import sys
import time
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
DEFAULT_INPUT = REPO.parent / "mock_datasets/AVUELO/AV320250228t154201_000_L2A_OE_5988d8f5_RFL_ORT_enhanced_v1.nc"
BACKENDS = ("hdf5-metno", "hdf5-pure", "h5jive-data")
CASES = ("avuelo-rgb-bands", "avuelo-spectrum", "avuelo-spatial-window")


def integer_tuple(text, size):
    values = tuple(int(value) for value in text.split(","))
    if len(values) != size or any(value < 0 for value in values):
        raise ValueError(f"expected {size} nonnegative comma-separated indices")
    return values


def make_workloads(shape, bands, pixel, window, band):
    if len(shape) != 3 or any(size <= 0 for size in shape):
        raise ValueError("expected a nonempty [wavelength,northing,easting] cube")
    count, rows, columns = shape
    pixel = pixel if pixel is not None else (rows // 2, columns // 2)
    if len(bands) != 3 or any(index >= count or index < 0 for index in (*bands, band)):
        raise ValueError("selected band is outside the wavelength axis")
    if len(pixel) != 2 or not (0 <= pixel[0] < rows and 0 <= pixel[1] < columns):
        raise ValueError("selected spectrum pixel is outside the source")
    height, width = window
    if not (0 < height <= rows and 0 < width <= columns):
        raise ValueError("window must fit inside the source")
    def selection(start, count):
        return {"start": list(start), "count": list(count)}
    return {
        CASES[0]: {"selections": [selection((index, 0, 0), (1, rows, columns)) for index in bands]},
        CASES[1]: {"selections": [selection((0, *pixel), (count, 1, 1))]},
        CASES[2]: {"selections": [selection((band, (rows-height)//2, (columns-width)//2), (1, height, width))]},
    }


def canonical_array(values):
    import numpy as np
    result = np.array(values, dtype="<f8", order="C", copy=True)
    result[np.isnan(result)] = np.nan
    return result


def special_counts(values, fill):
    import numpy as np
    return {"finite": int(np.isfinite(values).sum()), "nan": int(np.isnan(values).sum()),
            "positive_infinity": int(np.isposinf(values).sum()),
            "negative_infinity": int(np.isneginf(values).sum()),
            "explicit_fill": int((values == fill).sum()) if fill is not None else 0}


def read_selection(dataset, selection):
    slices = tuple(slice(first, first+count) for first, count in zip(selection["start"], selection["count"]))
    return canonical_array(dataset[slices])


def digest_file(path):
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        for block in iter(lambda: handle.read(4*1024*1024), b""):
            digest.update(block)
    return digest.hexdigest()


def references(input_path, args):
    import h5py
    import numpy as np
    import pyproj
    with h5py.File(input_path, "r") as source:
        dataset = source[args.dataset]
        if dataset.dtype.kind != "f" or dataset.dtype.itemsize != 4:
            raise ValueError("this AVUELO contract requires stored float32 reflectance")
        dimensions = [list(axis.values()) for axis in dataset.dims]
        if any(len(axis) != 1 for axis in dimensions):
            raise ValueError("each cube dimension must have exactly one attached coordinate")
        dimension_paths = [axis[0].name for axis in dimensions]
        if [path.rsplit("/", 1)[-1] for path in dimension_paths] != ["wavelength", "northing", "easting"]:
            raise ValueError("expected wavelength, northing, easting dimension order")
        fill_attr = dataset.attrs.get("_FillValue")
        fill = None if fill_attr is None else float(np.asarray(fill_attr, dtype=dataset.dtype).reshape(-1)[0])
        if fill is not None and not math.isfinite(fill):
            raise ValueError("this reference contract requires a finite explicit fill marker")
        workloads = make_workloads(dataset.shape, args.rgb_bands, args.pixel, args.window, args.band)
        for workload in workloads.values():
            digest = hashlib.sha256()
            counts = dict.fromkeys(("finite", "nan", "positive_infinity", "negative_infinity", "explicit_fill"), 0)
            elements = 0
            for selection in workload["selections"]:
                values = read_selection(dataset, selection)
                digest.update(values.tobytes(order="C"))
                elements += values.size
                for key, value in special_counts(values, fill).items():
                    counts[key] += value
            workload.update(sha256_f64le=digest.hexdigest(), counts=counts, elements=elements)
        def text(value):
            return value.decode() if isinstance(value, bytes) else str(value)
        mapping = text(dataset.attrs["grid_mapping"])
        wkt = text(source[mapping].attrs["crs_wkt"])
        crs = pyproj.CRS.from_wkt(wkt)
        if crs.to_epsg() != 32616:
            raise ValueError("this AVUELO coordinate check expects WGS 84 / UTM zone 16N")
        transformer = pyproj.Transformer.from_crs(crs, "EPSG:4326", always_xy=True)
        rows, columns = dataset.shape[1:]
        coordinate_samples = []
        for row in sorted({0, rows//2, rows-1}):
            for column in sorted({0, columns//2, columns-1}):
                x, y = float(source[dimension_paths[2]][column]), float(source[dimension_paths[1]][row])
                longitude, latitude = transformer.transform(x, y, errcheck=True)
                coordinate_samples.append(dict(row=row, column=column, x=x, y=y,
                                               longitude=longitude, latitude=latitude))
        wavelengths = source[dimension_paths[0]][:]
        plan = dict(dataset=args.dataset, shape=list(dataset.shape), fill_value=fill,
                    coordinate_samples=coordinate_samples, workloads=workloads)
        identity = dict(case="avuelo", filename=input_path.name, file_bytes=input_path.stat().st_size,
                        sha256=digest_file(input_path), dataset=args.dataset, shape=list(dataset.shape),
                        stored_type=dataset.dtype.str, chunks=list(dataset.chunks) if dataset.chunks else None,
                        compression=dataset.compression, compression_level=dataset.compression_opts,
                        dimension_paths=dimension_paths,
                        rgb_bands=list(args.rgb_bands), rgb_wavelengths=[float(wavelengths[index]) for index in args.rgb_bands],
                        wavelength_unit=text(source[dimension_paths[0]].attrs.get("units", "")),
                        window_band=args.band, window_wavelength=float(wavelengths[args.band]))
    return plan, identity, dict(h5py=h5py.__version__, h5py_libhdf5=h5py.version.hdf5_version,
                                numpy=np.__version__, pyproj=pyproj.__version__, proj=pyproj.proj_version_str,
                                reference_crs="EPSG:32616", geographic_crs="EPSG:4326",
                                coordinate_tolerance=dict(value=args.coordinate_tolerance, unit="deg"))


def check_values(input_path, dataset_path, workload, output_path):
    import h5py
    import numpy as np
    if output_path.stat().st_size != workload["elements"] * 8:
        raise ValueError("worker value file has an incorrect length")
    with h5py.File(input_path, "r") as source, output_path.open("rb") as handle:
        for selection in workload["selections"]:
            expected = read_selection(source[dataset_path], selection).reshape(-1)
            count = expected.size
            actual = np.fromfile(handle, dtype="<f8", count=count)
            if not np.array_equal(actual, expected, equal_nan=True):
                raise ValueError("worker output failed elementwise h5py comparison")


def check_coordinates(actual, plan, tolerance):
    import pyproj
    if (actual.get("epsg"), actual.get("shape"), actual.get("axis_names")) != (
            32616, plan["shape"], ["wavelength", "northing", "easting"]):
        raise ValueError("H5Jive metadata disagrees with the independent reference")
    expected_points = plan["coordinate_samples"]
    actual_points = actual.get("points", [])
    if len(actual_points) != len(expected_points):
        raise ValueError("coordinate report has missing points")
    geod = pyproj.Geod(ellps="WGS84")
    errors = []
    for reference, observed in zip(expected_points, actual_points):
        if any(observed.get(key) != reference[key] for key in ("row", "column", "x", "y")):
            raise ValueError("coordinate source positions disagree")
        lon, lat = observed.get("longitude"), observed.get("latitude")
        if not isinstance(lon, (float, int)) or not isinstance(lat, (float, int)) or not all(map(math.isfinite, (lon, lat))):
            raise ValueError("nonfinite geographic coordinate")
        error = max(abs(lon-reference["longitude"]), abs(lat-reference["latitude"]))
        if error > tolerance:
            raise ValueError("coordinate error exceeds the declared degree tolerance")
        _, _, distance = geod.inv(reference["longitude"], reference["latitude"], lon, lat)
        errors.append(dict(reference=reference, observed=observed, max_component_error_deg=error,
                           geodesic_error_m=abs(distance)))
    return dict(status="PASS", count=len(errors), max_error_deg=max(point["max_component_error_deg"] for point in errors),
                max_error_m=max(point["geodesic_error_m"] for point in errors), points=errors)


def invoke(worker, input_path, plan_path, flags):
    command = [str(worker), "--input", str(input_path), "--plan", str(plan_path), *flags]
    result = subprocess.run(command, capture_output=True, text=True)
    if result.returncode:
        # Native library errors may contain local paths; keep shared reports portable.
        reason = result.stderr.replace(str(input_path), input_path.name).replace(str(REPO), "<repository>")
        reason = reason.replace(str(Path.home()), "<home>")
        raise RuntimeError(reason.strip()[-2000:] or "worker failed without diagnostics")
    return json.loads(result.stdout)


def command_text(command):
    try:
        result = subprocess.run(command, cwd=REPO, capture_output=True, text=True)
    except OSError:
        return ""
    return result.stdout.strip() if result.returncode == 0 else ""


def environment():
    cpu = command_text(["sysctl", "-n", "machdep.cpu.brand_string"]) if sys.platform == "darwin" else ""
    if sys.platform.startswith("linux"):
        cpu = next((line.split(":", 1)[1].strip() for line in Path("/proc/cpuinfo").read_text().splitlines()
                    if line.startswith("model name")), "")
    return dict(os=sys.platform, arch=platform.machine(), cpu_model=cpu, logical_cpus=os.cpu_count(),
                python=platform.python_version(), rustc=command_text(["rustc", "--version"]),
                commit=command_text(["git", "rev-parse", "HEAD"]),
                tracked_changes=bool(command_text(["git", "diff", "--name-only", "HEAD"])),
                cargo_lock_sha256=digest_file(REPO / "Cargo.lock"))


def save_json(path, value):
    path.write_text(json.dumps(value, indent=2, allow_nan=False) + "\n")


def execute(args):
    input_path = args.input.resolve(strict=True)
    worker = args.worker.resolve(strict=True)
    output = args.output.resolve()
    output.mkdir(parents=True, exist_ok=False)
    plan_path, values_path = output / ".worker-plan.json", output / ".worker-values.f64"
    started = time.time()
    checks, workers, measurements = [], [], []
    try:
        print("Preparing h5py value references and pyproj coordinate references.", flush=True)
        plan, identity, reference_versions = references(input_path, args)
        plan["workloads"] = {case: plan["workloads"][case] for case in args.cases}
        save_json(plan_path, plan)
        coordinates = check_coordinates(invoke(worker, input_path, plan_path, ["--coordinates"]),
                                        plan, args.coordinate_tolerance)
        for case_index, case in enumerate(args.cases):
            workload = plan["workloads"][case]
            for phase in args.phases:
                for cache in args.caches:
                    if (phase, cache) == ("end-to-end", "warm"):
                        continue
                    backends = args.backends[case_index % len(args.backends):] + args.backends[:case_index % len(args.backends)]
                    for backend in backends:
                        print(f"Measuring {case} / {backend} / {phase} / {cache}", flush=True)
                        result = invoke(worker, input_path, plan_path, ["--case", case, "--backend", backend,
                            "--phase", phase, "--cache", cache, "--samples", str(args.samples),
                            "--warmup", str(args.warmup), "--values", str(values_path)])
                        observations = result.pop("observations")
                        if len(observations) != args.samples or {item["sample"] for item in observations} != set(range(args.samples)):
                            raise ValueError("incomplete worker timing series")
                        if result["sha256_f64le"] != workload["sha256_f64le"] or result["counts"] != workload["counts"]:
                            raise ValueError("worker digest or special-value counts disagree")
                        check_values(input_path, args.dataset, workload, values_path)
                        values_path.unlink()
                        workers.append(result)
                        checks.append(dict(case=case, backend=backend, phase=phase, cache=cache,
                                           status="PASS", elements=workload["elements"],
                                           all_sample_digests_match=True, final_sample_elementwise_match=True))
                        for item in observations:
                            measurements.append(dict(item, case=case, backend=backend, phase=phase, cache=cache,
                                elements=workload["elements"], input_bytes=workload["elements"]*4,
                                output_bytes=workload["elements"]*8))
        if identity["sha256"] != digest_file(input_path):
            raise ValueError("input changed while measurements were running")
        for case in args.cases:
            identity_case = dict(identity, case=case, **plan["workloads"][case])
            identity_case.pop("counts")
            identity_case.pop("sha256_f64le")
            # Repeated input identity is small and makes each case self-describing.
            if case == args.cases[0]:
                inputs = []
            inputs.append(identity_case)
        report = dict(schema_version=1, suite="h5jive-avuelo-io-v1", unix_time=int(started), label=args.label,
            environment=environment(), inputs=inputs, measurements=measurements, workers=workers,
            method=dict(samples=args.samples, warmup=args.warmup, backends=args.backends,
                phases=args.phases, caches=args.caches, output_type="f64, stored encoding",
                validation="every warmup/sample canonical f64 digest; final sample elementwise h5py comparison",
                os_cache="uncontrolled; reference reads and preceding workers warm the OS cache",
                chunk_cache="library/application defaults",
                library_isolation="one backend/case/phase/cache series per subprocess; shared source opened read-only",
                read="file and direct-library dataset setup excluded; allocations/conversion and H5Jive path lookup included",
                end_to_end="open, dataset lookup, read; H5Jive also discovers the tree",
                close_and_output_deallocation="excluded", backend_order="rotated between workloads; series run serially",
                memory="worker lifetime peak RSS, not incremental read allocation or GUI memory; unavailable on unsupported platforms"))
        verification = dict(schema_version=1, status="PASS", input=identity, references=reference_versions,
            scope="stored-value read equivalence and sampled UTM inverse transforms; no CF certification, RGB stretch, footprint or GUI validation",
            value_reference_independence="h5py is a separate binding/application path and uses native HDF5; projection reference is PROJ, separate from H5Jive's implementation",
            value_contract="little-endian f64, NaN payloads normalized; signed zero and infinities retained; no CF decoding or automatic missing-value filtering",
            fill_count_policy="finite explicit _FillValue cast to stored float32; other CF/default validity rules are outside scope",
            workload_references=plan["workloads"], worker_checks=checks, coordinates=coordinates)
        save_json(output / "raw.json", report)
        save_json(output / "verification.json", verification)
        (output / "Cargo.lock").write_bytes((REPO / "Cargo.lock").read_bytes())
        (output / "verification.md").write_text(
            "# AVUELO independent reading checks\n\nStatus: **PASS**\n\n"
            f"Validated {len(checks)} backend/workload/timing series against h5py. Every measured and warmup "
            "output matched the reference digest; each series' final result also matched element by element.\n\n"
            f"Checked {coordinates['count']} coordinate positions against pyproj/PROJ: maximum component error "
            f"{coordinates['max_error_deg']:.6g} deg; maximum geodesic difference {coordinates['max_error_m']:.6g} m. "
            f"Acceptance tolerance: {args.coordinate_tolerance:g} deg.\n\n"
            "The value reference shares native HDF5 with the native baseline; PROJ provides an independent "
            "coordinate implementation. This checks stored reads and selected center coordinates, "
            "rather than CF conformance, RGB rendering, or all footprints. See verification.json for full evidence.\n")
    except Exception as error:
        reason=str(error).replace(str(input_path),input_path.name).replace(str(REPO),"<repository>")
        reason=reason.replace(str(Path.home()),"<home>")
        save_json(output / "verification.json", dict(schema_version=1, status="FAIL", error=reason, worker_checks=checks))
        raise
    finally:
        values_path.unlink(missing_ok=True)
        plan_path.unlink(missing_ok=True)
    print("Saved AVUELO measurements and independent verification report.", flush=True)


def parse_args(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--input", type=Path, default=DEFAULT_INPUT)
    parser.add_argument("--dataset", default="/reflectance")
    parser.add_argument("--worker", type=Path)
    parser.add_argument("--output", type=Path)
    parser.add_argument("--case", action="append", dest="cases", choices=CASES)
    parser.add_argument("--list", action="store_true")
    parser.add_argument("--samples", type=int, default=20)
    parser.add_argument("--warmup", type=int, default=3)
    parser.add_argument("--backend", choices=BACKENDS, action="append", dest="backends")
    parser.add_argument("--phase", default="read,end-to-end")
    parser.add_argument("--cache", default="fresh")
    parser.add_argument("--label", default="")
    parser.add_argument("--rgb-bands", default="37,23,14")
    parser.add_argument("--band", type=int, default=23)
    parser.add_argument("--pixel", help="row,column; default: center")
    parser.add_argument("--window", default="256,256", help="height,width; default: 256,256")
    parser.add_argument("--coordinate-tolerance", type=float, default=1e-7, help="maximum longitude/latitude error in degrees")
    args = parser.parse_args(argv)
    if args.list:
        return args
    if args.output is None or args.worker is None:
        parser.error("--output and --worker are required")
    args.cases = args.cases or list(CASES)
    args.backends = args.backends or list(BACKENDS)
    args.phases = args.phase.split(",")
    args.caches = args.cache.split(",")
    for values, allowed in [(args.cases, CASES), (args.backends, BACKENDS),
                            (args.phases, ("read", "end-to-end")), (args.caches, ("fresh", "warm"))]:
        if len(set(values)) != len(values) or any(value not in allowed for value in values):
            parser.error("unknown or duplicate selection")
    if args.samples < 1 or args.warmup < 0 or not math.isfinite(args.coordinate_tolerance) or args.coordinate_tolerance <= 0:
        parser.error("samples/tolerance must be positive and warmup nonnegative")
    if args.phases == ["end-to-end"] and args.caches == ["warm"]:
        parser.error("end-to-end always uses fresh readers")
    try:
        args.rgb_bands = integer_tuple(args.rgb_bands, 3)
        args.pixel = integer_tuple(args.pixel, 2) if args.pixel else None
        args.window = integer_tuple(args.window, 2)
    except ValueError as error:
        parser.error(str(error))
    return args


if __name__ == "__main__":
    arguments = parse_args()
    if arguments.list:
        print("\n".join(CASES))
    else:
        try:
            execute(arguments)
        except Exception as error:
            message = str(error).replace(str(Path.home()), "<home>")
            print(f"AVUELO benchmark failed: {message}", file=sys.stderr)
            raise SystemExit(1)
