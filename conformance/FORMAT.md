# Catalog format, version 1

`registry.json` has `schema_version: 1` and a `catalogs` array. Each entry has
a unique `id` and `path` relative to `conformance/`. Catalog and check IDs use
letters, digits, dots, underscores, and hyphens, beginning with a letter or digit.

Every catalog is JSON with these fields:

| Field | Meaning |
| --- | --- |
| `schema_version` | `1` |
| `id`, `title`, `target` | Stable identity, readable title, and exact version or contract |
| `category` | `standard`, `scientific`, or `engineering` |
| `scope` | Explicit behavior covered and relevant exclusions |
| `inventory_reviewed` | Boolean; true only after the complete scoped requirement inventory has been reviewed |
| `inventory_note` | Optional explanation of unfinished inventory work |
| `sources` | Pinned references: repository `path`, original `url`, `sha256`, and retrieval date |
| `requirements` | Nonempty array of the requirement records below |
| `checks` | Executable evidence records below |

Each requirement has an `id`, a precise `statement`, a `level` (`required` or
`recommended`), a `status`, an `implementation` array of repository-relative
file paths, and a `checks` array referring to registered check IDs. Standard
requirements also identify `source` and preferably `section`. Self-defined
scientific contracts need no external standard, but must state their scope.

Statuses are `planned`, `in_progress`, `implemented`, and `not_applicable`.
Implemented items need both code and test evidence. Applicability exemptions
need a written `justification`; do not use them to hide unsupported mandatory
features. Several requirements may share an implementation or a check. Passing
one example only justifies the behavior actually exercised by that example.

Each check contains:

```json
{
  "id": "numeric-validity",
  "command": ["cargo", "test", "--locked", "-p", "h5jive-data", "--test", "cf_conformance", "cf_numeric_masks_before_unpacking_and_excludes_all_markers", "--", "--exact", "--test-threads=1"],
  "expected_tests": ["cf_numeric_masks_before_unpacking_and_excludes_all_markers"],
  "test_files": ["crates/data-source/tests/cf_conformance.rs"],
  "adapter": "libtest"
}
```

Commands are argv arrays executed from the repository root without a shell.
Only stdout is parsed as evidence. Stderr is retained separately in each log
so native-library diagnostics cannot interrupt passing-test lines or supply
forged test evidence.
The optional `adapter` field selects how command output is interpreted; it
defaults to `libtest`. A successful exit with zero, filtered, or ignored tests
is insufficient. New test-runner formats require an explicit adapter and
regression tests in `conformance/tests/`; they must not treat a bare exit code
as proof.

Supported adapters:

- `libtest`: the command output is parsed for `test <name> ... ok` lines, and
  every entry in `expected_tests` must appear as a passing Rust test.
- `ioos-json`: the command prints a schema-version-1 JSON summary from an
  independent checker adapter. `expected_tests` lists required fixture names.
  Each listed fixture must report `passed: true`, a positive
  `possible_points` count, no `unexpected_failures`, a nonempty checker suite
  and exit-code field, declared `CF-1.13`, and a written reason for every
  allowed failure or skipped checker check. The summary must identify the
  checker version, pinned commit, and suite. Missing, empty, malformed, or
  partially failing output fails the check.
- `hdf5-json`: the command prints a schema-version-1 JSON summary from the
  independent HDF Group command-line adapter. `expected_tests` lists required
  fixture names. Each fixture must report `passed: true`, a positive
  `possible_points` count matching a nonempty `assertions` list whose entries
  all passed, no `unexpected_failures`, and a written reason for every allowed
  limitation or skipped check. The summary must identify nonempty checker
  package and version data and tool identities for `h5dump`, `h5ls`, `h5diff`,
  and `h5repack`. Missing, empty, malformed, or partially failing output fails
  the check.
- `netcdf-json`: the command prints the same schema-version-1 JSON summary
  shape from the independent Unidata netCDF-C command-line adapter. Required
  fixture names, per-fixture assertion counts, unexpected-failure checks, and
  written limitation/skip reasons are enforced in the same way. Checker
  identity must include nonempty package and version data and tool identities
  for `ncdump`, `nccopy`, and `nc-config`.
- `real-products-json`: the command prints the same schema-version-1 JSON
  summary shape from the independent real-product adapter. It uses `ncdump`
  and `nc-config` to verify committed real-product statistics, exported
  arrays, coordinate selections, and provenance. Fixture names, assertion
  counts, unexpected-failure checks, and written limitation/skip reasons are
  enforced in the same way; checker identity must include nonempty package and
  version data and tool identities for `ncdump` and `nc-config`.
- `gdal-json`: the command prints the same schema-version-1 JSON summary shape
  from the independent GDAL/libtiff adapter. It uses `gdalinfo`,
  `gdal_translate`, `tiffinfo`, and `tiffdump` to verify generated ENVI and
  GeoTIFF fixtures, including dimensions, sample types, band values,
  pixel-center coordinates, GeoKeys, CRS, nodata, and raw GeoTIFF tags.
  Fixture names, assertion counts, unexpected-failure checks, and written
  limitation/skip reasons are enforced in the same way; checker identity must
  include nonempty package and version data and tool identities for all four
  commands.

Only run catalogs from a trusted checkout: commands are executable repository
code, just like build scripts.

Scientific adapters `cftime-json`, `numpy-spectrum-json`, `enmap-json`, and
`prismaread-json` use the same strict assertion envelope as `gdal-json`.
Required identities are respectively Python/cftime, Python/NumPy,
gdalinfo/gdal_translate/gdaltransform, and Rscript/prismaread/raster/hdf5r/h5py.
Missing tools, empty evidence, mismatches and nonzero exits fail.

The verifier validates file links, source hashes, IDs, test names, and status
rules. It cannot determine whether a scientific assertion is sufficient or a
requirement has been interpreted correctly; reviewers must assess those links
and assertions before setting `implemented` and `inventory_reviewed`.

## Reports

Reports use `schema_version: 1` and identify the catalog, target, scope, status,
timestamps, Git commit and dirty state, tracked diff hash, catalog hash, and
per-file evidence hashes. They list each check's exact command, exit code,
observed and missing tests, and log file; requirement records retain statuses
and check links. `missing_requirements` and `failed_checks` make gaps explicit.

Retain the catalog and checkout alongside the report: source URLs, statements,
and implementation links live in the catalog. Dirty-checkout reports describe
local work and are not evidence for the unchanged commit alone. JSON reports
are reproducible inspection records, not signed attestations.

## Shared infrastructure and artifact routing

All independent adapters use `conformance/evidence.py` for process execution and
complete stream-separated logs. Its strict assertion builder rejects empty
fixtures and requires written skip reasons. Mathematical references and
per-check tolerances remain adapter-owned; IOOS keeps its specialized evidence
interpretation. Shared infrastructure is hashed in every verifier report.

`verify.py --output-dir DIR` routes all adapter artifacts below DIR, including
workflow fixtures and logs. Standalone adapters accept their existing explicit
output flags and legacy per-adapter environment variables; a shared
`H5JIVE_CONFORMANCE_REPORT_DIR` root is also supported. Explicit output flags
win. The verifier sets both shared and legacy routes for compatibility.

`overview.py` generates `OVERVIEW.md` from validated catalog inventories. The
`--check` mode fails on drift and runs in CI. It never derives a PASS badge from
source declarations or replaces executed evidence.
