#!/usr/bin/env python3
"""Verify traceable standards/scientific evidence without claiming untested coverage.

Exit 0: complete scoped conformance; exit 1: evidence/catalog/test failure;
exit 2: incomplete coverage. --check-implemented permits exit 0 for passing
regressions while retaining INCOMPLETE in every report and console summary.
No shell is used to execute check commands.
"""
import argparse
import datetime
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
BASE = ROOT / "conformance"
STATUSES = {"planned", "in_progress", "implemented", "not_applicable"}
ADAPTERS = {
    "libtest",
    "ioos-json",
    "hdf5-json",
    "netcdf-json",
    "real-products-json",
    "gdal-json",
    "cftime-json",
    "numpy-spectrum-json",
    "enmap-json",
    "prismaread-json",
}
BACKEND_ADAPTERS = {
    "hdf5-json": ("h5dump", "h5ls", "h5diff", "h5repack"),
    "netcdf-json": ("ncdump", "nccopy", "nc-config"),
    "real-products-json": ("ncdump", "nc-config"),
    "gdal-json": ("gdalinfo", "gdal_translate", "tiffinfo", "tiffdump"),
    "cftime-json": ("python", "cftime"),
    "numpy-spectrum-json": ("python", "numpy"),
    "enmap-json": ("gdalinfo", "gdal_translate", "gdaltransform"),
    "prismaread-json": ("Rscript", "prismaread", "raster", "hdf5r", "h5py"),
}


def identifier(value):
    if not isinstance(value, str) or not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9_.-]*", value):
        raise ValueError(f"Invalid evidence identifier: {value!r}")
    return value


def repo_file(name, root=ROOT):
    path = (root / name).resolve()
    if not path.is_relative_to(root.resolve()) or not path.is_file():
        raise ValueError(f"Missing or out-of-repository evidence file: {name}")
    return path


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def load_catalog(path, root=ROOT):
    catalog = json.loads(path.read_text(encoding="utf-8"))
    for key in ["schema_version", "id", "title", "category", "target", "scope", "inventory_reviewed", "requirements", "checks", "sources"]:
        if key not in catalog:
            raise ValueError(f"Catalog is missing {key}: {path}")
    if catalog["schema_version"] != 1 or type(catalog["inventory_reviewed"]) is not bool:
        raise ValueError("Unsupported schema or invalid inventory_reviewed flag")
    identifier(catalog["id"])
    if not isinstance(catalog["requirements"], list) or not catalog["requirements"]:
        raise ValueError("An empty requirement inventory cannot establish conformance")
    if not catalog["scope"].strip() or catalog["category"] not in {"standard", "scientific", "engineering"}:
        raise ValueError("A catalog requires an explicit scope and category")
    check_ids = set()
    for check in catalog["checks"]:
        identifier(check["id"])
        if check["id"] in check_ids:
            raise ValueError(f"Duplicate check: {check['id']}")
        check_ids.add(check["id"])
        adapter = check.get("adapter", "libtest")
        if adapter not in ADAPTERS:
            raise ValueError(f"Unsupported evidence adapter: {adapter}")
        command = check.get("command")
        if not isinstance(command, list) or not command or not all(isinstance(arg, str) and arg for arg in command):
            raise ValueError("Check commands must be nonempty argv arrays")
        expected = check.get("expected_tests", [])
        if (not expected or not all(isinstance(item, str) and item for item in expected)
                or len(set(expected)) != len(expected)):
            raise ValueError(f"Named, unique regression tests are required: {check['id']}")
        files = [repo_file(name, root) for name in check.get("test_files", [])]
        if not files:
            raise ValueError(f"No test sources for {check['id']}")
        text = "\n".join(file.read_text(encoding="utf-8") for file in files)
        for test in expected:
            if adapter == "libtest":
                if not re.search(r"\bfn\s+" + re.escape(test.split("::")[-1]) + r"\s*\(", text):
                    raise ValueError(f"Test implementation not found: {test}")
            elif not re.search(r"[\"']" + re.escape(test) + r"[\"']", text):
                raise ValueError(f"Independent evidence fixture not found: {test}")
    requirement_ids = set()
    for requirement in catalog["requirements"]:
        rid = identifier(requirement["id"])
        if rid in requirement_ids:
            raise ValueError(f"Duplicate requirement: {rid}")
        requirement_ids.add(rid)
        if requirement.get("status") not in STATUSES or requirement.get("level") not in {"required", "recommended"}:
            raise ValueError(f"Invalid requirement status or level: {rid}")
        if not requirement.get("statement", "").strip():
            raise ValueError(f"Empty requirement: {rid}")
        checks = requirement.get("checks", [])
        if not set(checks).issubset(check_ids):
            raise ValueError(f"Unknown check for {rid}")
        implementations = requirement.get("implementation", [])
        for name in implementations:
            repo_file(name, root)
        if requirement["status"] == "implemented" and (not checks or not implementations):
            raise ValueError(f"Implemented requirement needs code and test evidence: {rid}")
        if requirement["status"] == "not_applicable" and not requirement.get("justification", "").strip():
            raise ValueError(f"Not-applicable requirement needs an explicit justification: {rid}")
    for source in catalog["sources"]:
        if digest(repo_file(source["path"], root)) != source["sha256"]:
            raise ValueError(f"Pinned source changed: {source['path']}")
    return catalog


def verified_tests(output):
    # Cargo can return success when a misspelled filter executes zero tests.
    # Ignored tests and filtered-out tests never count as evidence.
    return set(re.findall(r"^test (\S+) \.\.\. ok\s*$", output, re.MULTILINE))


def ioos_json_results(output):
    try:
        summary = json.loads(output)
    except json.JSONDecodeError as error:
        return set(), {}, None, f"invalid independent checker JSON: {error}"
    if not isinstance(summary, dict):
        return set(), {}, None, "independent checker output is not a JSON object"
    if summary.get("schema_version") != 1 or summary.get("adapter") != "ioos-json":
        return set(), {}, None, "unsupported independent checker summary"
    checker = summary.get("checker")
    if not isinstance(checker, dict) or not all(
        isinstance(checker.get(key), str) and checker[key].strip()
        for key in ("version", "pinned_commit", "suite")
    ):
        return set(), {}, None, "independent checker identity is missing"
    checks = summary.get("checks")
    if not isinstance(checks, dict) or not checks:
        return set(), {"checker": checker}, None, "independent checker ran no fixtures"
    observed = set()
    problems = []
    for name, result in checks.items():
        if not isinstance(name, str) or not isinstance(result, dict):
            problems.append(f"malformed result for {name!r}")
            continue
        allowed = result.get("allowed_failures")
        unexpected = result.get("unexpected_failures")
        skipped = result.get("skipped_checker_checks")
        possible_points = result.get("possible_points")
        suite = result.get("checker_suite")
        exit_code = result.get("checker_exit_code")
        declared = result.get("declared_conventions")
        valid = (
            result.get("passed") is True
            and isinstance(unexpected, list)
            and not unexpected
            and isinstance(allowed, list)
            and all(isinstance(item, dict) and isinstance(item.get("reason"), str)
                    and item["reason"].strip() for item in allowed)
            and isinstance(skipped, list)
            and all(isinstance(item, dict) and isinstance(item.get("reason"), str)
                    and item["reason"].strip() for item in skipped)
            and isinstance(possible_points, int)
            and not isinstance(possible_points, bool)
            and possible_points > 0
            and isinstance(suite, str)
            and bool(suite.strip())
            and isinstance(exit_code, int)
            and not isinstance(exit_code, bool)
            and isinstance(declared, list)
            and "CF-1.13" in declared
        )
        if valid:
            observed.add(name)
        else:
            problems.append(f"{name} failed independent evidence validation")
    details = {"checker": checker}
    if problems:
        return set(observed), details, None, "; ".join(problems)
    return observed, details, None, None


def nonempty_text(value):
    return isinstance(value, str) and bool(value.strip())


def backend_json_results(output, adapter):
    required_tools = BACKEND_ADAPTERS[adapter]
    try:
        summary = json.loads(output)
    except json.JSONDecodeError as error:
        return set(), {}, None, f"invalid independent checker JSON: {error}"
    if not isinstance(summary, dict):
        return set(), {}, None, "independent checker output is not a JSON object"
    if summary.get("schema_version") != 1 or summary.get("adapter") != adapter:
        return set(), {}, None, "unsupported independent checker summary"
    checker = summary.get("checker")
    tools = checker.get("tools") if isinstance(checker, dict) else None
    if not (
        isinstance(checker, dict)
        and nonempty_text(checker.get("package"))
        and nonempty_text(checker.get("version"))
        and isinstance(tools, dict)
        and all(nonempty_text(tools.get(name)) for name in required_tools)
    ):
        return set(), {}, None, "independent checker identity is missing"
    checks = summary.get("checks")
    if not isinstance(checks, dict) or not checks:
        return set(), {"checker": checker}, None, "independent checker ran no fixtures"
    observed = set()
    problems = []
    for name, result in checks.items():
        if not isinstance(name, str) or not isinstance(result, dict):
            problems.append(f"malformed result for {name!r}")
            continue
        assertions = result.get("assertions")
        unexpected = result.get("unexpected_failures")
        limitations = result.get("allowed_limitations")
        skipped = result.get("skipped_checks")
        possible_points = result.get("possible_points")
        valid = (
            result.get("passed") is True
            and isinstance(assertions, list)
            and bool(assertions)
            and all(
                isinstance(item, dict)
                and item.get("passed") is True
                and nonempty_text(item.get("name"))
                for item in assertions
            )
            and isinstance(possible_points, int)
            and not isinstance(possible_points, bool)
            and possible_points > 0
            and len(assertions) == possible_points
            and isinstance(unexpected, list)
            and not unexpected
            and isinstance(limitations, list)
            and all(
                isinstance(item, dict) and nonempty_text(item.get("reason"))
                for item in limitations
            )
            and isinstance(skipped, list)
            and all(
                isinstance(item, dict)
                and nonempty_text(item.get("check"))
                and nonempty_text(item.get("reason"))
                for item in skipped
            )
        )
        if valid:
            observed.add(name)
        else:
            problems.append(f"{name} failed independent evidence validation")
    details = {"checker": checker}
    if problems:
        return set(observed), details, None, "; ".join(problems)
    return observed, details, None, None


def evaluate_check(check, exit_code, output):
    adapter = check.get("adapter", "libtest")
    expected = set(check["expected_tests"])
    if adapter == "libtest":
        observed = verified_tests(output)
        missing = sorted(expected - observed)
        return exit_code == 0 and not missing, observed, missing, {"adapter": adapter}, None
    if adapter == "ioos-json":
        observed, details, _, problem = ioos_json_results(output)
    elif adapter in BACKEND_ADAPTERS:
        observed, details, _, problem = backend_json_results(output, adapter)
    else:
        raise ValueError(f"Unsupported evidence adapter: {adapter}")
    missing = sorted(expected - observed)
    if exit_code != 0:
        return False, observed, missing, {"adapter": adapter, **details}, problem or f"independent checker exited {exit_code}"
    if problem:
        return False, observed, missing, {"adapter": adapter, **details}, problem
    if missing:
        return False, observed, missing, {"adapter": adapter, **details}, "expected independent evidence missing: " + ", ".join(missing)
    return True, observed, missing, {"adapter": adapter, **details}, None


def classify(catalog, results):
    failed = [check["id"] for check in catalog["checks"] if not results[check["id"]]["passed"]]
    missing = [requirement["id"] for requirement in catalog["requirements"]
               if requirement["level"] == "required" and requirement["status"] not in {"implemented", "not_applicable"}]
    if failed:
        return "FAIL", missing, failed
    if not catalog["inventory_reviewed"] or missing:
        return "INCOMPLETE", missing, failed
    return "PASS", missing, failed


def git(*args):
    result = subprocess.run(["git", *args], cwd=ROOT, capture_output=True, check=False)
    if result.returncode:
        raise ValueError("Unable to establish source revision for the evidence report")
    return result.stdout


def run_catalog(catalog, output_dir, cache):
    started = datetime.datetime.now(datetime.timezone.utc).isoformat()
    results = {}
    for check in catalog["checks"]:
        key = (tuple(check["command"]), str(output_dir))
        if key not in cache:
            environment = os.environ.copy()
            environment["H5JIVE_IOOS_REPORT_DIR"] = str(output_dir / "independent-ioos")
            environment["H5JIVE_HDF5_REPORT_DIR"] = str(output_dir / "independent-hdf5")
            environment["H5JIVE_NETCDF_REPORT_DIR"] = str(output_dir / "independent-netcdf")
            environment["H5JIVE_REAL_PRODUCTS_REPORT_DIR"] = str(
                output_dir / "independent-real-products"
            )
            environment["H5JIVE_GDAL_REPORT_DIR"] = str(output_dir / "independent-gdal")
            completed = subprocess.run(check["command"], cwd=ROOT, env=environment, text=True, capture_output=True, check=False)
            cache[key] = (completed.returncode, completed.stdout, completed.stderr)
        exit_code, output, diagnostics = cache[key]
        passed, observed, missing_tests, details, error = evaluate_check(check, exit_code, output)
        log = output_dir / f"{catalog['id']}-{check['id']}.log"
        log.write_text(output + ("\n--- stderr ---\n" + diagnostics if diagnostics else ""), encoding="utf-8")
        result = {"passed": passed, "exit_code": exit_code,
                  "command": check["command"], "verified_tests": sorted(observed),
                  "missing_tests": missing_tests, "log": log.name,
                  "adapter": details.get("adapter", "libtest")}
        if "checker" in details:
            result["checker"] = details["checker"]
        if error:
            result["error"] = error
        results[check["id"]] = result
    status, missing, failed = classify(catalog, results)
    evidence = {"Cargo.toml", "Cargo.lock", "conformance/verify.py", "conformance/registry.json"}
    for requirement in catalog["requirements"]:
        evidence.update(requirement.get("implementation", []))
    for check in catalog["checks"]:
        evidence.update(check["test_files"])
    for source in catalog["sources"]:
        evidence.add(source["path"])
    report = {"schema_version": 1, "catalog": catalog["id"], "target": catalog["target"],
              "scope": catalog["scope"], "status": status, "started_at": started,
              "finished_at": datetime.datetime.now(datetime.timezone.utc).isoformat(),
              "commit": git("rev-parse", "HEAD").decode().strip(),
              "dirty": bool(git("status", "--porcelain")),
              "tracked_diff_sha256": hashlib.sha256(git("diff", "--binary", "HEAD")).hexdigest(),
              "catalog_sha256": hashlib.sha256(json.dumps(catalog, sort_keys=True).encode()).hexdigest(),
              "evidence_sha256": {name: digest(repo_file(name)) for name in sorted(evidence)},
              "environment": {"python": platform.python_version(), "platform": platform.platform()},
              "inventory_reviewed": catalog["inventory_reviewed"], "missing_requirements": missing,
              "failed_checks": failed, "checks": results,
              "requirements": [{"id": r["id"], "level": r["level"], "status": r["status"], "checks": r["checks"]} for r in catalog["requirements"]]}
    path = output_dir / f"{catalog['id']}.json"
    path.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    print(f"{catalog['id']}: {status}; {len(results) - len(failed)}/{len(results)} checks passed; {len(missing)} required items unfinished; inventory reviewed: {catalog['inventory_reviewed']}")
    print(f"  Report: {path}")
    return status


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("catalog", nargs="?", help="Catalog ID from conformance/registry.json")
    parser.add_argument("--all", action="store_true", help="Verify every registered catalog")
    parser.add_argument("--catalog-only", action="store_true", help="Check catalog integrity only; does not execute or certify conformance")
    parser.add_argument("--check-implemented", action="store_true", help="Run regression evidence while explicitly permitting INCOMPLETE coverage")
    parser.add_argument("--output-dir", type=Path, default=BASE / "results")
    args = parser.parse_args(argv)
    registry = json.loads((BASE / "registry.json").read_text())
    if registry.get("schema_version") != 1:
        raise ValueError("Unsupported registry schema")
    ids = [identifier(entry["id"]) for entry in registry["catalogs"]]
    if len(set(ids)) != len(ids):
        raise ValueError("Duplicate catalog in registry")
    selected = [entry for entry in registry["catalogs"] if args.all or entry["id"] == args.catalog]
    if not selected:
        parser.error("Select a registered catalog or --all")
    cache = {}
    statuses = []
    for entry in selected:
        catalog = load_catalog(repo_file("conformance/" + entry["path"]))
        if catalog["id"] != entry["id"]:
            raise ValueError("Registry and catalog IDs disagree")
        if args.catalog_only:
            print(f"{entry['id']}: catalog integrity OK (conformance not assessed)")
            continue
        args.output_dir.mkdir(parents=True, exist_ok=True)
        statuses.append(run_catalog(catalog, args.output_dir, cache))
    if "FAIL" in statuses:
        return 1
    if "INCOMPLETE" in statuses and not args.check_implemented:
        return 2
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (ValueError, KeyError, TypeError, OSError, json.JSONDecodeError) as error:
        print(f"Conformance verification failed: {error}", file=sys.stderr)
        sys.exit(1)
