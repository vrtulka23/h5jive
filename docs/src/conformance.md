# Conformance and scientific assurance

H5Jive keeps its conformance evidence in the repository's
[conformance directory](https://github.com/vrtulka23/h5jive/tree/main/conformance).
This is the common entry point for standards and scientific requirements:
each versioned catalog links requirement IDs to implementation files and
named regression tests. Reports distinguish passing scoped contracts from
failed checks and incomplete coverage.

| Target | Current coverage | Requirements and evidence |
| --- | --- | --- |
| CF 1.13 interpretation | Existing H5Jive workflows; 13 implemented requirements and 23 registered checks, with explicit capability limits | [Supported / partial / unsupported coverage and exact tests](https://github.com/vrtulka23/h5jive/tree/main/conformance/standards/cf-1.13) |
| Scientific numeric contract 1 | Seven implemented requirements for stored-space validity, exact integer masks, default fills, and physical export encoding | [Numeric contract and exact tests](https://github.com/vrtulka23/h5jive/tree/main/conformance/scientific/numeric) |

CF conformance applies to files. H5Jive's product contract covers interpretation
for workflows the application provides, rather than every construct CF permits.
The coverage table explicitly separates tested backend behavior, tested GUI
and export behavior with explicit capability limits, and features such as mesh decoding or projected-coordinate
transformation that are not provided. Opening a raw array is not a claim that
its scientific coordinate system has been interpreted.

A separate full-standard reference inventory retains 216 imported
requirement/recommendation records and the delegated UGRID dependency. It is not
the product backlog or a promise to add unrelated workflows. Existing regression
tests do not establish universal CF support or full file compliance, and a
file's `Conventions` attribute is not proof that its contents conform.

Native, combined-series, and mosaic exports now declare `CF-1.13` and add CF
geographic, time, and generated-helper metadata. H5Jive's conformance gate
also runs the independently developed IOOS compliance-checker pinned at
`ioos/compliance-checker@d07d07732538f11d5def03931edfc956b88ecb09`
(`6.1.1.dev169+gd07d07732`). At pinning time, the latest PyPI release (`6.1.0`)
did not include `cf:1.12`, and no `cf:1.13` checker suite existed. The pinned
checker therefore runs its latest suite, `cf:1.12`, against 14 generated
exports. This is independent `cf:1.12` evidence for files declaring
`CF-1.13`, not official CF 1.13 certification. The adapter parses checker JSON,
requires positive check-point coverage, rejects unexpected failures, and
accepts only the documented version-string, dimension-order, and grouped-check
limitations. The checkout must contain the environment described below.

## Verify the checked-out revision

With Python 3.9 or newer and the usual Rust/native build dependencies, run:

```sh
python3 -m venv conformance/independent/ioos/.venv
conformance/independent/ioos/.venv/bin/python -m pip install \
  -r conformance/independent/ioos/requirements.txt
python3 conformance/verify.py scientific-numeric
python3 conformance/verify.py cf-1.13
```

The verifier runs the exact named tests, checks source links and pinned source
hashes, and writes JSON reports, check logs, and raw independent-checker output
under `conformance/results/`. Reports record the commit, local changes,
evidence hashes, scope, commands, adapter results, checker identity, observed
test results, and remaining requirements. Tests create local fixtures; no
downloaded scientific dataset is required.

PASS means the reviewed, explicitly scoped inventory has passing evidence for
all required items or documented applicability exemptions. FAIL means evidence
failed. INCOMPLETE means requirements or inventory review remain unfinished,
even if every existing test passes. Their exit codes are 0, 1, and 2. A PASS
for the numeric contract is not a PASS for CF or for every scientific method.

CI builds the pinned checker environment on Linux and uses `--all` as a strict
gate for the registered scoped contracts, so the independent checker runs in
normal push and pull-request testing. Raw checker reports are retained with the
conformance artifact.
The optional development flag `--check-implemented` permits INCOMPLETE coverage
and is not used by this CI gate. Neither mode certifies universal CF support. Skipped tests, zero-test invocations, and integrity checks alone
cannot produce passing test evidence.

## Extend the evidence

Add a catalog for another standard, standard version, or scientific contract
and register it in
[registry.json](https://github.com/vrtulka23/h5jive/blob/main/conformance/registry.json).
The shared [format and extension contract](https://github.com/vrtulka23/h5jive/blob/main/conformance/FORMAT.md)
defines source pinning, scope, requirement IDs, implementation links, exact test
commands, applicability justifications, and report semantics. Examples include
ACDD, mesh handling, aggregation conservation, footprint geometry, and export
reproducibility; these are possible future catalogs, not current claims.

[Methodologies](methodologies.md) remains the reference for actual algorithms,
defaults, selectable alternatives, and effects on derived statistics. Catalogs
link those scientific claims to executable evidence. This infrastructure adds
no GUI controls; any UI changes needed for further scientific support require
separate design discussion.
