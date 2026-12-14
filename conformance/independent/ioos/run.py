#!/usr/bin/env python3
"""Run the pinned IOOS compliance-checker cf:1.12 suite on H5Jive exports.

This script is an independent verification adapter for conformance/verify.py.
It prints a JSON summary on stdout and writes raw checker reports below
--report-dir. It never treats the checker exit code alone as evidence.
"""
import argparse
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[3]
HERE = Path(__file__).resolve().parent
EXPECTED_COMMIT = "d07d07732538f11d5def03931edfc956b88ecb09"
EXPECTED_VERSION_MARKER = "gd07d07732"
CHECKER_SUITE = "cf:1.12"
VERSION_MESSAGE = '§2.6.1 Conventions global attribute does not contain "CF-1.12"'
FIXTURES = [
    "native_grid",
    "native_swath",
    "native_4d",
    "native_static",
    "series_grid",
    "series_root_grid",
    "series_swath",
    "series_root_swath",
    "series_4d",
    "series_static",
    "mosaic_grid",
    "mosaic_swath",
    "mosaic_4d",
    "mosaic_static",
]


def ensure_environment():
    try:
        import compliance_checker  # noqa: F401
        import netCDF4  # noqa: F401

        return
    except ImportError:
        pass
    candidates = []
    if os.environ.get("H5JIVE_IOOS_PYTHON"):
        candidates.append(Path(os.environ["H5JIVE_IOOS_PYTHON"]))
    candidates.extend(
        [
            HERE / ".venv" / "bin" / "python",
            HERE / ".venv" / "Scripts" / "python.exe",
        ]
    )
    for candidate in candidates:
        if candidate.is_file():
            os.execv(str(candidate), [str(candidate), str(Path(__file__).resolve()), *sys.argv[1:]])
    raise SystemExit(
        "The pinned IOOS compliance-checker is not importable. Create "
        "conformance/independent/ioos/.venv with requirements.txt or set "
        "H5JIVE_IOOS_PYTHON to the pinned environment's Python."
    )


def find_checker(explicit):
    if explicit:
        path = Path(explicit)
        if path.is_file():
            return path
        raise RuntimeError(f"Compliance checker executable not found: {explicit}")
    if os.environ.get("H5JIVE_COMPLIANCE_CHECKER"):
        path = Path(os.environ["H5JIVE_COMPLIANCE_CHECKER"])
        if path.is_file():
            return path
        raise RuntimeError(f"H5JIVE_COMPLIANCE_CHECKER does not exist: {path}")
    sibling = Path(sys.executable).parent / (
        "compliance-checker.exe" if os.name == "nt" else "compliance-checker"
    )
    if sibling.is_file():
        return sibling
    found = shutil.which("compliance-checker")
    if found:
        return Path(found)
    raise RuntimeError("Compliance checker executable not found")


def checker_identity(checker):
    version = subprocess.run(
        [str(checker), "--version"],
        cwd=ROOT,
        capture_output=True,
        text=True,
        check=False,
    )
    if version.returncode != 0:
        raise RuntimeError(f"Unable to read compliance-checker version: {version.stderr or version.stdout}")
    version_text = version.stdout.strip()
    if EXPECTED_VERSION_MARKER not in version_text:
        raise RuntimeError(
            f"Expected pinned IOOS compliance-checker commit {EXPECTED_COMMIT} "
            f"({EXPECTED_VERSION_MARKER}), found: {version_text}"
        )
    suites = subprocess.run(
        [str(checker), "-l"],
        cwd=ROOT,
        capture_output=True,
        text=True,
        check=False,
    )
    if suites.returncode != 0 or CHECKER_SUITE not in suites.stdout:
        raise RuntimeError(
            f"Pinned compliance checker does not provide the {CHECKER_SUITE} suite: "
            f"{suites.stdout}{suites.stderr}"
        )
    return {
        "package": "ioos/compliance-checker",
        "version": version_text,
        "pinned_commit": EXPECTED_COMMIT,
        "suite": CHECKER_SUITE,
    }


def generate_fixtures(fixture_dir):
    cargo = os.environ.get("CARGO", "cargo")
    completed = subprocess.run(
        [
            cargo,
            "run",
            "--locked",
            "-p",
            "h5jive-data",
            "--example",
            "cf_export_fixtures",
            "--",
            str(fixture_dir),
        ],
        cwd=ROOT,
        capture_output=True,
        text=True,
        check=False,
    )
    if completed.returncode != 0:
        raise RuntimeError(
            "Fixture generation failed:\n" + completed.stdout + completed.stderr
        )
    fixtures = {}
    for line in completed.stdout.splitlines():
        if line.startswith("FIXTURE "):
            _, name, path = line.split(" ", 2)
            fixtures[name] = Path(path)
    missing = [name for name in FIXTURES if name not in fixtures]
    if missing:
        raise RuntimeError(f"Fixture generator omitted: {', '.join(missing)}")
    return fixtures


def inspect_fixture(path):
    import netCDF4

    def group_count(group):
        return sum(1 + group_count(child) for child in group.groups.values())

    with netCDF4.Dataset(path) as dataset:
        conventions = getattr(dataset, "Conventions", "")
        tokens = [token for token in re.split(r"[\s,]+", str(conventions)) if token]
        if "CF-1.13" not in tokens:
            raise RuntimeError(
                f"{path.name} must declare CF-1.13 in Conventions, found {conventions!r}"
            )
        return {"conventions": tokens, "group_count": group_count(dataset)}


def allowed_failure(section, message):
    if message == VERSION_MESSAGE:
        return (
            "The export declares CF-1.13; the pinned checker's latest available suite is "
            "cf:1.12, whose version check predates CF 1.13. H5Jive tests separately assert "
            "the CF-1.13 declaration."
        )
    if section == "§2.4 Dimensions" and "spatio-temporal dimensions are not in the recommended order" in message:
        if "are time (T), row (A), column (A) (with U: other/unknown; L: unlimited)." in message:
            return (
                "The cf:1.12 dimension-order heuristic labels auxiliary-coordinate dimensions "
                "(A) instead of (Y)/(X); H5Jive's time,row,column order is T,Y,X."
            )
        if (
            "are time (T), latitude (Y), longitude (X), channel (U)" in message
            or "are time (T), latitude (Y), longitude (X), channel_0 (U)" in message
        ):
            return (
                "H5Jive's 4D data model stores spectral channels as the trailing dimension; "
                "moving that non-spatiotemporal axis left of time would break the 4D layout contract."
            )
    return None


def run_one(checker, path, report_path, grouped):
    command = [
        str(checker),
        "-t",
        CHECKER_SUITE,
        "-c",
        "strict",
        "-f",
        "json_new",
        "-o",
        str(report_path),
    ]
    skipped = []
    if grouped:
        command.extend(["-s", "check_invalid_same_named_dimension_across_groups"])
        skipped.append(
            {
                "check": "check_invalid_same_named_dimension_across_groups",
                "reason": (
                    "The cf:1.12 implementation assumes a local 'time' dimension in every "
                    "group and compares NetCDF Dimension object identity across sibling groups "
                    "instead of checking out-of-group variable references required by CF 1.13 "
                    "section 2.7.1. H5Jive grouped exports contain no out-of-group references; "
                    "equivalent checks are covered by cf_exports_keep_group_references_local."
                ),
            }
        )
    command.append(str(path))
    completed = subprocess.run(
        command, cwd=ROOT, capture_output=True, text=True, check=False
    )
    if not report_path.is_file():
        raise RuntimeError(
            f"compliance-checker produced no JSON for {path.name}:\n"
            + completed.stdout
            + completed.stderr
        )
    payload = json.loads(report_path.read_text(encoding="utf-8"))
    result = payload[str(path)][CHECKER_SUITE]
    if result.get("possible_points", 0) <= 0:
        raise RuntimeError(f"compliance-checker ran no checks for {path.name}")
    possible_points = 0
    unexpected = []
    allowed = []
    for priority, key in (
        ("high", "high_priorities"),
        ("medium", "medium_priorities"),
        ("low", "low_priorities"),
    ):
        for item in result.get(key, []):
            score, total = item.get("value", [0, 0])
            possible_points += total
            if score >= total:
                continue
            section = item.get("name", "")
            messages = list(item.get("msgs") or [])
            if not messages:
                unexpected.append(
                    {
                        "priority": priority,
                        "section": section,
                        "message": "(checker reported failure without a message)",
                    }
                )
                continue
            for message in messages:
                reason = allowed_failure(section, message)
                if reason:
                    allowed.append(
                        {
                            "priority": priority,
                            "section": section,
                            "message": message,
                            "reason": reason,
                        }
                    )
                else:
                    unexpected.append(
                        {
                            "priority": priority,
                            "section": section,
                            "message": message,
                        }
                    )
    return {
        "passed": not unexpected,
        "checker_suite": CHECKER_SUITE,
        "checker_exit_code": completed.returncode,
        "possible_points": possible_points,
        "high_failures": sum(1 for item in unexpected if item["priority"] == "high"),
        "medium_failures": sum(1 for item in unexpected if item["priority"] == "medium"),
        "low_failures": sum(1 for item in unexpected if item["priority"] == "low"),
        "unexpected_failures": unexpected,
        "allowed_failures": allowed,
        "skipped_checker_checks": skipped,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--checker", default="", help="Path to compliance-checker executable")
    parser.add_argument(
        "--report-dir",
        type=Path,
        default=Path(
            os.environ.get(
                "H5JIVE_IOOS_REPORT_DIR",
                str(ROOT / "conformance" / "results" / "independent-ioos"),
            )
        ),
        help="Directory for raw checker JSON reports and summary.json",
    )
    args = parser.parse_args()
    ensure_environment()
    checker = find_checker(args.checker)
    identity = checker_identity(checker)
    args.report_dir.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="h5jive-cf-fixtures-") as temporary:
        fixtures = generate_fixtures(Path(temporary))
        checks = {}
        for name in FIXTURES:
            path = fixtures[name]
            details = inspect_fixture(path)
            raw_report = args.report_dir / f"{name}.json"
            result = run_one(checker, path, raw_report, details["group_count"] >= 2)
            result["artifact"] = path.name
            result["declared_conventions"] = details["conventions"]
            result["group_count"] = details["group_count"]
            checks[name] = result
    summary = {
        "schema_version": 1,
        "adapter": "ioos-json",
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
        print(f"Independent CF check failed: {error}", file=sys.stderr)
        sys.exit(1)
