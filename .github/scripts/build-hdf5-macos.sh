#!/usr/bin/env bash
# Source this script from the repository root before building with Cargo.
set -euo pipefail

# H5B2_modify leaves an internal-node callback's "changed" flag uninitialized.
# Dense attribute writes can leave it untouched (H5HF_write does not change the
# B-tree record). On Intel this causes cache flush failures and nc_close crashes.
# Build the fixed library and make NetCDF use that same HDF5 instance.
hdf5_version=2.2.0
hdf5_build_root="${RUNNER_TEMP:?}/hdf5-patched"
hdf5_prefix="$hdf5_build_root/install"
mkdir -p "$hdf5_build_root"
if [ ! -f "$hdf5_build_root/hdf5.tar.gz" ]; then
  curl -fsSL --retry 3 \
    "https://github.com/HDFGroup/hdf5/releases/download/$hdf5_version/hdf5-$hdf5_version.tar.gz" \
    -o "$hdf5_build_root/hdf5.tar.gz"
fi
printf '%s  %s\n' \
  1a1ab8209b35586fbc1aa279ba76d102130b95badcb20ca329587219112d8c16 \
  "$hdf5_build_root/hdf5.tar.gz" | shasum -a 256 --check
tar -xzf "$hdf5_build_root/hdf5.tar.gz" -C "$hdf5_build_root"
patch -d "$hdf5_build_root/hdf5-$hdf5_version" -p1 \
  < .github/scripts/hdf5-btree-modify.patch
cmake -S "$hdf5_build_root/hdf5-$hdf5_version" -B "$hdf5_build_root/build" \
  -DCMAKE_BUILD_TYPE=Release \
  -DCMAKE_INSTALL_PREFIX="$hdf5_prefix" \
  -DCMAKE_INSTALL_NAME_DIR="$hdf5_prefix/lib" \
  -DHDF5_INSTALL_LIB_DIR=lib \
  -Dlibaec_ROOT="$(brew --prefix libaec)" \
  -DBUILD_SHARED_LIBS=ON -DBUILD_STATIC_LIBS=OFF \
  -DBUILD_TESTING=OFF -DHDF5_BUILD_TOOLS=OFF -DHDF5_BUILD_EXAMPLES=OFF \
  -DHDF5_BUILD_CPP_LIB=OFF -DHDF5_BUILD_HL_LIB=ON \
  -DHDF5_ENABLE_THREADSAFE=ON -DHDF5_ALLOW_UNSUPPORTED=ON \
  -DHDF5_ENABLE_ZLIB_SUPPORT=ON -DHDF5_ENABLE_SZIP_SUPPORT=ON \
  -DHDF5_ENABLE_ROS3_VFD=OFF
cmake --build "$hdf5_build_root/build" --parallel 4
cmake --install "$hdf5_build_root/build"
grep -F '#define H5_HAVE_FILTER_DEFLATE 1' "$hdf5_prefix/include/H5pubconf.h"
grep -F '#define H5_HAVE_FILTER_SZIP 1' "$hdf5_prefix/include/H5pubconf.h"

# Preserve Homebrew NetCDF's features, while redirecting its HDF5 dependencies
# in a local copy. This also makes release bundling pick up the patched HDF5.
netcdf_prefix="$(brew --prefix netcdf)"
cp "$netcdf_prefix"/include/netcdf*.h "$hdf5_prefix/include/"
cp -L "$netcdf_prefix/lib/libnetcdf.dylib" "$hdf5_prefix/lib/libnetcdf.dylib"
chmod u+w "$hdf5_prefix/lib/libnetcdf.dylib"
install_name_tool -id "$hdf5_prefix/lib/libnetcdf.dylib" "$hdf5_prefix/lib/libnetcdf.dylib"
otool -L "$hdf5_prefix/lib/libnetcdf.dylib" \
  | awk 'NR > 1 && /libhdf5/ {print $1}' > "$hdf5_build_root/netcdf-hdf5-dependencies.txt"
test -s "$hdf5_build_root/netcdf-hdf5-dependencies.txt"
while IFS= read -r dependency; do
  replacement="$hdf5_prefix/lib/$(basename "$dependency")"
  test -f "$replacement"
  install_name_tool -change "$dependency" "$replacement" "$hdf5_prefix/lib/libnetcdf.dylib"
done < "$hdf5_build_root/netcdf-hdf5-dependencies.txt"
codesign --force --sign - "$hdf5_prefix/lib/libnetcdf.dylib"
cp "$hdf5_build_root/hdf5-$hdf5_version/LICENSE" "$hdf5_prefix/lib/HDF5-LICENSE"

export HDF5_DIR="$hdf5_prefix"
export HDF5_ROOT="$hdf5_prefix"
export NETCDF_DIR="$hdf5_prefix"
export SNT3_HDF5_LIB_DIR="$hdf5_prefix/lib"
export PKG_CONFIG_PATH="$hdf5_prefix/lib/pkgconfig${PKG_CONFIG_PATH:+:$PKG_CONFIG_PATH}"

# Catch the native crash before compiling Rust. Each write needs a fresh copy;
# repeatedly writing the same value does not reproduce the original failure.
cc .github/scripts/check-netcdf-metadata.c -I"$hdf5_prefix/include" \
  -L"$hdf5_prefix/lib" -lnetcdf -o "$hdf5_build_root/check-netcdf-metadata"
for attempt in {1..10}; do
  cp examples/metadata/netcdf4_metadata.nc "$hdf5_build_root/metadata-smoke.nc"
  "$hdf5_build_root/check-netcdf-metadata" "$hdf5_build_root/metadata-smoke.nc"
done
echo 'Native NetCDF metadata check passed (10 fresh copies).'
