"""Guard against false passing conformance reports."""
import importlib.util
import copy
import json
from pathlib import Path
import tempfile
import unittest

spec = importlib.util.spec_from_file_location("verifier", Path(__file__).parents[1] / "verify.py")
v = importlib.util.module_from_spec(spec)
spec.loader.exec_module(v)


class EvidenceTests(unittest.TestCase):
    def test_zero_tests_or_ignored_tests_do_not_count(self):
        self.assertEqual(v.verified_tests("test a ... ignored\ntest result: ok. 0 passed; 1 ignored\n"), set())
        self.assertEqual(v.verified_tests("test a ... ok\ntest b ... FAILED\n"), {"a"})

    def test_green_tests_cannot_hide_unfinished_requirements(self):
        catalog = {"checks": [{"id": "a"}], "inventory_reviewed": True,
                   "requirements": [{"id": "R1", "level": "required", "status": "planned"}]}
        self.assertEqual(v.classify(catalog, {"a": {"passed": True}})[0], "INCOMPLETE")
        catalog["requirements"][0]["status"] = "implemented"
        catalog["inventory_reviewed"] = False
        self.assertEqual(v.classify(catalog, {"a": {"passed": True}})[0], "INCOMPLETE")
        catalog["inventory_reviewed"] = True
        self.assertEqual(v.classify(catalog, {"a": {"passed": False}})[0], "FAIL")
        self.assertEqual(v.classify(catalog, {"a": {"passed": True}})[0], "PASS")

    def test_published_catalogs_have_traceable_code_and_tests(self):
        for name in ["standards/cf-1.13/requirements.json", "standards/cf-1.13/reference-inventory.json", "scientific/numeric/requirements.json"]:
            v.load_catalog(v.BASE / name)

    def test_incomplete_or_altered_evidence_is_rejected(self):
        original = json.loads((v.BASE / "standards/cf-1.13/requirements.json").read_text())
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "catalog.json"
            variants = []
            altered = copy.deepcopy(original)
            altered["sources"][0]["sha256"] = "0" * 64
            variants.append(altered)
            altered = copy.deepcopy(original)
            altered["checks"][0]["expected_tests"] = ["nonexistent_test_case"]
            variants.append(altered)
            altered = copy.deepcopy(original)
            altered["requirements"][0]["status"] = "implemented"
            altered["requirements"][0]["checks"] = []
            variants.append(altered)
            altered = copy.deepcopy(original)
            altered["requirements"] = []
            variants.append(altered)
            altered = copy.deepcopy(original)
            altered["checks"][0]["id"] = "../../outside"
            variants.append(altered)
            altered = copy.deepcopy(original)
            altered["checks"][-1]["expected_tests"] = ["missing_fixture"]
            variants.append(altered)
            altered = copy.deepcopy(original)
            altered["checks"][-1]["adapter"] = "unregistered-adapter"
            variants.append(altered)
            for catalog in variants:
                with self.subTest(catalog=catalog["id"]):
                    path.write_text(json.dumps(catalog))
                    with self.assertRaises(ValueError):
                        v.load_catalog(path)

    def test_evidence_paths_cannot_escape_repository(self):
        with self.assertRaises(ValueError):
            v.repo_file("../outside.txt")


def independent_summary(fixtures=None):
    fixtures = fixtures or {
        "native_grid": {
            "passed": True,
            "checker_suite": "cf:1.12",
            "checker_exit_code": 1,
            "possible_points": 19,
            "unexpected_failures": [],
            "allowed_failures": [
                {
                    "priority": "medium",
                    "section": "§2.6 Attributes",
                    "message": '§2.6.1 Conventions global attribute does not contain "CF-1.12"',
                    "reason": "The export declares CF-1.13; the pinned suite is cf:1.12.",
                }
            ],
            "skipped_checker_checks": [],
            "declared_conventions": ["CF-1.13"],
            "group_count": 2,
        }
    }
    return {
        "schema_version": 1,
        "adapter": "ioos-json",
        "checker": {
            "package": "ioos/compliance-checker",
            "version": "IOOS compliance checker version 6.1.1.dev169+gd07d07732",
            "pinned_commit": "d07d07732538f11d5def03931edfc956b88ecb09",
            "suite": "cf:1.12",
        },
        "checks": fixtures,
    }


class IndependentAdapterTests(unittest.TestCase):
    def check(self, summary, exit_code=0, expected=("native_grid",)):
        return v.evaluate_check(
            {
                "id": "independent-ioos",
                "adapter": "ioos-json",
                "expected_tests": list(expected),
            },
            exit_code,
            json.dumps(summary),
        )

    def test_bare_exit_code_or_empty_output_cannot_pass(self):
        check = {
            "id": "independent-ioos",
            "adapter": "ioos-json",
            "expected_tests": ["native_grid"],
        }
        self.assertFalse(v.evaluate_check(check, 0, "")[0])
        self.assertFalse(self.check({}, exit_code=0)[0])
        summary = independent_summary()
        summary["checks"] = {}
        self.assertFalse(self.check(summary, exit_code=0)[0])

    def test_unexpected_failures_and_zero_points_are_rejected(self):
        altered = independent_summary()
        altered["checks"]["native_grid"]["unexpected_failures"] = [
            {"priority": "high", "section": "§3", "message": "failure"}
        ]
        self.assertFalse(self.check(altered, exit_code=0)[0])
        altered = independent_summary()
        altered["checks"]["native_grid"]["possible_points"] = 0
        self.assertFalse(self.check(altered, exit_code=0)[0])
        altered = independent_summary()
        altered["checks"]["native_grid"]["allowed_failures"][0]["reason"] = ""
        self.assertFalse(self.check(altered, exit_code=0)[0])
        altered = independent_summary()
        altered["checks"]["native_grid"]["declared_conventions"] = ["CF-1.12"]
        self.assertFalse(self.check(altered, exit_code=0)[0])

    def test_missing_or_failed_expected_fixture_is_rejected(self):
        summary = independent_summary()
        self.assertFalse(self.check(summary, expected=("native_grid", "native_swath"))[0])
        self.assertFalse(self.check(summary, exit_code=1)[0])
        summary["checks"]["native_grid"]["passed"] = False
        self.assertFalse(self.check(summary, exit_code=0)[0])

    def test_valid_independent_evidence_passes_with_identity(self):
        passed, observed, missing, details, error = self.check(independent_summary())
        self.assertTrue(passed)
        self.assertEqual(observed, {"native_grid"})
        self.assertEqual(missing, [])
        self.assertIsNone(error)
        self.assertEqual(details["checker"]["suite"], "cf:1.12")

    def test_ioos_adapter_allows_only_documented_checker_limitations(self):
        spec = importlib.util.spec_from_file_location(
            "ioos_runner", v.BASE / "independent/ioos/run.py"
        )
        runner = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(runner)
        self.assertIsNotNone(runner.allowed_failure("§2.6 Attributes", runner.VERSION_MESSAGE))
        self.assertIsNotNone(
            runner.allowed_failure(
                "§2.4 Dimensions",
                "temperature's spatio-temporal dimensions are not in the recommended order T, Z, Y, X and/or further dimensions are not located left of T, Z, Y, X. The dimensions (and their guessed types) are time (T), row (A), column (A) (with U: other/unknown; L: unlimited).",
            )
        )
        self.assertIsNone(runner.allowed_failure("§2.4 Dimensions", "unexpected order failure"))
        self.assertIsNone(runner.allowed_failure("§3.1 Units", "invalid units"))


if __name__ == "__main__":
    unittest.main()
