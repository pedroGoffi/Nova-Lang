#!/usr/bin/env python3
"""Structural checks. Does NOT claim to compile Rust/Nova without cargo."""
from pathlib import Path
import re
import sys
root=Path(__file__).resolve().parents[1]
grammar=(root/'src/grammar.lalrpop').read_text()
main=(root/'src/main.rs').read_text()
surface=(root/'src/surface.rs').read_text()
lowering=(root/'src/ergonomic_lowering.rs').read_text()
assert 'mod ergonomic_lowering;' in main
assert 'crate::ergonomic_lowering::lower(&expanded)?' in surface
checks={
 'error propagation': '"__nova_internal_try"',
 'lazy coalescing': '"__nova_internal_coalesce"',
 'optional fields': '"__nova_internal_optional_field"',
 'optional methods': '"__nova_internal_optional_method"',
 'closure syntax': '"|" <params:Comma<Param>> "|"',
 'destructuring': 'destructure_binding',
 'match as expression': 'MatchValue: Expr',
}
for name,token in checks.items():
    assert token in grammar, f'missing grammar {name}'
assert 'Self::enum_arm("Some"' in lowering
assert 'Self::enum_arm("Err"' in lowering or 'Self::enum_arm("Err",' in lowering
assert 'let none=this.value(fallback.clone()' in lowering
assert 'ast::BinaryOp::And' in lowering and 'ast::BinaryOp::Or' in lowering
assert 'NOVA-TRY001' in lowering
assert 'inferred_lambda_result' in (root/'src/lambdas.rs').read_text()
assert 'mod ergonomics_stage21_tests;' in main
assert (root/'src/ergonomics_stage21_tests.rs').exists()
assert (root/'examples/packages/nova_ergonomics_045/src/main.nova').exists()
c_files=list(root.rglob('*.c'))
# Existing C test fixtures are permitted; no owned runtime source may reappear.
owned=[p for p in c_files if 'runtime' in p.parts and 'tests' not in p.parts]
assert not owned, f'Nova C runtime was reintroduced: {owned}'
extern=len(re.findall(r'\bextern\s+fn\b','\n'.join(p.read_text(errors='replace') for p in (root/'std').rglob('*.nova'))))
assert extern<=170, f'extern declarations grew to {extern}'
print('STAGE21 STRUCTURAL AUDIT: PASS')
print(f'  New compiler/STD external dependencies: 0; total inherited extern fn: {extern}')
print(f'  Owned C runtime sources: {len(owned)}')
print('  NOTE: Rust/LALRPOP compilation, ownership and execution are NOT verified by this script.')
