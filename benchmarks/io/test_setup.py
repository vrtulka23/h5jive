"""Exercise launcher selection and quoting without compiling or drawing a GUI."""

import json
import os
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "setup.sh"


class LauncherTests(unittest.TestCase):
    def test_selected_scenes_and_all_case_arguments_are_forwarded(self):
        # /bin/bash also exercises macOS's older Bash when available.
        bash = "/bin/bash" if Path("/bin/bash").exists() else shutil.which("bash")
        if not bash:
            self.skipTest("Bash is required for the launcher")
        with tempfile.TemporaryDirectory(prefix="h5jive-benchmark-test-") as temporary:
            root = Path(temporary)
            stub = root / "record.py"
            stub.write_text(
                "import json, os, sys\n"
                "with open(os.environ['BENCHMARK_TEST_LOG'], 'a') as f:\n"
                "    f.write(json.dumps(sys.argv[1:]) + '\\n')\n"
            )
            env = dict(os.environ, BENCHMARK_TEST_LOG=str(root / "calls.jsonl"),
                       BENCHMARK_TEST_PYTHON=sys.executable, BENCHMARK_TEST_STUB=str(stub),
                       CARGO_TARGET_DIR=str(root / "target with spaces"))
            def executable(path, role):
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text('#!/bin/sh\nexec "$BENCHMARK_TEST_PYTHON" "$BENCHMARK_TEST_STUB" '
                                + role + ' "$@"\n')
                path.chmod(0o755)
                return path
            env["H5JIVE_BIN"] = str(executable(root / "gui with spaces", "gui"))
            executable(root / "bin" / "cargo", "cargo")
            executable(Path(env["CARGO_TARGET_DIR"]) / "release/examples/io_benchmark", "runner")
            env["PATH"] = str(root / "bin") + os.pathsep + env["PATH"]
            subprocess.run([bash, str(SCRIPT), "--scene", "avuelo-true-color-globe",
                            "--scenes", "scene file.dip"], env=env, check=True, capture_output=True)
            # Empty optional argument arrays must also work under Bash 3.2 and set -u.
            subprocess.run([bash, str(SCRIPT), "--run", "all", "--no-plot",
                            "--output", "result directory"], env=env, check=True, capture_output=True)
            calls = [json.loads(line) for line in (root / "calls.jsonl").read_text().splitlines()]
            self.assertEqual(calls[0], ["gui", "--screenshots", "scene file.dip",
                                        "--scene", "avuelo-true-color-globe"])
            self.assertEqual(calls[-1], ["runner", "--output", "result directory"])

    def test_missing_values_and_unknown_flags_fail_before_building(self):
        for flags in [["--samples"], ["--scene", "--screenshots"], ["--unknown"],
                      ["--plot-columns", "0"], ["--plot-columns", "-2"],
                      ["--suite", "typo"], ["--input", "fixture.nc"]]:
            result = subprocess.run(["bash", str(SCRIPT), *flags], capture_output=True, text=True)
            self.assertEqual(result.returncode, 2)


if __name__ == "__main__":
    unittest.main()
