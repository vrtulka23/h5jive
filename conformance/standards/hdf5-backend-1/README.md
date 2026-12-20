# HDF5 coverage for H5Jive's backend workflows

H5Jive targets **HDF5 format interpretation for the backend workflows it
provides**. It is not a universal HDF5 validator, repair tool, or file writer.
The enforceable [product requirements](requirements.json) connect the supported
scope to source documents, implementation files, exact Rust tests, and an
independent HDF Group command-line verification adapter.

The HDF5 File Format Specification defines on-disk storage for the complete
format; H5Jive's contract is the subset it discovers, reads, reports, mutates,
and copies. Passing this catalog does not certify arbitrary HDF5 files or every
HDF5 feature they may contain.

## Requirement summary

| ID | Scoped behavior |
| --- | --- |
| H5-BACK-001 | Group-first discovery order, hard/soft/external links, and non-opening broken links |
| H5-BACK-002 | Primitive integers, IEEE floats, booleans, and fixed/variable ASCII/Unicode text |
| H5-BACK-003 | Enum datasets visible and readable as numeric values with explicit edit/text boundaries |
| H5-BACK-004 | Compound, opaque, and bitfield datasets visible but explicitly non-numeric |
| H5-BACK-005 | Compact, contiguous, and chunked layouts plus supported filter pipelines |
| H5-BACK-006 | Typed scalar/array attributes with guarded edits, deletes, and fixed-length limits |
| H5-BACK-007 | Guarded cell edits and slices preserving datatype and untouched data |
| H5-BACK-008 | Dimension-scale identification, axis-name resolution, and read-only dimension metadata |
| H5-BACK-009 | Missing-object copy preserving links, attributes, and referenced dataset objects |
| H5-BACK-010 | Reference-containing attributes rejected before destination mutation |
| H5-BACK-011 | NetCDF-4 boundary attributes visible, protected, and not corrupted by ordinary edits |

## Supported

- **Discovery and links.** HDF5 groups and datasets are listed in deterministic
  group-first, name-sorted order. Hard, soft, and external links resolve to
  readable objects. Broken soft or external links remain visible as
  non-openable `Other` entries instead of aborting discovery.
- **Primitive datasets.** Signed and unsigned integers (8-64 bit), IEEE 32/64-bit
  floats including big-endian storage, and booleans are read for numerical
  display. Booleans, fixed/variable-length ASCII, and fixed/variable-length
  Unicode datasets are read as text. Dataset cell edits cover primitive numeric
  types only.
- **Enum datasets.** Datasets stored with an enumerated type are visible and
  read through their numeric representation. Enum text reads and cell edits are
  rejected rather than guessed.
- **Unsupported datatypes.** Compound, opaque, and bitfield datasets remain
  visible in the tree as non-numeric entries. Numeric, text, cell-read, and edit
  operations reject them explicitly.
- **Storage and filters.** H5Jive reports compact, contiguous, and chunked
  layouts, chunk shape, and the filter pipeline for shuffle, deflate, Fletcher32,
  N-bit, and scale-offset (integer and float) fixtures. Data is read through the
  same tested pipelines.
- **Typed attributes.** Scalar and array numeric and text attributes are
  inspected with type and shape preserved. Edits and deletions use a stale-value
  guard, fixed-length text respects byte capacity, and unrelated dataset values
  and sibling attributes remain unchanged.
- **Dataset mutations.** Guarded cell replacement preserves the stored datatype
  and untouched values. Slicing creates the requested subset without changing
  sibling datasets or attributes.
- **Dimension scales and NetCDF-4 boundary.** Datasets carrying the HDF5
  `DIMENSION_SCALE` class are identified, attached scales supply axis names,
  and hidden attributes such as `DIMENSION_LIST`, `REFERENCE_LIST`, and
  `_NCProperties` are visible but read-only. Ordinary non-protected attributes
  can still be edited without corrupting the NetCDF-4 boundary.
- **Copying.** Missing groups and datasets can be copied while preserving hard,
  soft, and external links, attributes, and referenced dataset objects.
  Cyclic and shared hard-linked groups are traversed by object identity during
  preflight and attribute restoration. Source/destination identity checks reject
  different hard-link names for the same physical file. Writable opens retain
  HDF5 file locking and reject conflicting readers rather than bypassing locks.
  Existing paths are untouched. Object-reference data in a copied dataset is
  expanded so the references resolve in the destination.

## Partial

- Enum values are read numerically; enum variant names are not displayed or
  edited.
- Variable-length text is supported for display and cell reads, but editing
  variable-length or fixed-length text datasets is not part of this contract.
- Common filter pipelines listed above are reported and read; filter
  creation/modification, custom plugin filters, and untested filter
  combinations are not covered.
- External links are preserved as links during copy. They are not converted into
  self-contained data, so a copied file still needs the external target.
- Dimension-scale references are read and preserved during dataset copy, but
  scale creation, attachment, detachment, and relabeling are not provided.
- NetCDF-4-specific semantics are verified at the HDF5 boundary here; the
  NetCDF data-model catalog covers the higher-level NetCDF behavior.

## Unsupported or out of scope

- Full HDF5 file validation, metadata corruption detection, free-space or
  superblock verification, and file repair.
- General HDF5 file/object creation, arbitrary datatype writing, and arbitrary
  group/dataset mutation beyond the tested metadata, cell-edit, slice, and copy
  operations.
- Numeric decoding of compound, array, complex, opaque, bitfield, time, or
  variable-length non-string datatypes; region or arbitrary object-reference
  data interpretation.
- Copying objects whose attributes contain object references. This is
  deliberately rejected before mutation because remapping attribute references
  is not implemented safely. Dataset object-reference *data* is handled by
  reference expansion.
- Virtual datasets (VDS), external raw-data storage semantics, parallel I/O,
  SWMR, alternate file drivers, user blocks, encryption, and HDF5 2.x-only
  features not exercised by the backend.
- Chunk-index internals, storage allocation strategy, and metadata cache
  behavior.

## Independent HDF5-tool verification

[`conformance/independent/hdf5/run.py`](../../independent/hdf5/run.py) generates
deterministic fixtures through the `hdf5_conformance_fixtures` example and
checks them with the HDF Group command-line tools `h5dump`, `h5ls`, `h5repack`,
and `h5diff`. It parses namespace-tolerant `h5dump -x` XML, inspects layout and
filter properties, verifies link kinds with `h5ls`, and repacks plus diffs every
fixture. The verifier requires those tools on `PATH`; CI installs `hdf5-tools`
on Linux.

```sh
python3 conformance/verify.py hdf5-backend-1
```

This runs the 16 named Rust checks plus the `hdf5-json` adapter over seven
fixtures: `links_order`, `datatype_matrix`, `layouts_filters`,
`typed_attributes`, `dimension_scales`, `mutation_result`, and
`netcdf4_boundary`. Raw tool output and `summary.json` are written under
`conformance/results/independent-hdf5/`. The adapter rejects zero-point runs,
unexpected failures, failed assertions, missing checker/tool identities, and
unreasoned limitations or skipped checks.

## Pinned references

- [HDF5 File Format Specification Version 3.0](https://support.hdfgroup.org/documentation/hdf5/latest/_f_m_t3.html),
  stored as [source/hdf5_file_format_spec_v3.html](source/hdf5_file_format_spec_v3.html).
- [HDF5 Dimension Scales APIs (H5DS)](https://support.hdfgroup.org/documentation/hdf5/latest/group___h5_d_s.html),
  stored as [source/hdf5_dimension_scales.html](source/hdf5_dimension_scales.html).

The catalog pins both snapshots with retrieval dates and SHA-256 hashes. The
HDF5 documentation snapshots retain their upstream notices. These requirements
cover only the H5Jive workflows described above; subsequent changes must keep
unsupported behavior explicit.
