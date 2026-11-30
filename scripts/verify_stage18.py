#!/usr/bin/env python3
"""Source-level checks only. Does NOT substitute Rust tests or a Nova compilation."""
from pathlib import Path
import re, subprocess, sys
root=Path(__file__).resolve().parents[1]
def require(path,strings):
    text=(root/path).read_text()
    for fragment in strings:
        if fragment not in text: raise SystemExit(f'Missing {fragment!r} from {path}')
require('src/grammar.lalrpop',['<parameters:FunctionGenerics> <target:Type> <where_bounds:WhereConcepts>', 'Requirement::AssociatedType {owner,item}'])
require('src/concepts.rs',['"default_constructible"','"has_associated_type"','"associated_type_is"','fn expand_alias','fn validate_associated_bindings'])
require('src/proc_macros.rs',['"struct_init"=>','"init_field"=>','"static_method"=>'])
require('std/src/meta.nova',['#[proc_derive(Constructor)]','#[proc_derive(Getters)]','#[proc_derive(Setters)]','#[proc_derive(FieldCount)]'])
require('std/src/algorithm.nova',['pub fn all<','pub fn any<','pub fn find<','pub fn transform<','pub fn count_if<'])
require('std/src/concepts.nova',['DefaultConstructible','HasAssociatedItem'])
require('src/ergonomics_stage18_tests.rs',['fn associated_types_are_usable_as_concepts','fn typedefs_are_transparent_to_compile_time_constraints','fn derived_constructor_is_ordinary_static_method'])
count=len(list((root/'std/src').rglob('*.nova')))
externs=sum(len(re.findall(r'\bextern\s+fn\b',p.read_text())) for p in (root/'std/src').rglob('*.nova'))
c_files=[str(p.relative_to(root)) for p in root.rglob('*.c')]
assert not c_files, c_files
assert externs==170, f'Unexpected external ABI count: {externs}'
print(f'STAGE18 SOURCE AUDIT PASSED: {count} STD Nova files, {externs} existing extern declarations, 0 owned .c')
print('Rust/Nova integration: NOT verified here (Cargo/rustc unavailable)')
