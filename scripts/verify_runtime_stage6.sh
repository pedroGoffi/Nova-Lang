#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
TEMP="$(mktemp -d)"
trap 'rm -rf "$TEMP"' EXIT

printf '%s\n' '[1/4] Native source syntax'
for module in runtime/nova_rt.c runtime/nova_coroutines.c runtime/nova_net.c; do
    clang -std=c11 -Wall -Wextra -Werror -fsyntax-only "$module"
done

printf '%s\n' '[2/4] JSON C ABI against unified String handles (ASan/UBSan)'
for name in json_release_test json_parse_test json_builder_shared_string; do
    clang -std=c11 -Wall -Wextra -Werror -O1 -g -fsanitize=address,undefined \
        runtime/nova_rt.c "runtime/tests/$name.c" -o "$TEMP/$name"
    ASAN_OPTIONS=detect_leaks=1 "$TEMP/$name"
done
for failure in overflow missing duplicate trailing bool_type wrong_root high_surrogate; do
    if ASAN_OPTIONS=detect_leaks=0 "$TEMP/json_parse_test" "$failure" >/dev/null 2>&1; then
        echo "Expected JSON rejection for $failure" >&2
        exit 1
    fi
done
if nm -g "$TEMP/json_builder_shared_string" | grep -q '__nova_std__builder____'; then
    echo 'Old native Builder ABI must no longer exist in C' >&2
    exit 1
fi

printf '%s\n' '[3/4] Selfhost syntax check (not the full compiler)'
if [[ -f selfhost/target/nova-selfhost ]]; then
    chmod +x selfhost/target/nova-selfhost
    ./selfhost/target/nova-selfhost --check std/src/native/builder.nova
    ./selfhost/target/nova-selfhost --check std/src/native/math.nova
    ./selfhost/target/nova-selfhost --check std/src/native/convert.nova
    ./selfhost/target/nova-selfhost --check examples/packages/nova_native_min_030/src/main.nova
fi

printf '%s\n' '[4/4] Nova compiler integration'
if command -v cargo >/dev/null 2>&1; then
    cargo test --test nova_runtime_stage6 -- --nocapture
    cargo test --bin nova embedded_standard_library_compiles -- --nocapture
    cargo test --bin nova optional_native_modules_activate_only_when_referenced -- --nocapture
else
    printf '%s\n' 'SKIPPED Rust integration tests: install Cargo/Rustc on this host.'
fi
