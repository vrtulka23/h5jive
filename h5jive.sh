#!/usr/bin/env bash
set -euo pipefail

invocation_dir=$PWD
cd "$(dirname "$0")"
repo_dir=$PWD

usage() {
  cat <<'EOF'
Usage: ./h5jive.sh [-b|--build] [-r|--run] [--view-VIEW] [--mapping MAPPING] [--backtrace|--no-backtrace] [-c|--clean] [FILE_A[:/DATASET] [FILE_B[:/DATASET]]]
       ./h5jive.sh -p|--plot RECIPE [--output PATH] [--timeout DURATION]
       ./h5jive.sh update [--version TAG]
       ./h5jive.sh -t|--test
       ./h5jive.sh -v|--version
       ./h5jive.sh --website

  -b, --build   Build the release viewer; run or plot it if file paths, --run, or --plot are supplied
  -r, --run     Run the existing build; with no files, start with A and B unassigned
  -p, --plot    Render a DIPL figure recipe without opening a window
  --output PATH Plot output file (.png, .jpg, .jpeg, or .pdf); requires --plot
  --timeout DURATION
                Maximum plot time as a PUQ duration; requires --plot
  --backtrace   Show a stack trace if the viewer panics
  --no-backtrace  Disable stack traces for this run
  --view-VIEW   Open the selected dataset in a specific view (requires :/DATASET)
                VIEW: table, metadata, plot, plane, map, space, globe
                Plot shortcuts: line, histogram, scatter, profiles
  --mapping MAPPING
                Select line, histogram, scatter, profiles, scalar, rgb,
                or preset:KEY (an enabled viewer.rgb.presets key or label)
                Explicit mapping overrides view shortcuts and runtime defaults
  -c, --clean   Remove Cargo build output and exit
  -t, --test    Run all workspace tests serially
  -v, --version Show the workspace version
  --website     Start the local website preview server (Ctrl+C to stop)
  -h, --help    Show this help

With no options or file paths, this help is shown. Use --run to start with file
slots A and B unassigned, or supply one or two HDF5 or NetCDF files with --run
(or directly) to open them. Add :/path/to/dataset to select a dataset at
startup. Paths containing spaces are supported. Use --plot RECIPE to render a
versioned h5jive.figure recipe without opening a window.
EOF
}

build=false
run=false
plot=false
clean=false
run_tests=false
show_version=false
website=false
backtrace_override=
view_override=
mapping_override=
files=()
plot_options=()

if [[ ${1:-} == update ]]; then
  shift
  if [[ ! -x target/release/h5jive ]]; then
    echo "H5Jive is not built. Run ./h5jive.sh --build first." >&2
    exit 1
  fi
  exec target/release/h5jive update "$@"
fi

while (($#)); do
  case "$1" in
    -b|--build) build=true ;;
    -r|--run) run=true ;;
    -p|--plot) plot=true ;;
    -c|--clean) clean=true ;;
    -t|--test) run_tests=true ;;
    -v|--version) show_version=true ;;
    --website) website=true ;;
    --backtrace) backtrace_override=1 ;;
    --no-backtrace) backtrace_override=0 ;;
    --output)
      if (($# < 2)); then
        echo "--output requires a path." >&2
        exit 2
      fi
      plot_options+=("$1" "$2")
      shift ;;
    --output=*) plot_options+=("$1") ;;
    --timeout)
      if (($# < 2)); then
        echo "--timeout requires a duration." >&2
        exit 2
      fi
      plot_options+=("$1" "$2")
      shift ;;
    --timeout=*) plot_options+=("$1") ;;
    --mapping|--mapping=*)
      if [[ -n $mapping_override ]]; then
        echo "Specify only one --mapping option." >&2
        exit 2
      fi
      if [[ $1 == --mapping ]]; then
        if (($# < 2)); then
          echo "--mapping requires a mapping name." >&2
          exit 2
        fi
        mapping_override=$2
        shift
      else
        mapping_override=${1#--mapping=}
      fi
      if [[ -z $mapping_override || $mapping_override == --* ]]; then
        echo "--mapping requires a mapping name." >&2
        exit 2
      fi ;;
    --view-table|--view-metadata|--view-plot|--view-profiles|--view-line|--view-histogram|--view-scatter|--view-plane|--view-space|--view-map|--view-globe)
      if [[ -n $view_override ]]; then
        echo "Specify only one --view-* option." >&2
        exit 2
      fi
      view_override=$1 ;;
    -h|--help) usage; exit 0 ;;
    --) shift; files+=("$@"); break ;;
    -*) echo "Unknown option: $1" >&2; usage >&2; exit 2 ;;
    *) files+=("$1") ;;
  esac
  shift
done

if ! "$plot" && ((${#plot_options[@]} > 0)); then
  echo "--output and --timeout require -p/--plot." >&2
  exit 2
fi

if "$show_version"; then
  if "$build" || "$run" || "$plot" || "$clean" || "$run_tests" || "$website" || [[ -n $backtrace_override || -n $view_override || -n $mapping_override ]] || ((${#files[@]} > 0)); then
    echo "--version cannot be combined with other options or input files." >&2
    exit 2
  fi
  workspace_version=$(awk -F '"' '/^version = "/ { print $2; exit }' Cargo.toml)
  if [[ -z $workspace_version ]]; then
    echo "Workspace version was not found in Cargo.toml." >&2
    exit 1
  fi
  echo "H5Jive v$workspace_version"
  exit 0
fi

if "$run_tests"; then
  if "$build" || "$run" || "$plot" || "$clean" || "$website" || [[ -n $backtrace_override || -n $view_override || -n $mapping_override ]] || ((${#files[@]} > 0)); then
    echo "--test cannot be combined with other options or input files." >&2
    exit 2
  fi
  cargo test --locked --workspace -- --test-threads=1
  exit 0
fi

if "$website"; then
  if "$build" || "$run" || "$plot" || "$clean" || [[ -n $backtrace_override || -n $view_override || -n $mapping_override ]] || ((${#files[@]} > 0)); then
    echo "--website cannot be combined with viewer options or input files." >&2
    exit 2
  fi
  if ! command -v npm >/dev/null 2>&1; then
    echo "npm is required to run the website preview." >&2
    exit 1
  fi
  if [[ ! -d website/node_modules ]]; then
    echo "Website dependencies are missing. Run: cd website && npm install" >&2
    exit 1
  fi
  cd website
  exec npm run dev -- --host 127.0.0.1
fi

if "$plot"; then
  if "$run" || "$clean" || [[ -n $view_override || -n $mapping_override ]]; then
    echo "--plot cannot be combined with --run, --view-*, --mapping, or --clean." >&2
    exit 2
  fi
  if "$build"; then
    cargo build --release -p h5jive
  fi
  if [[ ! -x target/release/h5jive ]]; then
    echo "H5Jive is not built. Run ./h5jive.sh --build first." >&2
    exit 1
  fi
  if [[ -n $backtrace_override ]]; then
    export RUST_BACKTRACE=$backtrace_override
  fi
  cd "$invocation_dir"
  plot_args=()
  if ((${#files[@]} > 0)); then plot_args+=("${files[@]}"); fi
  if ((${#plot_options[@]} > 0)); then plot_args+=("${plot_options[@]}"); fi
  if ((${#plot_args[@]} > 0)); then
    exec "$repo_dir/target/release/h5jive" plot "${plot_args[@]}"
  else
    exec "$repo_dir/target/release/h5jive" plot
  fi
fi

if ((${#files[@]} > 2)); then
  echo "H5Jive accepts at most two input files." >&2
  exit 2
fi

if "$clean"; then
  cargo clean
  exit 0
fi

if ! "$build" && ! "$run" && ((${#files[@]} == 0)) && [[ -z $view_override && -z $mapping_override ]]; then
  usage
  exit 0
fi

dataset_selected=false
for i in "${!files[@]}"; do
  input=${files[$i]}
  file=$input
  suffix=
  if [[ $input == *:/* ]]; then
    file=${input%:/*}
    suffix=${input:${#file}}
    if [[ $file == [A-Za-z] ]]; then
      file=$input
      suffix=
    fi
  fi
  if [[ $file != /* ]]; then file="$invocation_dir/$file"; fi
  if [[ ! -f $file ]]; then
    echo "Input file does not exist: $file" >&2
    exit 2
  fi
  files[$i]="$file$suffix"
  if [[ -n $suffix ]]; then dataset_selected=true; fi
done

if [[ -n $view_override || -n $mapping_override ]] && ! "$dataset_selected"; then
  echo "A --view-* or --mapping option requires FILE:/DATASET." >&2
  exit 2
fi

if "$build"; then
  cargo build --release -p h5jive
fi

if ((${#files[@]} == 0)) && ! "$run"; then
  exit 0
fi

if [[ ! -x target/release/h5jive ]]; then
  echo "H5Jive is not built. Run ./h5jive.sh --build first." >&2
  exit 1
fi

if [[ -n $backtrace_override ]]; then
  export RUST_BACKTRACE=$backtrace_override
fi

launch_args=()
if [[ -n $view_override ]]; then
  launch_args+=("$view_override")
fi
if [[ -n $mapping_override ]]; then
  launch_args+=("--mapping" "$mapping_override")
fi
if ((${#files[@]} > 0)); then
  launch_args+=("${files[@]}")
fi

if [[ $(uname -s) == Darwin && ${H5JIVE_LAUNCH_DIRECT:-0} != 1 ]]; then
  app=target/release/H5Jive.app
  mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
  launcher="$app/Contents/MacOS/h5jive"
  rm -f "$launcher"
  cat > "$launcher" <<'EOF'
#!/bin/sh
exec "$(CDPATH= cd -- "$(dirname -- "$0")/../../.." && pwd)/h5jive" "$@"
EOF
  chmod +x "$launcher"
  rm -rf "$app/Contents/_CodeSignature"
  cp assets/h5jive.icns "$app/Contents/Resources/H5Jive.icns"
  workspace_version=$(awk -F '"' '/^version = "/ { print $2; exit }' Cargo.toml)
  cat > "$app/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>org.h5jive.dev</string>
<key>CFBundleName</key><string>H5Jive</string>
<key>CFBundleDisplayName</key><string>H5Jive</string>
<key>CFBundleExecutable</key><string>h5jive</string>
<key>CFBundleIconFile</key><string>H5Jive</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>$workspace_version</string>
<key>CFBundleVersion</key><string>$workspace_version</string>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
EOF
  plutil -lint "$app/Contents/Info.plist" >/dev/null
  if ((${#launch_args[@]} > 0)); then
    open -n "$app" --args "${launch_args[@]}"
  else
    open -n "$app"
  fi
  exit 0
fi

if ((${#launch_args[@]} > 0)); then
  exec target/release/h5jive "${launch_args[@]}"
else
  exec target/release/h5jive
fi

