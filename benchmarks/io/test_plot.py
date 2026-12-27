import copy
import tempfile
import unittest
from pathlib import Path

from plot import AVUELO_GROUP, CASE_GROUPS, MODES, cleanup_generated_plots, figure_groups, summarize


class ReportTests(unittest.TestCase):
    def test_real_product_workflows_share_one_figure_without_losing_series(self):
        rows=[dict(case=case,backend=backend,phase=phase,cache=cache)
              for case,_ in AVUELO_GROUP[2] for backend in ["hdf5-pure","h5jive-data","hdf5-metno"]
              for phase,cache in MODES]
        groups=figure_groups(rows)
        self.assertEqual(len(groups),1)
        self.assertEqual(groups[0][0],"avuelo-workflows")
        self.assertEqual(len(groups[0][2]),3)
        self.assertEqual(sum(len(subset) for _,subset in groups[0][2]),27)

    def test_grouped_panels_preserve_every_workload_backend_and_timing_mode(self):
        rows = [dict(case=case, backend=backend, phase=phase, cache=cache)
                for _, _, cases in CASE_GROUPS for case, _ in cases
                for backend in ["hdf5-pure", "h5jive-data", "hdf5-metno"]
                for phase, cache in MODES]
        groups = figure_groups(rows)
        self.assertEqual(len(groups), 3)
        self.assertEqual([len(panels) for _, _, panels in groups], [4, 4, 4])
        regrouped = [row for _, _, panels in groups for _, subset in panels for row in subset]
        self.assertCountEqual([id(row) for row in regrouped], [id(row) for row in rows])
        self.assertEqual(len(regrouped), 108)
        # A selected subset produces only its relevant group; future case names
        # remain visible rather than disappearing from a hard-coded layout.
        selected = rows[:1] + [dict(case="future-workload", backend="hdf5-pure")]
        self.assertEqual([key for key, _, _ in figure_groups(selected)],
                         ["basic-reads", "other-workloads"])

    def test_cleanup_removes_only_superseded_generated_figures(self):
        with tempfile.TemporaryDirectory(prefix="h5jive-plot-test-") as temporary:
            directory = Path(temporary)
            stale = ["overview-read-fresh.png", "chunked_btree1_no_filter_1d-read-warm.svg",
                     "grouped-fixed-indexes.png"]
            preserved = ["raw.json", "summary.csv", "personal-figure.png", "grouped-basic-reads.png"]
            for name in stale + preserved:
                (directory / name).write_text("preserve data")
            cleanup_generated_plots(directory, {"grouped-basic-reads.png"})
            self.assertEqual({path.name for path in directory.iterdir()}, set(preserved))
            for name in preserved:
                self.assertEqual((directory / name).read_text(), "preserve data")

    def report(self):
        return {
            "schema_version": 1, "suite": "h5jive-hdf5-io-v1",
            "inputs": [{"case": "fixture"}],
            "method": {"samples": 4, "backends": ["hdf5-pure"],
                       "phases": ["read"], "caches": ["fresh"]},
            "measurements": [dict(
                case="fixture", backend="hdf5-pure", phase="read", cache="fresh",
                sample=index, elapsed_ns=time * 1_000_000,
                elements=131072, input_bytes=1048576, output_bytes=1048576,
            ) for index, time in enumerate([1, 2, 3, 10])],
        }

    def test_summary_uses_median_iqr_and_output_throughput(self):
        row, = summarize(self.report())
        self.assertEqual(row["median_ms"], 2.5)
        self.assertEqual(row["p25_ms"], 1.75)
        self.assertEqual(row["p75_ms"], 4.75)
        self.assertAlmostEqual(row["output_mib_per_s"], 400)

    def test_invalid_or_incomplete_series_are_rejected(self):
        source = self.report()
        variants = []
        for elapsed in [0, -1, float("nan"), float("inf")]:
            report = copy.deepcopy(source)
            report["measurements"][0]["elapsed_ns"] = elapsed
            variants.append(report)
        report = copy.deepcopy(source)
        report["measurements"].pop()
        variants.append(report)
        report = copy.deepcopy(source)
        report["measurements"].append(report["measurements"][0])
        variants.append(report)
        report = copy.deepcopy(source)
        report["measurements"][0]["output_bytes"] = 1
        variants.append(report)
        report = copy.deepcopy(source)
        report["method"]["backends"].append("h5jive-data")
        variants.append(report)
        for report in variants:
            with self.subTest(report=report):
                with self.assertRaises(ValueError):
                    summarize(report)


if __name__ == "__main__":
    unittest.main()
