#!/usr/bin/env python3
"""Plot this suite's raw observations; never combine timings from different runs."""

import argparse
import csv
import json
import math
import os
from collections import defaultdict
from pathlib import Path
from statistics import median

BACKENDS = ("hdf5-metno", "hdf5-pure", "h5jive-data")
COLORS = {"hdf5-metno": "#0072B2", "hdf5-pure": "#D55E00", "h5jive-data": "#009E73"}
LABELS = {"hdf5-metno": "Native HDF5 (hdf5-metno)", "hdf5-pure": "hdf5-pure",
          "h5jive-data": "H5Jive (data access)"}
MODES = (("read", "fresh"), ("read", "warm"), ("end-to-end", "fresh"))
MODE_LABELS = {("read", "fresh"): "Read · fresh", ("read", "warm"): "Read · retained",
               ("end-to-end", "fresh"): "Open + read"}
CASE_GROUPS = (
    ("basic-reads", "B-tree v1 · bulk reads, slices and compression", (
        ("chunked_btree1_no_filter_1d", "1D full read"),
        ("chunked_btree1_no_filter_2d", "2D full read"),
        ("chunked_btree1_no_filter_2d_slice", "2D slice · 100 values"),
        ("chunked_btree1_shuffle_deflate_1d", "1D full read · shuffle + deflate"),
    )),
    ("fixed-indexes", "Fixed-size datasets · chunk-index layouts", (
        ("chunked_single_chunk_no_filter_2d", "Single chunk"),
        ("chunked_implicit_no_filter_2d", "Implicit index"),
        ("chunked_fixed_array_no_filter_2d", "Fixed array"),
        ("chunked_fixed_array_paged_no_filter_2d", "Paged fixed array"),
    )),
    ("extensible-indexes", "Unlimited dimensions · extensible arrays and B-tree v2", (
        ("chunked_extensible_array_elements_no_filter_2d", "Extensible array · elements"),
        ("chunked_extensible_array_data_blocks_no_filter_2d", "Extensible array · data blocks"),
        ("chunked_extensible_array_secondary_blocks_no_filter_2d", "Extensible array · secondary blocks"),
        ("chunked_btree2_no_filter_2d", "B-tree v2"),
    )),
)


def percentile(values, fraction):
    """Linear interpolation between adjacent order statistics."""
    ordered = sorted(values)
    position = (len(ordered) - 1) * fraction
    lower = math.floor(position)
    upper = math.ceil(position)
    return ordered[lower] + (ordered[upper] - ordered[lower]) * (position - lower)


def summarize(report):
    if report.get("schema_version") != 1 or report.get("suite") != "h5jive-hdf5-io-v1":
        raise ValueError("unsupported benchmark report")
    groups = defaultdict(list)
    seen = set()
    cases = {item["case"] for item in report["inputs"]}
    expected_samples = report["method"]["samples"]
    expected_groups = {
        (case, backend, phase, cache)
        for case in cases
        for backend in report["method"]["backends"]
        for phase in report["method"]["phases"]
        for cache in report["method"]["caches"]
        if not (phase == "end-to-end" and cache == "warm")
    }
    for item in report["measurements"]:
        key = tuple(item[field] for field in ("case", "backend", "phase", "cache"))
        identity = (*key, item["sample"])
        if identity in seen:
            raise ValueError("duplicate observation")
        seen.add(identity)
        elapsed = item["elapsed_ns"]
        if not isinstance(elapsed, (int, float)) or not math.isfinite(elapsed) or elapsed <= 0:
            raise ValueError("elapsed_ns must be positive and finite")
        if item["case"] not in cases or item["backend"] not in BACKENDS:
            raise ValueError("unknown case or backend")
        if item["phase"] not in ("read", "end-to-end") or item["cache"] not in ("fresh", "warm"):
            raise ValueError("unknown phase or cache")
        if item["phase"] == "end-to-end" and item["cache"] != "fresh":
            raise ValueError("end-to-end measurements must use fresh handles")
        groups[key].append(item)
    if not groups:
        raise ValueError("report contains no measurements")
    if set(groups) != expected_groups:
        raise ValueError("report is missing or has unexpected measurement series")
    rows = []
    for key, items in groups.items():
        if {item["sample"] for item in items} != set(range(expected_samples)):
            raise ValueError("incomplete sample series")
        for field in ("elements", "input_bytes", "output_bytes"):
            if len({item[field] for item in items}) != 1 or items[0][field] <= 0:
                raise ValueError(f"inconsistent or nonpositive {field}")
        times = [item["elapsed_ns"] / 1e6 for item in items]
        midpoint = median(times)
        rows.append(dict(
            zip(("case", "backend", "phase", "cache"), key),
            samples=len(times), median_ms=midpoint,
            p25_ms=percentile(times, 0.25), p75_ms=percentile(times, 0.75),
            p95_ms=percentile(times, 0.95), min_ms=min(times), max_ms=max(times),
            output_mib_per_s=items[0]["output_bytes"] / (1024**2) / (midpoint / 1000),
        ))
    return rows


def figure_groups(rows):
    """Keep every selected series in exactly one workload panel."""
    remaining = dict.fromkeys(row["case"] for row in rows)
    groups = []
    for key, title, cases in CASE_GROUPS:
        panels = []
        for case, label in cases:
            if case in remaining:
                panels.append((label, [row for row in rows if row["case"] == case]))
                del remaining[case]
        if panels:
            groups.append((key, title, panels))
    if remaining:
        groups.append(("other-workloads", "Additional workloads", [
            (case, [row for row in rows if row["case"] == case]) for case in remaining
        ]))
    return groups


def cleanup_generated_plots(destination, keep):
    """Remove only filenames owned by this renderer, after new plots succeed."""
    names = {f"overview-{phase}-{cache}" for phase, cache in MODES}
    for _, _, cases in CASE_GROUPS:
        for case, _ in cases:
            names.update(f"{case}-{phase}-{cache}" for phase, cache in MODES)
    names.update(f"grouped-{key}" for key, _, _ in CASE_GROUPS)
    names.add("grouped-other-workloads")
    for name in names:
        for extension in ("png", "svg"):
            path = destination / f"{name}.{extension}"
            if path.name not in keep:
                path.unlink(missing_ok=True)


def render(rows, report, destination, columns=2):
    if columns < 1:
        raise ValueError("panel columns must be positive")
    # Keep persistent plotting caches writable even in a restricted environment.
    cache = Path(__file__).resolve().parents[1] / ".cache"
    os.environ.setdefault("MPLCONFIGDIR", str(cache / "matplotlib"))
    os.environ.setdefault("XDG_CACHE_HOME", str(cache))
    import matplotlib

    matplotlib.use("Agg")
    import warnings

    warnings.simplefilter("once", matplotlib.MatplotlibDeprecationWarning)
    import matplotlib.pyplot as plt

    backends = [backend for backend in BACKENDS if any(row["backend"] == backend for row in rows)]
    generated = set()
    for key, title, panels in figure_groups(rows):
        ncols = min(columns, len(panels))
        nrows = math.ceil(len(panels) / ncols)
        fig, axes = plt.subplots(nrows, ncols, squeeze=False,
                                 figsize=(7 * ncols, 3.2 * nrows + 1.6))
        handles = {}
        for index, (label, subset) in enumerate(panels):
            ax = axes.flat[index]
            modes = [mode for mode in MODES if any((row["phase"], row["cache"]) == mode for row in subset)]
            for offset, backend in enumerate(backends):
                selected = [row for row in subset if row["backend"] == backend]
                positions = [modes.index((row["phase"], row["cache"]))
                             + (offset - (len(backends) - 1) / 2) * 0.20 for row in selected]
                mid = [row["median_ms"] for row in selected]
                handles[backend] = ax.errorbar(mid, positions,
                    xerr=([row["median_ms"] - row["p25_ms"] for row in selected],
                          [row["p75_ms"] - row["median_ms"] for row in selected]),
                    fmt="o", capsize=3, color=COLORS[backend], label=LABELS[backend])
            ax.set_yticks(range(len(modes)), [MODE_LABELS[mode] for mode in modes])
            ax.set_ylim(len(modes) - 0.5, -0.5)
            ax.set_xscale("log")
            ax.set_xlabel("Latency (ms, log scale) · lower is faster")
            ax.set_title(f"{chr(65 + index)}  {label}", loc="left", fontsize=12, pad=12)
            ax.grid(axis="x", alpha=0.25, which="both")
        for ax in list(axes.flat)[len(panels):]:
            ax.set_visible(False)
        fig.suptitle(title, fontsize=16, y=0.97)
        fig.legend([handles[backend] for backend in backends], [LABELS[backend] for backend in backends],
                   loc="upper center", bbox_to_anchor=(0.5, 0.925), ncol=len(backends), frameon=False)
        fig.text(0.5, 0.025,
                 f"Median and interquartile range · {report['method']['samples']} samples · f64 output including allocation/conversion\n"
                 "Independent logarithmic time scale in each panel · library/application cache defaults · OS cache uncontrolled",
                 ha="center", fontsize=9)
        fig.tight_layout(rect=(0.01, 0.10, 0.99, 0.92), h_pad=2.8, w_pad=3)
        for extension in ("png", "svg"):
            path = destination / f"grouped-{key}.{extension}"
            fig.savefig(path, dpi=160,
                        metadata={"Creator": "H5Jive benchmark suite"} if extension == "svg" else {})
            if extension == "svg":
                # Matplotlib's multi-line SVG path data contains trailing spaces.
                # Newlines remain separators after trimming for clean Git diffs.
                path.write_text("\n".join(line.rstrip() for line in path.read_text().splitlines()) + "\n")
            generated.add(path.name)
        plt.close(fig)
    cleanup_generated_plots(destination, generated)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path, help="directory containing raw.json")
    parser.add_argument("--columns", type=int, default=2, help="positive panel column count (default: 2)")
    args = parser.parse_args()
    if args.columns < 1:
        parser.error("--columns must be positive")
    directory = args.directory.resolve(strict=True)
    report = json.loads((directory / "raw.json").read_text())
    rows = summarize(report)
    with (directory / "summary.csv").open("w", newline="") as handle:
        writer = csv.DictWriter(handle, fieldnames=list(rows[0]), lineterminator="\n")
        writer.writeheader()
        writer.writerows(rows)
    render(rows, report, directory, columns=args.columns)
    print(f"Wrote summary.csv and {len(figure_groups(rows))} grouped PNG/SVG figures.")


if __name__ == "__main__":
    main()
