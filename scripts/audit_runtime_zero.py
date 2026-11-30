#!/usr/bin/env python3
from collections import Counter
from pathlib import Path
import re

root = Path(__file__).resolve().parent.parent
runtime = sorted((root / 'runtime').glob('*.c'))
print('Runtime C proprietário')
for path in runtime:
    print(f'  {path.relative_to(root)}: {len(path.read_text().splitlines())} linhas')
print('  TOTAL:', sum(len(path.read_text().splitlines()) for path in runtime))

print('\nDeclarações externas da STD')
counts = Counter()
for path in (root / 'std/src').rglob('*.nova'):
    n = len(re.findall(r'\bextern\s+fn\b', path.read_text()))
    if n:
        counts[str(path.relative_to(root))] = n
for name, count in counts.most_common():
    print(f'  {name}: {count}')
print('  TOTAL:', sum(counts.values()))

print('\nVerificação estrutural')
empty = []
misnamed = []
for path in (root / 'std/src').rglob('*.nova'):
    source = path.read_text()
    if not re.sub(r'(?m)//[^\n]*|/\*[\s\S]*?\*/|\s+', '', source):
        empty.append(path.relative_to(root))
    source_no_extern = re.sub(r'\bextern\s+fn', 'extern_fn', source)
    if re.search(r'\bfn\s+native_[A-Za-z_0-9]+', source_no_extern):
        misnamed.append(path.relative_to(root))
print('  .nova vazios:', empty)
print('  funções não externas com prefixo native_:', misnamed)
if empty or misnamed:
    raise SystemExit(1)
