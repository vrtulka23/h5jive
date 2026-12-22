#!/usr/bin/env python3
"""Verify H5Jive ENVI and GeoTIFF fixtures with independent GDAL/libtiff tools.

This script is an independent verification adapter for conformance/verify.py.
It generates deterministic fixtures through the H5Jive fixture example, then
validates the resulting files with gdalinfo, gdal_translate, tiffinfo, and
tiffdump. It writes raw tool output below --report-dir and prints a JSON
summary on stdout.
"""
import argparse
import json
import math
import os
from pathlib import Path
import re
import shlex
import shutil
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[3]
FIXTURES = [
    "envi_bsq",
    "envi_bil",
    "envi_bip",
    "envi_geographic",
    "envi_utm",
    "envi_offset_big_endian",
    "envi_gain_offset",
    "envi_arbitrary",
    "envi_crs_string",
    "geotiff_geographic",
    "geotiff_utm_multiband",
    "geotiff_transform",
    "geotiff_transverse_mercator",
    "geotiff_no_crs",
]
TOOLS = ("gdalinfo", "gdal_translate", "tiffinfo", "tiffdump")
MINIMUM_GDAL_VERSION = (3, 6, 0)

ENVI_BAND_1 = [10.0, 11.0, 12.0, 20.0, 21.0, 22.0]
ENVI_BAND_2 = [30.0, 31.0, 32.0, 40.0, 41.0, 42.0]
GEOGRAPHIC_COORDS = [
    (-9.95, 49.9),
    (-9.85, 49.9),
    (-9.75, 49.9),
    (-9.95, 49.7),
    (-9.85, 49.7),
    (-9.75, 49.7),
]
UTM_COORDS = [
    (315720.0, 5942520.0),
    (315750.0, 5942520.0),
    (315780.0, 5942520.0),
    (315720.0, 5942490.0),
    (315750.0, 5942490.0),
    (315780.0, 5942490.0),
]
UTM_RGB_COORDS = [
    (315720.0, 5942520.0),
    (315750.0, 5942520.0),
    (315720.0, 5942490.0),
    (315750.0, 5942490.0),
]
TRANSFORM_COORDS = [
    (-10.0, 50.0),
    (-9.9, 50.0),
    (-10.0, 49.8),
    (-9.9, 49.8),
]
CRS_STRING_COORDS = [
    (876664.710270299, 997312.603863199),
    (876694.710270299, 997312.603863199),
    (876664.710270299, 997282.603863199),
    (876694.710270299, 997282.603863199),
]

EXPECTED = {
    "envi_bsq": {
        "driver": "ENVI",
        "size": [3, 2],
        "band_types": ["Int16", "Int16"],
        "bands": [ENVI_BAND_1, ENVI_BAND_2],
        "geotransform": None,
        "crs": None,
    },
    "envi_bil": {
        "driver": "ENVI",
        "size": [3, 2],
        "band_types": ["Int16", "Int16"],
        "bands": [ENVI_BAND_1, ENVI_BAND_2],
        "geotransform": None,
        "crs": None,
    },
    "envi_bip": {
        "driver": "ENVI",
        "size": [3, 2],
        "band_types": ["Int16", "Int16"],
        "bands": [ENVI_BAND_1, ENVI_BAND_2],
        "geotransform": None,
        "crs": None,
    },
    "envi_geographic": {
        "driver": "ENVI",
        "size": [3, 2],
        "band_types": ["Float32"],
        "bands": [[1.0, -9999.0, 3.0, 4.0, 5.0, 6.0]],
        "geotransform": [-10.0, 0.1, 0.0, 50.0, 0.0, -0.2],
        "crs": {
            "any_of": [
                {
                    "contains": ["GEOGCRS", "WGS 84", "World Geodetic System 1984"],
                    "contains_any": ["EPSG\",4326", "EPSG\",6326"],
                    "forbidden": ["PROJCRS", "ENGCRS"],
                },
                {
                    "contains": ["GEOGCS", "WGS 84"],
                    "contains_any": ["EPSG\",\"4326", "EPSG\",\"6326"],
                    "forbidden": ["PROJCS", "LOCAL_CS"],
                },
            ]
        },
        "nodata": -9999.0,
        "xyz": [GEOGRAPHIC_COORDS],
    },
    "envi_utm": {
        "driver": "ENVI",
        "size": [3, 2],
        "band_types": ["Int16"],
        "bands": [[1.0, 2.0, 3.0, 4.0, 5.0, 6.0]],
        "geotransform": [315705.0, 30.0, 0.0, 5942535.0, 0.0, -30.0],
        "crs": {"contains": ["WGS 84", "UTM zone 32N"]},
        "xyz": [UTM_COORDS],
    },
    "envi_offset_big_endian": {
        "driver": "ENVI",
        "size": [3, 2],
        "band_types": ["Int16"],
        "bands": [[1.0, 2.0, 3.0, -4.0, 5.0, 6.0]],
        "geotransform": None,
        "crs": None,
    },
    "envi_gain_offset": {
        "driver": "ENVI",
        "size": [2, 2],
        "band_types": ["UInt16", "UInt16"],
        "bands": [[2.0, 4.0, 6.0, 8.0], [10.0, 20.0, 30.0, 40.0]],
        "scales": [0.5, 2.0],
        "offsets": [10.0, -1.0],
        "unscaled_bands": [[11.0, 12.0, 13.0, 14.0], [19.0, 39.0, 59.0, 79.0]],
        "geotransform": None,
        "crs": None,
    },
    "envi_arbitrary": {
        "driver": "ENVI",
        "size": [2, 2],
        "band_types": ["Float32"],
        "bands": [[1.0, 2.0, 3.0, 4.0]],
        "geotransform": [0.0, 1.0, 0.0, 0.0, 0.0, -1.0],
        "crs": {
            "contains": ["ENGCRS", "Arbitrary"],
            "forbidden": ["GEOGCRS", "PROJCRS"],
        },
    },
    "envi_crs_string": {
        "driver": "ENVI",
        "size": [2, 2],
        "band_types": ["Float32"],
        "bands": [[1.0, 2.0, 3.0, 4.0]],
        "geotransform": [876649.710270299, 30.0, 0.0, 997327.603863199, 0.0, -30.0],
        "crs": {"contains": ["WGS 84 / UTM zone 16N", "EPSG\",32616"]},
        "xyz": [CRS_STRING_COORDS],
    },
    "geotiff_geographic": {
        "driver": "GTiff",
        "size": [3, 2],
        "band_types": ["Float32"],
        "bands": [[1.0, -9999.0, 3.0, 4.0, 5.0, 6.0]],
        "geotransform": [-10.0, 0.1, 0.0, 50.0, 0.0, -0.2],
        "crs": {"contains": ["WGS 84", "EPSG\",4326"]},
        "nodata": -9999.0,
        "area_or_point": "Area",
        "xyz": [GEOGRAPHIC_COORDS],
        "tiffinfo_contains": ["Tag 33550:", "Tag 33922:", "Tag 34735:"],
        "tiffdump_contains": ["33550", "33922", "34735", "42113"],
    },
    "geotiff_utm_multiband": {
        "driver": "GTiff",
        "size": [2, 2],
        "band_types": ["Byte", "Byte", "Byte"],
        "bands": [
            [1.0, 4.0, 7.0, 10.0],
            [2.0, 5.0, 8.0, 11.0],
            [3.0, 6.0, 9.0, 12.0],
        ],
        "geotransform": [315705.0, 30.0, 0.0, 5942535.0, 0.0, -30.0],
        "crs": {"contains": ["WGS 84 / UTM zone 32N", "EPSG\",32632"]},
        "area_or_point": "Area",
        "xyz": [UTM_RGB_COORDS, UTM_RGB_COORDS, UTM_RGB_COORDS],
        "tiffinfo_contains": ["Samples/Pixel: 3", "Tag 33550:", "Tag 33922:", "Tag 34735:"],
        "tiffdump_contains": ["33550", "33922", "34735"],
    },
    "geotiff_transform": {
        "driver": "GTiff",
        "size": [2, 2],
        "band_types": ["Float32"],
        "bands": [[1.0, 2.0, 3.0, 4.0]],
        "crs": {"contains": ["WGS 84", "EPSG\",4326"]},
        "area_or_point": "Point",
        "xyz": [TRANSFORM_COORDS],
        "tiffinfo_contains": ["Tag 34264:", "Tag 34735:"],
        "tiffdump_contains": ["34264", "34735"],
    },
    "geotiff_transverse_mercator": {
        "driver": "GTiff",
        "size": [3, 2],
        "band_types": ["Float32"],
        "bands": [[1.0, 2.0, 3.0, 4.0, 5.0, 6.0]],
        "geotransform": [315705.0, 30.0, 0.0, 5942535.0, 0.0, -30.0],
        "crs": {"contains": ["Transverse Mercator", "WGS 84"]},
        "area_or_point": "Area",
        "xyz": [UTM_COORDS],
        "tiffinfo_contains": ["Tag 33550:", "Tag 33922:", "Tag 34735:", "Tag 34736:"],
        "tiffdump_contains": ["33550", "33922", "34735", "34736"],
    },
    "geotiff_no_crs": {
        "driver": "GTiff",
        "size": [2, 2],
        "band_types": ["Byte"],
        "bands": [[1.0, 2.0, 3.0, 4.0]],
        "geotransform": None,
        "crs": None,
        "tiffinfo_absent": ["Tag 33550:", "Tag 34735:", "Tag 34264:"],
        "tiffdump_absent": ["33550", "34735", "34264"],
    },
}


class FixtureCheck:
    def __init__(self, name):
        self.name = name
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
        raise RuntimeError(f"Required raster tool not found on PATH: {name}")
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
        log_path.write_text(
            f"$ {shlex.join(command)}\n"
            f"[exit {completed.returncode}]\n"
            f"--- stdout ---\n{completed.stdout}\n"
            f"--- stderr ---\n{completed.stderr}",
            encoding="utf-8",
        )
    return completed.returncode, completed.stdout, completed.stderr


def first_line(*parts):
    for part in parts:
        for line in part.splitlines():
            if line.strip():
                return line.strip()
    return ""


def parse_gdal_version(version_text):
    match = re.search(r"\bGDAL\s+(\d+)\.(\d+)(?:\.(\d+))?", version_text)
    if not match:
        return None
    return tuple(int(part or 0) for part in match.groups())


def require_supported_gdal(version_text):
    version = parse_gdal_version(version_text)
    if version is None:
        raise RuntimeError(f"Unable to parse GDAL version: {version_text}")
    if version < MINIMUM_GDAL_VERSION:
        minimum = ".".join(str(part) for part in MINIMUM_GDAL_VERSION)
        raise RuntimeError(
            "Independent ENVI verification requires GDAL "
            f"{minimum} or newer for band scale/offset support; found {version_text}"
        )
    return version


def identify_tools(report_dir):
    paths = {name: find_tool(name) for name in TOOLS}
    code, stdout, stderr = invoke([paths["gdalinfo"], "--version"])
    gdal_version = first_line(stdout, stderr)
    if code != 0 or not gdal_version:
        raise RuntimeError("Unable to read gdalinfo --version")
    require_supported_gdal(gdal_version)
    code, stdout, stderr = invoke([paths["gdal_translate"], "--version"])
    translate_version = first_line(stdout, stderr)
    if code != 0 or not translate_version:
        raise RuntimeError("Unable to read gdal_translate --version")
    _, stdout, stderr = invoke([paths["tiffinfo"]])
    version_text = stdout + "\n" + stderr
    match = re.search(r"LIBTIFF,\s*Version\s+([^\s]+)", version_text, re.IGNORECASE)
    libtiff_version = match.group(1) if match else "libtiff"
    identities = {
        "gdalinfo": f"{paths['gdalinfo']} ({gdal_version})",
        "gdal_translate": f"{paths['gdal_translate']} ({translate_version})",
        "tiffinfo": f"{paths['tiffinfo']} (LIBTIFF {libtiff_version})",
        "tiffdump": f"{paths['tiffdump']} (LIBTIFF {libtiff_version})",
    }
    checker = {
        "package": "GDAL and libtiff command-line tools",
        "version": gdal_version,
        "libraries": {"libtiff": libtiff_version},
        "tools": identities,
    }
    (report_dir / "tool_versions.txt").write_text(
        "\n".join(f"{name}: {identity}" for name, identity in identities.items()) + "\n",
        encoding="utf-8",
    )
    return paths, checker


def generate_fixtures(fixture_dir):
    cargo = os.environ.get("CARGO", "cargo")
    code, stdout, stderr = invoke(
        [
            cargo,
            "run",
            "--locked",
            "-p",
            "h5jive-data",
            "--example",
            "raster_conformance_fixtures",
            "--",
            fixture_dir,
        ]
    )
    if code != 0:
        raise RuntimeError("Raster fixture generation failed:\n" + stdout + stderr)
    fixtures = {}
    for line in stdout.splitlines():
        if line.startswith("FIXTURE "):
            _, name, path = line.split(" ", 2)
            fixtures[name] = Path(path)
    missing = [
        name
        for name in FIXTURES
        if name not in fixtures
        or not fixtures[name].is_file()
        or fixtures[name].stat().st_size == 0
    ]
    if missing:
        raise RuntimeError("Raster fixture generator omitted: " + ", ".join(missing))
    return fixtures


def run_required(argv, log_path, label):
    code, stdout, stderr = invoke(argv, log_path)
    if code != 0:
        detail = (stderr or stdout).strip()
        raise RuntimeError(f"{label} exited {code}: {detail}")
    if not stdout.strip():
        raise RuntimeError(f"{label} produced empty output")
    return stdout


def close(actual, expected, tolerance=1e-6):
    return (
        isinstance(actual, (int, float))
        and not isinstance(actual, bool)
        and math.isfinite(float(actual))
        and abs(float(actual) - expected) <= tolerance
    )


def close_sequence(actual, expected, tolerance=1e-6):
    return (
        isinstance(actual, list)
        and len(actual) == len(expected)
        and all(close(value, target, tolerance) for value, target in zip(actual, expected))
    )


def read_xyz(path):
    rows = []
    for line in path.read_text(encoding="utf-8").splitlines():
        parts = line.split()
        if len(parts) != 3:
            raise RuntimeError(f"Unexpected XYZ row: {line!r}")
        rows.append(tuple(float(part) for part in parts))
    return rows


def find_area_or_point(metadata):
    if not isinstance(metadata, dict):
        return None
    for value in metadata.values():
        if isinstance(value, dict) and "AREA_OR_POINT" in value:
            return value["AREA_OR_POINT"]
    return None


def crs_wkt(info):
    coordinate_system = info.get("coordinateSystem")
    if isinstance(coordinate_system, dict):
        return coordinate_system.get("wkt") or coordinate_system.get("wktPretty") or ""
    return info.get("wkt") or ""


def crs_matches(wkt, expected):
    lowered = wkt.lower()

    def matches(pattern):
        alternatives = pattern.get("contains_any", [])
        return (
            all(token.lower() in lowered for token in pattern.get("contains", []))
            and (not alternatives or any(token.lower() in lowered for token in alternatives))
            and all(token.lower() not in lowered for token in pattern.get("forbidden", []))
        )

    variants = expected.get("any_of")
    if variants is not None:
        return any(matches(variant) for variant in variants)
    return matches(expected)


def verify_fixture(name, path, tools, report_dir, xyz_dir):
    expected = EXPECTED[name]
    checker = FixtureCheck(name)
    info_text = run_required(
        [tools["gdalinfo"], "-json", path],
        report_dir / f"{name}.gdalinfo.log",
        "gdalinfo -json",
    )
    info = json.loads(info_text)
    checker.check(
        "gdalinfo identifies the expected driver",
        info.get("driverShortName") == expected["driver"],
        f"driver={info.get('driverShortName')!r}",
    )
    checker.check(
        "raster dimensions and band count match the fixture",
        info.get("size") == expected["size"]
        and isinstance(info.get("bands"), list)
        and len(info["bands"]) == len(expected["bands"]),
        f"size={info.get('size')!r}, bands={len(info.get('bands', []))}",
    )
    actual_types = [band.get("type") for band in info.get("bands", [])]
    checker.check(
        "band sample types match the fixture",
        actual_types == expected["band_types"],
        f"types={actual_types!r}",
    )
    if "scales" in expected or "offsets" in expected:
        actual_scales = [band.get("scale", 1.0) for band in info.get("bands", [])]
        actual_offsets = [band.get("offset", 0.0) for band in info.get("bands", [])]
        expected_scales = expected.get("scales", [1.0] * len(expected["bands"]))
        expected_offsets = expected.get("offsets", [0.0] * len(expected["bands"]))
        checker.check(
            "gdalinfo reports the expected per-band scale and offset",
            close_sequence(actual_scales, expected_scales)
            and close_sequence(actual_offsets, expected_offsets),
            f"scales={actual_scales!r}, offsets={actual_offsets!r}",
        )
    expected_nodata = expected.get("nodata")
    actual_nodata = info["bands"][0].get("noDataValue") if info.get("bands") else None
    if expected_nodata is None:
        nodata_ok = all(band.get("noDataValue") is None for band in info.get("bands", []))
    else:
        nodata_ok = close(actual_nodata, expected_nodata)
    checker.check(
        "nodata metadata matches the fixture",
        nodata_ok,
        f"nodata={actual_nodata!r}",
    )
    wkt = crs_wkt(info)
    crs_expected = expected["crs"]
    if crs_expected is None:
        crs_ok = not wkt.strip()
    else:
        crs_ok = crs_matches(wkt, crs_expected)
    checker.check(
        "coordinate reference system matches the fixture",
        crs_ok,
        "no CRS" if crs_expected is None else "CRS text matched" if crs_ok else wkt.strip(),
    )
    if "geotransform" in expected:
        actual_transform = info.get("geoTransform")
        expected_transform = expected["geotransform"]
        transform_ok = (
            actual_transform is None
            if expected_transform is None
            else close_sequence(actual_transform, expected_transform)
        )
        checker.check(
            "GDAL geotransform matches the fixture",
            transform_ok,
            f"geotransform={actual_transform!r}",
        )
    if "area_or_point" in expected:
        actual_area_or_point = find_area_or_point(info.get("metadata"))
        checker.check(
            "GTRasterTypeGeoKey maps to the expected AREA_OR_POINT metadata",
            actual_area_or_point == expected["area_or_point"],
            f"AREA_OR_POINT={actual_area_or_point!r}",
        )

    for band_number, expected_values in enumerate(expected["bands"], start=1):
        output_path = xyz_dir / f"{name}.band{band_number}.xyz"
        code, stdout, stderr = invoke(
            [
                tools["gdal_translate"],
                "-q",
                "-of",
                "XYZ",
                "-b",
                band_number,
                path,
                output_path,
            ],
            report_dir / f"{name}.band{band_number}.gdal_translate.log",
        )
        if code != 0:
            detail = (stderr or stdout).strip()
            raise RuntimeError(f"gdal_translate XYZ band {band_number} exited {code}: {detail}")
        if not output_path.is_file() or output_path.stat().st_size == 0:
            raise RuntimeError(f"gdal_translate XYZ band {band_number} produced no output")
        rows = read_xyz(output_path)
        raw_xyz = output_path.read_text(encoding="utf-8")
        (report_dir / f"{name}.band{band_number}.xyz").write_text(raw_xyz, encoding="utf-8")
        actual_values = [row[2] for row in rows]
        checker.check(
            f"gdal_translate reads band {band_number} values",
            len(actual_values) == len(expected_values)
            and all(close(actual, target) for actual, target in zip(actual_values, expected_values)),
            f"values={actual_values!r}",
        )
        unscaled_bands = expected.get("unscaled_bands")
        if unscaled_bands is not None:
            unscaled_path = xyz_dir / f"{name}.band{band_number}.unscaled.xyz"
            code, stdout, stderr = invoke(
                [
                    tools["gdal_translate"],
                    "-q",
                    "-unscale",
                    "-of",
                    "XYZ",
                    "-b",
                    band_number,
                    path,
                    unscaled_path,
                ],
                report_dir / f"{name}.band{band_number}.gdal_translate_unscale.log",
            )
            if code != 0:
                detail = (stderr or stdout).strip()
                raise RuntimeError(
                    f"gdal_translate -unscale XYZ band {band_number} exited {code}: {detail}"
                )
            if not unscaled_path.is_file() or unscaled_path.stat().st_size == 0:
                raise RuntimeError(
                    f"gdal_translate -unscale XYZ band {band_number} produced no output"
                )
            unscaled_rows = read_xyz(unscaled_path)
            actual_unscaled = [row[2] for row in unscaled_rows]
            expected_unscaled = unscaled_bands[band_number - 1]
            checker.check(
                f"gdal_translate -unscale applies band {band_number} scale and offset",
                close_sequence(actual_unscaled, expected_unscaled),
                f"values={actual_unscaled!r}",
            )
        xyz_expected = expected.get("xyz")
        if xyz_expected is not None:
            expected_coords = xyz_expected[band_number - 1]
            actual_coords = [(row[0], row[1]) for row in rows]
            coords_ok = len(actual_coords) == len(expected_coords) and all(
                close(actual[0], target[0]) and close(actual[1], target[1])
                for actual, target in zip(actual_coords, expected_coords)
            )
            checker.check(
                f"gdal_translate band {band_number} pixel-center coordinates match",
                coords_ok,
                f"coordinates={actual_coords!r}",
            )

    if expected["driver"] == "GTiff":
        tiffinfo_text = run_required(
            [tools["tiffinfo"], path],
            report_dir / f"{name}.tiffinfo.log",
            "tiffinfo",
        )
        tiffdump_text = run_required(
            [tools["tiffdump"], path],
            report_dir / f"{name}.tiffdump.log",
            "tiffdump",
        )
        checker.check(
            "tiffinfo exposes the expected GeoTIFF tags",
            all(token in tiffinfo_text for token in expected.get("tiffinfo_contains", []))
            and all(token not in tiffinfo_text for token in expected.get("tiffinfo_absent", [])),
            "tiffinfo tags matched",
        )
        checker.check(
            "tiffdump exposes the expected raw TIFF tag IDs",
            all(token in tiffdump_text for token in expected.get("tiffdump_contains", []))
            and all(token not in tiffdump_text for token in expected.get("tiffdump_absent", [])),
            "tiffdump tags matched",
        )
    return checker.result()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--report-dir",
        type=Path,
        default=Path(
            os.environ.get(
                "H5JIVE_GDAL_REPORT_DIR",
                str(ROOT / "conformance" / "results" / "independent-gdal"),
            )
        ),
        help="Directory for raw GDAL/libtiff output and summary.json",
    )
    args = parser.parse_args()
    args.report_dir.mkdir(parents=True, exist_ok=True)
    tools, identity = identify_tools(args.report_dir)
    checks = {}
    with tempfile.TemporaryDirectory(prefix="h5jive-raster-fixtures-") as fixture_temp:
        fixtures = generate_fixtures(Path(fixture_temp))
        with tempfile.TemporaryDirectory(prefix="h5jive-raster-xyz-") as xyz_temp:
            for name in FIXTURES:
                try:
                    checks[name] = verify_fixture(
                        name,
                        fixtures[name],
                        tools,
                        args.report_dir,
                        Path(xyz_temp),
                    )
                except (RuntimeError, OSError, ValueError, KeyError, json.JSONDecodeError) as error:
                    checker = FixtureCheck(name)
                    checker.check("fixture verification completed", False, str(error))
                    checks[name] = checker.result()
    summary = {
        "schema_version": 1,
        "adapter": "gdal-json",
        "checker": identity,
        "checks": checks,
    }
    (args.report_dir / "summary.json").write_text(
        json.dumps(summary, indent=2) + "\n", encoding="utf-8"
    )
    print(json.dumps(summary, indent=2))
    return 0 if all(item["passed"] for item in checks.values()) else 1


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (RuntimeError, OSError, ValueError, KeyError, json.JSONDecodeError) as error:
        print(f"Independent GDAL/libtiff check failed: {error}", file=sys.stderr)
        sys.exit(1)
