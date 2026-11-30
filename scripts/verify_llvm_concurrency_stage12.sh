#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
source_file=runtime/tests/llvm_threads_sync_smoke.ll
for optimization in 0 2; do
  binary="$(mktemp /tmp/nova-llvm-thread-${optimization}-XXXXXX)"
  trap 'rm -f "$binary"' EXIT
  clang -x ir "$source_file" -pthread -O"$optimization" -o "$binary"
  "$binary"
  rm -f "$binary"
done
# Source contract checks: no native C sync source, no extern ABI in Nova.
test ! -f runtime/nova_sync.c
! grep -q 'extern fn' std/src/thread.nova
! grep -q 'extern fn' std/src/sync.nova
! grep -q 'extern fn' std/src/cooperative.nova
printf 'stage12: LLVM pthread and atomic smoke passed at -O0/-O2; no sync C adapter\n'
