#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

echo '[1/5] Native syntax with warnings as errors'
for source in runtime/nova_rt.c runtime/nova_coroutines.c runtime/nova_crypto.c runtime/nova_net.c; do
    clang -std=c11 -Wall -Wextra -Werror -fsyntax-only "$source"
done
# libpq headers are optional and usually installed only in PostgreSQL builds.
if pkg-config --exists libpq 2>/dev/null; then
    clang -std=c11 -Wall -Wextra -Werror -fsyntax-only $(pkg-config --cflags libpq) runtime/nova_postgres.c
else
    echo 'SKIPPED libpq source: libpq development headers unavailable.'
fi

echo '[2/5] Low-level runtime sanitizers: UTF-8 and JSON'
for name in test_nova_form_smoke json_release_test json_parse_test json_builder_shared_string raw_pointer_smoke; do
    clang -std=c11 -Wall -Wextra -Werror -O1 -g -fsanitize=address,undefined \
        runtime/nova_rt.c "runtime/tests/$name.c" -o "$TMP/$name"
    ASAN_OPTIONS=detect_leaks=1 "$TMP/$name"
done
for failure in overflow missing duplicate trailing bool_type wrong_root high_surrogate; do
    if ASAN_OPTIONS=detect_leaks=0 "$TMP/json_parse_test" "$failure" > /dev/null 2>&1; then
        echo "Missing invalid-JSON rejection: $failure" >&2
        exit 1
    fi
done

echo '[3/5] No vector, map, buffer, arena or builder C handlers'
clang -std=c11 -O1 -c runtime/nova_rt.c -o "$TMP/nova_rt.o"
if nm -g --defined-only "$TMP/nova_rt.o" | grep -E '__nova_std__(vec|map|arena|memory____buffer|builder)' ; then
    echo 'Unexpected collection/arena/byte buffer C handler' >&2
    exit 1
fi
for source in std/src/native/vec.nova std/src/native/map.nova std/src/native/arena.nova; do
    if grep -q 'extern fn' "$source"; then
        echo "Obsolete native interface: $source" >&2
        exit 1
    fi
done

echo '[4/5] Nova source ownership checks'
for source in std/src/vec.nova std/src/map.nova std/src/set.nova std/src/memory.nova std/src/arena.nova; do
    if grep -q 'extern fn' "$source"; then
        echo "Native handler leaked into $source" >&2
        exit 1
    fi
done

echo '[5/5] Compiler and Nova integration'
if command -v cargo >/dev/null 2>&1; then
    cargo test --bin nova embedded_standard_library_compiles -- --nocapture
    cargo test --bin nova std_021 -- --nocapture
    cargo run -- check examples/packages/nova_handle_free_collections_031
    cargo run -- run examples/packages/nova_handle_free_collections_031
else
    echo 'SKIPPED: Cargo/rustc unavailable; full Nova typecheck and execution not certified.'
fi
echo 'Stage 7 structural/native checks OK'
