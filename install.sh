#!/bin/sh
# Install or uninstall a native release in the current user's home directory.
set -eu

usage() {
    cat <<'EOF'
Usage: curl -fsSL .../install.sh | sh -s -- [--version TAG] [--uninstall]
       sh install.sh [--version TAG] [--uninstall]

Installs the latest release by default. No administrator access is needed.
Set H5JIVE_INSTALL_DIR and H5JIVE_BIN_DIR to change the destinations.
--uninstall removes the program, launcher, and Linux application-menu entry,
retaining settings/user/.
EOF
}

version=latest
uninstall=false
while [ "$#" -gt 0 ]; do
    case "$1" in
        --uninstall)
            uninstall=true
            shift
            ;;
        --version)
            [ "$#" -ge 2 ] || { usage >&2; exit 2; }
            version=$2
            shift 2
            ;;
        -h|--help) usage; exit 0 ;;
        *) usage >&2; exit 2 ;;
    esac
done
case "$version" in
    ''|*[!A-Za-z0-9._-]*) echo "Invalid release tag: $version" >&2; exit 2 ;;
esac

install_dir=${H5JIVE_INSTALL_DIR:-"$HOME/.local/share/h5jive"}
bin_dir=${H5JIVE_BIN_DIR:-"$HOME/.local/bin"}
case "$install_dir:$bin_dir" in
    /*:/*) ;;
    *) echo 'Installation and bin directories must be absolute paths.' >&2; exit 2 ;;
esac
case "$install_dir" in
    /|*/../*|*/..|*/./*|*/.)
        echo 'Choose a non-root installation directory without dot components.' >&2
        exit 2
        ;;
esac
if [ -e "$install_dir" ] && [ ! -d "$install_dir" ]; then
    echo "Installation path is not a directory: $install_dir" >&2
    exit 1
fi
if [ -L "$install_dir" ]; then
    echo "Installation path must not be a symbolic link: $install_dir" >&2
    exit 1
fi
link="$bin_dir/h5jive"
platform_os=$(uname -s)
platform_arch=$(uname -m)
data_home=${XDG_DATA_HOME:-}
case "$data_home" in
    /*) ;;
    *) data_home="$HOME/.local/share" ;;
esac
applications_dir="$data_home/applications"
desktop_entry="$applications_dir/h5jive.desktop"
icons_dir="$data_home/icons/hicolor/512x512/apps"
installed_icon="$icons_dir/h5jive.png"
make_macos_app() {
    package_dir=$1
    bundle_version=$2
    app="$package_dir/H5Jive.app"
    mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
    mv "$package_dir/h5jive" "$app/Contents/MacOS/h5jive"
    if [ -d "$package_dir/lib" ]; then
        mv "$package_dir/lib" "$app/Contents/MacOS/lib"
    fi
    mv "$package_dir/H5Jive.icns" "$app/Contents/Resources/H5Jive.icns"
    cat > "$app/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>org.h5jive.app</string>
<key>CFBundleName</key><string>H5Jive</string>
<key>CFBundleDisplayName</key><string>H5Jive</string>
<key>CFBundleExecutable</key><string>h5jive</string>
<key>CFBundleIconFile</key><string>H5Jive</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>$bundle_version</string>
<key>CFBundleVersion</key><string>$bundle_version</string>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
EOF
    plutil -lint "$app/Contents/Info.plist" >/dev/null
    codesign --force --deep --sign - "$app"
    codesign --verify --deep --strict "$app"
    ln -s H5Jive.app/Contents/MacOS/h5jive "$package_dir/h5jive"
    if [ -d "$app/Contents/MacOS/lib" ]; then
        ln -s H5Jive.app/Contents/MacOS/lib "$package_dir/lib"
    fi
}
is_our_launcher() {
    if [ -L "$link" ]; then
        [ "$(readlink "$link")" = "$install_dir/h5jive" ]
    elif [ -f "$link" ]; then
        grep -q '^# H5Jive launcher$' "$link" &&
            grep -Fq "$install_dir/h5jive" "$link"
    else
        return 1
    fi
}
desktop_exec_quote() {
    printf '%s' "$1" | sed \
        -e 's/%/%%/g' \
        -e 's/\\/\\\\/g' \
        -e 's/"/\\"/g' \
        -e 's/[$`]/\\&/g'
}
desktop_escape_string() {
    printf '%s' "$1" | sed -e 's/\\/\\\\/g'
}
is_our_desktop_entry() {
    [ "$platform_os" = Linux ] &&
        [ -f "$desktop_entry" ] &&
        grep -Fqx '# Installed by the H5Jive installer' "$desktop_entry" &&
        grep -Fqx "X-H5Jive-InstallDir=$install_dir" "$desktop_entry"
}
remove_our_desktop_entry() {
    if is_our_desktop_entry; then
        rm -f "$desktop_entry" "$installed_icon"
        rmdir "$icons_dir" 2>/dev/null || true
    fi
}
write_linux_desktop_entry() {
    mkdir -p "$applications_dir"
    quoted_exec=$(desktop_exec_quote "$link")
    escaped_install_dir=$(desktop_escape_string "$install_dir")
    if [ -f "$install_dir/h5jive.png" ]; then
        mkdir -p "$icons_dir"
        cp "$install_dir/h5jive.png" "$installed_icon"
        chmod 0644 "$installed_icon"
    fi
    cat > "$desktop_entry" <<EOF
[Desktop Entry]
# Installed by the H5Jive installer
Type=Application
Version=1.0
Name=H5Jive
Comment=Explore scientific HDF5 and NetCDF data
Exec="$quoted_exec"
Icon=h5jive
Terminal=false
Categories=Science;Education;
Keywords=HDF5;NetCDF;dataset;viewer;science;
StartupWMClass=h5jive
X-H5Jive-InstallDir=$escaped_install_dir
EOF
    chmod 0644 "$desktop_entry"
}
if [ "$uninstall" = true ]; then
    if [ ! -d "$install_dir" ] || [ ! -e "$install_dir/h5jive" ]; then
        if is_our_launcher; then rm -f "$link"; fi
        remove_our_desktop_entry
        echo 'H5Jive is not installed at the selected location.'
        exit 0
    fi
    if [ ! -f "$install_dir/settings/runtime/DIPfile" ] && [ ! -f "$install_dir/settings/DIPfile" ]; then
        echo "Refusing to remove an unrecognized installation: $install_dir" >&2
        exit 1
    fi
    if is_our_launcher; then rm -f "$link"; fi
    remove_our_desktop_entry
    rm -rf "$install_dir/H5Jive.app" "$install_dir/lib" "$install_dir/examples"
    rm -f "$install_dir/h5jive" "$install_dir/h5jive.png" "$install_dir/README.md" "$install_dir/LICENSE"
    echo "Uninstalled H5Jive from $install_dir"
    echo "User settings retained at $install_dir/settings/user"
    exit 0
fi
if [ -e "$link" ] || [ -L "$link" ]; then
    if ! is_our_launcher; then
        echo "Existing file would be replaced: $link" >&2
        exit 1
    fi
fi
if [ "$platform_os" = Linux ] && { [ -e "$desktop_entry" ] || [ -L "$desktop_entry" ]; } &&
    ! is_our_desktop_entry; then
    echo "Existing desktop entry would be replaced: $desktop_entry" >&2
    exit 1
fi

case "$platform_os:$platform_arch" in
    Linux:x86_64|Linux:amd64) archive=h5jive-linux-x86_64.tar.gz ;;
    Darwin:arm64|Darwin:aarch64) archive=h5jive-macos-aarch64.tar.gz ;;
    Darwin:x86_64)
        echo 'Intel macOS is no longer supported. v0.2.5 is the final Intel release; newer releases require Apple Silicon.' >&2
        exit 1
        ;;
    *) echo 'Unsupported platform; use the Windows PowerShell installer on Windows.' >&2; exit 1 ;;
esac

command -v curl >/dev/null 2>&1 || { echo 'curl is required.' >&2; exit 1; }
command -v tar >/dev/null 2>&1 || { echo 'tar is required.' >&2; exit 1; }
if command -v sha256sum >/dev/null 2>&1; then
    hash_command=sha256sum
elif command -v shasum >/dev/null 2>&1; then
    hash_command=shasum
else
    echo 'sha256sum or shasum is required.' >&2
    exit 1
fi

repository=${H5JIVE_REPOSITORY:-vrtulka23/h5jive}
case "$repository" in
    */*) ;;
    *) echo 'H5JIVE_REPOSITORY must be owner/repository.' >&2; exit 2 ;;
esac
if [ -n "${H5JIVE_DOWNLOAD_BASE:-}" ]; then
    base=$H5JIVE_DOWNLOAD_BASE
elif [ "$version" = latest ]; then
    base="https://github.com/$repository/releases/latest/download"
else
    base="https://github.com/$repository/releases/download/$version"
fi

parent=$(dirname "$install_dir")
mkdir -p "$parent" "$bin_dir"
stage=$(mktemp -d "$parent/.h5jive-install.XXXXXX")
cleanup_stage() {
    if [ -d "$stage" ]; then
        rm -rf "$stage" 2>/dev/null || {
            sleep 1
            rm -rf "$stage" 2>/dev/null ||
                echo "Warning: temporary files remain at $stage" >&2
        }
    fi
}
trap cleanup_stage 0
trap 'exit 1' 1 2 3 15

echo "Downloading $archive"
echo "Temporary archive: $stage/$archive (removed when the installer exits)"
curl -fsSL "$base/$archive" -o "$stage/$archive"
curl -fsSL "$base/SHA256SUMS" -o "$stage/SHA256SUMS"
expected=$(awk -v name="$archive" '$2 == name { print $1 }' "$stage/SHA256SUMS")
if [ "${#expected}" -ne 64 ]; then
    echo "Missing checksum for $archive" >&2
    exit 1
fi
if [ "$hash_command" = shasum ]; then
    actual=$(shasum -a 256 "$stage/$archive" | awk '{ print $1 }')
else
    actual=$(sha256sum "$stage/$archive" | awk '{ print $1 }')
fi
echo "Expected SHA-256:   $expected"
echo "Downloaded SHA-256: $actual"
if [ "$actual" != "$expected" ]; then
    echo "Checksum mismatch for $archive" >&2
    exit 1
fi
echo 'Checksum verified.'

package="$stage/package"
mkdir "$package"
tar -xzf "$stage/$archive" -C "$package"
if [ ! -x "$package/h5jive" ] || [ ! -f "$package/settings/runtime/DIPfile" ]; then
    echo 'Release archive is missing the executable or DIPL settings.' >&2
    exit 1
fi
if [ "$platform_os" = Darwin ] && [ ! -f "$package/H5Jive.icns" ]; then
    echo 'macOS release archive is missing H5Jive.icns.' >&2
    exit 1
fi
if downloaded_version=$("$package/h5jive" --version 2>&1); then
    echo "Downloaded version: $downloaded_version"
elif help_text=$("$package/h5jive" --help 2>&1) &&
    ! printf '%s\n' "$help_text" | grep -Fq -- '--version'; then
    echo 'Downloaded version: unavailable (this release predates --version support).'
else
    echo "Downloaded executable failed its version check: $downloaded_version" >&2
    exit 1
fi
package_user="$package/settings/user"
mkdir -p "$package_user"
if [ -d "$install_dir/settings/user" ]; then
    # User DIPL resources are local additions and must survive every upgrade.
    cp -R "$install_dir/settings/user/." "$package_user/"
else
    if [ -f "$install_dir/settings/overrides.dip" ]; then
        # Local repository paths belong to the user, so carry them into upgrades.
        cp "$install_dir/settings/overrides.dip" "$package_user/overrides.dip"
    fi
    if [ -d "$install_dir/settings/.cache" ]; then
        # Product and overpass indexes are expensive to regenerate on large repositories.
        cp -R "$install_dir/settings/.cache" "$package_user/.cache"
    fi
fi
if [ "$platform_os" = Darwin ]; then
    bundle_version=${downloaded_version#H5Jive v}
    case "$bundle_version" in
        ''|*[!A-Za-z0-9._-]*) bundle_version=1.0 ;;
    esac
    make_macos_app "$package" "$bundle_version"
fi
(cd "$stage" && "$package/h5jive" --inspect)

backup="$stage/previous"
if [ -d "$install_dir" ]; then
    mv "$install_dir" "$backup"
fi
if ! mv "$package" "$install_dir"; then
    if [ -d "$backup" ]; then mv "$backup" "$install_dir"; fi
    echo 'Could not install the downloaded release.' >&2
    exit 1
fi
quoted_target=$(printf '%s' "$install_dir/h5jive" | sed "s/'/'\\\\''/g")
quoted_bin_dir=$(printf '%s' "$bin_dir" | sed "s/'/'\\\\''/g")
if [ "$platform_os" = Darwin ]; then
    quoted_app=$(printf '%s' "$install_dir/H5Jive.app" | sed "s/'/'\\\\''/g")
    cat > "$stage/launcher" <<EOF
#!/bin/sh
# H5Jive launcher
case "\${1:-}" in
    -v|--version|-h|--help|--inspect|--settings-help|update)
        export H5JIVE_BIN_DIR='$quoted_bin_dir'
        exec '$quoted_target' "\$@"
        ;;
esac
remaining=\$#
while [ "\$remaining" -gt 0 ]; do
    argument=\$1
    shift
    case "\$argument" in
        -*) ;;
        *)
            file=\${argument%%:/*}
            suffix=\${argument#"\$file"}
            case "\$file" in
                /*) ;;
                *) argument="\$PWD/\$file\$suffix" ;;
            esac
            ;;
    esac
    set -- "\$@" "\$argument"
    remaining=\$((remaining - 1))
done
exec open -n '$quoted_app' --args "\$@"
EOF
else
    cat > "$stage/launcher" <<EOF
#!/bin/sh
# H5Jive launcher
export H5JIVE_BIN_DIR='$quoted_bin_dir'
exec '$quoted_target' "\$@"
EOF
fi
chmod +x "$stage/launcher"
mv -f "$stage/launcher" "$link"
if [ "$platform_os" = Linux ]; then
    write_linux_desktop_entry
fi

echo "Installed H5Jive at $install_dir"
echo "Executable: $link"
if [ "$platform_os" = Linux ]; then
    echo "Application menu entry: $desktop_entry"
fi
echo "Dataset paths: $install_dir/settings/user/overrides.dip"
echo "User DIPL resources: $install_dir/settings/user"
case ":$PATH:" in
    *":$bin_dir:"*) ;;
    *) echo "Add $bin_dir to PATH, or run $link directly." ;;
esac
