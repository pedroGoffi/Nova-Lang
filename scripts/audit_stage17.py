#!/usr/bin/env python3
"""Stage 17 source audit; reports static evidence, not compilation results."""
from pathlib import Path
import re
root=Path(__file__).resolve().parents[1]
std=list((root/'std/src').rglob('*.nova'))
external={str(p.relative_to(root)):len(re.findall(r'\bextern\s+fn\b',p.read_text())) for p in std}
external={k:v for k,v in external.items() if v}
c_sources=[p for p in root.rglob('*.c') if 'target' not in p.parts]
assert not c_sources, f'Unexpected C source: {c_sources}'
assert 'pub concept Factory<T>' in (root/'std/src/concepts.nova').read_text()
assert '"static" <f:Function>' in (root/'src/grammar.lalrpop').read_text()
assert '"new" <name:Path> "("' in (root/'src/grammar.lalrpop').read_text()
assert 'concept_bounds: Vec<ConceptBound>' in (root/'src/ast.rs').read_text()
assert 'has_static_method' in (root/'src/concepts.rs').read_text()
assert 'generic_println_accepts_typed_expression_once' in (root/'src/format_macros.rs').read_text()
print('STATIC SOURCE AUDIT: PASSED')
print('Own C runtime files:',len(c_sources))
print('STD Nova sources:',len(std))
print('Extern declarations:',sum(external.values()))
for file,n in sorted(external.items(),key=lambda x:-x[1]):
    print(f'  {n:3d} {file}')
print('CARGO/RUSTC tests are NOT run by this source-only audit.')
