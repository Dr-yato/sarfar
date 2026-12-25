#!/usr/bin/env bash
# The checks CI runs (.github/workflows/ci.yml), from the repository root.
# Each CI job calls one step of this script, so a local run is the same check.
#
#   scripts/ci.sh                 every step, in the order below (CI's job order)
#   scripts/ci.sh readme          one step
#   scripts/ci.sh fmt clippy      several, in the order given
#
# Steps:
#   fmt          cargo fmt --all -- --check
#   clippy       cargo clippy --workspace --all-targets -- -D warnings
#   doc          cargo doc --workspace --no-deps, with RUSTDOCFLAGS="-D warnings"
#                (broken or private intra-doc links fail it)
#   test         cargo test --workspace --no-fail-fast (CI: Linux, macOS, and
#                Windows since v0.55), every test binary even after one fails
#   msrv         cargo +<rust-version> check --workspace --all-targets --locked
#                (the rust-version in Cargo.toml, installed with rustup if missing)
#   readme       cargo build --release, then scripts/check_readme.py on that binary,
#                which re-runs the console transcripts of README.md and the docs/
#                files it lists (docs/tour.md, docs/agents.md, docs/cli.md,
#                docs/calling.md, docs/serving.md, docs/databases.md,
#                docs/approvals.md)
#   examples     cargo build --release, then `sarfar fmt --check` on every .sfr
#                file under examples/ except examples/errors/ (which holds
#                programs that are broken on purpose, some unparseable)
set -euo pipefail
cd "$(dirname "$0")/.."

STEPS=(fmt clippy doc test msrv readme examples)
SARFAR="${CARGO_TARGET_DIR:-target}/release/sarfar"

run() {
    printf '+ %s\n' "$*" >&2
    "$@"
}

step_fmt() { run cargo fmt --all -- --check; }

step_clippy() { run cargo clippy --workspace --all-targets -- -D warnings; }

step_doc() { run env RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps; }

step_test() { run cargo test --workspace --no-fail-fast; }

step_msrv() {
    local version
    version=$(sed -n 's/^rust-version = "\(.*\)"$/\1/p' Cargo.toml)
    if [ -z "$version" ]; then
        echo "ci.sh: no rust-version in Cargo.toml" >&2
        return 1
    fi
    run rustup toolchain install "$version" --profile minimal --no-self-update
    run cargo "+$version" check --workspace --all-targets --locked
}

step_readme() {
    run cargo build --release
    run python3 scripts/check_readme.py "$SARFAR"
}

step_examples() {
    run cargo build --release
    local files=() failed=0 file
    while IFS= read -r file; do
        files+=("$file")
    done < <(find examples -name '*.sfr' -not -path 'examples/errors/*' | LC_ALL=C sort)
    if [ "${#files[@]}" -eq 0 ]; then
        echo "ci.sh: no examples found" >&2
        return 1
    fi
    printf '+ %s fmt --check <file>, for %d files under examples/ (not errors/)\n' \
        "$SARFAR" "${#files[@]}" >&2
    for file in "${files[@]}"; do
        "$SARFAR" fmt --check "$file" || failed=1
    done
    if [ "$failed" -ne 0 ]; then
        echo "ci.sh: run \`sarfar fmt --write <file>\` on the files above" >&2
        return 1
    fi
    echo "${#files[@]} example files are formatted"
}

if [ "$#" -eq 0 ]; then
    set -- "${STEPS[@]}"
fi
for step in "$@"; do
    if ! declare -F "step_$step" >/dev/null; then
        echo "ci.sh: unknown step \`$step\`; steps: ${STEPS[*]}" >&2
        exit 2
    fi
done
for step in "$@"; do
    printf '\n== %s\n' "$step" >&2
    "step_$step"
done
printf '\nci.sh: passed: %s\n' "$*" >&2
