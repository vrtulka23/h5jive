#!/usr/bin/env bash
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
fixtures="$repo_root/scripts/fixtures/layering"

expect_failure() {
    local case_name="$1"
    local expected="$2"
    local output
    if output="$("$repo_root/scripts/check-layering.sh" \
        --source-root "$fixtures/$case_name/crates/h5jive/src" 2>&1)"; then
        echo "fixture $case_name unexpectedly passed" >&2
        exit 1
    fi
    if ! grep -Fq "$expected" <<<"$output"; then
        echo "fixture $case_name did not report: $expected" >&2
        echo "$output" >&2
        exit 1
    fi
}

expect_success() {
    local case_name="$1"
    "$repo_root/scripts/check-layering.sh" \
        --source-root "$fixtures/$case_name/crates/h5jive/src" >/dev/null
}

expect_failure after_test "import backend API through h5jive-data"
expect_failure nested_production "import backend API through h5jive-data"
expect_failure nested_after_test "import backend API through h5jive-data"
expect_failure rendering_app_import "rendering must not depend on app or plugins"
expect_failure platform_rendering_import "platform must not depend on app, plugins, rendering, or core"
expect_failure core_rendering_import "core must not depend on app, plugins, rendering, or platform"
expect_success allowed_tests

echo "Layering checker fixtures passed."
