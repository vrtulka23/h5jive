# Conformance and scientific assurance

Start here to inspect what H5Jive implements, what has been tested, and what
remains unfinished. The [registry](registry.json) lists versioned standards and
scoped scientific contracts. Each catalog connects stable requirement IDs to
source documents, implementation files, and executable named regression tests.
The [guide](../docs/src/conformance.md) gives a shorter overview.

| Catalog | Scope | Current coverage |
| --- | --- | --- |
| [CF 1.13 interpretation](standards/cf-1.13/README.md) | Workflows H5Jive actually provides, with explicit supported / partial / unsupported coverage | All 13 registered requirements have evidence, including independent checking of 14 exports with the pinned IOOS `cf:1.12` suite. Universal CF coverage is not the product goal |
| [Scientific numeric contract 1](scientific/numeric/README.md) | Missing markers, validity, exact integer masks, default fills, and physical export encoding | Implemented within the stated scope; execute checks to verify a revision |

## Verify a checkout

Use Python 3.9 or newer, Rust, and the normal H5Jive native build dependencies.
Commands run from the repository root. Tests generate their own small fixtures;
no external datasets or checker services are needed. Cargo may need network
access on the first build to retrieve locked dependencies. The CF catalog also
runs an independent checker that must be installed once from the pinned
requirements file:

```sh
python3 -m venv conformance/independent/ioos/.venv
conformance/independent/ioos/.venv/bin/python -m pip install \
  -r conformance/independent/ioos/requirements.txt
```

```sh
python3 conformance/verify.py scientific-numeric
python3 conformance/verify.py cf-1.13
```

`verify.py cf-1.13` executes the 22 named Rust checks plus the `ioos-json`
adapter over 14 generated exports. The adapter invokes the pinned IOOS
compliance-checker at `ioos/compliance-checker@d07d07732` with its latest
available suite, `cf:1.12`; no `cf:1.13` checker suite exists. It parses the
checker JSON and fails on unexpected failures, zero-check runs, or missing
fixtures. The only accepted limitations are the version-string expectation,
the dimension-order heuristic for auxiliary/trailing-channel dimensions, and a
skipped grouped-file check whose upstream implementation does not test
out-of-group references. These limits are documented in the
[CF coverage report](standards/cf-1.13/README.md#independent-ioos-checker).

The verifier writes JSON reports and complete check logs under
`conformance/results/`. Reports identify the commit, local modifications,
catalog and evidence hashes, environment, commands, observed tests, failed
checks, and unfinished requirements. Results are generated evidence and are
ignored by Git; retain them with the audited checkout or CI artifact.

- **PASS**: the scoped inventory is reviewed, every required item is implemented
  with passing evidence or has a documented applicability exemption, and all
  registered checks pass. This establishes only the catalog's explicit scope,
  not universal format support, certification of arbitrary input metadata, or
  official CF 1.13 certification (for which no checker suite exists).
- **FAIL**: a check fails or expected named tests did not actually execute.
- **INCOMPLETE**: required work or inventory review is unfinished, even when
  every implemented check passes. Unfinished profiles retain this status even when their implemented tests pass.

Exit codes are 0, 1, and 2 respectively. Invalid catalogs fail with exit 1.
Recommended items remain visible but do not prevent PASS. A standard's complete
normative inventory must be reviewed before its catalog can pass.

CI runs all registered scoped contracts as a strict regression gate:

```sh
python3 -m unittest discover -s conformance/tests -v
python3 conformance/verify.py --all
```

The Linux CI job creates the pinned checker environment before running
`verify.py --all`, so the independent check is part of normal pull-request and
push testing rather than an optional manual step. Raw checker JSON and
`summary.json` are included in the conformance artifact.

`--check-implemented` is available for explicitly incomplete development catalogs,
but is not used by the current CI gate. It allows exit 0 for INCOMPLETE coverage, while keeping
**INCOMPLETE** in the report. It never allows failed checks. Remove that option
for a strict scoped-conformance gate. `--catalog-only` checks links and source hashes;
it does not run tests or establish conformance.

## Add another standard or scientific requirement

Follow the [catalog format and extension contract](FORMAT.md). Add a catalog
under `standards/<name-version>/`, `scientific/<method>/`, or `engineering/`,
and register it in `registry.json`. The verifier needs no standard-specific
code. Examples of future catalogs include ACDD metadata, UGRID mesh handling,
conservation in aggregation, footprint geometry, and reproducible export.
These examples are not claims of existing support.

Keep scientific methods and their user-visible limitations documented in
[Methodologies](../docs/src/methodologies.md), with evidence linked here.
Existing [view contracts](../contracts/README.md) remain the acceptance criteria
for GUI behavior; their presence alone is not automated conformance evidence.
File-format implementation stays inside `crates/data-source`; this directory
owns traceability and verification, not a second implementation.
