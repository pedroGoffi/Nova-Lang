#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
python3 scripts/verify_runtime_stage11.py
bash scripts/verify_llvm_bindings_stage10.sh
bash scripts/verify_runtime_free_stage10.sh
if command -v cargo >/dev/null 2>&1; then
  cargo test
  cargo run -- check examples/packages/nova_runtime_zero_036
  exe="$(mktemp -u /tmp/nova-zero-stage11.XXXXXX)"
  trap 'rm -f "$exe" "$exe.ll"' EXIT
  cargo run -- build examples/packages/nova_runtime_zero_036 --runtime-zero -o "$exe"
  "$exe"
  echo 'PASS: Nova compiler emitted runtime-zero example without any custom C adapter'
else
  echo 'SKIPPED: Cargo/rustc unavailable, full Nova compiler integration NOT validated'
fi
