#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
if ! command -v clang >/dev/null; then echo 'SKIP: clang unavailable'; exit 0; fi
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT
cat > "$tmp/windows.ll" <<'LL'
target triple = "x86_64-pc-windows-msvc"
declare ptr @GetStdHandle(i32)
declare i32 @WriteFile(ptr,ptr,i32,ptr,ptr)
declare void @ExitProcess(i32)
define i64 @std__llvm__win_std_handle(i32 %arg0) {
entry:
  %handle = call ptr @GetStdHandle(i32 %arg0)
  %address = ptrtoint ptr %handle to i64
  ret i64 %address
}
define i32 @std__llvm__win_write_file(i64 %arg0, i64 %arg1, i32 %arg2, ptr %arg3) {
entry:
  %handle = inttoptr i64 %arg0 to ptr
  %data = inttoptr i64 %arg1 to ptr
  %result = call i32 @WriteFile(ptr %handle, ptr %data, i32 %arg2, ptr %arg3, ptr null)
  ret i32 %result
}
define void @std__llvm__win_exit_process(i32 %arg0) noreturn {
entry:
  call void @ExitProcess(i32 %arg0)
  unreachable
}
LL
for level in 0 2; do
 clang --target=x86_64-pc-windows-msvc -O"$level" -c -x ir "$tmp/windows.ll" -o "$tmp/windows$level.obj"
 test -s "$tmp/windows$level.obj"
done
python3 - <<'PY'
from pathlib import Path
r=Path('std/src'); manifest=(r/'native/mod.nova').read_text()
for m in ('raw','math','builder','panic','time'):
 assert f'pub mod {m};' not in manifest, m
for p in (r/'native').rglob('*.nova'):
 import re
 src=p.read_text()
 for match in re.finditer(r'(?m)^\s*(?:\[\[unsafe\]\]\s*)?(?:pub\s+)?fn\s+(\w+)\s*\(',src):
  raise AssertionError(f'non-extern implementation still in {p}: {match.group(1)}')
assert 'pub macro_rules! spawn' in (r/'helpers.nova').read_text()
assert 'where std::concepts::ThreadCallback' in (r/'helpers.nova').read_text()
assert 'GetStdHandle' in (r/'llvm.nova').read_text()
print('PASS: STD algorithms outside native/, typed macro_rules, Windows LLVM ABI object')
PY
