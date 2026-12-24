# H5Jive settings

This tree contains the DIPL configuration for H5Jive. [build](build/README.md)
supplies constants compiled into Rust. [runtime](runtime/README.md) supplies the
bundled application defaults, schemas, and dataset catalog.
[user](user/README.md) contains every preserved user-owned item: local
overrides, caches, and additional DIPL resources. The runtime and user trees
are peer projects with their own `DIPfile`s; the app composes the user project
with the runtime project at startup.

[scenes](scenes/README.md) is a separate, capture-only DIPL project for the
README and website screenshot automation. It is never loaded as runtime or user
configuration and does not affect an installed application.

[recipes](recipes/README.md) owns the embedded `h5jive.figure` schema used by
versioned figure recipes and windowless plotting. It is not composed with the
runtime or user project and never reads persistent overrides.

The build project's resource limits cap the matching runtime budgets; an
override above a compiled ceiling prevents startup and identifies the setting.
Release packages use the same `settings/runtime/` and `settings/user/` layout as
a source checkout, while the build project stays in the source tree.

Start at a project's README to follow the configuration from schema to value
to Rust consumer. DIPL schemas define types, defaults, and constraints; source
files provide concrete values. The runtime project also links dataset formats
to browser sources. See [Find data in the browser](../docs/src/dataset-browser.md)
for sources and formats and the [settings reference](../docs/src/settings-and-formats.md)
for user-facing configuration.
Dimensional settings declare explicit DIPL/PUEL units in their schemas,
including `s`/`ms` for time, `Hz` for rates, `deg`/`rad` for angles, `%` for
percentages, and the bundled custom `px` unit for logical pixel geometry.
Parameter names describe the quantity without unit suffixes; units belong only
in the DIPL declaration and compatible conditions. Legacy unit-suffixed paths
in `user/overrides.dip` are migrated automatically when names change.
Counts, indices, fractions, magnification factors, opacities, and
dataset-defined color limits remain unitless. The generated settings report
shows the evaluated units beside each value.

With `snt dip format` on `PATH`, compilation checks and formats the `.dip`
files and `DIPfile`s in `build/` and `runtime/`; local `user/` files are left
untouched. Validate the projects with
`snt dip validate --project settings/build/DIPfile` and
`snt dip validate --project settings/runtime/DIPfile`.

The combined [settings report](settings-report.pdf) contains the runtime and
build parameter references followed by the DIPL cheatsheet. Compilation
refreshes it when the settings change and `snt`, `pdflatex`, and `pdfjam` are
available. Run `./generate-settings-report.sh` from the repository root to
refresh it manually. The report is generated from project defaults and excludes
the local `user/` tree.
