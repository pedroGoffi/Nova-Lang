#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
./scripts/verify_llvm_concurrency_stage12.sh
for source in runtime/*.c; do
  if [[ "$source" == "runtime/nova_postgres.c" ]]; then
    if pkg-config --exists libpq; then
      clang -std=c11 -Wall -Wextra -Werror -fsyntax-only $(pkg-config --cflags libpq) "$source"
    else
      echo 'SKIP postgres: libpq development headers not installed'
    fi
  else
    clang -std=c11 -Wall -Wextra -Werror -fsyntax-only "$source"
  fi
done
if command -v cargo >/dev/null 2>&1; then
  cargo test
  cargo run -- check examples/packages/nova_nort_concurrency_037
  cargo run -- build examples/packages/nova_nort_concurrency_037 --runtime-zero -o /tmp/nova-stage12
  /tmp/nova-stage12
  rm -f /tmp/nova-stage12 /tmp/nova-stage12.ll
else
  echo 'PENDING: Cargo/Rustc unavailable. Full Nova type checking, ownership and runtime-zero build NOT validated.'
fi
