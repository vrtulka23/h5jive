# A/B path comparison demo

Generate two small HDF5 files from the repository root:

```sh
cargo run -p h5jive --example generate_plugin_demo
cargo run -p h5jive -- examples/plugins/path_comparison/plugin_demo_a.hdf5 examples/plugins/path_comparison/plugin_demo_b.hdf5
```

When fewer than two files are loaded, the panel's **Load example files A and
B** button loads both demo files into the A and B slots in one step.

Open **Plugin Lab → A/B path comparison**. The files include matching paths,
shape and datatype changes, changed and missing attributes, an empty text
attribute, many per-dataset attributes, a group whose attributes changed,
root attributes that match and differ, objects unique to each side, and a path
that changes from a group to a dataset.
`value_only` has different numeric values but matching
metadata. Path filters are metadata-only, but a metadata-identical dataset path
shows a grey tick until its values are checked. Click the tick to run the
on-demand chunked value check; it turns green when the values match and red when
they differ.
Double-click a dataset in either column to open it in the core Data inspector.
From there, use the existing visualization selector for compatible datasets.
Use the status count buttons to filter the list. Clicking a path in either
column reveals its details in both columns; both columns scroll together.

To try synchronization, make copies of the demo files first. Use **Copy missing
A → B** or **Copy missing B → A**, review the proposed count, and confirm. The
missing-path status icon can copy one path. The destination is reloaded when
copying finishes; existing paths are not replaced.
Path icons distinguish groups from datasets. Expanded paths show compact
aligned rows for the combined dataset fields and each attribute. The Dataset row
has separate Shape, Datatype, and Values icons; its center icon compares
unchecked values or resolves a difference. An equal content check adds a compact
hash beside Values. Attribute rows show compact values inline, with fuller values
in their tooltips. **Help → Help for current section** explains the workflow and
shows a visual legend for every path-kind and status icon and color. Dataset
values are read in bounded chunks only after you
trigger a check. Click an attribute status
icon to copy only that attribute in either direction. Unsupported, protected,
reference-like, and fill-value
attributes are rejected with a reason. The file root `/` is included when it has
attributes, even if ordinary groups are hidden. The root cannot be copied or
replaced as a whole; expand it and copy individual root attributes instead.
Click another path-level **Different** status icon to replace an existing object
in either direction. This also replaces dataset values or group children, so
review the confirmation prompt first.

The comparison checks paths, object kinds, dataset shapes and datatypes, and
group and dataset attributes on separate aligned rows. Attribute values are
compared and shown compactly inline. Dataset values are not read during the
metadata scan. Their optional on-demand check compares chunks, can stop early
when contents differ, and reports a content hash when complete values match.
Metadata is scanned in the background so large files do not freeze the
interface.
