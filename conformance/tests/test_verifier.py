"""Guard against false passing conformance reports."""
import importlib.util
import copy
import contextlib
import io
import json
from pathlib import Path
import tempfile
import unittest

spec = importlib.util.spec_from_file_location("verifier", Path(__file__).parents[1] / "verify.py")
v = importlib.util.module_from_spec(spec)
spec.loader.exec_module(v)


class EvidenceTests(unittest.TestCase):
    def test_stderr_diagnostics_do_not_break_or_forge_passing_tests(self):
        command = [v.sys.executable, "-c", 'import sys; sys.stdout.write("test actual ... "); sys.stdout.flush(); sys.stderr.write("HDF5-DIAG: diagnostic\\ntest forged ... ok\\n"); sys.stdout.write("ok\\n")']
        with tempfile.TemporaryDirectory() as directory:
            output_dir = Path(directory)
            cache = {}
            for expected, status in [("actual", "PASS"), ("forged", "FAIL")]:
                catalog = {
                    "id": "test-streams", "target": "stream isolation", "scope": "verifier regression",
                    "inventory_reviewed": True, "sources": [], "requirements": [],
                    "checks": [{"id": "streams", "command": command, "expected_tests": [expected],
                                "test_files": ["conformance/tests/test_verifier.py"]}],
                }
                with contextlib.redirect_stdout(io.StringIO()):
                    self.assertEqual(v.run_catalog(catalog, output_dir, cache), status)
                log = (output_dir / "test-streams-streams.log").read_text()
                self.assertIn("test actual ... ok", log)
                self.assertIn("--- stderr ---\nHDF5-DIAG:", log)
                self.assertIn("test forged ... ok", log)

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
        registry = json.loads((v.BASE / "registry.json").read_text())
        for entry in registry["catalogs"]:
            with self.subTest(catalog=entry["id"]):
                catalog = v.load_catalog(v.BASE / entry["path"])
                self.assertEqual(catalog["id"], entry["id"])
        v.load_catalog(v.BASE / "standards/cf-1.13/reference-inventory.json")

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


class RealProductParserTests(unittest.TestCase):
    def test_ncdump_string_metadata_and_wide_unsigned_counts_are_retained(self):
        spec = importlib.util.spec_from_file_location(
            "real_products_runner", v.BASE / "independent/real-products/run.py"
        )
        runner = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(runner)
        header = runner.parse_header('netcdf example {\n'
            'double result(x);\n'
            'string result:units = "m";\n'
            'string result:H5Jive_value_encoding = "physical";\n'
            ':H5Jive_mosaic_excluded_invalid_footprints = 0ULL;\n'
            ':large_count = 9007199254740993ULL;\n' + '}')
        self.assertEqual(header["variable_attributes"]["result"]["units"], "m")
        self.assertEqual(header["variable_attributes"]["result"]["H5Jive_value_encoding"], "physical")
        self.assertEqual(header["global_attributes"]["H5Jive_mosaic_excluded_invalid_footprints"], 0)
        self.assertEqual(header["global_attributes"]["large_count"], 9007199254740993)


class GdalAdapterTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        spec = importlib.util.spec_from_file_location(
            "gdal_runner", v.BASE / "independent/gdal/run.py"
        )
        cls.runner = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(cls.runner)

    def test_envi_geographic_crs_accepts_gdal_wkt_variants(self):
        expected = self.runner.EXPECTED["envi_geographic"]["crs"]
        accepted = [
            'GEOGCRS["WGS 84",DATUM["World Geodetic System 1984",'
            'ELLIPSOID["WGS 84",6378137,298.257223563,LENGTHUNIT["metre",1]],'
            'ID["EPSG",6326]],CS[ellipsoidal,2]]',
            'GEOGCRS["WGS 84",DATUM["World Geodetic System 1984",'
            'ELLIPSOID["WGS 84",6378137,298.257223563,LENGTHUNIT["metre",1]]],'
            'CS[ellipsoidal,2],ID["EPSG",4326]]',
            'GEOGCS["WGS 84",DATUM["WGS_1984",SPHEROID["WGS 84",6378137,298.257223563]],'
            'AUTHORITY["EPSG","4326"]]',
        ]
        for wkt in accepted:
            with self.subTest(wkt=wkt):
                self.assertTrue(self.runner.crs_matches(wkt, expected))

        rejected = [
            'PROJCRS["WGS 84 / UTM zone 32N",BASEGEOGCRS["WGS 84",'
            'DATUM["World Geodetic System 1984"],ID["EPSG",4326]],ID["EPSG",32632]]',
            'PROJCS["WGS 84 / UTM zone 32N",GEOGCS["WGS 84",DATUM["WGS_1984"],'
            'AUTHORITY["EPSG","4326"]],AUTHORITY["EPSG","32632"]]',
            'GEOGCRS["NAD83",DATUM["North American Datum 1983"],ID["EPSG",4269]]',
        ]
        for wkt in rejected:
            with self.subTest(wkt=wkt):
                self.assertFalse(self.runner.crs_matches(wkt, expected))

    def test_gdal_version_requires_envi_gain_offset_support(self):
        self.assertEqual(
            self.runner.parse_gdal_version("GDAL 3.4.1, released 2021/12/27"),
            (3, 4, 1),
        )
        self.assertEqual(
            self.runner.parse_gdal_version("GDAL 3.6, released 2022/12/14"),
            (3, 6, 0),
        )
        self.assertIsNone(self.runner.parse_gdal_version("not a GDAL version"))
        with self.assertRaisesRegex(RuntimeError, "3.6.0 or newer"):
            self.runner.require_supported_gdal("GDAL 3.4.1, released 2021/12/27")
        self.assertEqual(
            self.runner.require_supported_gdal("GDAL 3.8.4, released 2024/02/08"),
            (3, 8, 4),
        )


BACKEND_TOOLS = {
    "hdf5-json": ("h5dump", "h5ls", "h5diff", "h5repack"),
    "netcdf-json": ("ncdump", "nccopy", "nc-config"),
    "real-products-json": ("ncdump", "nc-config"),
    "gdal-json": ("gdalinfo", "gdal_translate", "tiffinfo", "tiffdump"),
}
BACKEND_FIXTURES = {
    "hdf5-json": (
        "links_order",
        "datatype_matrix",
        "layouts_filters",
        "typed_attributes",
        "dimension_scales",
        "mutation_result",
        "netcdf4_boundary",
    ),
    "netcdf-json": (
        "classic",
        "offset64",
        "cdf5",
        "netcdf4_classic",
        "netcdf4_enhanced",
        "user_types",
        "classic_mutated",
        "netcdf4_mutated",
        "netcdf4_copy_guard",
    ),
    "real-products-json": (
        "provenance",
        "era5_statistics",
        "gridmet_statistics",
        "era5_native",
        "era5_series",
        "era5_mosaic",
        "gridmet_native",
        "packed_coordinate_mosaic",
        "packed_mask_arithmetic",
    ),
    "gdal-json": (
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
    ),
}


def backend_fixture():
    return {
        "passed": True,
        "possible_points": 1,
        "assertions": [{"name": "fixture check", "passed": True, "detail": "matched"}],
        "unexpected_failures": [],
        "allowed_limitations": [],
        "skipped_checks": [],
    }


def backend_summary(adapter):
    return {
        "schema_version": 1,
        "adapter": adapter,
        "checker": {
            "package": "test command-line tools",
            "version": "1.0",
            "tools": {tool: f"{tool} 1.0" for tool in BACKEND_TOOLS[adapter]},
        },
        "checks": {name: backend_fixture() for name in BACKEND_FIXTURES[adapter]},
    }


class BackendAdapterTests(unittest.TestCase):
    def check(self, adapter, summary, exit_code=0, expected=None):
        expected = list(BACKEND_FIXTURES[adapter] if expected is None else expected)
        return v.evaluate_check(
            {
                "id": f"independent-{adapter}",
                "adapter": adapter,
                "expected_tests": expected,
            },
            exit_code,
            json.dumps(summary),
        )

    def test_bare_malformed_and_misidentified_output_cannot_pass(self):
        for adapter in BACKEND_TOOLS:
            with self.subTest(adapter=adapter):
                check = {
                    "id": f"independent-{adapter}",
                    "adapter": adapter,
                    "expected_tests": list(BACKEND_FIXTURES[adapter]),
                }
                self.assertFalse(v.evaluate_check(check, 0, "")[0])
                self.assertFalse(v.evaluate_check(check, 0, "{not json")[0])
                summary = backend_summary(adapter)
                summary["checks"] = {}
                self.assertFalse(self.check(adapter, summary)[0])
                summary = backend_summary(adapter)
                summary["adapter"] = "ioos-json"
                self.assertFalse(self.check(adapter, summary)[0])
                summary = backend_summary(adapter)
                summary["checker"].pop("version")
                self.assertFalse(self.check(adapter, summary)[0])
                summary = backend_summary(adapter)
                summary["checker"]["tools"].pop(BACKEND_TOOLS[adapter][0])
                self.assertFalse(self.check(adapter, summary)[0])

    def test_invalid_fixture_evidence_and_unreasoned_limits_are_rejected(self):
        for adapter in BACKEND_TOOLS:
            fixture = BACKEND_FIXTURES[adapter][0]
            with self.subTest(adapter=adapter):
                summary = backend_summary(adapter)
                summary["checks"][fixture]["possible_points"] = 0
                self.assertFalse(self.check(adapter, summary)[0])
                summary = backend_summary(adapter)
                summary["checks"][fixture]["possible_points"] = 2
                self.assertFalse(self.check(adapter, summary)[0])
                summary = backend_summary(adapter)
                summary["checks"][fixture]["assertions"][0]["passed"] = False
                self.assertFalse(self.check(adapter, summary)[0])
                summary = backend_summary(adapter)
                summary["checks"][fixture]["unexpected_failures"] = [
                    {"check": "fixture check", "detail": "failed"}
                ]
                self.assertFalse(self.check(adapter, summary)[0])
                summary = backend_summary(adapter)
                summary["checks"][fixture]["allowed_limitations"] = [
                    {"check": "fixture check", "reason": ""}
                ]
                self.assertFalse(self.check(adapter, summary)[0])
                summary = backend_summary(adapter)
                summary["checks"][fixture]["skipped_checks"] = [
                    {"check": "fixture check", "reason": "  "}
                ]
                self.assertFalse(self.check(adapter, summary)[0])
                summary = backend_summary(adapter)
                summary["checks"][fixture]["passed"] = False
                self.assertFalse(self.check(adapter, summary)[0])

    def test_missing_expected_fixture_or_nonzero_exit_is_rejected(self):
        for adapter in BACKEND_TOOLS:
            with self.subTest(adapter=adapter):
                expected = list(BACKEND_FIXTURES[adapter]) + ["missing_fixture"]
                self.assertFalse(self.check(adapter, backend_summary(adapter), expected=expected)[0])
                self.assertFalse(self.check(adapter, backend_summary(adapter), exit_code=1)[0])

    def test_valid_backend_evidence_passes_with_identity(self):
        for adapter in BACKEND_TOOLS:
            with self.subTest(adapter=adapter):
                summary = backend_summary(adapter)
                passed, observed, missing, details, error = self.check(adapter, summary)
                self.assertTrue(passed)
                self.assertEqual(observed, set(BACKEND_FIXTURES[adapter]))
                self.assertEqual(missing, [])
                self.assertIsNone(error)
                self.assertEqual(details["checker"]["version"], "1.0")
                self.assertEqual(set(details["checker"]["tools"]), set(BACKEND_TOOLS[adapter]))

    def test_reasoned_skipped_check_is_accepted(self):
        summary = backend_summary("netcdf-json")
        summary["checks"]["user_types"]["skipped_checks"] = [
            {
                "check": "full ncdump data dump",
                "reason": "Uninitialized user-defined-type values cannot be serialized.",
            }
        ]
        passed, observed, missing, _, error = self.check("netcdf-json", summary)
        self.assertTrue(passed)
        self.assertIn("user_types", observed)
        self.assertEqual(missing, [])
        self.assertIsNone(error)


if __name__ == "__main__":
    unittest.main()
