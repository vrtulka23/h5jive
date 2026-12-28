"""Shared conformance plumbing; scientific calculations stay in each adapter."""
import os
from pathlib import Path
import shlex
import shutil
import subprocess

ROOT = Path(__file__).resolve().parents[1]
REPORT_ROOT_ENV = "H5JIVE_CONFORMANCE_REPORT_DIR"
LEGACY_REPORT_ENV = {
    "ioos": "H5JIVE_IOOS_REPORT_DIR",
    "hdf5": "H5JIVE_HDF5_REPORT_DIR",
    "netcdf": "H5JIVE_NETCDF_REPORT_DIR",
    "real-products": "H5JIVE_REAL_PRODUCTS_REPORT_DIR",
    "gdal": "H5JIVE_GDAL_REPORT_DIR",
}


def report_directory(kind, explicit=None, *, environ=None):
    """Explicit CLI path, legacy adapter path, shared root, then local default."""
    environment = os.environ if environ is None else environ
    if explicit is not None:
        return Path(explicit).resolve()
    legacy = LEGACY_REPORT_ENV.get(kind)
    if legacy and environment.get(legacy):
        return Path(environment[legacy]).resolve()
    root = Path(environment.get(REPORT_ROOT_ENV, ROOT / "conformance/results"))
    return (root / ("independent-" + kind)).resolve()


def report_environment(output_dir, environment=None):
    """Route every adapter into the selected verifier output, preserving aliases."""
    result = dict(os.environ if environment is None else environment)
    root = Path(output_dir).resolve()
    result[REPORT_ROOT_ENV] = str(root)
    for kind, variable in LEGACY_REPORT_ENV.items():
        result[variable] = str(root / ("independent-" + kind))
    return result


def find_tool(name):
    found = shutil.which(name)
    if not found:
        raise RuntimeError(f"Required conformance tool not found on PATH: {name}")
    return Path(found)


def run_process(argv, *, cwd=ROOT, env=None, input=None, text=True,
                capture_output=True, check=False, log_path=None, append=False,
                require_output=False, label=None, redact=None):
    """Keep stdout/stderr separate; record full diagnostics before validating."""
    command = [str(argument) for argument in argv]
    completed = subprocess.run(command, cwd=cwd, env=env, input=input,
                               text=text, capture_output=capture_output, check=False)
    if log_path is not None:
        content = (f"$ {shlex.join(command)}\n[exit {completed.returncode}]\n"
                   f"--- stdout ---\n{completed.stdout}\n"
                   f"--- stderr ---\n{completed.stderr}\n")
        if redact is not None:
            content = redact(content)
        with Path(log_path).open("a" if append else "w", encoding="utf-8") as stream:
            stream.write(content)
    description = label or Path(command[0]).name
    if (check or require_output) and completed.returncode != 0:
        message = (f"{description} exited {completed.returncode}:\n"
                   f"--- stdout ---\n{completed.stdout}\n"
                   f"--- stderr ---\n{completed.stderr}")
        raise RuntimeError(redact(message) if redact else message)
    if require_output and not completed.stdout.strip():
        raise RuntimeError(f"{description} produced empty output")
    return completed


def invoke(argv, log_path=None):
    completed = run_process(argv, log_path=log_path)
    return completed.returncode, completed.stdout, completed.stderr


def run_required(argv, log_path, label):
    return run_process(argv, log_path=log_path, label=label, require_output=True).stdout


class FixtureCheck:
    """One strict assertion envelope; allowed omissions always need reasons."""
    def __init__(self, name=None, *, redact=None):
        self.name = name
        self.assertions = []
        self.unexpected_failures = []
        self.failures = self.unexpected_failures  # Historical GDAL/real-product API.
        self.allowed_limitations = []
        self.skipped_checks = []
        self.redact = redact

    def check(self, name, condition, detail=None):
        passed = bool(condition)
        if not passed and not detail:
            detail = "assertion failed"
        entry = {"name": name, "passed": passed}
        if detail is not None:
            entry["detail"] = self.redact(str(detail)) if self.redact else str(detail)
        self.assertions.append(entry)
        if not passed:
            self.unexpected_failures.append({"check": name, "detail": entry["detail"]})
        return passed

    def skip(self, name, reason):
        if not isinstance(reason, str) or not reason.strip():
            raise ValueError("skipped checks need a written reason")
        self.skipped_checks.append({"check": name, "reason": reason})

    def result(self):
        if not self.assertions:
            self.check("fixture verification executed", False, "no assertions were recorded")
        return {
            "passed": not self.unexpected_failures and all(a["passed"] for a in self.assertions),
            "possible_points": len(self.assertions),
            "assertions": self.assertions,
            "unexpected_failures": self.unexpected_failures,
            "allowed_limitations": self.allowed_limitations,
            "skipped_checks": self.skipped_checks,
        }
