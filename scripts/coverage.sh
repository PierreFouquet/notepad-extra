#!/usr/bin/env bash
# Checks how many lines the tests of notepad-core and notepad-syntax reach (#27).
#
# Runs their tests with cargo-llvm-cov and fails if the coverage is below one of two
# limits (ADR-0104):
#
#   * COVERAGE_GATE  (default 99): the percentage of lines in both crates together.
#   * PER_FILE_GATE  (default 99): the percentage in each single file.
#
# The shell (notepad-iced) is not checked here. Both crates have to be named. With only
# the core, notepad-syntax would be compiled too, but its own tests would not run, and
# its coverage would look too low.
#
# Requires: cargo-llvm-cov (cargo install cargo-llvm-cov) and jq.
# To change the limits:  COVERAGE_GATE=95 PER_FILE_GATE=90 scripts/coverage.sh
# To pass on more flags: scripts/coverage.sh --html   (--summary-only does nothing here,
#     because this script always prints its own summary.)
set -euo pipefail

GATE="${COVERAGE_GATE:-99}"
PER_FILE_GATE="${PER_FILE_GATE:-99}"
PKGS=(--package notepad-core --package notepad-syntax)

COV_JSON="$(mktemp)"
trap 'rm -f "$COV_JSON"' EXIT

# Use exactly the versions in the committed Cargo.lock: ADR-0197.
LOCKED=(--locked)

# 0. Remove what earlier runs have left: their raw data and the builds of our own crates
#    (ADR-0199). `--workspace` keeps the builds of the dependencies. Without this step,
#    `--no-report` below would add to the old data, and `report` would count every
#    function in an old test binary as never run.
cargo llvm-cov clean --workspace "${LOCKED[@]}"

# 1. Run the tests once and keep the raw data, so that the reports below need not run
#    them again.
cargo llvm-cov --no-report "${LOCKED[@]}" "${PKGS[@]}"

# 2. If there are other flags, such as --html, make a report with them. `--summary-only`,
#    which CI passes, is left out: it does not go together with a plain text report, and
#    step 4 prints a summary anyway.
report_args=()
for arg in "$@"; do
    [[ "$arg" == "--summary-only" ]] || report_args+=("$arg")
done
if [[ ${#report_args[@]} -gt 0 ]]; then
    cargo llvm-cov report "${LOCKED[@]}" "${PKGS[@]}" "${report_args[@]}"
fi

# 3. Write the data as JSON. Both limits are checked with it.
cargo llvm-cov report "${LOCKED[@]}" "${PKGS[@]}" --json --output-path "$COV_JSON"

# 4. Print a short table for the log, one line per file.
jq -r '.data[0]
    | "line coverage: \(.totals.lines.percent * 100 | round / 100)% of all lines, in \(.files | length) files",
      ( .files[]
        | "  \(.summary.lines.percent * 100 | round / 100)%\t\(.summary.lines.covered)/\(.summary.lines.count)\t\(.filename | sub(".*/notepad-extra/"; ""))" )
    ' "$COV_JSON" | { column -t -s $'\t' 2>/dev/null || cat; }

# 5. Make sure that no file is missing. llvm-cov leaves out a file of which nothing has
#    run, so a module without tests, or one that is not compiled, could go unnoticed.
#    Every `.rs` file of both crates that defines a `fn` must be in the report. Files
#    with only `mod`, `use` or `type`, such as notepad-core's lib.rs, have nothing to
#    test and may be missing.
reported=$(jq -r '.data[0].files[].filename' "$COV_JSON")
missing=()
while IFS= read -r src; do
    grep -qE '^[[:space:]]*[a-z()" ]*fn[[:space:]]' "$src" || continue
    abs="$(cd "$(dirname "$src")" && pwd)/$(basename "$src")"
    grep -Fxq "$abs" <<<"$reported" || missing+=("$src")
done < <(find crates/core/src crates/syntax/src -name '*.rs')
if [[ ${#missing[@]} -gt 0 ]]; then
    echo "coverage.sh: these files have code but are missing from the coverage report (does no test run them, or are they not compiled?):" >&2
    printf '  - %s\n' "${missing[@]}" >&2
    exit 1
fi

# 6. List everything that is below its limit, all lines together or a single file, and
#    fail if there is anything.
offenders=$(jq -r --argjson agg "$GATE" --argjson each "$PER_FILE_GATE" '
    [ ( if .data[0].totals.lines.percent < $agg
        then "all files together: \(.data[0].totals.lines.percent * 100 | round / 100)%, the limit is \($agg)%"
        else empty end ),
      ( .data[0].files[]
        | select(.summary.lines.percent < $each)
        | "\(.filename | sub(".*/notepad-extra/"; "")): \(.summary.lines.percent * 100 | round / 100)%, the limit is \($each)%" ) ]
    | .[]' "$COV_JSON")

if [[ -n "$offenders" ]]; then
    echo "coverage.sh: the tests run too few lines:" >&2
    echo "$offenders" | sed 's/^/  - /' >&2
    exit 1
fi

echo "coverage.sh: OK. All files together reach at least ${GATE}%, and each file at least ${PER_FILE_GATE}%."
