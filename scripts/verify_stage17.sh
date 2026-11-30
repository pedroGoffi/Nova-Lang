#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
python3 scripts/audit_stage17.py
bash scripts/verify_runtime_zero_stage16.sh
if command -v cargo >/dev/null 2>&1; then
    cargo test
    cargo run -- run examples/packages/nova_concepts_static_042 --runtime-zero
else
    echo 'PENDING: Rustc/Cargo missing; parser/typecheck/MIR/LLVM integration NOT verified.' >&2
fi
