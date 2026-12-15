#!/usr/bin/env python3
"""Verify H5Jive HDF5 fixtures with independent HDF Group command-line tools.

This script is an independent verification adapter for conformance/verify.py.
It generates deterministic fixtures through the H5Jive fixture example, then
validates the resulting files with h5dump, h5ls, h5repack, and h5diff. It writes
raw tool output below --report-dir and prints a JSON summary on stdout.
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
import xml.etree.ElementTree as ET

ROOT = Path(__file__).resolve().parents[3]
FIXTURES = [
    "links_order",
    "datatype_matrix",
    "layouts_filters",
    "typed_attributes",
    "dimension_scales",
    "mutation_result",
    "netcdf4_boundary",
]
TOOLS = ("h5dump", "h5ls", "h5diff", "h5repack")
TYPE_TAGS = {
    "ArrayType",
    "BitfieldType",
    "CompoundType",
    "EnumType",
    "FloatType",
    "IntegerType",
    "OpaqueType",
    "ReferenceType",
    "StringType",
    "VLType",
}


def local_name(tag):
    return tag.rsplit("}", 1)[-1]


def find_tool(name):
    found = shutil.which(name)
    if not found:
        raise RuntimeError(f"Required HDF5 tool not found on PATH: {name}")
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


def identify_tool(path):
    for flag in ("--version", "-V"):
        code, stdout, stderr = invoke([path, flag])
        text = "\n".join(part.strip() for part in (stdout, stderr) if part.strip())
        if code == 0 and text:
            return text.splitlines()[0].strip()
    return str(path)


def discover_tools():
    paths = {name: find_tool(name) for name in TOOLS}
    identities = {name: identify_tool(path) for name, path in paths.items()}
    version_match = re.search(r"Version\s+([^\s]+)", identities["h5dump"])
    version = version_match.group(1) if version_match else identities["h5dump"]
    checker = {
        "package": "HDF Group HDF5 command-line tools",
        "version": version,
        "tools": identities,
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
            "hdf5_conformance_fixtures",
            "--",
            fixture_dir,
        ]
    )
    if code != 0:
        raise RuntimeError("HDF5 fixture generation failed:\n" + stdout + stderr)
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
        raise RuntimeError("HDF5 fixture generator omitted: " + ", ".join(missing))
    return fixtures


def decode_token(token):
    if len(token) >= 2 and token[0] == '"' and token[-1] == '"':
        return token[1:-1]
    return token


def parse_data(data_node):
    if data_node is None:
        return [], False
    for child in data_node.iter():
        tag = local_name(child.tag)
        if tag == "DataFromFile":
            lines = [
                line.strip()
                for line in "".join(child.itertext()).splitlines()
                if line.strip()
            ]
            return [decode_token(line) for line in lines], False
        if tag == "NoData":
            return [], True
    return [], False


def parse_dataspace(node):
    if node is None:
        return []
    for child in node.iter():
        tag = local_name(child.tag)
        if tag == "ScalarDataspace":
            return []
        if tag == "SimpleDataspace":
            return [
                int(dimension.get("DimSize"))
                for dimension in child
                if local_name(dimension.tag) == "Dimension"
                and dimension.get("DimSize") is not None
            ]
    return []


def summarize_type(node):
    if node is None:
        return None
    for child in node.iter():
        tag = local_name(child.tag)
        if tag in TYPE_TAGS:
            summary = {
                "kind": tag,
                "attrs": dict(child.attrib),
                "all_tags": [local_name(item.tag) for item in node.iter()],
            }
            if tag == "EnumType":
                summary["elements"] = [
                    "".join(item.itertext()).strip()
                    for item in child.iter()
                    if local_name(item.tag) == "EnumElement"
                ]
            if tag == "CompoundType":
                summary["fields"] = [
                    item.get("FieldName")
                    for item in child.iter()
                    if local_name(item.tag) == "Field"
                ]
            return summary
    return None


def direct_child(node, tag):
    return next((child for child in node if local_name(child.tag) == tag), None)


def direct_attributes(node):
    attributes = {}
    for child in node:
        if local_name(child.tag) == "Attribute":
            attribute = parse_attribute(child)
            attributes[attribute["name"]] = attribute
    return attributes


def parse_attribute(node):
    values, no_data = parse_data(direct_child(node, "Data"))
    return {
        "name": node.get("Name"),
        "type": summarize_type(direct_child(node, "DataType")),
        "shape": parse_dataspace(direct_child(node, "Dataspace")),
        "data": values,
        "no_data": no_data,
    }


def parse_dataset(node, parent_path):
    name = node.get("Name")
    path = node.get("H5Path") or (f"/{name}" if parent_path == "/" else f"{parent_path}/{name}")
    values, no_data = parse_data(direct_child(node, "Data"))
    return {
        "name": name,
        "path": path,
        "type": summarize_type(direct_child(node, "DataType")),
        "shape": parse_dataspace(direct_child(node, "Dataspace")),
        "data": values,
        "no_data": no_data,
        "attributes": direct_attributes(node),
        "ptr": [
            child.get("H5Path")
            for child in node.iter()
            if local_name(child.tag) == "DatasetPtr" and child.get("H5Path")
        ],
    }


def parse_h5dump(text):
    if not text.strip():
        raise ValueError("h5dump XML is empty")
    try:
        root = ET.fromstring(text)
    except ET.ParseError as error:
        raise ValueError(f"invalid h5dump XML: {error}") from error
    if local_name(root.tag) != "HDF5-File":
        raise ValueError("h5dump output root is not HDF5-File")
    root_group = next((child for child in root if local_name(child.tag) == "RootGroup"), None)
    if root_group is None:
        raise ValueError("h5dump XML has no RootGroup")
    root_attributes = direct_attributes(root_group)
    parsed = {
        "datasets": {},
        "groups": {"/": {"attributes": root_attributes}},
        "links": [],
        "root_attributes": root_attributes,
    }

    def join_path(parent_path, name):
        return f"/{name}" if parent_path == "/" else f"{parent_path}/{name}"

    def walk(node, parent_path):
        for child in node:
            tag = local_name(child.tag)
            if tag == "Dataset":
                dataset = parse_dataset(child, parent_path)
                parsed["datasets"][dataset["path"]] = dataset
            elif tag == "Group":
                path = child.get("H5Path") or join_path(parent_path, child.get("Name"))
                parsed["groups"][path] = {"attributes": direct_attributes(child)}
                walk(child, path)
            elif tag in {"SoftLink", "ExternalLink"}:
                link_name = child.get("LinkName")
                kind = "soft" if tag == "SoftLink" else "external"
                link = {
                    "kind": kind,
                    "name": link_name,
                    "path": child.get("H5SourcePath") or join_path(parent_path, link_name),
                    "target": child.get("TargetPath"),
                }
                if kind == "external":
                    link["file"] = child.get("TargetFilename")
                parsed["links"].append(link)

    walk(root_group, "/")
    return parsed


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


def type_matches(value, kind, **attrs):
    data_type = value.get("type") if isinstance(value, dict) else None
    if not data_type or data_type.get("kind") != kind:
        return False
    actual = data_type.get("attrs", {})
    return all(actual.get(key) == expected for key, expected in attrs.items())


def numeric_values(raw, expected, tolerance=1e-6):
    try:
        actual = [float(value) for value in raw]
    except (TypeError, ValueError):
        return False
    if len(actual) != len(expected):
        return False
    return all(
        abs(left - right) <= tolerance * max(1.0, abs(right))
        for left, right in zip(actual, expected)
    )


def integer_values(raw, expected):
    try:
        return [int(value) for value in raw] == expected
    except (TypeError, ValueError):
        return False


def attribute_integers(attributes, name, expected):
    attribute = attributes.get(name)
    return attribute is not None and integer_values(attribute["data"], expected)


def attribute_strings(attributes, name, expected):
    attribute = attributes.get(name)
    return attribute is not None and attribute["data"] == expected


def h5ls_entries(listing):
    return {
        line.strip().split()[0]
        for line in listing.splitlines()
        if line.strip()
    }


def h5ls_has_line(listing, path, pattern):
    for line in listing.splitlines():
        match = re.match(rf"{re.escape(path)}\s+(.*)$", line.strip())
        if match and re.fullmatch(pattern, match.group(1).strip()):
            return True
    return False


def dataset_block(text, name):
    lines = text.splitlines()
    target = f'DATASET "{name}" {{'
    for index, line in enumerate(lines):
        if line.strip() != target:
            continue
        indent = len(line) - len(line.lstrip())
        for end in range(index + 1, len(lines)):
            current_indent = len(lines[end]) - len(lines[end].lstrip())
            if lines[end].strip() == "}" and current_indent == indent:
                return "\n".join(lines[index : end + 1])
        return "\n".join(lines[index:])
    return None


def check_repack_and_diff(tools, source, name, report_dir, repack_dir, checker):
    repacked = Path(repack_dir) / f"{name}.repacked.hdf5"
    code, stdout, stderr = invoke(
        [tools["h5repack"], source, repacked],
        report_dir / f"{name}.h5repack.log",
    )
    produced = code == 0 and repacked.is_file() and repacked.stat().st_size > 0
    detail = (
        "h5repack produced a nonempty repacked file"
        if produced
        else f"h5repack exited {code}: {(stderr or stdout).strip()}"
    )
    checker.check("h5repack round-trips the fixture", produced, detail)
    if not produced:
        checker.check(
            "h5diff reports no data changes after h5repack",
            False,
            "h5repack did not produce a repacked file",
        )
        return
    diff_code, diff_stdout, diff_stderr = invoke(
        [tools["h5diff"], "-q", source, repacked],
        report_dir / f"{name}.h5diff.log",
    )
    checker.check(
        "h5diff reports no data changes after h5repack",
        diff_code == 0,
        "h5diff -q reported no differences"
        if diff_code == 0
        else f"h5diff exited {diff_code}: {(diff_stderr or diff_stdout).strip()}",
    )


def verify_links_order(checker, parsed, listing, source, tools, report_dir):
    entries = h5ls_entries(listing)
    expected_paths = {
        "/a_data",
        "/z_data",
        "/alpha/inner",
        "/zeta/inner",
        "/hard_alias",
        "/soft_alias",
        "/external_alias",
        "/broken_soft",
        "/broken_external",
    }
    missing = sorted(expected_paths - entries)
    checker.check(
        "h5ls lists every fixture link and dataset",
        not missing,
        "all fixture paths found" if not missing else "missing: " + ", ".join(missing),
    )
    link_checks = [
        ("/hard_alias", r"Dataset,\s+same as /alpha/inner"),
        ("/soft_alias", r"Soft Link\s+\{alpha/inner\}"),
        ("/external_alias", r"External Link\s+\{external_source\.hdf5//target\}"),
        ("/broken_soft", r"Soft Link\s+\{missing/target\}"),
        ("/broken_external", r"External Link\s+\{missing_external\.hdf5//target\}"),
    ]
    for path, pattern in link_checks:
        checker.check(
            f"h5ls identifies {path}",
            h5ls_has_line(listing, path, pattern),
            "link representation matched",
        )
    for path, expected in [
        ("/a_data", [1, 2]),
        ("/z_data", [9, 10]),
        ("/alpha/inner", [3, 4]),
    ]:
        dataset = parsed["datasets"].get(path)
        checker.check(
            f"h5dump reads {path}",
            dataset is not None and integer_values(dataset["data"], expected),
            "values matched" if dataset is not None else "dataset missing",
        )
    zeta = parsed["datasets"].get("/zeta/inner")
    checker.check(
        "h5dump reads /zeta/inner",
        zeta is not None and numeric_values(zeta["data"], [5.0, 6.0]),
        "values matched" if zeta is not None else "dataset missing",
    )
    alpha_inner = parsed["datasets"].get("/alpha/inner")
    unit = alpha_inner["attributes"].get("unit") if alpha_inner else None
    checker.check(
        "h5dump sees /alpha/inner unit attribute",
        unit is not None and unit["data"] == ["count"],
        "unit=count" if unit is not None else "unit attribute missing",
    )
    description = parsed["root_attributes"].get("description")
    checker.check(
        "h5dump sees the root description attribute",
        description is not None
        and description["data"] == ["link and ordering fixture"],
        "description matched" if description is not None else "description missing",
    )
    links = {(link["path"], link["kind"]): link for link in parsed["links"]}
    soft = links.get(("/soft_alias", "soft"))
    external = links.get(("/external_alias", "external"))
    broken_soft = links.get(("/broken_soft", "soft"))
    broken_external = links.get(("/broken_external", "external"))
    links_ok = (
        soft is not None
        and soft.get("target") == "alpha/inner"
        and external is not None
        and external.get("file") == "external_source.hdf5"
        and external.get("target") == "/target"
        and broken_soft is not None
        and broken_soft.get("target") == "missing/target"
        and broken_external is not None
        and broken_external.get("file") == "missing_external.hdf5"
        and broken_external.get("target") == "/target"
    )
    checker.check(
        "h5dump XML preserves soft, external, and broken link targets",
        links_ok,
        "link targets matched",
    )
    hard_alias = parsed["datasets"].get("/hard_alias")
    alias_ok = hard_alias is not None and (
        "/alpha/inner" in hard_alias["ptr"]
        or numeric_values(hard_alias["data"], [3.0, 4.0])
    )
    checker.check(
        "h5dump identifies the hard alias with its target object",
        alias_ok,
        "hard alias resolved" if alias_ok else "hard alias target missing",
    )
    external_source = source.parent / "external_source.hdf5"
    external_xml = run_required(
        [tools["h5dump"], "-x", external_source],
        report_dir / "external_source.h5dump.xml",
        "h5dump -x external_source",
    )
    external_parsed = parse_h5dump(external_xml)
    target = external_parsed["datasets"].get("/target")
    checker.check(
        "external link target resolves to a valid HDF5 dataset",
        target is not None and numeric_values(target["data"], [2.5, 3.5]),
        "external target values matched"
        if target is not None
        else "external target dataset missing",
    )


def verify_datatype_matrix(checker, parsed, listing):
    integer_cases = [
        ("/i8", {"Sign": "true", "Size": "1"}, [-8, 8]),
        ("/u8", {"Sign": "false", "Size": "1"}, [0, 255]),
        ("/i16", {"Sign": "true", "Size": "2"}, [-300, 300]),
        ("/u16", {"Sign": "false", "Size": "2"}, [0, 60000]),
        ("/i32", {"Sign": "true", "Size": "4"}, [-70000, 70000]),
        ("/u32", {"Sign": "false", "Size": "4"}, [0, 4000000000]),
        ("/i64", {"Sign": "true", "Size": "8"}, [-9000000000000, 9000000000000]),
        ("/u64", {"Sign": "false", "Size": "8"}, [0, 18000000000000000000]),
    ]
    expected_paths = {path for path, _, _ in integer_cases}
    for path, type_attrs, values in integer_cases:
        dataset = parsed["datasets"].get(path)
        matches = (
            dataset is not None
            and type_matches(dataset, "IntegerType", **type_attrs)
            and integer_values(dataset["data"], values)
        )
        checker.check(
            f"{path} integer datatype and values match fixture",
            matches,
            "type and values matched" if matches else "type or values differed",
        )
    for path, type_attrs, values in [
        ("/f32", {"Size": "4"}, [1.5, -2.5]),
        ("/f64", {"Size": "8"}, [1.25, -2.75]),
        ("/be_f64", {"Size": "8", "ByteOrder": "BE"}, [4.5, 5.5]),
    ]:
        dataset = parsed["datasets"].get(path)
        matches = (
            dataset is not None
            and type_matches(dataset, "FloatType", **type_attrs)
            and numeric_values(dataset["data"], values)
        )
        expected_paths.add(path)
        checker.check(
            f"{path} floating-point datatype and values match fixture",
            matches,
            "type and values matched" if matches else "type or values differed",
        )
    bool_dataset = parsed["datasets"].get("/bool")
    bool_ok = (
        bool_dataset is not None
        and type_matches(bool_dataset, "EnumType")
        and set(bool_dataset["type"].get("elements", [])) == {"FALSE", "TRUE"}
        and bool_dataset["data"] == ["TRUE", "FALSE"]
    )
    expected_paths.add("/bool")
    checker.check(
        "/bool enum datatype exposes TRUE/FALSE values",
        bool_ok,
        "enum elements and values matched",
    )
    enum_dataset = parsed["datasets"].get("/enum_values")
    enum_ok = (
        enum_dataset is not None
        and type_matches(enum_dataset, "EnumType")
        and set(enum_dataset["type"].get("elements", [])) == {"LOW", "HIGH"}
        and enum_dataset["data"] == ["LOW", "HIGH"]
    )
    expected_paths.add("/enum_values")
    checker.check(
        "/enum_values enum datatype exposes LOW/HIGH values",
        enum_ok,
        "enum elements and values matched",
    )
    string_cases = [
        ("/fixed_ascii", {"StrSize": "8"}, ["alpha", "beta"]),
        ("/fixed_unicode", {"StrSize": "16"}, ["café", "naïve"]),
        ("/vlen_ascii", {"StrSize": "H5T_VARIABLE"}, ["one", "two"]),
        ("/vlen_unicode", {"StrSize": "H5T_VARIABLE"}, ["temperature", "湿度"]),
    ]
    for path, type_attrs, values in string_cases:
        dataset = parsed["datasets"].get(path)
        matches = (
            dataset is not None
            and type_matches(dataset, "StringType", **type_attrs)
            and dataset["data"] == values
        )
        expected_paths.add(path)
        checker.check(
            f"{path} string datatype and values match fixture",
            matches,
            "type and values matched" if matches else "type or values differed",
        )
    compound = parsed["datasets"].get("/compound_values")
    compound_ok = (
        compound is not None
        and type_matches(compound, "CompoundType")
        and set(compound["type"].get("fields", [])) == {"value", "id"}
    )
    expected_paths.add("/compound_values")
    checker.check(
        "h5dump preserves compound fields",
        compound_ok,
        "compound fields matched" if compound_ok else "compound fields differed",
    )
    opaque = parsed["datasets"].get("/opaque_values")
    opaque_ok = opaque is not None and type_matches(opaque, "OpaqueType", Size="4")
    expected_paths.add("/opaque_values")
    checker.check(
        "h5dump reports the opaque datatype",
        opaque_ok,
        "opaque type matched" if opaque_ok else "opaque type differed",
    )
    bitfield = parsed["datasets"].get("/bitfield_values")
    bitfield_ok = bitfield is not None and type_matches(
        bitfield, "BitfieldType", Size="2", ByteOrder="BE"
    )
    expected_paths.add("/bitfield_values")
    checker.check(
        "h5dump reports the bitfield datatype",
        bitfield_ok,
        "bitfield type matched" if bitfield_ok else "bitfield type differed",
    )
    entries = h5ls_entries(listing)
    missing = sorted(expected_paths - entries)
    checker.check(
        "h5ls lists every datatype fixture dataset",
        not missing,
        "all datatype datasets found" if not missing else "missing: " + ", ".join(missing),
    )


def verify_layouts_filters(checker, parsed, property_text):
    cases = [
        (
            "compact",
            r"\bCOMPACT\b",
            [r"FILTERS\s*\{\s*NONE\s*\}"],
            [8.0, 9.0],
            False,
        ),
        (
            "contiguous",
            r"\bCONTIGUOUS\b",
            [r"FILTERS\s*\{\s*NONE\s*\}"],
            [1.0, 2.0, 3.0, 4.0],
            False,
        ),
        (
            "shuffle_deflate",
            r"\bCHUNKED\s*\(\s*4\s*\)",
            [
                r"PREPROCESSING\s+SHUFFLE",
                r"COMPRESSION\s+DEFLATE\s*\{\s*LEVEL\s+6\s*\}",
            ],
            [float(value) for value in range(1, 17)],
            True,
        ),
        (
            "fletcher32",
            r"\bCHUNKED\s*\(\s*4\s*\)",
            [r"CHECKSUM\s+FLETCHER32"],
            [float(value) for value in range(1, 9)],
            True,
        ),
        (
            "nbit",
            r"\bCHUNKED\s*\(\s*8\s*\)",
            [r"COMPRESSION\s+NBIT"],
            [10.0, 20.0, 30.0, 40.0, 50.0, 60.0, 70.0, 80.0],
            True,
        ),
        (
            "scale_offset_integer",
            r"\bCHUNKED\s*\(\s*8\s*\)",
            [r"COMPRESSION\s+SCALEOFFSET\s*\{\s*MIN\s+BITS\s+\d+\s*\}"],
            [10.0, 20.0, 30.0, 40.0, 50.0, 60.0, 70.0, 80.0],
            True,
        ),
        (
            "scale_offset_float",
            r"\bCHUNKED\s*\(\s*8\s*\)",
            [r"COMPRESSION\s+SCALEOFFSET\s*\{\s*MIN\s+BITS\s+\d+\s*\}"],
            [1.25, 2.5, 3.75, 5.0, 6.25, 7.5, 8.75, 10.0],
            False,
        ),
    ]
    for name, layout_pattern, filter_patterns, values, exact_integers in cases:
        block = dataset_block(property_text, name)
        layout_ok = block is not None and re.search(layout_pattern, block) is not None
        checker.check(
            f"{name} storage layout reported by h5dump -pBH",
            layout_ok,
            "storage layout matched" if layout_ok else "storage layout missing",
        )
        filters_ok = block is not None and all(
            re.search(pattern, block, re.S) for pattern in filter_patterns
        )
        checker.check(
            f"{name} filter pipeline reported by h5dump -pBH",
            filters_ok,
            "filter pipeline matched" if filters_ok else "filter pipeline missing",
        )
        dataset = parsed["datasets"].get(f"/{name}")
        if dataset is None:
            values_ok = False
        elif exact_integers:
            values_ok = integer_values(dataset["data"], [int(value) for value in values])
        else:
            values_ok = numeric_values(dataset["data"], values)
        checker.check(
            f"{name} values read through h5dump",
            values_ok,
            "values matched" if values_ok else "values missing or different",
        )


def verify_typed_attributes(checker, parsed, listing):
    root = parsed["root_attributes"]
    group = parsed["groups"].get("/measurements")
    dataset = parsed["datasets"].get("/measurements/values")
    checker.check(
        "h5dump sees the root typed text attribute",
        attribute_strings(root, "title", ["typed attribute fixture"]),
        "root title matched",
    )
    checker.check(
        "h5dump sees the group title attribute",
        group is not None
        and attribute_strings(group["attributes"], "title", ["measurements"]),
        "group title matched" if group is not None else "group missing",
    )
    values_ok = dataset is not None and numeric_values(
        dataset["data"], [1.0, -9999.0, 3.0, -9999.0]
    )
    checker.check(
        "h5dump reads typed attribute fixture dataset values",
        values_ok,
        "dataset values matched" if values_ok else "dataset missing or values differed",
    )
    attributes = dataset["attributes"] if dataset else {}
    quality = attributes.get("quality")
    quality_ok = (
        quality is not None
        and type_matches(quality, "IntegerType", Sign="true", Size="2")
        and quality["shape"] == []
        and quality["data"] == ["3"]
    )
    checker.check(
        "h5dump reports scalar i16 quality attribute",
        quality_ok,
        "quality attribute matched" if quality_ok else "quality attribute differed",
    )
    limits = attributes.get("limits")
    limits_ok = (
        limits is not None
        and type_matches(limits, "IntegerType", Sign="true", Size="4")
        and limits["shape"] == [2, 2]
        and integer_values(limits["data"], [1, 2, 3, 4])
    )
    checker.check(
        "h5dump reports i32 2x2 limits attribute",
        limits_ok,
        "limits attribute matched" if limits_ok else "limits attribute differed",
    )
    fixed_label = attributes.get("fixed_label")
    fixed_ok = (
        fixed_label is not None
        and type_matches(fixed_label, "StringType", StrSize="16")
        and fixed_label["data"] == ["alpha"]
    )
    checker.check(
        "h5dump reports fixed-width ASCII attribute",
        fixed_ok,
        "fixed_label attribute matched" if fixed_ok else "fixed_label attribute differed",
    )
    note = attributes.get("note")
    note_ok = (
        note is not None
        and type_matches(note, "StringType", StrSize="H5T_VARIABLE")
        and note["data"] == ["café"]
    )
    checker.check(
        "h5dump reports UTF-8 variable-length attribute",
        note_ok,
        "note attribute matched" if note_ok else "note attribute differed",
    )
    source = attributes.get("source")
    source_ok = (
        source is not None
        and type_matches(source, "StringType", StrSize="H5T_VARIABLE")
        and source["data"] == ["sensor"]
    )
    checker.check(
        "h5dump reports ASCII variable-length attribute",
        source_ok,
        "source attribute matched" if source_ok else "source attribute differed",
    )
    fill = attributes.get("_FillValue")
    fill_ok = (
        fill is not None
        and type_matches(fill, "FloatType", Size="8")
        and numeric_values(fill["data"], [-9999.0])
    )
    checker.check(
        "h5dump reports f64 _FillValue attribute",
        fill_ok,
        "_FillValue attribute matched" if fill_ok else "_FillValue attribute differed",
    )
    entries = h5ls_entries(listing)
    checker.check(
        "h5ls lists the typed attribute fixture path",
        "/measurements/values" in entries,
        "/measurements/values present" if "/measurements/values" in entries else "/measurements/values missing",
    )


def verify_dimension_scales(checker, parsed, listing):
    for path, expected, exact in [
        ("/station", [10, 20], True),
        ("/time", [0, 1, 2], True),
        ("/temperature", [270.0, 271.0, 272.0, 273.0, 274.0, -9999.0], False),
    ]:
        dataset = parsed["datasets"].get(path)
        matches = dataset is not None and (
            integer_values(dataset["data"], expected)
            if exact
            else numeric_values(dataset["data"], expected)
        )
        checker.check(
            f"h5dump reads dimension-scale fixture dataset {path}",
            matches,
            "values matched" if matches else "values missing or different",
        )
    for path, expected_name in [("/station", "station"), ("/time", "time")]:
        dataset = parsed["datasets"].get(path)
        attributes = dataset["attributes"] if dataset else {}
        scale_ok = attribute_strings(attributes, "CLASS", ["DIMENSION_SCALE"]) and attribute_strings(
            attributes, "NAME", [expected_name]
        )
        checker.check(
            f"h5dump identifies {path} as a dimension scale",
            scale_ok,
            "CLASS and NAME attributes matched" if scale_ok else "dimension-scale attributes differed",
        )
    temperature = parsed["datasets"].get("/temperature")
    temperature_attrs = temperature["attributes"] if temperature else {}
    dimension_list = temperature_attrs.get("DIMENSION_LIST")
    dimension_list_ok = (
        dimension_list is not None
        and dimension_list["type"] is not None
        and dimension_list["type"]["kind"] == "VLType"
        and "ReferenceType" in dimension_list["type"].get("all_tags", [])
        and any("/time" in value for value in dimension_list["data"])
        and any("/station" in value for value in dimension_list["data"])
    )
    checker.check(
        "h5dump shows /temperature DIMENSION_LIST references",
        dimension_list_ok,
        "DIMENSION_LIST references /time and /station"
        if dimension_list_ok
        else "DIMENSION_LIST missing or malformed",
    )
    for path in ["/station", "/time"]:
        dataset = parsed["datasets"].get(path)
        attributes = dataset["attributes"] if dataset else {}
        reference_list = attributes.get("REFERENCE_LIST")
        reference_ok = (
            reference_list is not None
            and reference_list["type"] is not None
            and reference_list["type"]["kind"] == "CompoundType"
            and "ReferenceType" in reference_list["type"].get("all_tags", [])
            and any("/temperature" in value for value in reference_list["data"])
        )
        checker.check(
            f"h5dump shows {path} REFERENCE_LIST reference to /temperature",
            reference_ok,
            "REFERENCE_LIST references /temperature"
            if reference_ok
            else "REFERENCE_LIST missing or malformed",
        )
    properties = parsed["root_attributes"].get("_NCProperties")
    properties_ok = properties is not None and any(
        "netcdf" in value.lower() for value in properties["data"]
    )
    checker.check(
        "h5dump preserves the NetCDF-4 _NCProperties root attribute",
        properties_ok,
        "_NCProperties matched" if properties_ok else "_NCProperties missing",
    )
    entries = h5ls_entries(listing)
    required = {"/station", "/temperature", "/time"}
    checker.check(
        "h5ls lists dimension-scale fixture datasets",
        required <= entries,
        "all dimension-scale datasets present"
        if required <= entries
        else "missing: " + ", ".join(sorted(required - entries)),
    )


def verify_mutation_result(checker, parsed, listing):
    expected_paths = {
        "/values",
        "/sliced",
        "/untouched",
        "/nested/keep",
        "/copied/values",
    }
    entries = h5ls_entries(listing)
    missing = sorted(expected_paths - entries)
    checker.check(
        "h5ls lists every mutated or copied dataset",
        not missing,
        "all mutation paths found" if not missing else "missing: " + ", ".join(missing),
    )
    values = parsed["datasets"].get("/values")
    values_ok = (
        values is not None
        and type_matches(values, "IntegerType", Sign="true", Size="8")
        and integer_values(values["data"], [1, 20, -12345, 4])
    )
    checker.check(
        "h5dump reads cell-edited /values with preserved i64 datatype",
        values_ok,
        "values and datatype matched" if values_ok else "values or datatype differed",
    )
    attributes = values["attributes"] if values else {}
    quality = attributes.get("quality")
    quality_ok = (
        quality is not None
        and type_matches(quality, "IntegerType", Sign="true", Size="2")
        and quality["shape"] == []
        and quality["data"] == ["9"]
    )
    checker.check(
        "h5dump reads edited i16 quality attribute",
        quality_ok,
        "quality=9 matched" if quality_ok else "quality attribute differed",
    )
    fill = attributes.get("_FillValue")
    fill_ok = (
        fill is not None
        and type_matches(fill, "IntegerType", Sign="true", Size="8")
        and fill["shape"] == []
        and fill["data"] == ["-12345"]
    )
    checker.check(
        "h5dump reads edited i64 _FillValue attribute",
        fill_ok,
        "_FillValue=-12345 matched" if fill_ok else "_FillValue attribute differed",
    )
    sliced = parsed["datasets"].get("/sliced")
    sliced_ok = (
        sliced is not None
        and type_matches(sliced, "IntegerType", Sign="true", Size="8")
        and integer_values(sliced["data"], [1, 20, -12345, 4])
    )
    checker.check(
        "h5dump reads sliced dataset with preserved i64 datatype",
        sliced_ok,
        "sliced values and datatype matched" if sliced_ok else "sliced values or datatype differed",
    )
    keep = parsed["datasets"].get("/nested/keep")
    nested = parsed["groups"].get("/nested")
    checker.check(
        "h5dump reads untouched nested dataset and group attribute",
        keep is not None
        and numeric_values(keep["data"], [1.0, 2.0])
        and nested is not None
        and attribute_strings(nested["attributes"], "title", ["nested group"]),
        "nested data and group attribute matched",
    )
    untouched = parsed["datasets"].get("/untouched")
    checker.check(
        "h5dump reads untouched dataset and attribute",
        untouched is not None
        and numeric_values(untouched["data"], [7.5, 8.5])
        and attribute_strings(untouched["attributes"], "units", ["m"]),
        "untouched data and units matched",
    )
    copied = parsed["datasets"].get("/copied/values")
    copied_group = parsed["groups"].get("/copied")
    checker.check(
        "h5dump reads copied group data, units, and group title",
        copied is not None
        and numeric_values(copied["data"], [11.0, 12.0])
        and attribute_strings(copied["attributes"], "units", ["K"])
        and copied_group is not None
        and attribute_strings(copied_group["attributes"], "title", ["copied group"]),
        "copied group matched",
    )


def verify_netcdf4_boundary(checker, parsed, listing):
    x_values = parsed["datasets"].get("/x")
    checker.check(
        "h5dump reads NetCDF-4 coordinate dataset /x",
        x_values is not None and numeric_values(x_values["data"], [0.5, 1.5, 2.5, 3.5]),
        "coordinate values matched" if x_values is not None else "coordinate dataset missing",
    )
    x_attributes = x_values["attributes"] if x_values else {}
    checker.check(
        "h5dump identifies /x as a dimension scale",
        attribute_strings(x_attributes, "CLASS", ["DIMENSION_SCALE"])
        and attribute_strings(x_attributes, "NAME", ["x"]),
        "dimension-scale attributes matched",
    )
    values = parsed["datasets"].get("/values")
    values_ok = (
        values is not None
        and type_matches(values, "IntegerType", Sign="true", Size="2")
        and integer_values(values["data"], [1, 2, -32767, 4])
    )
    checker.check(
        "h5dump reads stored int16 values through NetCDF-4 packing",
        values_ok,
        "stored values and datatype matched" if values_ok else "stored values or datatype differed",
    )
    attributes = values["attributes"] if values else {}
    fill_attribute = attributes.get("_FillValue")
    fill_ok = (
        fill_attribute is not None
        and type_matches(fill_attribute, "IntegerType", Size="2")
        and integer_values(fill_attribute["data"], [-32767])
    )
    checker.check(
        "h5dump reads the int16 _FillValue storage attribute",
        fill_ok,
        "_FillValue matched" if fill_ok else "_FillValue differed",
    )
    add_offset = attributes.get("add_offset")
    scale_factor = attributes.get("scale_factor")
    packing_ok = (
        add_offset is not None
        and numeric_values(add_offset["data"], [20.0])
        and scale_factor is not None
        and numeric_values(scale_factor["data"], [0.1])
    )
    checker.check(
        "h5dump reads packing attributes add_offset and scale_factor",
        packing_ok,
        "packing attributes matched" if packing_ok else "packing attributes differed",
    )
    dimension_list = attributes.get("DIMENSION_LIST")
    dimension_list_ok = (
        dimension_list is not None
        and dimension_list["type"] is not None
        and dimension_list["type"]["kind"] == "VLType"
        and "ReferenceType" in dimension_list["type"].get("all_tags", [])
        and any("/x" in value for value in dimension_list["data"])
    )
    checker.check(
        "h5dump shows the /values DIMENSION_LIST reference to /x",
        dimension_list_ok,
        "DIMENSION_LIST references /x" if dimension_list_ok else "DIMENSION_LIST missing or malformed",
    )
    conventions = parsed["root_attributes"].get("Conventions")
    properties = parsed["root_attributes"].get("_NCProperties")
    checker.check(
        "h5dump sees CF and NetCDF-4 global attributes",
        conventions is not None
        and conventions["data"] == ["CF-1.13"]
        and properties is not None
        and any("netcdf" in value.lower() for value in properties["data"]),
        "global attributes matched",
    )
    entries = h5ls_entries(listing)
    checker.check(
        "h5ls lists both NetCDF-4 boundary datasets",
        {"/x", "/values"} <= entries,
        "both datasets present" if {"/x", "/values"} <= entries else "datasets missing",
    )


def verify_fixture(name, path, tools, report_dir, repack_dir):
    checker = FixtureCheck(name)
    if not path.is_file() or path.stat().st_size == 0:
        raise RuntimeError(f"fixture is missing or empty: {path}")
    xml_text = run_required(
        [tools["h5dump"], "-x", path],
        report_dir / f"{name}.h5dump.xml",
        "h5dump -x",
    )
    parsed = parse_h5dump(xml_text)
    listing = run_required(
        [tools["h5ls"], "-r", path],
        report_dir / f"{name}.h5ls.txt",
        "h5ls -r",
    )
    property_text = run_required(
        [tools["h5dump"], "-pBH", path],
        report_dir / f"{name}.h5dump-pBH.txt",
        "h5dump -pBH",
    )
    if name == "links_order":
        verify_links_order(checker, parsed, listing, path, tools, report_dir)
    elif name == "datatype_matrix":
        verify_datatype_matrix(checker, parsed, listing)
    elif name == "layouts_filters":
        verify_layouts_filters(checker, parsed, property_text)
    elif name == "typed_attributes":
        verify_typed_attributes(checker, parsed, listing)
    elif name == "dimension_scales":
        verify_dimension_scales(checker, parsed, listing)
    elif name == "mutation_result":
        verify_mutation_result(checker, parsed, listing)
    elif name == "netcdf4_boundary":
        verify_netcdf4_boundary(checker, parsed, listing)
    else:
        raise RuntimeError(f"unknown fixture: {name}")
    check_repack_and_diff(tools, path, name, report_dir, repack_dir, checker)
    return checker.result()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--report-dir",
        type=Path,
        default=Path(
            os.environ.get(
                "H5JIVE_HDF5_REPORT_DIR",
                str(ROOT / "conformance" / "results" / "independent-hdf5"),
            )
        ),
        help="Directory for raw h5dump/h5ls/h5repack/h5diff output and summary.json",
    )
    args = parser.parse_args()
    args.report_dir.mkdir(parents=True, exist_ok=True)
    tools, identity = discover_tools()
    with tempfile.TemporaryDirectory(prefix="h5jive-hdf5-fixtures-") as fixture_temp:
        fixtures = generate_fixtures(Path(fixture_temp))
        checks = {}
        with tempfile.TemporaryDirectory(prefix="h5jive-hdf5-repack-") as repack_temp:
            for name in FIXTURES:
                try:
                    checks[name] = verify_fixture(
                        name,
                        fixtures[name],
                        tools,
                        args.report_dir,
                        Path(repack_temp),
                    )
                except (RuntimeError, OSError, ValueError, KeyError) as error:
                    checker = FixtureCheck(name)
                    checker.check("fixture verification completed", False, str(error))
                    checks[name] = checker.result()
    summary = {
        "schema_version": 1,
        "adapter": "hdf5-json",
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
        print(f"Independent HDF5 check failed: {error}", file=sys.stderr)
        sys.exit(1)
