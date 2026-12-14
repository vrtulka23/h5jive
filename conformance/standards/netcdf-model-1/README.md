# NetCDF coverage for H5Jive's backend workflows

H5Jive targets **NetCDF data-model interpretation for the backend workflows it
provides**. It is not a general NetCDF writer, a complete NetCDF-4 codec, or a
validator for arbitrary files. The enforceable [product requirements](requirements.json)
connect the supported scope to source documents, implementation files, exact
Rust tests, and an independent Unidata command-line verification adapter.

The NetCDF data model defines both the classic model and the enhanced model.
H5Jive reads the supported subsets of both and mutates metadata and copied
objects within the explicit boundaries below. Passing this catalog establishes
only this scoped behavior at the reported revision.

## Requirement summary

| ID | Scoped behavior |
| --- | --- |
| NC-MODEL-001 | Classic, 64-bit offset, CDF-5, NetCDF-4 classic, and NetCDF-4 enhanced detection and primitive reads |
| NC-MODEL-002 | Classic dimensions, variables, current-length unlimited data, values, attributes, and character labels |
| NC-MODEL-003 | CDF-5 unsigned and 64-bit primitive integer reads |
| NC-MODEL-004 | Enhanced-model groups, group-local dimensions, and group/dataset metadata |
| NC-MODEL-005 | User-defined datatypes and variables shown safely with explicit support boundaries |
| NC-MODEL-006 | Classic and NetCDF-4 metadata edits/deletes with stale guards and protected attributes |
| NC-MODEL-007 | `_FillValue`, `missing_value`, packing, stored/physical values, and masked-region fills |
| NC-MODEL-008 | NetCDF-4 group-copy reference guard leaving the destination unchanged |

## Supported

- **Container formats.** H5Jive detects and labels NetCDF-3 classic, 64-bit
  offset, CDF-5, NetCDF-4 classic model, and NetCDF-4 enhanced model files, and
  reads primitive variable values from each format.
- **Classic model.** Fixed and unlimited dimensions are exposed through current
  variable shapes, including data stored along an unlimited dimension at its
  current length. Variables, numeric values, attributes, and fixed-width
  character arrays are read; character arrays are presented as text rather than
  numeric data.
- **CDF-5 primitives.** Unsigned 8/16/32-bit and signed/unsigned 64-bit CDF-5
  variables are read with their values preserved.
- **Enhanced model.** NetCDF-4 groups and group-local dimensions are discovered.
  Variable dimensions resolve to local or ancestor scales, and group and dataset
  metadata are exposed, including dimension-list information.
- **User-defined types.** Committed datatypes and user-typed variables appear in
  the tree without being misclassified. NetCDF string variables are read as
  text, enum variables are marked numeric, and unsupported compound, opaque, and
  vlen variables are visible but rejected for numeric reads and edits.
- **Metadata mutation.** Classic and NetCDF-4 attribute edits and deletions are
  routed through the appropriate backend. Stale-value guards reject concurrent
  changes, packing attributes require the dedicated path, and `_NCProperties`
  and dimension-scale attributes remain protected.
- **Fill and packing.** `_FillValue`, `missing_value`, `scale_factor`, and
  `add_offset` metadata is preserved. Reading supports stored and physical
  encodings, reports the packing pair, and exposes masked-region missingness and
  fill values.
- **Copy safety.** Attempting to copy a NetCDF-4 group whose attributes contain
  HDF5 object references, such as dimension-scale links, is refused before the
  destination is mutated.

## Partial

- Enum variables are marked numeric, but enum variant names are not displayed;
  this catalog does not claim full user-defined-type value inspection beyond the
  tested string and classification behavior.
- Compound, opaque, and vlen variables remain visible for discovery but are not
  decoded or edited.
- Unlimited dimensions are read at their current length; this catalog does not
  claim an editing or resizing interface for unlimited dimensions.
- NetCDF-4 filtering follows the tested HDF5 backend filter support; NetCDF-4
  filter creation/configuration and untested filter combinations are not part of
  this contract.
- Only metadata edits, guarded dataset operations, and reference-safe copies
  are covered; structural NetCDF mutation is not.

## Unsupported or out of scope

- General creation of new NetCDF files, dimensions, variables, groups, or
  user-defined types.
- Full encoding/decoding of compound, opaque, vlen, and other user-defined type
  values, and user-defined-type editing.
- Legacy `_Unsigned` signed-storage reinterpretation, arbitrary fill-mode
  controls, and complete NetCDF-4 filter configuration.
- DAP/OPeNDAP access, remote services, NCZarr, parallel I/O, and format
  conversion tools.
- Whole-file NetCDF validation or certification of arbitrary third-party files.
  H5Jive's own independent check verifies the generated fixtures and mutations;
  a file's opening does not certify all of its contents.

## Independent NetCDF-tool verification

[`conformance/independent/netcdf/run.py`](../../independent/netcdf/run.py)
generates deterministic fixtures through the `netcdf_conformance_fixtures`
example and checks them with Unidata's `ncdump`, `nccopy`, and `nc-config`. The
adapter requires netCDF-4 and CDF-5 capability (`nc-config --has-nc4` and
`--has-cdf5`) and records the tool versions. It verifies container kinds with
`ncdump -k`, headers, declarations, attributes, values, missing markers,
NetCDF-4 special metadata, mutated results, and destination integrity after a
refused copy. Every fixture is also round-tripped through `nccopy` and compared
by normalized header and data output.

The `user_types` fixture intentionally leaves user-defined-type variables
uninitialized, so the adapter verifies declarations with `ncdump -h`, string
data with `ncdump -v names`, and an `nccopy` header round trip. It records a
written reason for skipping the full `ncdump` data dump; unreasoned skips are
rejected by the verifier.

```sh
python3 conformance/verify.py netcdf-model-1
```

This runs eight named Rust checks plus the `netcdf-json` adapter over nine
fixtures: `classic`, `offset64`, `cdf5`, `netcdf4_classic`,
`netcdf4_enhanced`, `user_types`, `classic_mutated`, `netcdf4_mutated`, and
`netcdf4_copy_guard`. Raw tool output and `summary.json` are written under
`conformance/results/independent-netcdf/`. CI installs `netcdf-bin` on Linux so
this check runs in the normal conformance gate.

## Pinned references

- [The NetCDF Data Model](https://docs.unidata.ucar.edu/netcdf-c/current/netcdf_data_model.html),
  stored as [source/netcdf_data_model.html](source/netcdf_data_model.html).
- [NetCDF Attribute Conventions](https://docs.unidata.ucar.edu/netcdf-c/current/attribute_conventions.html),
  shared with the CF catalog as
  [../cf-1.13/source/netcdf-attribute-conventions.html](../cf-1.13/source/netcdf-attribute-conventions.html).

Both snapshots are NetCDF-C 4.10.1 documentation with pinned retrieval dates and
SHA-256 hashes in the catalog. They are Unidata documents, not H5Jive
specifications. These requirements cover only the H5Jive workflows described
above; unsupported behavior remains explicit.
