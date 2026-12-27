#!/usr/bin/env bash
# Fails if a crate in the build compiles C code, on Linux, Windows or macOS (#273, ADR-0002).
#
# A crate does that with the `cc` crate, which `cmake` and `cxx-build` use too. So this
# looks at who depends on `cc`. One crate may: wayland-backend, which calls it only with
# its "log" feature. What is linked is not looked at.
#
# Usage:
#   scripts/no-c-code.sh
#   scripts/no-c-code.sh --self-test  # the script's own test, offline
#
# Requires: cargo.
set -euo pipefail

cd "$(dirname "$0")/.."

self_test() {
  local dir failures=0
  dir="$(mktemp -d)"
  mkdir "$dir/scripts"
  cp scripts/no-c-code.sh "$dir/scripts/"
  echo 'name = "cc"' >"$dir/Cargo.lock"
  # Says who depends on cc for the targets that hold $SYSTEM, and fails like cargo if
  # STATUS says so.
  cat >"$dir/cargo" <<'END'
#!/usr/bin/env bash
[[ $* != *"$SYSTEM"* ]] || printf '0 cc v1.0.0 \n%s\n' "$DEPENDENT"
exit "${STATUS:-0}"
END
  chmod +x "$dir/cargo"
  # reports <exit status> <system> <line of cargo tree> [exit status of cargo]
  reports() {
    local status=0
    PATH="$dir:$PATH" SYSTEM="$2" DEPENDENT="$3" STATUS="${4:-0}" \
      bash "$dir/scripts/no-c-code.sh" >/dev/null 2>&1 || status=$?
    [ "$status" = "$1" ] || {
      echo "self-test: FAIL: $2, \"$3\": expected exit status $1, got $status" >&2
      failures=$((failures + 1))
    }
  }
  reports 0 linux '1 wayland-backend v0.3.0 client_system,dlopen'
  reports 1 linux '1 wayland-backend v0.3.0 client_system,log'
  reports 1 linux '1 onig_sys v69.0.0 '
  reports 1 windows '1 onig_sys v69.0.0 '
  reports 1 darwin '1 onig_sys v69.0.0 '
  reports 101 linux '1 wayland-backend v0.3.0 ' 101
  rm -r "$dir"
  [ "$failures" -eq 0 ] || exit 1
  echo "self-test: ok"
}
case "${1:-}" in
  --self-test) self_test; exit ;;
  '') ;;
  *) echo "usage: $0 [--self-test]" >&2; exit 2 ;;
esac

# Without `cc` in Cargo.lock nothing can use it, and `cargo tree` would not find it.
grep -qx 'name = "cc"' Cargo.lock || { echo "no crate compiles C code"; exit; }

found=""
for target in {x86_64,aarch64}-{unknown-linux-gnu,pc-windows-msvc,apple-darwin}; do
  found+="$(cargo tree --quiet --locked --workspace --target "$target" \
    --invert cc --depth 1 --prefix depth --format ' {p} {f}')"$'\n'
done
# The lines at depth 1 are the crates that depend on cc.
bad="$(awk '$1 == 1 && !($2 == "wayland-backend" && !/[ ,]log(,| |$)/)' <<<"$found" | sort -u)"
if [ -n "$bad" ]; then
  echo "error: these crates would compile C code (AGENTS.md §1, ADR-0002):" >&2
  echo "$bad" >&2
  exit 1
fi
echo "no crate compiles C code"
