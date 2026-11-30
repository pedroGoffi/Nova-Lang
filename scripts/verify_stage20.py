#!/usr/bin/env python3
from pathlib import Path
import re
root = Path(__file__).resolve().parents[1]
def require(file, *parts):
    source = (root / file).read_text()
    for part in parts:
        assert part in source, f"{file}: missing {part!r}"
require('src/grammar.lalrpop', 'refutable_let_else(path, bindings, value, failure)')
require('src/ast.rs', 'fn branch_exits(', 'fn is_refutable_let_marker(', 'let-else', 'arms[0].body = rest;')
require('src/surface.rs', 'let-else requires its else branch to exit')
require('src/ergonomics_stage20_tests.rs', 'multiple_let_else_bindings_compose_in_same_scope', 'missing_early_exit_rejected_before_uninitialized_use')
require('selfhost/src/parser.nova', 'attach(p,id,pattern(p));', 'need(p,"else");')
assert not list(root.rglob('*.c'))
extern_count = sum(len(re.findall(r'\bextern\s+fn\b', file.read_text())) for file in (root / 'std/src').rglob('*.nova'))
assert extern_count == 170, f'unexpected ABI change: {extern_count}'
assert (root/'examples/packages/nova_let_else_045/src/main.nova').is_file()
print(f'STAGE20 SOURCE AUDIT PASSED: 0 owned C, {extern_count} existing extern declarations')
print('Rust grammar generation, type checking, and program execution: NOT VERIFIED (Cargo/Rustc unavailable)')
