#!/usr/bin/env bash
# Nova: focused LALRPOP parser smoke tests without wiping target/ cache.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
if ! command -v cargo >/dev/null 2>&1; then
    echo 'Cargo não encontrado. Instale o toolchain Rust para executar o teste.' >&2
    exit 127
fi
# Limiting jobs can reduce memory pressure while rustc compiles grammar.rs.
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-2}"
if command -v timeout >/dev/null 2>&1; then
    timeout "${NOVA_GRAMMAR_TIMEOUT:-240}s" cargo test --bin nova grammar_build_regression_tests -- --nocapture
else
    cargo test --bin nova grammar_build_regression_tests -- --nocapture
fi
