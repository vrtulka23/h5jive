#!/usr/bin/env bash
# Render every mapping against the bundled synthetic HDF5 fixture.
set -euo pipefail
repo_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd -P)"
gallery_dir="${1:-plot-gallery}"
mkdir -p -- "$gallery_dir"
gallery_dir="$(cd -- "$gallery_dir" && pwd -P)"
cd -- "$repo_root"
for mapping in line_xy histogram scatter; do
    cargo run --locked -p h5jive -- plot "examples/recipes/${mapping}_demo.dip" \
        --output "$gallery_dir/${mapping}.png"
done
