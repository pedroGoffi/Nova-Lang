#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."

printf '%s\n' '[1/4] Stage 7 C ABI and ASan/UBSan regression suite'
./scripts/verify_runtime_stage7.sh

printf '%s\n' '[2/4] Compiler intrinsic and no C pointer-offset helper'
TEMP="$(mktemp -d)"
trap 'rm -rf "$TEMP"' EXIT
clang -std=c11 -Wall -Wextra -Werror -c runtime/nova_rt.c -o "$TEMP/nova_rt.o"
if nm -g --defined-only "$TEMP/nova_rt.o" | grep -q '__nova_std__raw____byte_offset'; then
    echo 'ERROR: obsolete byte_offset C symbol is still linked' >&2
    exit 1
fi
grep -Fq 'getelementptr i8, ptr {address}, i64 {distance}' src/codegen.rs
grep -Fq 'std::raw::take_from::<T>' std/src/vec.nova
grep -Fq 'std::raw::drop_in_place::<T>' std/src/vec.nova
grep -Fq 'pub concept MapValue<T> = std::concepts::Storable<T>;' std/src/map.nova

# Check the LLVM GEP/trap syntax with the system LLVM parser (independent of Nova).
cat > "$TEMP/intrinsic.ll" <<'IR'
source_filename = "nova-raw-offset-syntax"
declare void @llvm.trap()
define ptr @byte_offset(ptr %addr, i64 %delta) {
entry:
  %missing = icmp eq ptr %addr, null
  %too_far = icmp ugt i64 %delta, 9223372036854775807
  %invalid = or i1 %missing, %too_far
  br i1 %invalid, label %reject, label %valid
reject:
  call void @llvm.trap()
  unreachable
valid:
  %result = getelementptr i8, ptr %addr, i64 %delta
  ret ptr %result
}
IR
clang -x ir -c "$TEMP/intrinsic.ll" -o "$TEMP/intrinsic.o"

printf '%s\n' '[3/4] Nova example syntax: owning Vec/Map and generic structs'
if [[ -x selfhost/target/nova-selfhost ]]; then
    selfhost/target/nova-selfhost --check examples/packages/nova_plain_generic_032/src/main.nova
    selfhost/target/nova-selfhost --check examples/packages/nova_owned_vec_033/src/main.nova
else
    echo 'SKIPPED syntax check: selfhost binary not bundled.'
fi

printf '%s\n' '[4/4] Compiler concept/ownership checks and full Nova integration'
if command -v cargo >/dev/null 2>&1; then
    cargo test --bin nova recursive_storage_concepts_respect_typedef_and_drop -- --nocapture
    cargo test --test nova_runtime_stage8 -- --nocapture
    cargo test --bin nova embedded_standard_library_compiles -- --nocapture
else
    echo 'SKIPPED complete compiler typecheck, Drop/ownership and Nova execution: Cargo/rustc unavailable.'
fi
printf '%s\n' 'Stage 8 available checks finished'
