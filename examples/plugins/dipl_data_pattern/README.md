# DIPL data pattern demo

From the repository root:

```sh
cargo run -p h5jive --example generate_dipl_data_pattern_demo
cargo run -p h5jive -- examples/plugins/dipl_data_pattern/data_pattern_demo_a.hdf5 examples/plugins/dipl_data_pattern/data_pattern_demo_b.hdf5
```

In Plugin Lab, choose the **DIPL data pattern** icon. With File A selected,
extract a data pattern to a new `.dip` file. Then select File B, choose that
data pattern, and run **Compare selected file**. The comparison reports the
changed `temperature` values and the extra `cloud_mask` dataset in B.

Edit the `.dip` file to try the matching flags. Add `!tags ["ignore-value"]`
below `temperature` to skip its payload check, or add this group control below
`observations` to permit the extra dataset:

```dipl
observations
  __flags
    allow-extra bool = true
```
