#!/usr/bin/env bash
# Fails if a crate in the build compiles C code, on Linux, Windows or macOS (#273, ADR-0002).
#
# A crate does that with the `cc` crate, which `cmake` and `cxx-build` use too. So this
# looks at who depends on `cc`. One crate may: wayland-backend, which calls it only with
# its "log" feature. A build script that calls a compiler itself, or a crate with a finished
# library in it, is not noticed. What is linked is not looked at.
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
  # Says who depends on cc, and fails like cargo if STATUS says so. Asked for anything
  # else than the check asks for, it fails too.
  cat >"$dir/cargo" <<'END'
#!/usr/bin/env bash
asked='tree --quiet --locked --workspace'
asked+=' --target=x86_64-unknown-linux-gnu --target=x86_64-pc-windows-msvc --target=x86_64-apple-darwin'
asked+=' --target=aarch64-unknown-linux-gnu --target=aarch64-pc-windows-msvc --target=aarch64-apple-darwin'
asked+=' --invert cc --depth 1 --prefix depth --format  {p} {f}'
[[ $* == "$asked" ]] || exit 2
printf '0 cc v1.0.0 \n%s\n' "$DEPENDENT"
exit "${STATUS:-0}"
END
  chmod +x "$dir/cargo"
  # reports <exit status> <line of cargo tree> [exit status of cargo]
  reports() {
    local status=0
    PATH="$dir:$PATH" DEPENDENT="$2" STATUS="${3:-0}" \
      bash "$dir/scripts/no-c-code.sh" >/dev/null 2>&1 || status=$?
    [ "$status" = "$1" ] || {
      echo "self-test: FAIL: \"$2\": expected exit status $1, got $status" >&2
      failures=$((failures + 1))
    }
  }
  reports 0 '1 wayland-backend v0.3.0 client_system,dlopen'
  reports 1 '1 wayland-backend v0.3.0 client_system,log'
  reports 1 '1 onig_sys v69.0.0 '
  reports 101 '1 wayland-backend v0.3.0 ' 101
  # Without `cc` in Cargo.lock, cargo is not asked.
  : >"$dir/Cargo.lock"
  reports 0 '' 101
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
grep -qx 'name = "cc"' Cargo.lock || { echo "no crate compiles C code with cc"; exit; }

found="$(cargo tree --quiet --locked --workspace \
  --target={x86_64,aarch64}-{unknown-linux-gnu,pc-windows-msvc,apple-darwin} \
  --invert cc --depth 1 --prefix depth --format ' {p} {f}')"
# The lines at depth 1 are the crates that depend on cc.
bad="$(awk '$1 == 1 && !($2 == "wayland-backend" && !/[ ,]log(,| |$)/)' <<<"$found" | sort -u)"
if [ -n "$bad" ]; then
  echo "error: these crates would compile C code (AGENTS.md §1, ADR-0002):" >&2
  echo "$bad" >&2
  exit 1
fi
echo "no crate compiles C code with cc"
