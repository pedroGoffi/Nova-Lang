#!/usr/bin/env python3
"""Source-level checks only. Never advertises compilation success."""
from pathlib import Path
import re
import subprocess
root=Path(__file__).resolve().parents[1]
def has(path,*pieces):
    source=(root/path).read_text()
    for piece in pieces:
        assert piece in source, f'Missing {piece} in {path}'
has('src/grammar.lalrpop',
    '"if" "let" <pattern:Pattern>',
    '"while" "let" <pattern:Pattern>',
    '"|>" <stage:Atom>',
    '<name:MemberIdent> => (name.clone(), Expr::Var(name))',
    '"property" <name:MemberIdent>',
    'Field { name, ty, default:Some(default) }',
    'Requirement::StaticMethod {owner,method,arguments,result}')
has('src/ast.rs', 'pub fn pipeline_call(', 'pub default: Option<Expr>')
has('src/surface.rs', 'fn struct_init(', 'cannot infer field',
    'duplicate field', 'missing field', 'property_{field}', 'set_{field}')
has('src/concepts.rs', 'fn find_static_signature(',
    'Requirement::StaticMethod {owner,method,arguments,result}')
has('src/format_macros.rs', 'fn capture_path(',
    'nested_named_capture_uses_typed_field_ast')
has('src/consteval.rs','if let Some(default)=&mut field.default')
has('src/macros.rs','field.default=Some(self.expression(')
has('std/src/algorithm.nova','pub fn fold<','pub fn sort_by<','pub fn partition<')
has('std/src/option.nova','fn map<U>','fn and_then<U>','fn unwrap_or_else(')
has('std/src/result.nova','fn map<U>','fn map_err<F>','fn and_then<U>')
has('src/ergonomics_stage19_tests.rs','fn if_let_and_while_let_use_existing_match_lowering',
    'fn computed_properties_are_ordinary_static_typed_methods',
    'fn requires_static_signature_rejects_wrong_parameter_type')
has('src/main.rs','mod ergonomics_stage19_tests;')
assert not list(root.rglob('*.c')), 'The Nova-owned runtime C reappeared'
count=sum(len(re.findall(r'\bextern\s+fn\b',p.read_text()))
          for p in (root/'std/src').rglob('*.nova'))
assert count==170, f'Foreign ABI declaration count changed: {count}'
assert (root/'examples/packages/nova_ergonomics_044/src/main.nova').is_file()
print(f'STAGE19 SOURCE CHECK PASSED: 0 owned C files, {count} existing extern declarations')
print('COMPILER INTEGRATION: NOT VALIDATED without Rustc/Cargo.')
