#!/usr/bin/env python3
"""Check the *actual Rust LLVM IR templates* with Clang without Cargo.

This does not replace compiling the Rust compiler and loading std in Nova.
"""
from __future__ import annotations
import codecs
from pathlib import Path
import re
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
RUST = (ROOT / 'src/llvm_intrinsics.rs').read_text()
CASES = {
    'HeapAllocate': ('test_allocate', 'i64 %arg0, i64 %arg1'),
    'HeapFree': ('test_deallocate', 'i64 %arg0'),
    'PointerOffset': ('test_pointer_offset', 'i64 %arg0, i64 %arg1'),
    'TextLength': ('test_text_length', 'ptr %arg0'),
    'TextAddress': ('test_text_address', 'ptr %arg0'),
    'WriteBytes': ('test_write_bytes', 'i32 %arg0, i64 %arg1, i64 %arg2'),
    'ProcessExit': ('test_process_exit', 'i32 %arg0'),
    'Errno': ('test_last_errno', ''),
    'ClockGetTime': ('test_clock', 'i32 %arg0, ptr %arg1'),
    'OpenAt': ('test_openat', 'i32 %arg0, ptr %arg1, i32 %arg2, i32 %arg3'),
    'CloseFd': ('test_close_fd', 'i32 %arg0'),
    'LoadByte': ('test_load_byte', 'i64 %arg0'),
}


def snippet(kind: str, symbol: str, params: str) -> str:
    regexp = rf'Self::{kind} => \{{.*?return format!\("((?:\\.|[^"\\])*)"\);'
    if kind == 'HeapAllocate':
        regexp = r'if self == Self::HeapAllocate \{\s*return format!\("((?:\\.|[^"\\])*)"\);'
    found = re.search(regexp, RUST, re.S)
    assert found, f'missing LLVM implementation template {kind}'
    template = codecs.decode(found.group(1), 'unicode_escape')
    template = template.replace('{symbol}', symbol).replace('{parameters}', params)
    # Rust's format! uses doubled braces for literal LLVM IR braces.
    template = template.replace('{{', '{').replace('}}', '}')
    if kind == 'HeapAllocate':
        template = template.replace('{call}', 'call ptr @aligned_alloc(i64 %arg0, i64 %arg1)')
    return template


HEADER = '''; source produced directly from Nova's Rust intrinsic templates
source_filename = "nova-stage11-llvm"
declare ptr @aligned_alloc(i64, i64)
declare void @free(ptr)
declare i64 @write(i32, ptr, i64)
declare void @_Exit(i32)
declare ptr @__errno_location()
declare i32 @clock_gettime(i32, ptr)
declare i32 @openat(i32, ptr, i32, i32)
declare i32 @close(i32)
'''

TEST_C = r'''
#define _GNU_SOURCE
#include <stdlib.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <sys/types.h>
#include <sys/wait.h>
#include <unistd.h>
extern uint64_t test_allocate(uint64_t,uint64_t);
extern void test_deallocate(uint64_t);
extern uint64_t test_pointer_offset(uint64_t,uint64_t);
extern uint64_t test_text_length(const char*);
extern uint64_t test_text_address(const char*);
extern int64_t test_write_bytes(int32_t,uint64_t,uint64_t);
extern void test_process_exit(int32_t);
extern int32_t test_last_errno(void);
extern int32_t test_clock(int32_t,void*);
extern int32_t test_openat(int32_t,const char*,int32_t,int32_t);
extern int32_t test_close_fd(int32_t);
extern unsigned char test_load_byte(uint64_t);
static int fail(int n) {fprintf(stderr,"FAIL stage11 test %d\n",n);return n;}
int main(void) {
  uint64_t ptr = test_allocate(64, 128);
  if (!ptr || (ptr % 64)) return fail(1);
  memset((void*)(uintptr_t)ptr,0xA5,128);
  if (test_pointer_offset(ptr, 13) != ptr + 13) return fail(2);
  if (((unsigned char*)(uintptr_t)ptr)[13] != 0xA5) return fail(3);
  test_deallocate(ptr);
  if (test_text_length("") != 0) return fail(4);
  if (test_text_length("abc") != 3) return fail(5);
  if (test_text_length("café") != 5) return fail(6);
  if (test_load_byte(test_text_address("ABC")+1) != 66) return fail(20);
  const char *message = "NOVA_LLVM_PLATFORM_OK\n";
  if (test_text_address(message) != (uint64_t)(uintptr_t)message) return fail(7);
  if (test_write_bytes(1, test_text_address(message), test_text_length(message))
      != (int64_t)strlen(message)) return fail(8);
  if (test_write_bytes(-1, test_text_address(message), 1) != -1) return fail(9);
  if (test_last_errno() != 9) return fail(10); // EBADF
  struct {int64_t seconds; int64_t nanos;} stamp={0,0};
  if (test_clock(1,&stamp) != 0 || stamp.seconds < 0 ||
      stamp.nanos < 0 || stamp.nanos >= 1000000000) return fail(13);
  char path[] = "/tmp/nova-stage11-XXXXXX";
  int initial = mkstemp(path);
  if(initial<0) return fail(14);
  close(initial);
  int opened = test_openat(-100,path,577,0600);
  if(opened<0) return fail(15);
  const char *payload="source-in-Nova";
  if(test_write_bytes(opened,test_text_address(payload),strlen(payload)) != (int64_t)strlen(payload))
    return fail(16);
  if(test_close_fd(opened)!=0) return fail(17);
  FILE *file=fopen(path,"rb");
  if(!file) return fail(18);
  char actual[32]={0};
  size_t read_count=fread(actual,1,sizeof(actual),file);
  fclose(file);
  unlink(path);
  if(read_count!=strlen(payload) || strcmp(actual,payload)!=0) return fail(19);
  pid_t child=fork();
  if(child < 0) return fail(11);
  if(child == 0) {test_process_exit(37);return 1;}
  int status=0;
  if(waitpid(child,&status,0)!=child || !WIFEXITED(status) || WEXITSTATUS(status)!=37)
    return fail(12);
  return 0;
}
'''


def run(*args: str) -> None:
    subprocess.run(args, cwd=ROOT, check=True)


def main() -> None:
    with tempfile.TemporaryDirectory(prefix='nova_stage11_') as temp:
        work = Path(temp)
        ir = work / 'platform.ll'
        ir.write_text(HEADER + '\n' + '\n'.join(snippet(k, *v) for k,v in CASES.items()))
        fixture = work / 'platform_test.c'
        fixture.write_text(TEST_C)
        for level in ('0', '2'):
            exe = work / f'platform_O{level}'
            run('clang', '-x', 'ir', str(ir), '-x', 'c', str(fixture), '-std=c11',
                '-Wall', '-Wextra', '-Werror', '-Wno-override-module', f'-O{level}', '-o', str(exe))
            run(str(exe))
        # Standalone executable whose only object is LLVM IR (plus host CRT).
        # The Rust compiler emits these wrappers; no custom Nova C is linked.
        message = b'Nova .nova + LLVM, no custom C\n'
        escaped = ''.join(f'\\{byte:02X}' if byte < 32 or byte >= 127
                          else chr(byte) for byte in message) + r'\00'
        size = len(message) + 1
        pure_ir = work / 'runtime_zero.ll'
        pure_ir.write_text(ir.read_text() + f'''\n@message = private constant [{size} x i8] c"{escaped}"
define i32 @main() {{
entry:
  %p = getelementptr [{size} x i8], ptr @message, i64 0, i64 0
  %count = call i64 @test_text_length(ptr %p)
  %addr = call i64 @test_text_address(ptr %p)
  %n = call i64 @test_write_bytes(i32 1, i64 %addr, i64 %count)
  %heap = call i64 @test_allocate(i64 16, i64 64)
  call void @test_deallocate(i64 %heap)
  %ok = icmp eq i64 %n, %count
  %status = select i1 %ok, i32 0, i32 1
  ret i32 %status
}}
''')
        pure_bin = work / 'runtime_zero'
        run('clang','-x','ir',str(pure_ir),'-Wno-override-module',
            '-O2','-Wl,--gc-sections','-o',str(pure_bin))
        completed = subprocess.run([str(pure_bin)], check=True, capture_output=True)
        assert completed.stdout == message, completed.stdout
        referenced = subprocess.check_output(['nm','-u',str(pure_bin)],text=True)
        assert '__nova_' not in referenced, referenced
        print('PASS: LLVM-only application prints, allocates, frees without any Nova-owned C object')
        run('clang', '-std=c11', '-Wall', '-Wextra', '-Werror', '-fsyntax-only',
            str(ROOT / 'runtime/nova_rt.c'))
        for file in sorted((ROOT / 'runtime').glob('nova_*.c')):
            if file.name == 'nova_rt.c':
                continue
            # crypto/postgres require platform dependency headers and are
            # outside the scope of this standalone compiler/platform test.
            if file.name in {'nova_crypto.c', 'nova_postgres.c'}:
                continue
            run('clang', '-std=c11', '-Wall', '-Wextra', '-Werror', '-fsyntax-only', str(file))
        obj = work / 'rt.o'
        run('clang', '-std=c11', '-c', str(ROOT/'runtime/nova_rt.c'),'-o',str(obj))
        nm = subprocess.check_output(['nm','--defined-only',str(obj)],text=True)
        for symbol in ('__nova_std__raw____allocate','__nova_std__raw____reallocate',
                       '__nova_std__raw____deallocate','__nova_std__io____write_fd',
                       '__nova_std__io____print_i64','__nova_std__io____println',
                       '__nova_std__time____unix_millis','__nova_std__time____monotonic_millis',
                       '__nova_std__fs____write_text','__nova_std__fs____exists',
                       '__nova_std__string____text_length',
                       '__nova_std__io____print_debug_str'):
            assert symbol not in nm, f'native implementation still exported: {symbol}'
        print('PASS: actual LLVM template bodies, optimized and nonoptimized, errno, exit, heap, Unicode, POSIX write')
        print('PASS: runtime C syntax and removed native symbols')


if __name__ == '__main__':
    main()
