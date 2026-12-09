; Isolated IR smoke fixture for the std::llvm compiler-provided APIs.
; Backend definitions are generated from src/llvm_intrinsics.rs; this file
; is an independent validation of the same LLVM instructions and semantics.
source_filename = "nova-llvm-memory-bit-intrinsics"
declare void @llvm.memcpy.p0.p0.i64(ptr, ptr, i64, i1)
declare void @llvm.memmove.p0.p0.i64(ptr, ptr, i64, i1)
declare void @llvm.memset.p0.i64(ptr, i8, i64, i1)
declare i64 @llvm.ctpop.i64(i64)
declare i64 @llvm.ctlz.i64(i64, i1)
declare i64 @llvm.cttz.i64(i64, i1)
declare i64 @llvm.bswap.i64(i64)
declare i64 @llvm.bitreverse.i64(i64)

define void @std__llvm__copy_bytes(ptr %dest, ptr %src, i64 %size) {
entry:
  call void @llvm.memcpy.p0.p0.i64(ptr align 1 %dest, ptr align 1 %src, i64 %size, i1 false)
  ret void
}
define void @std__llvm__move_bytes(ptr %dest, ptr %src, i64 %size) {
entry:
  call void @llvm.memmove.p0.p0.i64(ptr align 1 %dest, ptr align 1 %src, i64 %size, i1 false)
  ret void
}
define void @std__llvm__set_bytes(ptr %dest, i8 %value, i64 %size) {
entry:
  call void @llvm.memset.p0.i64(ptr align 1 %dest, i8 %value, i64 %size, i1 false)
  ret void
}
define i64 @std__llvm__popcount64(i64 %value) {
entry:
  %out = call i64 @llvm.ctpop.i64(i64 %value)
  ret i64 %out
}
define i64 @std__llvm__leading_zeros64(i64 %value) {
entry:
  %out = call i64 @llvm.ctlz.i64(i64 %value, i1 false)
  ret i64 %out
}
define i64 @std__llvm__trailing_zeros64(i64 %value) {
entry:
  %out = call i64 @llvm.cttz.i64(i64 %value, i1 false)
  ret i64 %out
}
define i64 @std__llvm__byte_swap64(i64 %value) {
entry:
  %out = call i64 @llvm.bswap.i64(i64 %value)
  ret i64 %out
}
define i64 @std__llvm__reverse_bits64(i64 %value) {
entry:
  %out = call i64 @llvm.bitreverse.i64(i64 %value)
  ret i64 %out
}

declare double @llvm.sqrt.f64(double)
declare double @llvm.fabs.f64(double)
declare double @llvm.floor.f64(double)
declare double @llvm.ceil.f64(double)
define double @std__llvm__square_root_f64(double %x) {
entry:
  %out = call double @llvm.sqrt.f64(double %x)
  ret double %out
}
define double @std__llvm__absolute_f64(double %x) {
entry:
  %out = call double @llvm.fabs.f64(double %x)
  ret double %out
}
define double @std__llvm__floor_f64(double %x) {
entry:
  %out = call double @llvm.floor.f64(double %x)
  ret double %out
}
define double @std__llvm__ceil_f64(double %x) {
entry:
  %out = call double @llvm.ceil.f64(double %x)
  ret double %out
}
