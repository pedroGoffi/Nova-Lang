#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
ulimit -c 0
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

printf '%s\n' '[1/5] Verify C atomic module was deleted'
test ! -e runtime/nova_atomic.c
! grep -q 'nova_atomic\.c\|atomic_enabled\|needs_atomic_runtime' src/main.rs
! grep -q 'native_new_i64\|native_free_i64' std/src/atomic.nova
! grep -q 'native_new_i64\|native_free_i64' std/src/native/atomic.nova

printf '%s\n' '[2/5] LLVM IR syntax, machine code, and symbol definitions'
{
    printf 'source_filename = "nova-atomic-stage9"\n'
    printf 'declare ptr @malloc(i64)\ndeclare void @free(ptr)\ndeclare void @llvm.trap()\n\n'
    cat src/llvm/atomic_i64.ll
} > "$TMP/atomics.ll"
clang -x ir -Wno-override-module -O2 -c "$TMP/atomics.ll" -o "$TMP/atomics.o"
for symbol in new_i64 free_i64 load_i64 store_i64 swap_i64 fetch_add_i64 fetch_sub_i64 fetch_and_i64 fetch_or_i64 fetch_xor_i64 compare_exchange_i64; do
    nm --defined-only "$TMP/atomics.o" | grep -q "__nova_std__atomic____$symbol"
done

printf '%s\n' '[3/5] Verify runtime semantics, orders, and four concurrent threads'
clang -std=c11 -O2 -Wall -Wextra -Werror -pthread runtime/tests/llvm_atomic_ir_test.c "$TMP/atomics.o" -o "$TMP/atomic_test"
"$TMP/atomic_test"

printf '%s\n' '[4/5] Verify native C modules with strict warnings'
for source in runtime/*.c; do
    if [[ "$source" == 'runtime/nova_postgres.c' ]]; then
        if pkg-config --exists libpq 2>/dev/null; then
            clang -std=c11 -Wall -Wextra -Werror $(pkg-config --cflags libpq) -fsyntax-only "$source"
        fi
    else
        clang -std=c11 -Wall -Wextra -Werror -fsyntax-only "$source"
    fi
done

printf '%s\n' '[5/5] Full compiler and Nova integration tests'
if command -v cargo >/dev/null 2>&1; then
    cargo test --bin nova atomic_llvm -- --nocapture
    cargo test --bin nova embedded_standard_library_compiles -- --nocapture
    cargo run -- check examples/packages/nova_llvm_atomic_034
    cargo run -- run examples/packages/nova_llvm_atomic_034
else
    echo 'SKIPPED: Cargo/rustc unavailable; LLVM/native verification passed, full Nova compiler integration NOT certified.'
fi
