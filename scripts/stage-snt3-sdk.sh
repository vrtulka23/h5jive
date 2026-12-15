#!/usr/bin/env bash
# Source this script before building on Windows to stage a hybrid SNT3 prefix:
# release archives plus a DIP HDF5 adapter built against the local HDF5.
set -euo pipefail

if [[ -z "${BASH_SOURCE[0]:-}" || "${BASH_SOURCE[0]}" == "$0" ]]; then
  echo "Source this script from bash so SNT3_PREFIX is exported." >&2
  return 1 2>/dev/null || exit 1
fi

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
target="${1:-$(rustc -vV | awk '/^host:/ {print $2}')}"
version="${SNT3_VERSION:-$(awk '
  /^name = "scinumtools3"$/ { package = 1; next }
  package && /^version = / {
    gsub(/^version = "|"$/, "", $0)
    print
    exit
  }
' "$repo_root/Cargo.lock")}"
test -n "$version"

cargo_home="${CARGO_HOME:-${HOME:-${USERPROFILE:?}}/.cargo}"
temp_root="${RUNNER_TEMP:-${TMPDIR:-/tmp}}"
if command -v cygpath >/dev/null 2>&1; then
  cargo_home="$(cygpath -u "$cargo_home")"
  temp_root="$(cygpath -u "$temp_root")"
fi
native_path() {
  if command -v cygpath >/dev/null 2>&1; then
    cygpath -m "$1"
  else
    printf '%s\n' "$1"
  fi
}

cargo fetch --locked --manifest-path "$repo_root/Cargo.toml"
sys_dir="$(find "$cargo_home/registry/src" -maxdepth 2 -type d \
  -name "scinumtools3-sys-$version" -print -quit)"
test -n "$sys_dir"

sdk_name="snt3-sdk-v$version-$target"
sdk_root="$temp_root/$sdk_name"
if [[ ! -f "$sdk_root/SDK_MANIFEST.json" ]]; then
  archive="$temp_root/$sdk_name.tar.gz"
  checksum="$archive.sha256"
  rm -rf "$sdk_root"
  mkdir -p "$sdk_root"
  curl -fsSL --retry 3 \
    "https://github.com/scinumtools/snt3/releases/download/v$version/$sdk_name.tar.gz" \
    -o "$archive"
  curl -fsSL --retry 3 \
    "https://github.com/scinumtools/snt3/releases/download/v$version/$sdk_name.tar.gz.sha256" \
    -o "$checksum"
  if command -v sha256sum >/dev/null 2>&1; then
    (cd "$temp_root" && sha256sum -c "$(basename "$checksum")")
  else
    (cd "$temp_root" && shasum -a 256 -c "$(basename "$checksum")")
  fi
  tar -xzf "$archive" -C "$sdk_root" --strip-components=1
fi

adapter_build="$temp_root/$sdk_name-dip-adapter"
rm -rf "$adapter_build"
cmake -S "$(native_path "$sys_dir/cmake/dip-adapter")" \
  -B "$(native_path "$adapter_build")" \
  -DCMAKE_BUILD_TYPE=Release \
  -DSNT3_SOURCE_DIR="$(native_path "$sys_dir/vendor/snt3")" \
  -DSNT3_CODE_VERSION="$version"
cmake --build "$(native_path "$adapter_build")" --config Release --target snt-dip-hdf5 \
  --parallel "${SNT3_BUILD_JOBS:-2}"

case "$target" in
  *windows-msvc)
    adapter=snt-dip-hdf5.lib
    sdk_libs=("$sdk_root"/lib/*.lib)
    ;;
  *)
    adapter=libsnt-dip-hdf5.a
    sdk_libs=("$sdk_root"/lib/*.a)
    ;;
esac
test -f "$adapter_build/lib/$adapter"

stage="$temp_root/$sdk_name-staged"
rm -rf "$stage"
mkdir -p "$stage/lib"
cp "${sdk_libs[@]}" "$stage/lib/"
cp "$adapter_build/lib/$adapter" "$stage/lib/$adapter"

export SNT3_SDK_ROOT="$sdk_root"
unset SNT3_BUILD_DIR
if command -v cygpath >/dev/null 2>&1; then
  export SNT3_PREFIX="$(cygpath -m "$stage")"
else
  export SNT3_PREFIX="$stage"
fi
echo "Staged SNT3 $version for $target at $SNT3_PREFIX" >&2
