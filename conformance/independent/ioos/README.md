# Pinned IOOS compliance-checker verification

This directory pins the independent checker used by the `independent-ioos`
evidence check in `conformance/standards/cf-1.13/requirements.json`.

The pinned upstream revision is
`ioos/compliance-checker@d07d07732538f11d5def03931edfc956b88ecb09`
(`6.1.1.dev169+gd07d07732`). At the time of pinning, the latest PyPI release
(`6.1.0`) did not contain the `cf:1.12` suite, and no released or upstream
checker suite for `cf:1.13` existed. This check therefore provides independent
`cf:1.12` verification of exports that declare `CF-1.13`; it is not an
official CF 1.13 certification.

## Run

From the repository root:

```sh
python3 -m venv conformance/independent/ioos/.venv
conformance/independent/ioos/.venv/bin/python -m pip install \
  -r conformance/independent/ioos/requirements.txt
python3 conformance/independent/ioos/run.py
```

`run.py` re-executes itself with the local `.venv` when the checker is not
importable, or uses `H5JIVE_IOOS_PYTHON` when that variable names the pinned
Python environment. The standard conformance command runs this adapter
automatically:

```sh
python3 conformance/verify.py cf-1.13
```

## What is verified

- The Rust fixture generator creates 14 deterministic H5Jive exports covering
  native, combined-series, and mosaic modes over regular-grid, swath, 4-D, and
  static products.
- Every export is checked for a `CF-1.13` token in the global `Conventions`
  attribute before the external checker runs.
- The pinned checker runs with `-t cf:1.12 -c strict -f json_new`. The adapter
  parses the JSON report and rejects any unexpected failure; a zero exit code
  alone never establishes a pass.
- Raw checker reports and `summary.json` are written below the conformance
  report directory (`conformance/results/independent-ioos/` by default).

## Documented checker limitations

These are the only failures the adapter accepts:

- The `cf:1.12` suite reports that `Conventions` does not contain `"CF-1.12"`.
  The exports intentionally declare `CF-1.13`, and the Rust export-contract
  test asserts that declaration.
- The `§2.4` dimension-order heuristic labels the auxiliary-coordinate
  dimensions `row` and `column` as `(A)` in root-level series, and flags the
  trailing spectral-channel dimension in 4-D exports as not being left of
  `T, Z, Y, X`. CF 1.13 makes the order a recommendation; H5Jive's established
  4-D layout contract keeps channels trailing.
- For files with multiple groups, the adapter skips the checker's
  `check_invalid_same_named_dimension_across_groups` check. That implementation
  assumes every group has a local `time` dimension and compares NetCDF
  `Dimension` object identity across sibling groups, rather than checking the
  CF 1.13 section 2.7.1 rule for out-of-group references. H5Jive grouped
  exports keep references local and omit `Conventions` and `external_variables`
  from non-root groups; `cf_exports_keep_group_references_local` covers those
  rules directly.
