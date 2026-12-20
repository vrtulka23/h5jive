# H5Jive documentation

The project guide is written with [mdBook](https://rust-lang.github.io/mdBook/).
It is organized around user tasks, then reference material, then the internal
layout of the Rust workspace. Rust API documentation is generated separately
by `cargo doc --workspace --open`.

Build the guide with `mdbook build docs` and open `docs/book/index.html`.
Install mdBook with `cargo install mdbook` if it is not already available.

## Use H5Jive

- [Getting started](src/getting-started.md)
- [Find data in the browser](src/dataset-browser.md)
- [Explore a dataset](src/exploring-data.md)
- [Views and figures](src/views.md)
- [Plugin Lab](src/plugin-lab.md)
- [Settings reference](src/settings-and-formats.md)
- [Troubleshooting](src/troubleshooting.md)

## Reference and project

- [Methodologies](src/methodologies.md)
- [Conformance and scientific assurance](src/conformance.md)
- [Architecture and development](src/development.md)
