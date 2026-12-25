#!/usr/bin/env python3
"""Independently validate H5Jive statistics and real-product subset exports.

The script uses committed real products, asks H5Jive to produce statistics and
exports, and recomputes reference values from ncdump output with Python's
standard library. It does not call H5Jive code to calculate expected results.
"""
import argparse
import datetime
import hashlib
import json
import math
import os
from pathlib import Path
import platform
import re
import shlex
import shutil
import struct
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[3]
ERA5 = ROOT / "examples" / "plugins" / "spatiotemporal_subset" / "era5" / "ERA5_2026_04.nc"
GRIDMET = ROOT / "examples" / "climate" / "tmmn_2025.nc"
TOOLS = ("ncdump", "nc-config")
FIXTURES = [
    "provenance",
    "era5_statistics",
    "gridmet_statistics",
    "era5_native",
    "era5_series",
    "era5_mosaic",
    "gridmet_native",
    "packed_coordinate_mosaic",
    "packed_mask_arithmetic",
]


class Check:
    def __init__(self):
        self.assertions = []
        self.failures = []

    def check(self, name, condition, detail=""):
        passed = bool(condition)
        entry = {"name": name, "passed": passed}
        if detail:
            entry["detail"] = detail
        self.assertions.append(entry)
        if not passed:
            self.failures.append({"name": name, "detail": detail or "assertion failed"})

    def result(self):
        return {
            "passed": not self.failures,
            "possible_points": len(self.assertions),
            "assertions": self.assertions,
            "unexpected_failures": self.failures,
            "allowed_limitations": [],
            "skipped_checks": [],
        }


def find_tool(name):
    found = shutil.which(name)
    if not found:
        raise RuntimeError(f"Required command-line tool not found on PATH: {name}")
    return Path(found)


def invoke(argv, log_path=None):
    command = [str(argument) for argument in argv]
    completed = subprocess.run(
        command,
        cwd=ROOT,
        capture_output=True,
        text=True,
        check=False,
    )
    if log_path is not None:
        with log_path.open("a", encoding="utf-8") as stream:
            stream.write(f"$ {shlex.join(command)}\n")
            stream.write(f"[exit {completed.returncode}]\n")
            if completed.stdout:
                stream.write("--- stdout ---\n" + completed.stdout + "\n")
            if completed.stderr:
                stream.write("--- stderr ---\n" + completed.stderr + "\n")
    return completed


def ncdump(tools, args, log_path=None, required=True):
    completed = invoke([tools["ncdump"], *args], log_path)
    if required and completed.returncode != 0:
        raise RuntimeError(
            f"ncdump {' '.join(args)} exited {completed.returncode}: "
            f"{completed.stderr or completed.stdout}"
        )
    return completed.stdout


def identify_tools(report_dir):
    paths = {name: find_tool(name) for name in TOOLS}
    completed = invoke([paths["nc-config"], "--version"])
    version = (completed.stdout or completed.stderr).strip().splitlines()
    if completed.returncode != 0 or not version:
        raise RuntimeError("Unable to read nc-config --version")
    netcdf_version = version[0].strip()
    identity = {
        "package": "H5Jive independent real-product verifier",
        "version": "1.0",
        "python": platform.python_version(),
        "tools": {
            "ncdump": f"{paths['ncdump']} (netCDF {netcdf_version})",
            "nc-config": f"{paths['nc-config']} ({netcdf_version})",
        },
    }
    (report_dir / "tool_versions.txt").write_text(
        f"python {platform.python_version()}\n"
        f"ncdump {paths['ncdump']}\n"
        f"nc-config {netcdf_version}\n",
        encoding="utf-8",
    )
    return paths, identity


def parse_attribute(raw):
    raw = raw.strip()
    if raw.startswith('"') and raw.endswith('"'):
        try:
            return json.loads(raw)
        except json.JSONDecodeError:
            return raw[1:-1].replace('\\"', '"').replace("\\\\", "\\")
    cleaned = re.sub(r"(?:[fF]|[uU]?[sS]|[uU]?[lL]{1,2})$", "", raw)
    if cleaned.lower() == "nan":
        return float("nan")
    if cleaned.lower() in {"inf", "+inf", "infinity", "+infinity"}:
        return float("inf")
    if cleaned.lower() in {"-inf", "-infinity"}:
        return float("-inf")
    try:
        return int(cleaned) if re.fullmatch(r"[+-]?\d+", cleaned) else float(cleaned)
    except ValueError:
        return raw


def parse_header(text):
    root_text = re.split(r"(?m)^group:", text, maxsplit=1)[0]
    dimensions = {}
    for match in re.finditer(r"(?m)^\s*(\w+)\s*=\s*(\d+)\s*;", text):
        dimensions[match.group(1)] = int(match.group(2))
    variables = {}
    scalars = set()
    for match in re.finditer(
        r"(?m)^\s*[A-Za-z_][\w ]*?\s+([A-Za-z_]\w*)\s*\(([^)]*)\)\s*;",
        text,
    ):
        variables[match.group(1)] = [
            part.strip() for part in match.group(2).split(",") if part.strip()
        ]
    for match in re.finditer(r"(?m)^\s*[A-Za-z_][\w ]*?\s+([A-Za-z_]\w*)\s*;", text):
        scalars.add(match.group(1))
    global_attributes = {}
    for match in re.finditer(r"(?m)^\s*(?:string\s+)?:([^ =]+)\s*=\s*(.*?)\s*;", root_text):
        global_attributes[match.group(1)] = parse_attribute(match.group(2))
    variable_attributes = {}
    for match in re.finditer(r"(?m)^\s*(?:string\s+)?([A-Za-z_]\w*):([^ =]+)\s*=\s*(.*?)\s*;", text):
        variable_attributes.setdefault(match.group(1), {})[match.group(2)] = (
            parse_attribute(match.group(3))
        )
    return {
        "dimensions": dimensions,
        "variables": variables,
        "scalars": scalars,
        "global_attributes": global_attributes,
        "variable_attributes": variable_attributes,
    }


def placeholder_standard_name_variables(header):
    return sorted(
        name
        for name, attributes in header["variable_attributes"].items()
        if isinstance(attributes.get("standard_name"), str)
        and attributes["standard_name"].strip().lower() in {"", "unknown"}
    )


def ncdump_values(tools, path, variable, log_path=None):
    output = ncdump(
        tools, ["-p", "9,17", "-v", variable, str(path)], log_path=log_path
    )
    if "data:" not in output:
        raise RuntimeError(f"ncdump produced no data section for {variable} in {path}")
    data = output.split("data:", 1)[1]
    name = variable.rsplit("/", 1)[-1]
    match = re.search(
        r"(?m)^\s*" + re.escape(name) + r"\s*=\s*(.*?);",
        data,
        re.DOTALL,
    )
    if not match:
        raise RuntimeError(f"ncdump did not report values for {variable} in {path}")
    tokens = [token.strip() for token in match.group(1).split(",")]
    tokens = [token for token in tokens if token]
    values = []
    for token in tokens:
        if token in {"_", "NaN", "nan"}:
            values.append(None)
            continue
        cleaned = re.sub(r"(?:[fF]|[uU]?[sS]|[uU]?[lL]{1,2})$", "", token)
        try:
            values.append(float(cleaned))
        except ValueError as error:
            raise RuntimeError(f"Unexpected ncdump token {token!r} in {path}") from error
    return values


def close(left, right, relative=1e-10, absolute=1e-12):
    if left is None or right is None:
        return left is right
    if not math.isfinite(left) or not math.isfinite(right):
        return left == right
    return math.isclose(left, right, rel_tol=relative, abs_tol=absolute)


def float32_roundtrip(value):
    if value is None:
        return None
    return struct.unpack("<f", struct.pack("<f", value))[0]


def reference_statistics(values):
    finite = [value for value in values if value is not None and math.isfinite(value)]
    count = len(finite)
    positive = sum(1 for value in finite if value > 0.0)
    negative = sum(1 for value in finite if value < 0.0)
    zero = count - positive - negative
    mean = math.fsum(finite) / count
    variance = math.fsum((value - mean) ** 2 for value in finite) / count
    ordered = sorted(finite)

    def quantile(fraction):
        position = fraction * (count - 1)
        lower = math.floor(position)
        upper = math.ceil(position)
        if lower == upper:
            return ordered[lower]
        return ordered[lower] + (ordered[upper] - ordered[lower]) * (position - lower)

    first = quantile(0.25)
    median = quantile(0.5)
    third = quantile(0.75)
    span = third - first
    lower_fence = first - 1.5 * span
    upper_fence = third + 1.5 * span
    outliers = sum(
        1 for value in finite if value < lower_fence or value > upper_fence
    )
    return {
        "valid": count,
        "positive": positive,
        "zero": zero,
        "negative": negative,
        "nan": sum(1 for value in values if value is not None and math.isnan(value)),
        "positive_infinity": sum(
            1 for value in values if value == float("inf")
        ),
        "negative_infinity": sum(
            1 for value in values if value == float("-inf")
        ),
        "fill": sum(1 for value in values if value is None),
        "min": ordered[0],
        "max": ordered[-1],
        "mean": mean,
        "variance": variance,
        "standard_deviation": math.sqrt(variance),
        "median": median,
        "first_quartile": first,
        "third_quartile": third,
        "outliers": outliers,
        "approximate_quartiles": False,
        "approximate_outliers": False,
    }


def compare_statistics(check, prefix, actual, expected, relative=1e-9, absolute=1e-10):
    for name in [
        "valid",
        "positive",
        "zero",
        "negative",
        "nan",
        "positive_infinity",
        "negative_infinity",
        "fill",
        "outliers",
    ]:
        check.check(
            f"{prefix} {name}",
            actual.get(name) == expected.get(name),
            f"actual={actual.get(name)!r} expected={expected.get(name)!r}",
        )
    for name in [
        "min",
        "max",
        "mean",
        "variance",
        "standard_deviation",
        "median",
        "first_quartile",
        "third_quartile",
    ]:
        check.check(
            f"{prefix} {name}",
            close(actual.get(name), expected.get(name), relative, absolute),
            f"actual={actual.get(name)!r} expected={expected.get(name)!r}",
        )
    check.check(
        f"{prefix} exact flags",
        actual.get("approximate_quartiles") is False
        and actual.get("approximate_outliers") is False,
        f"actual={actual.get('approximate_quartiles')!r}/{actual.get('approximate_outliers')!r}",
    )


def compare_values(check, name, actual, expected, relative=1e-12, absolute=1e-12):
    check.check(
        f"{name} length",
        len(actual) == len(expected),
        f"actual={len(actual)} expected={len(expected)}",
    )
    if len(actual) != len(expected):
        return
    mismatches = []
    for index, (left, right) in enumerate(zip(actual, expected)):
        if right is None:
            if left is not None:
                mismatches.append((index, left, None))
        elif left is None or not close(left, right, relative, absolute):
            mismatches.append((index, left, right))
        if len(mismatches) >= 3:
            break
    check.check(f"{name} values", not mismatches, f"first mismatches={mismatches}")


def flatten_selection(values, shape, time_indices, row_indices, column_indices):
    _, rows, columns = shape
    result = []
    for time in time_indices:
        for row in row_indices:
            base = (time * rows + row) * columns
            for column in column_indices:
                result.append(values[base + column])
    return result


def epoch(day):
    return datetime.datetime(
        day.year, day.month, day.day, tzinfo=datetime.timezone.utc
    ).timestamp()


def grid_indices(coordinates, lower, upper):
    return [index for index, value in enumerate(coordinates) if lower <= value <= upper]


def decode_gridmet(values, attributes):
    scale = attributes.get("scale_factor", 1.0)
    offset = attributes.get("add_offset", 0.0)
    markers = set()
    for name in ["_FillValue", "missing_value"]:
        marker = attributes.get(name)
        if isinstance(marker, float) and math.isfinite(marker):
            markers.add(marker)
    decoded = []
    for value in values:
        if value is None or value in markers:
            decoded.append(None)
        else:
            decoded.append(value * scale + offset)
    return decoded


def workspace_version():
    text = (ROOT / "Cargo.toml").read_text(encoding="utf-8")
    match = re.search(
        r"\[workspace\.package\].*?version\s*=\s*\"([^\"]+)\"", text, re.DOTALL
    )
    if not match:
        raise RuntimeError("Unable to read workspace package version from Cargo.toml")
    return match.group(1)


def requested_variable_metadata(header, name):
    dimensions = header["variables"].get(name)
    if dimensions is None:
        raise ValueError(f"Source variable {name} is missing from ncdump header")
    shape = ",".join(
        str(header["dimensions"][dimension]) for dimension in dimensions
    )
    time = None
    for dimension in dimensions:
        units = header["variable_attributes"].get(dimension, {}).get("units", "")
        if isinstance(units, str) and " since " in units:
            time = dimension
            break
    return shape, time or ""


def generate_h5jive_outputs(output_dir):
    cargo = os.environ.get("CARGO", "cargo")
    completed = invoke(
        [
            cargo,
            "run",
            "--locked",
            "-p",
            "h5jive-data",
            "--example",
            "real_product_reference",
            "--",
            str(output_dir),
        ]
    )
    if completed.returncode != 0:
        raise RuntimeError(
            "Real-product H5Jive runner failed:\n"
            + completed.stdout
            + completed.stderr
        )
    return json.loads((output_dir / "h5jive_results.json").read_text(encoding="utf-8"))


def verify_provenance(
    check, tools, outputs, results, source_paths, source_headers, report_dir
):
    version = workspace_version()
    source_metadata = {
        label: {
            "path": str(path.resolve()),
            "sha256": hashlib.sha256(path.read_bytes()).hexdigest(),
            "size": float(path.stat().st_size),
            "variables": ["u10", "v10"] if label == "era5" else ["air_temperature"],
            "header": source_headers[label],
            "from": "2026-04-02" if label == "era5" else "2025-01-01",
            "through": "2025-01-02" if label == "gridmet" else None,
            "bounds": (
                (114.0, 116.0, 21.0, 24.0)
                if label == "era5"
                else (-105.0, -104.0, 40.0, 41.0)
            ),
        }
        for label, path in source_paths.items()
    }
    source_metadata["era5"]["through"] = "2026-04-02"
    expected_modes = {
        "era5_native": ("native", "era5", "2026-04-02"),
        "era5_series": ("time_series", "era5", "2026-04-02"),
        "era5_mosaic": ("mosaic", "era5", "2026-04-03"),
        "gridmet_native": ("native", "gridmet", "2025-01-02"),
    }
    timestamp_pattern = re.compile(
        r"^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}\.\d{3}Z$"
    )
    revision_pattern = re.compile(r"^(?:[0-9a-f]{40}(?:-dirty)?|unknown)$")
    headers = {}
    for key, filename in results["outputs"].items():
        path = outputs / filename
        header_text = ncdump(
            tools,
            ["-h", str(path)],
            log_path=report_dir / f"{key}.ncdump.txt",
        )
        headers[key] = parse_header(header_text)
        attributes = headers[key]["global_attributes"]
        mode, source_label, through_date = expected_modes[key]
        source = source_metadata[source_label]
        prefix = f"provenance {key}"
        check.check(
            f"{prefix} Conventions",
            attributes.get("Conventions") == "CF-1.13",
            repr(attributes.get("Conventions")),
        )
        check.check(
            f"{prefix} version",
            attributes.get("H5Jive_version") == version,
            f"actual={attributes.get('H5Jive_version')!r} expected={version!r}",
        )
        check.check(
            f"{prefix} source revision",
            isinstance(attributes.get("H5Jive_source_revision"), str)
            and revision_pattern.match(attributes["H5Jive_source_revision"]) is not None,
            repr(attributes.get("H5Jive_source_revision")),
        )
        timestamp = attributes.get("H5Jive_export_timestamp")
        check.check(
            f"{prefix} timestamp",
            isinstance(timestamp, str)
            and timestamp_pattern.match(timestamp) is not None
            and int(timestamp[:4]) >= 2024,
            repr(timestamp),
        )
        check.check(
            f"{prefix} mode",
            attributes.get("H5Jive_export_mode") == mode,
            repr(attributes.get("H5Jive_export_mode")),
        )
        west, east, south, north = source["bounds"]
        for name, expected in [
            ("H5Jive_selection_bounds_west", west),
            ("H5Jive_selection_bounds_east", east),
            ("H5Jive_selection_bounds_south", south),
            ("H5Jive_selection_bounds_north", north),
            ("H5Jive_source_count", 1.0),
            ("H5Jive_products_exported", 1.0),
        ]:
            check.check(
                f"{prefix} {name}",
                close(attributes.get(name), expected, 0.0, 0.0),
                f"actual={attributes.get(name)!r} expected={expected!r}",
            )
        check.check(
            f"{prefix} from date",
            attributes.get("H5Jive_selection_from_date") == source["from"],
            repr(attributes.get("H5Jive_selection_from_date")),
        )
        check.check(
            f"{prefix} through date",
            attributes.get("H5Jive_selection_through_date") == through_date,
            repr(attributes.get("H5Jive_selection_through_date")),
        )
        check.check(
            f"{prefix} scan filter",
            attributes.get("H5Jive_selection_scan_filter") == "both",
            repr(attributes.get("H5Jive_selection_scan_filter")),
        )
        check.check(
            f"{prefix} geolocation rules",
            attributes.get("H5Jive_geolocation_rules") == "[]",
            repr(attributes.get("H5Jive_geolocation_rules")),
        )
        check.check(
            f"{prefix} source path",
            attributes.get("H5Jive_source_0000_path") == source["path"],
            f"actual={attributes.get('H5Jive_source_0000_path')!r} expected={source['path']!r}",
        )
        check.check(
            f"{prefix} source sha256",
            attributes.get("H5Jive_source_0000_sha256") == source["sha256"],
            repr(attributes.get("H5Jive_source_0000_sha256")),
        )
        check.check(
            f"{prefix} source size",
            close(attributes.get("H5Jive_source_0000_size_bytes"), source["size"], 0.0, 0.0),
            repr(attributes.get("H5Jive_source_0000_size_bytes")),
        )
        check.check(
            f"{prefix} requested variable count",
            close(
                attributes.get("H5Jive_requested_variable_count"),
                float(len(source["variables"])),
                0.0,
                0.0,
            ),
            repr(attributes.get("H5Jive_requested_variable_count")),
        )
        for index, variable in enumerate(source["variables"]):
            expected_shape, expected_time = requested_variable_metadata(
                source["header"], variable
            )
            check.check(
                f"{prefix} requested variable {index} path",
                attributes.get(f"H5Jive_requested_variable_{index:04}_path") == variable,
                repr(attributes.get(f"H5Jive_requested_variable_{index:04}_path")),
            )
            check.check(
                f"{prefix} requested variable {index} shape",
                attributes.get(f"H5Jive_requested_variable_{index:04}_shape")
                == expected_shape,
                repr(attributes.get(f"H5Jive_requested_variable_{index:04}_shape")),
            )
            check.check(
                f"{prefix} requested variable {index} time",
                attributes.get(f"H5Jive_requested_variable_{index:04}_time")
                == expected_time,
                repr(attributes.get(f"H5Jive_requested_variable_{index:04}_time")),
            )
        history = attributes.get("history", "")
        check.check(
            f"{prefix} history",
            all(token in history for token in [timestamp or "", version, mode, "H5Jive"]),
            repr(history),
        )
        if mode == "time_series":
            check.check(
                f"{prefix} series group",
                attributes.get("H5Jive_series_group") == "combined",
                repr(attributes.get("H5Jive_series_group")),
            )
            check.check(
                f"{prefix} series dimension",
                attributes.get("H5Jive_series_dimension") == "product",
                repr(attributes.get("H5Jive_series_dimension")),
            )
        if mode == "mosaic":
            check.check(
                f"{prefix} mosaic method",
                attributes.get("H5Jive_mosaic_method") == "mean",
                repr(attributes.get("H5Jive_mosaic_method")),
            )
            check.check(
                f"{prefix} mosaic sampling",
                attributes.get("H5Jive_mosaic_sampling") == "center",
                repr(attributes.get("H5Jive_mosaic_sampling")),
            )
            check.check(
                f"{prefix} mosaic resolution",
                close(attributes.get("H5Jive_mosaic_resolution"), 0.5, 0.0, 0.0),
                repr(attributes.get("H5Jive_mosaic_resolution")),
            )
            check.check(
                f"{prefix} mosaic channel selection",
                attributes.get("H5Jive_mosaic_channel_selection") == "all",
                repr(attributes.get("H5Jive_mosaic_channel_selection")),
            )
    return headers


def verify_scientific_counterexamples(checks, tools, output_dir, report_dir):
    check = checks["packed_coordinate_mosaic"]
    output = output_dir / "packed_grid_mosaic.nc"
    compare_values(check, "decoded grid occupies every half-degree output cell",
                   ncdump_values(tools, output, "values", report_dir / "packed_grid.ncdump.txt"),
                   [10, 10, 20, 20] * 2 + [30, 30, 40, 40] * 2)
    compare_values(check, "per-cell contribution counts",
                   ncdump_values(tools, output, "values_count"), [1] * 16)
    compare_values(check, "physical latitude centers", ncdump_values(tools, output, "latitude"),
                   [0.25, 0.75, 1.25, 1.75])
    compare_values(check, "physical longitude centers", ncdump_values(tools, output, "longitude"),
                   [0.75, 1.25, 1.75, 2.25])
    header = parse_header(ncdump(tools, ["-h", str(output)]))
    check.check("actual spherical weighting is recorded",
                "unit-sphere" in header["global_attributes"].get("H5Jive_mosaic_weighting", ""))
    check.check("invalid footprint exclusions are explicit",
                header["global_attributes"].get("H5Jive_mosaic_excluded_invalid_footprints") == 0)

    check = checks["packed_mask_arithmetic"]
    output = output_dir / "packed_mask_arithmetic.h5"
    compare_values(check, "missing mask survives decoded fill collision in persisted arithmetic",
                   ncdump_values(tools, output, "result", report_dir / "packed_arithmetic.ncdump.txt"),
                   [None, -7, -6, -5])
    header = parse_header(ncdump(tools, ["-h", str(output)]))
    attributes = header["variable_attributes"].get("result", {})
    check.check("physical result units", attributes.get("units") == "m")
    check.check("stale packing and source quantity are absent",
                not any(name in attributes for name in ("scale_factor", "add_offset", "standard_name", "actual_range")))
    check.check("physical encoding and admission mode are recorded",
                attributes.get("H5Jive_value_encoding") == "physical" and
                attributes.get("H5Jive_operation_mode") == "physical")
    for role in ("left", "right"):
        source = output_dir / f"packed_mask_{role}.nc"
        check.check(f"{role} source digest independently matches persisted provenance",
                    attributes.get(f"H5Jive_{role}_sha256") == hashlib.sha256(source.read_bytes()).hexdigest())
    for index, expected in [(0, [0.5, 1.5]), (1, [1, 2])]:
        name = f"axis_{index}"
        raw = ncdump_values(tools, output, f"/result_coordinates/{name}")
        metadata = header["variable_attributes"].get(name, {})
        physical = [value * metadata.get("scale_factor", 1) + metadata.get("add_offset", 0) for value in raw]
        compare_values(check, f"copied physical axis {index} coordinates", physical, expected)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--report-dir",
        type=Path,
        default=Path(
            os.environ.get(
                "H5JIVE_REAL_PRODUCTS_REPORT_DIR",
                str(ROOT / "conformance" / "results" / "independent-real-products"),
            )
        ),
    )
    args = parser.parse_args()
    args.report_dir.mkdir(parents=True, exist_ok=True)
    for log in args.report_dir.glob("*.ncdump.txt"):
        log.unlink()
    tools, identity = identify_tools(args.report_dir)
    checks = {name: Check() for name in FIXTURES}

    try:
        with tempfile.TemporaryDirectory(prefix="h5jive-real-products-") as temp:
            output_dir = Path(temp)
            results = generate_h5jive_outputs(output_dir)
            verify_scientific_counterexamples(checks, tools, output_dir, args.report_dir)
            (args.report_dir / "h5jive_results.json").write_text(
                json.dumps(results, indent=2) + "\n", encoding="utf-8"
            )
            era5_header = parse_header(
                ncdump(
                    tools,
                    ["-h", str(ERA5)],
                    log_path=args.report_dir / "source_headers.ncdump.txt",
                )
            )
            gridmet_header = parse_header(
                ncdump(
                    tools,
                    ["-h", str(GRIDMET)],
                    log_path=args.report_dir / "source_headers.ncdump.txt",
                )
            )
            headers = verify_provenance(
                checks["provenance"],
                tools,
                output_dir,
                results,
                {"era5": ERA5, "gridmet": GRIDMET},
                {"era5": era5_header, "gridmet": gridmet_header},
                args.report_dir,
            )
            era5_lat = ncdump_values(tools, ERA5, "latitude")
            era5_lon = ncdump_values(tools, ERA5, "longitude")
            era5_time = ncdump_values(tools, ERA5, "valid_time")
            era5_u10 = [
                float32_roundtrip(value)
                for value in ncdump_values(tools, ERA5, "u10")
            ]
            era5_v10 = [
                float32_roundtrip(value)
                for value in ncdump_values(tools, ERA5, "v10")
            ]
            era5_shape = (len(era5_time), len(era5_lat), len(era5_lon))
            check = checks["era5_statistics"]
            stats = results["statistics"]
            compare_statistics(
                check,
                "era5 u10",
                stats["era5/u10"],
                reference_statistics(era5_u10),
            )
            compare_statistics(
                check,
                "era5 v10",
                stats["era5/v10"],
                reference_statistics(era5_v10),
            )

            gridmet_lat = ncdump_values(tools, GRIDMET, "lat")
            gridmet_lon = ncdump_values(tools, GRIDMET, "lon")
            gridmet_day = ncdump_values(tools, GRIDMET, "day")
            gridmet_attributes = gridmet_header["variable_attributes"].get(
                "air_temperature", {}
            )
            gridmet_stored = ncdump_values(tools, GRIDMET, "air_temperature")
            gridmet_decoded = decode_gridmet(gridmet_stored, gridmet_attributes)
            gridmet_shape = (len(gridmet_day), len(gridmet_lat), len(gridmet_lon))
            compare_statistics(
                checks["gridmet_statistics"],
                "gridmet air_temperature",
                stats["gridmet/air_temperature"],
                reference_statistics(gridmet_decoded),
            )

            check = checks["era5_native"]
            native_times = [
                index
                for index, value in enumerate(era5_time)
                if epoch(datetime.date(2026, 4, 2))
                <= value
                < epoch(datetime.date(2026, 4, 3))
            ]
            native_rows = grid_indices(era5_lat, 21.0, 24.0)
            native_columns = grid_indices(era5_lon, 114.0, 116.0)
            expected_u10 = flatten_selection(
                era5_u10, era5_shape, native_times, native_rows, native_columns
            )
            expected_v10 = flatten_selection(
                era5_v10, era5_shape, native_times, native_rows, native_columns
            )
            check.check(
                "era5 native dimensions",
                headers["era5_native"]["dimensions"].get("time") == len(native_times)
                and headers["era5_native"]["dimensions"].get("row") == len(native_rows)
                and headers["era5_native"]["dimensions"].get("column")
                == len(native_columns),
                f"source indices time={len(native_times)} row={len(native_rows)} column={len(native_columns)}",
            )
            placeholder_names = placeholder_standard_name_variables(
                headers["era5_native"]
            )
            check.check(
                "era5 native omits placeholder standard names",
                not placeholder_names,
                repr(placeholder_names),
            )
            for variable, expected in [("u10", expected_u10), ("v10", expected_v10)]:
                compare_values(
                    check,
                    f"era5 native {variable}",
                    ncdump_values(
                        tools,
                        output_dir / results["outputs"]["era5_native"],
                        f"/product_0000/{variable}",
                        log_path=args.report_dir / "era5_native.ncdump.txt",
                    ),
                    expected,
                )
            compare_values(
                check,
                "era5 native time",
                ncdump_values(
                    tools,
                    output_dir / results["outputs"]["era5_native"],
                    "/product_0000/time",
                    log_path=args.report_dir / "era5_native.ncdump.txt",
                ),
                [era5_time[index] for index in native_times],
            )
            compare_values(
                check,
                "era5 native latitude",
                ncdump_values(
                    tools,
                    output_dir / results["outputs"]["era5_native"],
                    "/product_0000/latitude",
                    log_path=args.report_dir / "era5_native.ncdump.txt",
                ),
                [era5_lat[index] for index in native_rows],
            )
            compare_values(
                check,
                "era5 native longitude",
                ncdump_values(
                    tools,
                    output_dir / results["outputs"]["era5_native"],
                    "/product_0000/longitude",
                    log_path=args.report_dir / "era5_native.ncdump.txt",
                ),
                [era5_lon[index] for index in native_columns],
            )

            check = checks["era5_series"]
            check.check(
                "era5 series dimensions",
                headers["era5_series"]["dimensions"].get("valid_time")
                == len(native_times)
                and headers["era5_series"]["dimensions"].get("row")
                == len(native_rows)
                and headers["era5_series"]["dimensions"].get("column")
                == len(native_columns),
                repr(headers["era5_series"]["dimensions"]),
            )
            placeholder_names = placeholder_standard_name_variables(
                headers["era5_series"]
            )
            check.check(
                "era5 series omits placeholder standard names",
                not placeholder_names,
                repr(placeholder_names),
            )
            for variable, expected in [("u10", expected_u10), ("v10", expected_v10)]:
                compare_values(
                    check,
                    f"era5 series {variable}",
                    ncdump_values(
                        tools,
                        output_dir / results["outputs"]["era5_series"],
                        f"/combined/{variable}",
                        log_path=args.report_dir / "era5_series.ncdump.txt",
                    ),
                    expected,
                )
            compare_values(
                check,
                "era5 series time",
                ncdump_values(
                    tools,
                    output_dir / results["outputs"]["era5_series"],
                    "/combined/valid_time",
                    log_path=args.report_dir / "era5_series.ncdump.txt",
                ),
                [era5_time[index] for index in native_times],
            )

            check = checks["era5_mosaic"]
            mosaic_times = [
                index
                for index, value in enumerate(era5_time)
                if epoch(datetime.date(2026, 4, 2))
                <= value
                < epoch(datetime.date(2026, 4, 4))
            ]
            resolution = 0.5
            west, east, south, north = 114.0, 116.0, 21.0, 24.0
            width = math.ceil((east - west) / resolution)
            height = math.ceil((north - south) / resolution)
            check.check(
                "era5 mosaic dimensions",
                headers["era5_mosaic"]["dimensions"].get("latitude") == height
                and headers["era5_mosaic"]["dimensions"].get("longitude") == width,
                repr(headers["era5_mosaic"]["dimensions"]),
            )
            placeholder_names = placeholder_standard_name_variables(
                headers["era5_mosaic"]
            )
            check.check(
                "era5 mosaic omits placeholder standard names",
                not placeholder_names,
                repr(placeholder_names),
            )
            check.check(
                "era5 mosaic preserves u10 long_name",
                headers["era5_mosaic"]["variable_attributes"]
                .get("u10", {})
                .get("long_name")
                == "10 metre U wind component",
                repr(
                    headers["era5_mosaic"]["variable_attributes"]
                    .get("u10", {})
                    .get("long_name")
                ),
            )
            for variable, source in [("u10", era5_u10), ("v10", era5_v10)]:
                sums = [0.0] * (width * height)
                counts = [0] * (width * height)
                for time in mosaic_times:
                    for row in native_rows:
                        for column in native_columns:
                            value = source[
                                (time * era5_shape[1] + row) * era5_shape[2] + column
                            ]
                            if value is None or not math.isfinite(value):
                                continue
                            y = min(
                                max(math.floor((era5_lat[row] - south) / resolution), 0),
                                height - 1,
                            )
                            x = min(
                                max(math.floor((era5_lon[column] - west) / resolution), 0),
                                width - 1,
                            )
                            cell = y * width + x
                            sums[cell] += value
                            counts[cell] += 1
                expected = [
                    sums[index] / counts[index] if counts[index] else None
                    for index in range(width * height)
                ]
                compare_values(
                    check,
                    f"era5 mosaic {variable}",
                    ncdump_values(
                        tools,
                        output_dir / results["outputs"]["era5_mosaic"],
                        variable,
                        log_path=args.report_dir / "era5_mosaic.ncdump.txt",
                    ),
                    expected,
                )
                compare_values(
                    check,
                    f"era5 mosaic {variable}_count",
                    ncdump_values(
                        tools,
                        output_dir / results["outputs"]["era5_mosaic"],
                        f"{variable}_count",
                        log_path=args.report_dir / "era5_mosaic.ncdump.txt",
                    ),
                    [float(value) for value in counts],
                    relative=0.0,
                    absolute=0.0,
                )
            compare_values(
                check,
                "era5 mosaic latitude",
                ncdump_values(
                    tools,
                    output_dir / results["outputs"]["era5_mosaic"],
                    "latitude",
                    log_path=args.report_dir / "era5_mosaic.ncdump.txt",
                ),
                [south + (index + 0.5) * resolution for index in range(height)],
            )
            compare_values(
                check,
                "era5 mosaic longitude",
                ncdump_values(
                    tools,
                    output_dir / results["outputs"]["era5_mosaic"],
                    "longitude",
                    log_path=args.report_dir / "era5_mosaic.ncdump.txt",
                ),
                [west + (index + 0.5) * resolution for index in range(width)],
            )

            check = checks["gridmet_native"]
            gridmet_times = list(range(len(gridmet_day)))
            gridmet_rows = grid_indices(gridmet_lat, 40.0, 41.0)
            gridmet_columns = grid_indices(gridmet_lon, -105.0, -104.0)
            gridmet_expected = flatten_selection(
                gridmet_decoded,
                gridmet_shape,
                gridmet_times,
                gridmet_rows,
                gridmet_columns,
            )
            check.check(
                "gridmet native dimensions",
                headers["gridmet_native"]["dimensions"].get("time")
                == len(gridmet_times)
                and headers["gridmet_native"]["dimensions"].get("row")
                == len(gridmet_rows)
                and headers["gridmet_native"]["dimensions"].get("column")
                == len(gridmet_columns),
                f"source indices time={len(gridmet_times)} row={len(gridmet_rows)} column={len(gridmet_columns)}",
            )
            placeholder_names = placeholder_standard_name_variables(
                headers["gridmet_native"]
            )
            check.check(
                "gridmet native omits placeholder standard names",
                not placeholder_names,
                repr(placeholder_names),
            )
            gridmet_output_attributes = headers["gridmet_native"][
                "variable_attributes"
            ].get("air_temperature", {})
            check.check(
                "gridmet native output is unpacked",
                "scale_factor" not in gridmet_output_attributes
                and "add_offset" not in gridmet_output_attributes,
                repr(gridmet_output_attributes.keys()),
            )
            fill_value = gridmet_output_attributes.get("_FillValue")
            check.check(
                "gridmet native output uses NaN fill",
                isinstance(fill_value, float) and math.isnan(fill_value),
                repr(fill_value),
            )
            check.check(
                "gridmet native preserves unit-length CRS as scalar",
                "crs" in headers["gridmet_native"]["scalars"]
                and headers["gridmet_native"]["variable_attributes"]
                .get("crs", {})
                .get("grid_mapping_name")
                == "latitude_longitude",
                repr(headers["gridmet_native"]["scalars"]),
            )
            compare_values(
                check,
                "gridmet native air_temperature",
                ncdump_values(
                    tools,
                    output_dir / results["outputs"]["gridmet_native"],
                    "/product_0000/air_temperature",
                    log_path=args.report_dir / "gridmet_native.ncdump.txt",
                ),
                gridmet_expected,
            )
    except (RuntimeError, OSError, ValueError, KeyError) as error:
        for name, check in checks.items():
            if not check.failures:
                check.check(f"{name} verification completed", False, str(error))

    summary = {
        "schema_version": 1,
        "adapter": "real-products-json",
        "checker": identity,
        "checks": {name: check.result() for name, check in checks.items()},
    }
    (args.report_dir / "summary.json").write_text(
        json.dumps(summary, indent=2) + "\n", encoding="utf-8"
    )
    print(json.dumps(summary, indent=2))
    return 0 if all(item["passed"] for item in summary["checks"].values()) else 1


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (RuntimeError, OSError, ValueError, KeyError) as error:
        print(f"Independent real-product check failed: {error}", file=sys.stderr)
        sys.exit(1)
