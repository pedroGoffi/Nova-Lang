#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

printf '[1/5] Verify a direct, typed LLVM binding interface (no extern declarations)\n'
! grep -Eq '^.*extern fn ' std/src/llvm.nova
for name in copy_bytes move_bytes set_bytes popcount64 leading_zeros64 trailing_zeros64 byte_swap64 reverse_bits64 square_root_f64 absolute_f64 floor_f64 ceil_f64; do
    grep -q "fn $name(" std/src/llvm.nova
    grep -q "\"$name\"" src/llvm_intrinsics.rs
 done
printf '[2/5] Compile LLVM IR with Clang\n'
clang -x ir -O2 -Wno-override-module -c src/llvm/memory_bits_smoke.ll -o "$TMP/bindings.o"
for name in copy_bytes move_bytes set_bytes popcount64 leading_zeros64 trailing_zeros64 byte_swap64 reverse_bits64 square_root_f64 absolute_f64 floor_f64 ceil_f64; do
    nm --defined-only "$TMP/bindings.o" | grep -q "std__llvm__$name"
done
printf '[3/5] Runtime memory overlap and bit operation tests\n'
clang -std=c11 -O1 -g -Wall -Wextra -Werror -fsanitize=address,undefined -fno-omit-frame-pointer runtime/tests/llvm_binding_ir_test.c "$TMP/bindings.o" -o "$TMP/llvm_test"
"$TMP/llvm_test"
# -O0 may lower llvm.floor/ceil to system libm calls on some targets.
clang -x ir -O0 -Wno-override-module -c src/llvm/memory_bits_smoke.ll -o "$TMP/bindings_o0.o"
clang -std=c11 -O0 -Wall -Wextra -Werror runtime/tests/llvm_binding_ir_test.c "$TMP/bindings_o0.o" -lm -o "$TMP/llvm_test_o0"
"$TMP/llvm_test_o0"
printf '[4/5] Verify existing C runtime regression suite\n'
./scripts/verify_llvm_atomic_stage9.sh
printf '[5/5] Check full compiler and Nova end-to-end if Rust toolchain available\n'
if command -v cargo >/dev/null 2>&1; then
    cargo test --bin nova llvm_bindings_stage10 -- --nocapture
    cargo test --bin nova rejects_forged_compiler_intrinsics -- --nocapture
    cargo run -- check examples/packages/nova_llvm_bindings_035
    cargo run -- run examples/packages/nova_llvm_bindings_035
else
    echo 'SKIPPED: Rust/Cargo unavailable; LLVM IR and C runtime checked; Nova compiler integration remains UNVERIFIED.'
fi
