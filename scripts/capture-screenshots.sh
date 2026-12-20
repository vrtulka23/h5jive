#!/usr/bin/env bash
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$repo_root"

if [[ ${1:-} == --help || ${1:-} == -h ]]; then
  echo "Usage: scripts/capture-screenshots.sh [SCENE ...]"
  echo "Capture all settings/scenes/scenes.dip items, or only the named scenes."
  echo "Set H5JIVE_BIN to use an existing executable instead of building release."
  exit 0
fi

if [[ -z ${H5JIVE_BIN:-} ]]; then
  cargo build --locked --release -p h5jive
  screenshot_binary="${CARGO_TARGET_DIR:-target}/release/h5jive"
else
  screenshot_binary="$H5JIVE_BIN"
fi

scenes="$repo_root/settings/scenes/scenes.dip"
if (($# == 0)); then
  exec "$screenshot_binary" --screenshots "$scenes"
fi
for scene in "$@"; do
  "$screenshot_binary" --screenshots "$scenes" --scene "$scene"
done
