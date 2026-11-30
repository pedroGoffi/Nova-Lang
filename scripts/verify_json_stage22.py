#!/usr/bin/env python3
"""Static integration audit only. Does not substitute for cargo test / nova run."""
from pathlib import Path
import re

root = Path(__file__).resolve().parents[1]
js = (root / 'std/src/json.nova').read_text()
meta = (root / 'std/src/meta.nova').read_text()
proc = (root / 'src/proc_macros.rs').read_text()
example = (root / 'examples/packages/nova_json_generic_046/src/main.nova').read_text()
negative = (root / 'examples/packages/nova_json_invalid_047/src/main.nova').read_text()

public = set(re.findall(r'\bpub fn (\w+)\s*(?:<[^\n]*>)?\s*\(', js))
for name in ('parse', 'stringify', 'validate', 'field', 'required', 'optional',
             'parse_array', 'parse_string', 'parse_i64', 'parse_i32', 'parse_f64',
             'parse_bool', 'array_items', 'begin_object', 'add_nested', 'end_object'):
    assert name in public, f'missing public JSON entrypoint {name}'
for derive in ('JsonDecode', 'JsonEncode'):
    assert f'#[proc_derive({derive})]' in meta
    assert f'#[derive(JsonDecode, JsonEncode)]' in example
for name in ('type_apply2','call0','call2','call3','generic_call2','borrow','try_expr',
             'str_expr','field_type_name','field_inner_type','field_family','field_inner_name'):
    assert f'#[meta_proc_intrinsic({name})]' in meta, f'Nova AST declaration missing: {name}'
    assert f'"{name}"=>' in proc, f'compile-time VM missing: {name}'

# The new methods are pure Nova/AST; no JSON C runtime dependency may be added.
assert not re.search(r'\bextern\s+fn\b', js)
assert not re.search(r'\bextern\s+fn\b', meta)
assert '__nova_json_builder' not in js
assert '__nova_json_parse' not in js
assert 'std::json::JsonText' not in example
assert 'parse::<User>' in example
assert 'stringify::<User>' in example
assert 'parse::<i64>' in example
for expected in ('9223372036854775809','2147483648','\\uD800','\\u0000'):
    assert expected in negative
assert not list((root/'runtime').glob('*.c')) if (root/'runtime').exists() else True
for f in (root / 'examples/packages/nova_json_generic_046/Nova.toml',
          root / 'examples/packages/nova_json_invalid_047/Nova.toml',
          root / 'src/json_stage22_tests.rs'):
    assert f.exists(), f
assert 'mod json_stage22_tests;' in (root/'src/main.rs').read_text()

# Newly generated field call names must exist in the public JSON module.
used = set(re.findall(r'"std::json::([a-zA-Z_][a-zA-Z0-9_]*)"', meta))
missing = used - public - {"JsonError"}
assert not missing, f'unresolved derived JSON helper(s): {sorted(missing)}'

print('STAGE22 SOURCE-LEVEL AUDIT: PASS')
print(f'  JSON functions: {len(re.findall("fn ",js))}; AST intrinsics verified')
print('  C JSON runtime references newly added: 0')
print('  NOTE: this does not compile, typecheck, or execute Nova programs.')
