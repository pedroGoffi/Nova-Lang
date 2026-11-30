#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
cat > "$TMP/pure.ll" <<'IR'
source_filename = "nova-standalone-pure"
define i32 @main() {
entry:
  ret i32 42
}
IR
clang -x ir -Wno-override-module -O2 "$TMP/pure.ll" -o "$TMP/pure"
set +e
"$TMP/pure"
code=$?
set -e
[[ "$code" == 42 ]]
! nm -u "$TMP/pure" | grep -q '__nova_std__'
! grep -E 'native_(allocate|memcpy)' std/src/llvm.nova
printf '%s\n' 'PASS: LLVM-only Nova program linked without custom C runtime and returned 42.'
