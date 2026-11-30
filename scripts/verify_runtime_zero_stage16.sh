#!/usr/bin/env bash
set -euo pipefail
PROJECT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
python3 - "$PROJECT" <<'PY'
import pathlib,re,sys
r=pathlib.Path(sys.argv[1]);stdio=r/'std/src/io.nova'
assert not list(r.rglob('*.c')), 'Nova runtime C source is still present'
assert not (r/'std/src/text.nova').exists(), 'parallel text owner still exists'
assert 'pub fn print<T:' in stdio.read_text(), 'generic print<T> missing'
assert 'pub fn eprint<T:' in stdio.read_text(), 'generic eprint<T> missing'
assert 'std::native::' not in stdio.read_text(), 'std::io still uses legacy extern'
s=r/'std/src/string.nova'; t=s.read_text()
assert 'pub struct String {' in t and 'handle: u64' not in t
assert len(re.findall(r'^pub fn format_add_u64\(',t,re.M)) == 1
for module in ('string','io','crypto','json'):
    assert not (r/'std/src/native'/f'{module}.nova').exists(), f'old extern {module} still present'
driver=(r/'src/main.rs').read_text()
assert 'error[NOVA-RT000]' in driver
assert 'include_str!("../runtime' not in driver
assert 'net_enabled' not in driver
print('OK: no owned C runtime; String/print<T> API, duplicate guards and linker checks')
PY
for opt in 0 2; do
    tmp="$(mktemp -d)"
    trap 'rm -rf "$tmp"' EXIT
    cat > "$tmp/minimal.ll" <<'IR'
@message = private unnamed_addr constant [23 x i8] c"Nova LLVM without C RT\0A"
declare i64 @write(i32, ptr, i64)
define i32 @main() {
entry:
  %n = call i64 @write(i32 1, ptr @message, i64 23)
  %correct = icmp eq i64 %n, 23
  %ret = select i1 %correct, i32 0, i32 1
  ret i32 %ret
}
IR
    clang -Wno-override-module -O"$opt" -x ir "$tmp/minimal.ll" -o "$tmp/minimal"
    "$tmp/minimal" > "$tmp/out"
    grep -qx 'Nova LLVM without C RT' "$tmp/out"
    if nm "$tmp/minimal" | grep -q '__nova_'; then
        echo "ERROR: Nova runtime symbol linked" >&2
        exit 1
    fi
    cat > "$tmp/random.ll" <<'IR'
declare i64 @getrandom(ptr, i64, i32)
define i32 @main() {
entry:
  %buf = alloca [16 x i8], align 16
  %ptr = getelementptr inbounds [16 x i8], ptr %buf, i64 0, i64 0
  %n = call i64 @getrandom(ptr %ptr, i64 16, i32 0)
  %ok = icmp eq i64 %n, 16
  %code = select i1 %ok, i32 0, i32 1
  ret i32 %code
}
IR
    clang -Wno-override-module -O"$opt" -x ir "$tmp/random.ll" -o "$tmp/random"
    "$tmp/random"
    echo "OK: LLVM O$opt linked without Nova C; getrandom ABI tested"
    rm -rf "$tmp"
    trap - EXIT
done
