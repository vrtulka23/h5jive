#!/usr/bin/env bash
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$repo_root"

usage() {
  cat <<'HELP'
Usage: ./benchmarks/setup.sh [FLAGS]

Actions (may be combined):
  --install              Create benchmarks/.venv and install plotting requirements
  --build                Build the release benchmark executable
  --list                 List benchmark case names
  --run NAME             Run a case; repeat for several, or use "all"
  --plot DIR             Regenerate plots and summary.csv from DIR/raw.json
  --screenshots          Capture AVUELO scenes (builds H5Jive unless H5JIVE_BIN is set)
  --scene NAME           Select one screenshot scene; repeat for several
  --test                 Run benchmark correctness and report regression tests

Benchmark options:
  --output DIR           New result directory (default: benchmarks/results/UTC-TIMESTAMP)
  --samples N            Measured samples per case/backend/phase/cache (default: 20)
  --warmup N             Untimed warmup operations (default: 3)
  --phase LIST           read,end-to-end (default: both, comma separated)
  --cache LIST           fresh,warm (default: fresh; end-to-end always uses fresh)
  --backend NAME         Select backend; repeat (default: all three)
  --label TEXT           Public description of the run, e.g. CPU/RAM/storage
  --no-plot              Save raw results only; no Matplotlib needed
  --suite NAME           synthetic (default) or avuelo
  --input FILE           Local AVUELO product (default: sibling mock_datasets/AVUELO)
  --rgb-bands R,G,B       AVUELO band indices (default: 37,23,14)
  --band N               Spatial-window band index (default: 23)
  --pixel ROW,COLUMN     Spectrum position (default: image center)
  --window HEIGHT,WIDTH  Centered spatial window (default: 256,256)
  --coordinate-tolerance VALUE  AVUELO coordinate tolerance in degrees (default: 1e-7)
  --plot-columns N       Panel columns in grouped figures (default: 2)
  --python COMMAND       Python interpreter for installation (default: PYTHON or python3)
  --scenes FILE          Alternative DIPL screenshot scene file
  -h, --help             Show this help

Examples:
  ./benchmarks/setup.sh --install --build --run all --label "local SSD"
  ./benchmarks/setup.sh --run chunked_btree1_no_filter_2d_slice --samples 30
  ./benchmarks/setup.sh --run all --phase read --cache fresh,warm
  ./benchmarks/setup.sh --suite avuelo --install --run all --cache fresh,warm
  ./benchmarks/setup.sh --screenshots --scene avuelo-true-color-globe

Paths are relative to the repository root. Runs automatically build the runner.
Screenshot scenes use local input paths and output destinations from their DIPL.
HELP
}

build=false install=false list=false run=false screenshots=false test=false no_plot=false
output="" plot="" scenes="benchmarks/avuelo/scenes.dip"
plot_columns=2
suite=synthetic
install_python="${PYTHON:-python3}"
benchmark_args=() screenshot_scenes=() selected_cases=() avuelo_args=()
require_value() {
  if (($# < 2)) || [[ -z $2 || $2 == --* ]]; then
    echo "$1 requires a value" >&2
    exit 2
  fi
}
while (($#)); do
  case "$1" in
    -h|--help) usage; exit 0 ;;
    --install) install=true; shift ;;
    --build) build=true; shift ;;
    --list) list=true; shift ;;
    --test) test=true; shift ;;
    --screenshots) screenshots=true; shift ;;
    --no-plot) no_plot=true; shift ;;
    --suite) require_value "$@"; suite="$2"; shift 2 ;;
    --input|--dataset|--rgb-bands|--band|--pixel|--window|--coordinate-tolerance)
      require_value "$@"; avuelo_args+=("$1" "$2"); shift 2 ;;
    --run) require_value "$@"; run=true; selected_cases+=("$2"); shift 2 ;;
    --output) require_value "$@"; output="$2"; shift 2 ;;
    --plot) require_value "$@"; plot="$2"; shift 2 ;;
    --plot-columns) require_value "$@"; plot_columns="$2"; shift 2 ;;
    --scenes) require_value "$@"; scenes="$2"; shift 2 ;;
    --python) require_value "$@"; install_python="$2"; shift 2 ;;
    --scene) require_value "$@"; screenshot_scenes+=("$2"); screenshots=true; shift 2 ;;
    --samples|--warmup|--phase|--cache|--backend|--label)
      require_value "$@"; benchmark_args+=("$1" "$2"); shift 2 ;;
    *) echo "Unknown flag: $1 (use --help)" >&2; exit 2 ;;
  esac
done
if [[ $suite != synthetic && $suite != avuelo ]]; then
  echo "--suite must be synthetic or avuelo" >&2
  exit 2
fi
if [[ $suite != avuelo ]] && ((${#avuelo_args[@]})); then
  echo "AVUELO input/workload options require --suite avuelo" >&2
  exit 2
fi
if [[ ! $plot_columns =~ ^[1-9][0-9]*$ ]]; then
  echo "--plot-columns must be a positive integer" >&2
  exit 2
fi
if ! $install && ! $build && ! $list && ! $run && ! $screenshots && ! $test && [[ -z $plot ]]; then
  usage
  exit 2
fi

venv_python="$repo_root/benchmarks/.venv/bin/python"
if [[ ${OS:-} == Windows_NT ]]; then
  venv_python="$repo_root/benchmarks/.venv/Scripts/python.exe"
fi
if $install; then
  "$install_python" -m venv "$repo_root/benchmarks/.venv"
  "$venv_python" -m pip install -r benchmarks/io/requirements.txt
  if [[ $suite == avuelo ]]; then
    "$venv_python" -m pip install -r benchmarks/avuelo/requirements.txt
  fi
fi
plot_python="$venv_python"
if [[ ! -x $plot_python ]]; then plot_python="$install_python"; fi
if [[ -n $plot ]] || { $run && ! $no_plot; }; then
  if ! "$plot_python" -c 'import matplotlib' >/dev/null 2>&1; then
    echo "Plotting needs matplotlib. Use --install, or --no-plot for raw results." >&2
    exit 2
  fi
fi
if [[ $suite == avuelo ]] && { $run || $test; }; then
  if ! "$plot_python" -c 'import h5py, pyproj' >/dev/null 2>&1; then
    echo "AVUELO references need h5py and pyproj. Use --suite avuelo --install." >&2
    exit 2
  fi
fi

example=io_benchmark
if [[ $suite == avuelo ]]; then example=avuelo_benchmark; fi
if $build || $run || $list; then
  cargo build --locked --release -p h5jive-data --example "$example" --features benchmark
fi
target_dir="${CARGO_TARGET_DIR:-target}"
suffix=""
if [[ ${OS:-} == Windows_NT ]]; then suffix=".exe"; fi
runner="$target_dir/release/examples/$example$suffix"
if $list; then
  if [[ $suite == avuelo ]]; then "$plot_python" benchmarks/avuelo/run.py --list; else "$runner" --list; fi
fi
if $test; then
  cargo test --locked --release -p h5jive-data --example "$example" --features benchmark -- --test-threads=1
  test_directory=benchmarks/io
  if [[ $suite == avuelo ]]; then test_directory=benchmarks/avuelo; fi
  "$plot_python" -m unittest discover -s "$test_directory" -p 'test_*.py' -v
fi
if $run; then
  all=false
  for selected in "${selected_cases[@]}"; do
    if [[ $selected == all ]]; then all=true; fi
  done
  if $all && ((${#selected_cases[@]} > 1)); then
    echo "Use --run all alone, or select individual cases." >&2
    exit 2
  fi
  if ! $all; then
    for selected in "${selected_cases[@]}"; do benchmark_args+=(--case "$selected"); done
  fi
  if [[ -z $output ]]; then output="benchmarks/results/$(date -u +%Y%m%dT%H%M%SZ)"; fi
  if [[ $suite == avuelo ]]; then
    "$plot_python" benchmarks/avuelo/run.py --worker "$runner" --output "$output" \
      ${benchmark_args[@]+"${benchmark_args[@]}"} ${avuelo_args[@]+"${avuelo_args[@]}"}
  else
    "$runner" --output "$output" ${benchmark_args[@]+"${benchmark_args[@]}"}
  fi
  if ! $no_plot; then "$plot_python" benchmarks/io/plot.py "$output" --columns "$plot_columns"; fi
fi
if [[ -n $plot ]]; then "$plot_python" benchmarks/io/plot.py "$plot" --columns "$plot_columns"; fi
if $screenshots; then
  if [[ -z ${H5JIVE_BIN:-} ]]; then
    cargo build --locked --release -p h5jive
    screenshot_binary="$target_dir/release/h5jive$suffix"
  else
    screenshot_binary="$H5JIVE_BIN"
  fi
  if ((${#screenshot_scenes[@]} == 0)); then
    "$screenshot_binary" --screenshots "$scenes"
  else
    for scene in "${screenshot_scenes[@]}"; do
      "$screenshot_binary" --screenshots "$scenes" --scene "$scene"
    done
  fi
fi
