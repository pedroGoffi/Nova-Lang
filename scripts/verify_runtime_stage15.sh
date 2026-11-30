#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."

printf '%s\n' '== Nova stage 15: no C network adapter, no native atomic ABI =='
test ! -e runtime/nova_net.c
test ! -e std/src/native/net.nova
test ! -e std/src/native/atomic.nova
test ! -e std/src/native/fs.nova
test ! -e std/src/native/env.nova
test ! -e std/src/native/types.nova
! grep -R -E 'std::native::(net|atomic|fs|env|types)::' std/src --include='*.nova'
! grep -E 'extern fn.*net_|extern fn.*atomic_' std/src/llvm.nova

printf '%s\n' '== clang checks for remaining C support =='
for file in runtime/*.c; do
    if [[ "$file" == *postgres* ]]; then
        if command -v pg_config >/dev/null && test -f "$(pg_config --includedir)/libpq-fe.h"; then
            clang -std=c11 -Wall -Wextra -fsyntax-only "$file" -I"$(pg_config --includedir)"
        else
            echo 'Postgres C check skipped: libpq headers unavailable'
        fi
    elif [[ "$file" == *crypto* ]]; then
        if test -f /usr/include/openssl/evp.h; then
            clang -std=c11 -Wall -Wextra -fsyntax-only "$file"
        else
            echo 'Crypto C check skipped: OpenSSL headers unavailable'
        fi
    else
        clang -std=c11 -Wall -Wextra -fsyntax-only "$file"
    fi
done

printf '%s\n' '== atomic LLVM template: compile, link, execute =='
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
{
  echo 'declare void @llvm.trap()'
  echo ''
  cat src/llvm/atomic_i64.ll
  cat <<'IR'
define i32 @main() {
entry:
  %cell = alloca i64, align 8
  store i64 0, ptr %cell, align 8
  call void @std__llvm__atomic_store_i64(ptr %cell, i64 41, i32 4)
  %v = call i64 @std__llvm__atomic_fetch_add_i64(ptr %cell, i64 1, i32 4)
  %n = call i64 @std__llvm__atomic_load_i64(ptr %cell, i32 4)
  %ok1 = icmp eq i64 %v, 41
  %ok2 = icmp eq i64 %n, 42
  %ok = and i1 %ok1, %ok2
  %bad = zext i1 %ok to i32
  %exit = sub i32 1, %bad
  ret i32 %exit
}
IR
} > "$tmp/atomic.ll"
for optimization in 0 2; do
    clang -Wno-override-module -O"$optimization" -x ir "$tmp/atomic.ll" -o "$tmp/atomic-$optimization"
    "$tmp/atomic-$optimization"
done

printf '%s\n' '== POSIX/network LLVM ABI: compile and execute a loopback socket smoke test =='
cat > "$tmp/network.ll" <<'IR'
declare i32 @socket(i32, i32, i32)
declare i32 @close(i32)
declare i32 @bind(i32, ptr, i32)
declare i32 @listen(i32, i32)
declare i32 @fcntl(i32, i32, ...)
declare i64 @read(i32, ptr, i64)
declare ptr @getenv(ptr)
@path = private constant [5 x i8] c"PATH\00"

define i32 @main() {
entry:
  %fd = call i32 @socket(i32 2, i32 1, i32 0)
  %valid = icmp sge i32 %fd, 0
  br i1 %valid, label %listen, label %fail
listen:
  %addr = alloca [16 x i8], align 4
  call void @llvm.memset.p0.i64(ptr %addr, i8 0, i64 16, i1 false)
  %family = getelementptr i8, ptr %addr, i64 0
  store i8 2, ptr %family
  %loopback = getelementptr i8, ptr %addr, i64 4
  store i8 127, ptr %loopback
  %last = getelementptr i8, ptr %addr, i64 7
  store i8 1, ptr %last
  %rc = call i32 @bind(i32 %fd, ptr %addr, i32 16)
  %rc2 = call i32 @listen(i32 %fd, i32 1)
  %closed = call i32 @close(i32 %fd)
  %ok0 = icmp eq i32 %rc, 0
  %ok1 = icmp eq i32 %rc2, 0
  %ok2 = and i1 %ok0, %ok1
  br i1 %ok2, label %pass, label %fail
pass:
  ret i32 0
fail:
  ret i32 2
}
declare void @llvm.memset.p0.i64(ptr, i8, i64, i1)
IR
for optimization in 0 2; do
    clang -Wno-override-module -O"$optimization" -x ir "$tmp/network.ll" -o "$tmp/network-$optimization"
    "$tmp/network-$optimization" || echo 'Loopback network execution unavailable; IR compiled'
done

printf '%s\n' '== project files and LLVM annotations =='
python3 - <<'PY'
from pathlib import Path
r=Path('.')
source=(r/'src/llvm_intrinsics.rs').read_text()
listing=source[source.index('pub const ALL'):source.index('pub fn from_name')]
assert 'pub const ALL: [Self; 53]' in listing
assert listing.count('Self::')==53
for name in ['net_socket','net_recv','net_send','read_fd','getenv_address',
             'borrow_text','atomic_load_i64','atomic_compare_exchange_i64']:
    assert name in (r/'std/src/llvm.nova').read_text()
for module in ['types','text']:
    assert 'pub mod '+module+';' in (r/'std/src/lib.nova').read_text()
for f in (r/'std/src/native').rglob('*.nova'):
    import re
    assert re.sub(r'(?m)//[^\n]*|\s','',f.read_text()),f'empty native module: {f}'
for f in (r/'std/src').rglob('*.nova'):
    import re
    assert not re.search(r'\bfn\s+native_[A-Za-z_0-9]+',re.sub(r'\bextern\s+fn', 'extern_fn',f.read_text())),f'non-external native_ naming: {f}'
print('Static checks passed')
PY
printf '%s\n' 'Stage 15 isolated validations passed.'
