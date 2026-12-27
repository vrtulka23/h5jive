import copy
import importlib.util
import tempfile
import unittest
from pathlib import Path

SPEC = importlib.util.spec_from_file_location("avuelo_run", Path(__file__).with_name("run.py"))
RUN = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(RUN)


class ReferenceTests(unittest.TestCase):
    def test_workloads_select_requested_bands_spectrum_and_cross_chunk_window(self):
        plans = RUN.make_workloads((284, 1563, 1743), (37, 23, 14), None, (256, 256), 23)
        self.assertEqual([part["start"][0] for part in plans[RUN.CASES[0]]["selections"]], [37, 23, 14])
        self.assertEqual(plans[RUN.CASES[1]]["selections"], [{"start": [0, 781, 871], "count": [284, 1, 1]}])
        self.assertEqual(plans[RUN.CASES[2]]["selections"], [{"start": [23, 653, 743], "count": [1, 256, 256]}])
        for keyword, value in [("bands", (284, 23, 14)), ("pixel", (1563, 0)),
                               ("window", (0, 256)), ("window", (2000, 256))]:
            args = dict(shape=(284, 1563, 1743), bands=(37, 23, 14), pixel=None, window=(256, 256), band=23)
            args[keyword] = value
            with self.subTest(keyword=keyword, value=value), self.assertRaises(ValueError):
                RUN.make_workloads(**args)

    def test_canonical_data_preserves_special_values_and_signed_zero(self):
        import numpy as np
        values = RUN.canonical_array([0., -0., np.nan, np.inf, -np.inf, -9999.])
        self.assertFalse(np.signbit(values[0]))
        self.assertTrue(np.signbit(values[1]))
        self.assertEqual(values.view("<u8")[2], 0x7ff8000000000000)
        self.assertEqual(RUN.special_counts(values, -9999.), {
            "finite": 3, "nan": 1, "positive_infinity": 1, "negative_infinity": 1, "explicit_fill": 1})

    def test_elementwise_reference_rejects_changed_and_truncated_values(self):
        import h5py
        import numpy as np
        with tempfile.TemporaryDirectory(prefix="h5jive-avuelo-reference-") as temporary:
            root = Path(temporary)
            path, output = root / "fixture.h5", root / "values.f64"
            data = np.arange(24, dtype="f4").reshape(3, 2, 4)
            data[1, 0, 1] = np.nan
            with h5py.File(path, "w") as source:
                source.create_dataset("reflectance", data=data)
            workload = {"selections": [{"start": [1, 0, 1], "count": [1, 2, 2]}], "elements": 4}
            values = RUN.canonical_array(data[1:2, :, 1:3]).reshape(-1)
            output.write_bytes(values.tobytes())
            RUN.check_values(path, "/reflectance", workload, output)
            values[-1] += 1
            output.write_bytes(values.tobytes())
            with self.assertRaisesRegex(ValueError, "elementwise"):
                RUN.check_values(path, "/reflectance", workload, output)
            output.write_bytes(b"incorrect length")
            with self.assertRaisesRegex(ValueError, "length"):
                RUN.check_values(path, "/reflectance", workload, output)

    def test_coordinate_reference_rejects_shifted_missing_and_nonfinite_positions(self):
        point = dict(row=0, column=0, x=500000., y=0., longitude=-87., latitude=0.)
        plan = dict(shape=[3, 2, 4], coordinate_samples=[point])
        actual = dict(epsg=32616, shape=plan["shape"], axis_names=["wavelength", "northing", "easting"], points=[point.copy()])
        self.assertEqual(RUN.check_coordinates(actual, plan, 1e-7)["max_error_m"], 0.)
        bad = []
        shifted = copy.deepcopy(actual)
        shifted["points"][0]["longitude"] += .001
        bad.append(shifted)
        missing = copy.deepcopy(actual)
        missing["points"] = []
        bad.append(missing)
        invalid = copy.deepcopy(actual)
        invalid["points"][0]["latitude"] = float("nan")
        bad.append(invalid)
        for report in bad:
            with self.subTest(report=report), self.assertRaises(ValueError):
                RUN.check_coordinates(report, plan, 1e-7)


if __name__ == "__main__":
    unittest.main()
