#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
python3 - <<'PY'
from pathlib import Path
ast=Path('src/ast.rs').read_text(); grammar=Path('src/grammar.lalrpop').read_text()
ctfe=Path('src/consteval.rs').read_text(); modules=Path('src/modules.rs').read_text()
assert 'CompileTimeConst(CompileTimeConst)' in ast
assert '"comptime" "const"' in grammar
assert 'NOVA-CTFE020' in ctfe and 'NOVA-CTFE021' in ctfe and 'NOVA-CTFE022' in ctfe
assert 'Item::CompileTimeConst' in modules
assert '--helpers <macro|function>' in Path('src/main.rs').read_text()
assert 'pub macro spawn' in Path('std/src/helpers.nova').read_text()
assert 'pub comptime const AT_FDCWD' in Path('std/src/platform.nova').read_text()
assert Path('examples/packages/nova_comptime_helpers_038/Nova.toml').is_file()
print('OK: stage13 source integration checks (NOT compiler/ABI tests)')
PY
