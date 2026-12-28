#!/usr/bin/env python3
"""Run external scientific references; missing prerequisites fail, never skip."""
import argparse
import importlib
import os
from pathlib import Path
import sys
import tempfile

HERE = Path(__file__).resolve().parent
venv = HERE / ".venv" / ("Scripts/python.exe" if os.name == "nt" else "bin/python")
if venv.is_file() and Path(sys.prefix).resolve() != (HERE / ".venv").resolve():
    os.execv(str(venv), [str(venv), str(Path(__file__).resolve()), *sys.argv[1:]])

from common import ROOT, Check, build_reader, save_report, summary, private_text
from conformance.evidence import report_directory


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", choices=["calendars", "spectra", "enmap", "prisma"], required=True)
    parser.add_argument("--input", type=Path, help="Additional authorized real product; absence of this flag runs mandatory small fixtures")
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    if args.input and args.check not in {"enmap", "prisma"}:
        parser.error("--input is supported only by the EnMAP and PRISMA product checks")
    directory = report_directory(args.check, args.output)
    directory.mkdir(parents=True, exist_ok=True)
    # CSV publication correctly refuses overwrites: each execution needs fresh
    # owned artifacts, while summary.json remains the latest report.
    workspace = Path(tempfile.mkdtemp(prefix="run-", dir=directory))
    try:
        module = importlib.import_module(args.check)
        reader = build_reader(workspace) if args.check != "spectra" else None
        report = module.run(reader, workspace, args)
        report["artifacts"] = workspace.name
        return save_report(directory, report)
    except Exception as error:
        # A partial report can never supply passing evidence for the verifier.
        c = Check()
        c.check("reference execution completed", False, str(error))
        adapters = dict(calendars="cftime-json", spectra="numpy-spectrum-json", enmap="enmap-json", prisma="prismaread-json")
        return save_report(directory, summary(adapters[args.check], {}, {"execution": c}))


if __name__ == "__main__":
    sys.exit(main())
