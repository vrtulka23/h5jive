"""Shared execution and evidence envelope; scientific expectations live in adapters."""
import hashlib
import json
import os
from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parents[3]
HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(ROOT))
from conformance.evidence import FixtureCheck, run_process


class Check(FixtureCheck):
    def __init__(self):
        super().__init__(redact=private_text)


def execute(argv, *, stdin=None, env=None, log=None):
    return run_process(argv, input=stdin, env=env, log_path=log,
                       check=True, redact=private_text).stdout


def private_text(text):
    return text.replace(str(ROOT), "<repository>").replace(str(Path.home()), "/home/user")


def build_reader(directory):
    execute(["cargo", "build", "--locked", "-p", "h5jive-data", "--example", "independent_workflow_read"],
            log=directory / "build.log")
    target = Path(os.environ.get("CARGO_TARGET_DIR", "target"))
    if not target.is_absolute():
        target = ROOT / target
    if os.environ.get("CARGO_BUILD_TARGET"):
        target = target / os.environ["CARGO_BUILD_TARGET"]
    return target / "debug/examples" / ("independent_workflow_read.exe" if os.name == "nt" else "independent_workflow_read")


def read_h5jive(reader, plan):
    return json.loads(execute([reader], stdin=json.dumps(plan)))


def sha256(path):
    h = hashlib.sha256()
    with Path(path).open("rb") as stream:
        for block in iter(lambda: stream.read(1024 * 1024), b""):
            h.update(block)
    return h.hexdigest()


def array_check(check, name, actual, expected, *, rtol=1e-12, atol=1e-12):
    import numpy as np
    a, b = np.asarray(actual, dtype=float), np.asarray(expected, dtype=float)
    passed = a.shape == b.shape and np.allclose(a, b, rtol=rtol, atol=atol, equal_nan=True)
    detail = f"shapes {a.shape}/{b.shape}"
    if a.shape == b.shape and a.size:
        finite = np.isfinite(a) & np.isfinite(b)
        if finite.any():
            detail += f"; maximum finite absolute error {np.max(np.abs(a[finite]-b[finite])):.9g}"
    check.check(name, passed, detail)


def summary(adapter, tools, checks, **extra):
    return dict(schema_version=1, adapter=adapter,
                checker=dict(package="H5Jive independent scientific workflow adapters", version="1",
                             tools=tools), checks={name: c.result() for name, c in checks.items()}, **extra)


def save_report(directory, report):
    text = json.dumps(report, indent=2, allow_nan=False) + "\n"
    (directory / "summary.json").write_text(private_text(text))
    print(private_text(text), end="")
    return 0 if all(c["passed"] for c in report["checks"].values()) else 1
