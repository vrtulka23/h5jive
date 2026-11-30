# Build settings

This independent DIPL project defines constants generated during compilation.
[DIPfile](DIPfile) registers the [schemas](schemas/README.md) and the concrete
`plugin_layout.dip`, `resource_limits.dip`, and `notice_display.dip` values. The Rust build script at
[`crates/h5jive/build.rs`](../../crates/h5jive/build.rs) reads this project and
generates Rust constants in `OUT_DIR`.

These values are not user overrides. Editable application settings belong in
the [user project](../user/README.md); the [runtime project](../runtime/README.md)
provides release-owned bundled defaults.

Notice bubble lifetimes and geometry are compiled here because they describe
application behavior rather than user preferences. Notice accent colors remain
in runtime appearance profiles so each theme can keep readable contrast.
