#!/usr/bin/env python3
"""Verify H5Jive NetCDF fixtures with independent Unidata command-line tools.

This script is an independent verification adapter for conformance/verify.py.
It generates deterministic fixtures through the H5Jive fixture example, then
validates the resulting files with ncdump, nccopy, and nc-config. It writes raw
tool output below --report-dir and prints a JSON summary on stdout.
"""
import argparse
import json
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
    "classic",
    "offset64",
    "cdf5",
    "netcdf4_classic",
    "netcdf4_enhanced",
    "user_types",
    "classic_mutated",
    "netcdf4_mutated",
    "netcdf4_copy_guard",
]
TOOLS = ("ncdump", "nccopy", "nc-config")
EXPECTED_KINDS = {
    "classic": "classic",
    "offset64": "64-bit offset",
    "cdf5": "cdf5",
    "netcdf4_classic": "netCDF-4 classic model",
    "netcdf4_enhanced": "netCDF-4",
    "user_types": "netCDF-4",
    "classic_mutated": "classic",
    "netcdf4_mutated": "netCDF-4",
    "netcdf4_copy_guard": "netCDF-4",
}
USER_TYPES_REASON = (
    "The fixture intentionally leaves user-defined-type variables uninitialized; "
    "ncdump cannot serialize uninitialized UDT values, so declarations are verified "
    "with ncdump -h, string data with ncdump -v names, and nccopy round-trip by "
    "normalized header comparison."
)


def find_tool(name):
    found = shutil.which(name)
    if not found:
        raise RuntimeError(f"Required NetCDF tool not found on PATH: {name}")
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


def run_required(argv, log_path, label):
    code, stdout, stderr = invoke(argv, log_path)
    if code != 0:
        detail = (stderr or stdout).strip()
        raise RuntimeError(f"{label} exited {code}: {detail}")
    if not stdout.strip():
        raise RuntimeError(f"{label} produced empty output")
    return stdout


def discover_tools():
    paths = {name: find_tool(name) for name in TOOLS}
    code, stdout, stderr = invoke([paths["nc-config"], "--version"])
    version_lines = [
        line.strip()
        for line in (stdout + "\n" + stderr).splitlines()
        if line.strip()
    ]
    if code != 0 or not version_lines:
        raise RuntimeError(
            "Unable to read nc-config --version: "
            + (stderr or stdout).strip()
        )
    version = version_lines[0]
    capabilities = {}
    for key, flag in (("netcdf4", "--has-nc4"), ("cdf5", "--has-cdf5")):
        flag_code, flag_stdout, flag_stderr = invoke([paths["nc-config"], flag])
        value = flag_stdout.strip().lower()
        if flag_code != 0 or value not in {"yes", "no"}:
            raise RuntimeError(
                f"Unable to read nc-config {flag}: "
                + (flag_stderr or flag_stdout).strip()
            )
        capabilities[key] = value
    if capabilities["netcdf4"] != "yes" or capabilities["cdf5"] != "yes":
        raise RuntimeError(
            "NetCDF tools lack netCDF-4 or CDF-5 support required by conformance fixtures"
        )
    identities = {
        "nc-config": version,
        "ncdump": f"{paths['ncdump']} ({version})",
        "nccopy": f"{paths['nccopy']} ({version})",
    }
    checker = {
        "package": "Unidata netCDF-C command-line tools",
        "version": version,
        "tools": identities,
        "capabilities": capabilities,
    }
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
            "netcdf_conformance_fixtures",
            "--",
            fixture_dir,
        ]
    )
    if code != 0:
        raise RuntimeError("NetCDF fixture generation failed:\n" + stdout + stderr)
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
        raise RuntimeError("NetCDF fixture generator omitted: " + ", ".join(missing))
    return fixtures


class FixtureCheck:
    def __init__(self, name):
        self.name = name
        self.assertions = []
        self.unexpected_failures = []
        self.allowed_limitations = []
        self.skipped_checks = []

    def check(self, name, condition, detail=""):
        passed = bool(condition)
        if not passed and not detail:
            detail = "assertion failed"
        self.assertions.append({"name": name, "passed": passed, "detail": str(detail)})
        if not passed:
            self.unexpected_failures.append({"check": name, "detail": str(detail)})
        return passed

    def skip(self, name, reason):
        if not reason.strip():
            raise ValueError("skipped checks need a written reason")
        self.skipped_checks.append({"check": name, "reason": reason})

    def result(self):
        if not self.assertions:
            self.check("fixture verification executed", False, "no assertions were recorded")
        return {
            "passed": not self.unexpected_failures
            and all(item["passed"] for item in self.assertions),
            "possible_points": len(self.assertions),
            "assertions": self.assertions,
            "unexpected_failures": self.unexpected_failures,
            "allowed_limitations": self.allowed_limitations,
            "skipped_checks": self.skipped_checks,
        }


def without_first_line(text):
    lines = text.splitlines()
    if not lines:
        raise ValueError("empty ncdump output")
    return "\n".join(lines[1:])


def assignment_matches(text, name, expected):
    tokens = []
    for value in expected:
        token = re.escape(str(value))
        if re.fullmatch(r"-?\d+", str(value)):
            token += r"(?:[uUlL]{1,3}|[sS])?"
        tokens.append(token)
    pattern = rf"\b{re.escape(name)}\s*=\s*" + r"\s*,\s*".join(tokens) + r"\s*;"
    return re.search(pattern, text, re.S) is not None


def quoted_assignment_matches(text, name, expected):
    tokens = [re.escape(f'"{value}"') for value in expected]
    pattern = rf"\b{re.escape(name)}\s*=\s*" + r"\s*,\s*".join(tokens) + r"\s*;"
    return re.search(pattern, text, re.S) is not None


def verify_kind(checker, tools, path, name, report_dir):
    kind = run_required(
        [tools["ncdump"], "-k", path],
        report_dir / f"{name}.kind.txt",
        "ncdump -k",
    ).strip()
    expected = EXPECTED_KINDS[name]
    checker.check(
        "ncdump -k identifies the expected container format",
        kind == expected,
        f"expected {expected}, got {kind}",
    )
    return kind


def check_classic_structure(checker, header, data, title, note, history_present):
    dimensions_ok = all(
        [
            re.search(r"time\s*=\s*UNLIMITED\s*;\s*//\s*\(2 currently\)", header),
            re.search(r"station\s*=\s*3\s*;", header),
            re.search(r"name_len\s*=\s*4\s*;", header),
        ]
    )
    checker.check(
        "dimensions include unlimited time and fixed station/name_len",
        dimensions_ok,
        "dimension declarations matched" if dimensions_ok else "dimension declarations differed",
    )
    variables_ok = all(
        [
            re.search(r"double\s+time\(time\)\s*;", header),
            re.search(r"int\s+station\(station\)\s*;", header),
            re.search(r"float\s+temperature\(time,\s*station\)\s*;", header),
            re.search(r"char\s+label\(station,\s*name_len\)\s*;", header),
        ]
    )
    checker.check(
        "variable declarations and primitive types match fixture",
        variables_ok,
        "variable declarations matched" if variables_ok else "variable declarations differed",
    )
    note_lines = re.findall(r'temperature:note\s*=\s*"([^"]*)"', header)
    attributes_ok = all(
        [
            re.search(r'time:standard_name\s*=\s*"time"\s*;', header),
            re.search(r'time:units\s*=\s*"days since 2024-01-01 00:00:00"\s*;', header),
            re.search(r'time:calendar\s*=\s*"standard"\s*;', header),
            re.search(r'station:long_name\s*=\s*"Station identifier"\s*;', header),
            re.search(r'station:units\s*=\s*"1"\s*;', header),
            re.search(r'temperature:standard_name\s*=\s*"air_temperature"\s*;', header),
            re.search(r'temperature:long_name\s*=\s*"Air temperature"\s*;', header),
            re.search(r'temperature:units\s*=\s*"K"\s*;', header),
            re.search(r"temperature:_FillValue\s*=\s*-9999\.f\s*;", header),
            re.search(r"temperature:missing_value\s*=\s*-8888\.f\s*;", header),
            re.search(r"temperature:scale_factor\s*=\s*0\.1\s*;", header),
            re.search(r"temperature:add_offset\s*=\s*250\.?\s*;", header),
            re.search(r'label:long_name\s*=\s*"Station label"\s*;', header),
        ]
    )
    checker.check(
        "variable attributes preserve CF metadata, packing, and note value",
        attributes_ok and note_lines == [note],
        "attributes matched" if attributes_ok and note_lines == [note] else "attributes differed",
    )
    history_present_actual = re.search(r":history\s*=", header) is not None
    globals_ok = (
        re.search(r':Conventions\s*=\s*"CF-1\.13"\s*;', header) is not None
        and re.search(rf':title\s*=\s*"{re.escape(title)}"\s*;', header) is not None
        and history_present_actual == history_present
    )
    checker.check(
        "global attributes match fixture and mutation expectations",
        globals_ok,
        "global attributes matched" if globals_ok else "global attributes differed",
    )
    data_ok = (
        assignment_matches(data, "time", [0, 1])
        and assignment_matches(data, "station", [10, 20, 30])
        and assignment_matches(data, "temperature", [270, 271, 272, 273, "_", 275])
        and quoted_assignment_matches(data, "label", ["Alph", "Beta", "Gamm"])
    )
    checker.check(
        "classic data values, missing marker, and char labels match fixture",
        data_ok,
        "data values matched" if data_ok else "data values differed",
    )


def check_nccopy_roundtrip(
    checker,
    tools,
    source,
    name,
    expected_kind,
    source_header,
    source_data,
    report_dir,
    copy_dir,
):
    copied = Path(copy_dir) / f"{name}_copy.nc"
    code, stdout, stderr = invoke(
        [tools["nccopy"], source, copied],
        report_dir / f"{name}.nccopy.log",
    )
    produced = code == 0 and copied.is_file() and copied.stat().st_size > 0
    checker.check(
        "nccopy creates a nonempty output file",
        produced,
        "nccopy succeeded"
        if produced
        else f"nccopy exited {code}: {(stderr or stdout).strip()}",
    )
    if not produced:
        checker.check(
            "nccopy preserves the NetCDF container format",
            False,
            "nccopy output unavailable",
        )
        checker.check(
            "nccopy preserves the normalized header",
            False,
            "nccopy output unavailable",
        )
        if source_data is not None:
            checker.check(
                "nccopy preserves normalized data output",
                False,
                "nccopy output unavailable",
            )
        return
    copied_kind = run_required(
        [tools["ncdump"], "-k", copied],
        report_dir / f"{name}.nccopy-kind.txt",
        "ncdump -k copied",
    ).strip()
    checker.check(
        "nccopy preserves the NetCDF container format",
        copied_kind == expected_kind,
        f"expected {expected_kind}, got {copied_kind}",
    )
    copied_header = run_required(
        [tools["ncdump"], "-h", copied],
        report_dir / f"{name}.nccopy-header.txt",
        "ncdump -h copied",
    )
    header_ok = without_first_line(copied_header) == without_first_line(source_header)
    checker.check(
        "nccopy preserves the normalized header",
        header_ok,
        "normalized headers matched" if header_ok else "normalized headers differed",
    )
    if source_data is not None:
        copied_data = run_required(
            [tools["ncdump"], copied],
            report_dir / f"{name}.nccopy-data.txt",
            "ncdump copied",
        )
        data_ok = without_first_line(copied_data) == without_first_line(source_data)
        checker.check(
            "nccopy preserves normalized data output",
            data_ok,
            "normalized data matched" if data_ok else "normalized data differed",
        )


def verify_classic_family(
    checker,
    tools,
    path,
    name,
    title,
    note,
    history_present,
    report_dir,
    copy_dir,
):
    verify_kind(checker, tools, path, name, report_dir)
    header = run_required(
        [tools["ncdump"], "-h", path],
        report_dir / f"{name}.header.txt",
        "ncdump -h",
    )
    data = run_required(
        [tools["ncdump"], path],
        report_dir / f"{name}.data.txt",
        "ncdump",
    )
    check_classic_structure(checker, header, data, title, note, history_present)
    check_nccopy_roundtrip(
        checker,
        tools,
        path,
        name,
        EXPECTED_KINDS[name],
        header,
        data,
        report_dir,
        copy_dir,
    )


def verify_netcdf4_classic(checker, tools, path, name, report_dir, copy_dir):
    verify_kind(checker, tools, path, name, report_dir)
    header = run_required(
        [tools["ncdump"], "-h", path],
        report_dir / f"{name}.header.txt",
        "ncdump -h",
    )
    data = run_required(
        [tools["ncdump"], path],
        report_dir / f"{name}.data.txt",
        "ncdump",
    )
    check_classic_structure(
        checker,
        header,
        data,
        "NetCDF-4 classic model fixture",
        "original",
        True,
    )
    special = run_required(
        [tools["ncdump"], "-s", "-h", path],
        report_dir / f"{name}.special-header.txt",
        "ncdump -s -h",
    )
    special_ok = (
        re.search(r':_Format\s*=\s*"netCDF-4 classic model"\s*;', special) is not None
        and "_NCProperties" in special
        and re.search(r':_Storage\s*=\s*"chunked"', special) is not None
        and re.search(r':_Storage\s*=\s*"contiguous"', special) is not None
        and "_ChunkSizes" in special
    )
    checker.check(
        "ncdump -s -h reports NetCDF-4 classic model storage metadata",
        special_ok,
        "special metadata matched" if special_ok else "special metadata differed",
    )
    check_nccopy_roundtrip(
        checker,
        tools,
        path,
        name,
        EXPECTED_KINDS[name],
        header,
        data,
        report_dir,
        copy_dir,
    )


def verify_cdf5(checker, tools, path, name, report_dir, copy_dir):
    verify_kind(checker, tools, path, name, report_dir)
    header = run_required(
        [tools["ncdump"], "-h", path],
        report_dir / f"{name}.header.txt",
        "ncdump -h",
    )
    data = run_required(
        [tools["ncdump"], path],
        report_dir / f"{name}.data.txt",
        "ncdump",
    )
    header_ok = all(
        [
            re.search(r"\bn\s*=\s*2\s*;", header),
            re.search(r"ubyte\s+u8_values\(n\)\s*;", header),
            re.search(r"ushort\s+u16_values\(n\)\s*;", header),
            re.search(r"uint\s+u32_values\(n\)\s*;", header),
            re.search(r"int64\s+i64_values\(n\)\s*;", header),
            re.search(r"uint64\s+u64_values\(n\)\s*;", header),
            re.search(r':title\s*=\s*"CDF-5 primitive type fixture"\s*;', header),
        ]
    )
    checker.check(
        "CDF-5 header exposes dimension and wide primitive types",
        header_ok,
        "CDF-5 declarations matched" if header_ok else "CDF-5 declarations differed",
    )
    data_ok = all(
        [
            assignment_matches(data, "u8_values", [0, 255]),
            assignment_matches(data, "u16_values", [0, 60000]),
            assignment_matches(data, "u32_values", [0, 4000000000]),
            assignment_matches(data, "i64_values", [-9000000000, 9000000000]),
            assignment_matches(data, "u64_values", [0, 9000000000000000]),
        ]
    )
    checker.check(
        "CDF-5 wide primitive values round-trip through ncdump",
        data_ok,
        "wide primitive values matched" if data_ok else "wide primitive values differed",
    )
    check_nccopy_roundtrip(
        checker,
        tools,
        path,
        name,
        EXPECTED_KINDS[name],
        header,
        data,
        report_dir,
        copy_dir,
    )


def check_netcdf4_enhanced_structure(checker, header, special, data, note, obsolete_present):
    root_ok = all(
        [
            re.search(r"time\s*=\s*UNLIMITED\s*;\s*//\s*\(2 currently\)", header),
            re.search(r"\bx\s*=\s*3\s*;", header),
            re.search(r"double\s+time\(time\)\s*;", header),
            re.search(r"double\s+x\(x\)\s*;", header),
            re.search(r"float\s+values\(time,\s*x\)\s*;", header),
            re.search(r':Conventions\s*=\s*"CF-1\.13"\s*;', header),
            re.search(r':title\s*=\s*"NetCDF-4 enhanced fixture"\s*;', header),
            re.search(r"values:_FillValue\s*=\s*-9999\.f\s*;", header),
            re.search(r"values:units\s*=\s*\"K\"\s*;", header),
        ]
    )
    checker.check(
        "root dimensions, variables, and attributes match NetCDF-4 fixture",
        root_ok,
        "root metadata matched" if root_ok else "root metadata differed",
    )
    groups_ok = all(
        [
            re.search(r"group:\s*obs\s*\{", header),
            re.search(r"group:\s*meta\s*\{", header),
            re.search(r"station\s*=\s*2\s*;", header),
            re.search(r"station\s*=\s*3\s*;", header),
            re.search(r':title\s*=\s*"Observation group"\s*;', header),
            re.search(r':title\s*=\s*"Quality metadata"\s*;', header),
        ]
    )
    checker.check(
        "nested groups and local dimensions are visible",
        groups_ok,
        "groups and local dimensions matched" if groups_ok else "group structure differed",
    )
    note_lines = re.findall(r'temperature:note\s*=\s*"([^"]*)"', header)
    obsolete_lines = re.findall(r'temperature:obsolete\s*=\s*"([^"]*)"', header)
    group_vars_ok = all(
        [
            re.search(r"int\s+station\(station\)\s*;", header),
            re.search(r"float\s+temperature\(station\)\s*;", header),
            re.search(r"double\s+station\(station\)\s*;", header),
            re.search(r"short\s+quality\(station\)\s*;", header),
            re.search(r'temperature:long_name\s*=\s*"Station temperature"\s*;', header),
            re.search(r'quality:long_name\s*=\s*"Quality flag"\s*;', header),
            re.search(r'quality:flag_meanings\s*=\s*"good suspect bad"\s*;', header),
            re.search(r"quality:flag_values\s*=\s*0s,\s*1s,\s*2s\s*;", header),
        ]
    )
    expected_obsolete = ["remove me"] if obsolete_present else []
    checker.check(
        "group variables and attributes match mutation expectations",
        group_vars_ok and note_lines == [note] and obsolete_lines == expected_obsolete,
        "group metadata matched"
        if group_vars_ok and note_lines == [note] and obsolete_lines == expected_obsolete
        else "group metadata differed",
    )
    special_ok = (
        re.search(r':_Format\s*=\s*"netCDF-4"\s*;', special) is not None
        and "_NCProperties" in special
        and re.search(r'values:_Storage\s*=\s*"chunked"', special) is not None
        and re.search(r'x:_Storage\s*=\s*"contiguous"', special) is not None
        and re.search(r"_ChunkSizes\s*=\s*1,\s*3", special) is not None
    )
    checker.check(
        "ncdump -s -h reports NetCDF-4 storage and format metadata",
        special_ok,
        "special metadata matched" if special_ok else "special metadata differed",
    )
    root_data_ok = (
        assignment_matches(data, "time", [0, 1])
        and assignment_matches(data, "x", [0.5, 1.5, 2.5])
        and assignment_matches(data, "values", [1, 2, 3, 4, "_", 6])
    )
    checker.check(
        "root data values and fill masking match fixture",
        root_data_ok,
        "root data matched" if root_data_ok else "root data differed",
    )
    group_data_ok = (
        assignment_matches(data, "station", [10, 20])
        and assignment_matches(data, "temperature", [280, 281])
        and assignment_matches(data, "station", [100, 200, 300])
        and assignment_matches(data, "quality", [0, 1, 2])
    )
    checker.check(
        "nested group data values match fixture",
        group_data_ok,
        "group data matched" if group_data_ok else "group data differed",
    )


def verify_netcdf4_enhanced_family(
    checker,
    tools,
    path,
    name,
    report_dir,
    copy_dir,
    note,
    obsolete_present,
):
    verify_kind(checker, tools, path, name, report_dir)
    header = run_required(
        [tools["ncdump"], "-h", path],
        report_dir / f"{name}.header.txt",
        "ncdump -h",
    )
    special = run_required(
        [tools["ncdump"], "-s", "-h", path],
        report_dir / f"{name}.special-header.txt",
        "ncdump -s -h",
    )
    data = run_required(
        [tools["ncdump"], path],
        report_dir / f"{name}.data.txt",
        "ncdump",
    )
    check_netcdf4_enhanced_structure(
        checker, header, special, data, note, obsolete_present
    )
    check_nccopy_roundtrip(
        checker,
        tools,
        path,
        name,
        EXPECTED_KINDS[name],
        header,
        data,
        report_dir,
        copy_dir,
    )


def verify_user_types(checker, tools, path, name, report_dir, copy_dir):
    verify_kind(checker, tools, path, name, report_dir)
    header = run_required(
        [tools["ncdump"], "-h", path],
        report_dir / f"{name}.header.txt",
        "ncdump -h",
    )
    types_ok = all(
        [
            re.search(
                r"ubyte\s+enum\s+quality_t\s*\{\s*good\s*=\s*0\s*,\s*bad\s*=\s*1\s*\}\s*;",
                header,
            ),
            re.search(r"compound\s+sample_t\s*\{", header),
            re.search(r"double\s+value\s*;", header),
            re.search(r"int\s+count\s*;", header),
            re.search(r"opaque\(4\)\s+blob_t\s*;", header),
            re.search(r"int\(\*\)\s+ragged_i32\s*;", header),
        ]
    )
    checker.check(
        "ncdump -h exposes NetCDF-4 enum, compound, opaque, and vlen types",
        types_ok,
        "user-defined type declarations matched"
        if types_ok
        else "user-defined type declarations differed",
    )
    variables_ok = all(
        [
            re.search(r"quality_t\s+quality\(n\)\s*;", header),
            re.search(r"sample_t\s+samples\(n\)\s*;", header),
            re.search(r"blob_t\s+blobs\(n\)\s*;", header),
            re.search(r"ragged_i32\s+ragged\(n\)\s*;", header),
            re.search(r"string\s+names\(n\)\s*;", header),
            re.search(r':title\s*=\s*"NetCDF-4 user-defined type fixture"\s*;', header),
        ]
    )
    checker.check(
        "ncdump -h exposes user-typed variables and title",
        variables_ok,
        "user-typed variable declarations matched"
        if variables_ok
        else "user-typed variable declarations differed",
    )
    names = run_required(
        [tools["ncdump"], "-v", "names", path],
        report_dir / f"{name}.names.txt",
        "ncdump -v names",
    )
    checker.check(
        "ncdump -v names reads NetCDF string variable data",
        quoted_assignment_matches(names, "names", ["alpha", "beta"]),
        "string variable values matched",
    )
    checker.skip("full ncdump data dump", USER_TYPES_REASON)
    check_nccopy_roundtrip(
        checker,
        tools,
        path,
        name,
        EXPECTED_KINDS[name],
        header,
        None,
        report_dir,
        copy_dir,
    )


def verify_netcdf4_copy_guard(checker, tools, path, name, report_dir, copy_dir):
    verify_kind(checker, tools, path, name, report_dir)
    header = run_required(
        [tools["ncdump"], "-h", path],
        report_dir / f"{name}.header.txt",
        "ncdump -h",
    )
    special = run_required(
        [tools["ncdump"], "-s", "-h", path],
        report_dir / f"{name}.special-header.txt",
        "ncdump -s -h",
    )
    data = run_required(
        [tools["ncdump"], path],
        report_dir / f"{name}.data.txt",
        "ncdump",
    )
    enhanced_path = path.parent / "netcdf4_enhanced.nc"
    enhanced_header = run_required(
        [tools["ncdump"], "-h", enhanced_path],
        report_dir / f"{name}.enhanced-header.txt",
        "ncdump -h enhanced",
    )
    enhanced_data = run_required(
        [tools["ncdump"], enhanced_path],
        report_dir / f"{name}.enhanced-data.txt",
        "ncdump enhanced",
    )
    header_unchanged = without_first_line(header) == without_first_line(enhanced_header)
    data_unchanged = without_first_line(data) == without_first_line(enhanced_data)
    copied_absent = (
        re.search(r"\bcopied\b", header) is None
        and re.search(r"\bcopied\b", data) is None
    )
    checker.check(
        "refused group copy leaves destination header unchanged",
        header_unchanged and copied_absent,
        "header unchanged and no copied group present"
        if header_unchanged and copied_absent
        else "destination header changed or copied group present",
    )
    checker.check(
        "refused group copy leaves destination data unchanged",
        data_unchanged,
        "destination data unchanged" if data_unchanged else "destination data changed",
    )
    special_ok = (
        re.search(r':_Format\s*=\s*"netCDF-4"\s*;', special) is not None
        and "_NCProperties" in special
    )
    checker.check(
        "ncdump -s -h still reports intact NetCDF-4 metadata",
        special_ok,
        "special metadata intact" if special_ok else "special metadata changed",
    )
    check_nccopy_roundtrip(
        checker,
        tools,
        path,
        name,
        EXPECTED_KINDS[name],
        header,
        data,
        report_dir,
        copy_dir,
    )


def verify_fixture(name, path, tools, report_dir, copy_dir):
    checker = FixtureCheck(name)
    if not path.is_file() or path.stat().st_size == 0:
        raise RuntimeError(f"fixture is missing or empty: {path}")
    if name == "classic":
        verify_classic_family(
            checker,
            tools,
            path,
            name,
            "NetCDF classic fixture",
            "original",
            True,
            report_dir,
            copy_dir,
        )
    elif name == "offset64":
        verify_classic_family(
            checker,
            tools,
            path,
            name,
            "NetCDF 64-bit offset fixture",
            "original",
            True,
            report_dir,
            copy_dir,
        )
    elif name == "cdf5":
        verify_cdf5(checker, tools, path, name, report_dir, copy_dir)
    elif name == "netcdf4_classic":
        verify_netcdf4_classic(checker, tools, path, name, report_dir, copy_dir)
    elif name == "netcdf4_enhanced":
        verify_netcdf4_enhanced_family(
            checker,
            tools,
            path,
            name,
            report_dir,
            copy_dir,
            "original",
            True,
        )
    elif name == "user_types":
        verify_user_types(checker, tools, path, name, report_dir, copy_dir)
    elif name == "classic_mutated":
        verify_classic_family(
            checker,
            tools,
            path,
            name,
            "NetCDF classic fixture",
            "edited by H5Jive",
            False,
            report_dir,
            copy_dir,
        )
    elif name == "netcdf4_mutated":
        verify_netcdf4_enhanced_family(
            checker,
            tools,
            path,
            name,
            report_dir,
            copy_dir,
            "edited by H5Jive",
            False,
        )
    elif name == "netcdf4_copy_guard":
        verify_netcdf4_copy_guard(checker, tools, path, name, report_dir, copy_dir)
    else:
        raise RuntimeError(f"unknown fixture: {name}")
    return checker.result()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--report-dir",
        type=Path,
        default=Path(
            os.environ.get(
                "H5JIVE_NETCDF_REPORT_DIR",
                str(ROOT / "conformance" / "results" / "independent-netcdf"),
            )
        ),
        help="Directory for raw ncdump/nccopy/nc-config output and summary.json",
    )
    args = parser.parse_args()
    args.report_dir.mkdir(parents=True, exist_ok=True)
    tools, identity = discover_tools()
    with tempfile.TemporaryDirectory(prefix="h5jive-netcdf-fixtures-") as fixture_temp:
        fixtures = generate_fixtures(Path(fixture_temp))
        checks = {}
        with tempfile.TemporaryDirectory(prefix="h5jive-netcdf-copy-") as copy_temp:
            for name in FIXTURES:
                try:
                    checks[name] = verify_fixture(
                        name,
                        fixtures[name],
                        tools,
                        args.report_dir,
                        Path(copy_temp),
                    )
                except (RuntimeError, OSError, ValueError, KeyError) as error:
                    checker = FixtureCheck(name)
                    checker.check("fixture verification completed", False, str(error))
                    checks[name] = checker.result()
    summary = {
        "schema_version": 1,
        "adapter": "netcdf-json",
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
    except (RuntimeError, OSError, ValueError, KeyError) as error:
        print(f"Independent NetCDF check failed: {error}", file=sys.stderr)
        sys.exit(1)
