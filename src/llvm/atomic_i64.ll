; Nova LLVM backend intrinsics — compiled into program IR, never linked as a C runtime.
; Memory order: 0 relaxed, 1 acquire, 2 release, 3 acq_rel, 4 seq_cst.
; The compiler selects only referenced functions. LLVM IR requires literal memory orders,
; therefore dynamic Nova ordering arguments dispatch through verified switches.
; Every atomic cell must be aligned to 8 bytes, which malloc guarantees on supported ABIs.

; NOVA_ATOMIC std__abi__llvm__atomic_load_i64
define i64 @std__abi__llvm__atomic_load_i64(ptr %pointer, i32 %order) {
entry:
  %is_null = icmp eq ptr %pointer, null
  br i1 %is_null, label %invalid, label %check_order
check_order:
  switch i32 %order, label %invalid [
    i32 0, label %case_0
    i32 1, label %case_1
    i32 4, label %case_4
  ]
case_0:
  %v_monotonic = load atomic i64, ptr %pointer monotonic, align 8
  ret i64 %v_monotonic
case_1:
  %v_acquire = load atomic i64, ptr %pointer acquire, align 8
  ret i64 %v_acquire
case_4:
  %v_seq_cst = load atomic i64, ptr %pointer seq_cst, align 8
  ret i64 %v_seq_cst
invalid:
  call void @llvm.trap()
  unreachable
}

; NOVA_ATOMIC std__abi__llvm__atomic_store_i64
define void @std__abi__llvm__atomic_store_i64(ptr %pointer, i64 %value, i32 %order) {
entry:
  %is_null = icmp eq ptr %pointer, null
  br i1 %is_null, label %invalid, label %check_order
check_order:
  switch i32 %order, label %invalid [
    i32 0, label %case_0
    i32 2, label %case_2
    i32 4, label %case_4
  ]
case_0:
  store atomic i64 %value, ptr %pointer monotonic, align 8
  ret void
case_2:
  store atomic i64 %value, ptr %pointer release, align 8
  ret void
case_4:
  store atomic i64 %value, ptr %pointer seq_cst, align 8
  ret void
invalid:
  call void @llvm.trap()
  unreachable
}

; NOVA_ATOMIC std__abi__llvm__atomic_swap_i64
define i64 @std__abi__llvm__atomic_swap_i64(ptr %pointer, i64 %value, i32 %order) {
entry:
  %is_null = icmp eq ptr %pointer, null
  br i1 %is_null, label %invalid, label %check_order
check_order:
  switch i32 %order, label %invalid [
    i32 0, label %case_0
    i32 1, label %case_1
    i32 2, label %case_2
    i32 3, label %case_3
    i32 4, label %case_4
  ]
case_0:
  %v_monotonic = atomicrmw xchg ptr %pointer, i64 %value monotonic, align 8
  ret i64 %v_monotonic
case_1:
  %v_acquire = atomicrmw xchg ptr %pointer, i64 %value acquire, align 8
  ret i64 %v_acquire
case_2:
  %v_release = atomicrmw xchg ptr %pointer, i64 %value release, align 8
  ret i64 %v_release
case_3:
  %v_acq_rel = atomicrmw xchg ptr %pointer, i64 %value acq_rel, align 8
  ret i64 %v_acq_rel
case_4:
  %v_seq_cst = atomicrmw xchg ptr %pointer, i64 %value seq_cst, align 8
  ret i64 %v_seq_cst
invalid:
  call void @llvm.trap()
  unreachable
}

; NOVA_ATOMIC std__abi__llvm__atomic_fetch_add_i64
define i64 @std__abi__llvm__atomic_fetch_add_i64(ptr %pointer, i64 %amount, i32 %order) {
entry:
  %is_null = icmp eq ptr %pointer, null
  br i1 %is_null, label %invalid, label %check_order
check_order:
  switch i32 %order, label %invalid [
    i32 0, label %case_0
    i32 1, label %case_1
    i32 2, label %case_2
    i32 3, label %case_3
    i32 4, label %case_4
  ]
case_0:
  %v_monotonic = atomicrmw add ptr %pointer, i64 %amount monotonic, align 8
  ret i64 %v_monotonic
case_1:
  %v_acquire = atomicrmw add ptr %pointer, i64 %amount acquire, align 8
  ret i64 %v_acquire
case_2:
  %v_release = atomicrmw add ptr %pointer, i64 %amount release, align 8
  ret i64 %v_release
case_3:
  %v_acq_rel = atomicrmw add ptr %pointer, i64 %amount acq_rel, align 8
  ret i64 %v_acq_rel
case_4:
  %v_seq_cst = atomicrmw add ptr %pointer, i64 %amount seq_cst, align 8
  ret i64 %v_seq_cst
invalid:
  call void @llvm.trap()
  unreachable
}

; NOVA_ATOMIC std__abi__llvm__atomic_fetch_sub_i64
define i64 @std__abi__llvm__atomic_fetch_sub_i64(ptr %pointer, i64 %amount, i32 %order) {
entry:
  %is_null = icmp eq ptr %pointer, null
  br i1 %is_null, label %invalid, label %check_order
check_order:
  switch i32 %order, label %invalid [
    i32 0, label %case_0
    i32 1, label %case_1
    i32 2, label %case_2
    i32 3, label %case_3
    i32 4, label %case_4
  ]
case_0:
  %v_monotonic = atomicrmw sub ptr %pointer, i64 %amount monotonic, align 8
  ret i64 %v_monotonic
case_1:
  %v_acquire = atomicrmw sub ptr %pointer, i64 %amount acquire, align 8
  ret i64 %v_acquire
case_2:
  %v_release = atomicrmw sub ptr %pointer, i64 %amount release, align 8
  ret i64 %v_release
case_3:
  %v_acq_rel = atomicrmw sub ptr %pointer, i64 %amount acq_rel, align 8
  ret i64 %v_acq_rel
case_4:
  %v_seq_cst = atomicrmw sub ptr %pointer, i64 %amount seq_cst, align 8
  ret i64 %v_seq_cst
invalid:
  call void @llvm.trap()
  unreachable
}

; NOVA_ATOMIC std__abi__llvm__atomic_fetch_and_i64
define i64 @std__abi__llvm__atomic_fetch_and_i64(ptr %pointer, i64 %mask, i32 %order) {
entry:
  %is_null = icmp eq ptr %pointer, null
  br i1 %is_null, label %invalid, label %check_order
check_order:
  switch i32 %order, label %invalid [
    i32 0, label %case_0
    i32 1, label %case_1
    i32 2, label %case_2
    i32 3, label %case_3
    i32 4, label %case_4
  ]
case_0:
  %v_monotonic = atomicrmw and ptr %pointer, i64 %mask monotonic, align 8
  ret i64 %v_monotonic
case_1:
  %v_acquire = atomicrmw and ptr %pointer, i64 %mask acquire, align 8
  ret i64 %v_acquire
case_2:
  %v_release = atomicrmw and ptr %pointer, i64 %mask release, align 8
  ret i64 %v_release
case_3:
  %v_acq_rel = atomicrmw and ptr %pointer, i64 %mask acq_rel, align 8
  ret i64 %v_acq_rel
case_4:
  %v_seq_cst = atomicrmw and ptr %pointer, i64 %mask seq_cst, align 8
  ret i64 %v_seq_cst
invalid:
  call void @llvm.trap()
  unreachable
}

; NOVA_ATOMIC std__abi__llvm__atomic_fetch_or_i64
define i64 @std__abi__llvm__atomic_fetch_or_i64(ptr %pointer, i64 %mask, i32 %order) {
entry:
  %is_null = icmp eq ptr %pointer, null
  br i1 %is_null, label %invalid, label %check_order
check_order:
  switch i32 %order, label %invalid [
    i32 0, label %case_0
    i32 1, label %case_1
    i32 2, label %case_2
    i32 3, label %case_3
    i32 4, label %case_4
  ]
case_0:
  %v_monotonic = atomicrmw or ptr %pointer, i64 %mask monotonic, align 8
  ret i64 %v_monotonic
case_1:
  %v_acquire = atomicrmw or ptr %pointer, i64 %mask acquire, align 8
  ret i64 %v_acquire
case_2:
  %v_release = atomicrmw or ptr %pointer, i64 %mask release, align 8
  ret i64 %v_release
case_3:
  %v_acq_rel = atomicrmw or ptr %pointer, i64 %mask acq_rel, align 8
  ret i64 %v_acq_rel
case_4:
  %v_seq_cst = atomicrmw or ptr %pointer, i64 %mask seq_cst, align 8
  ret i64 %v_seq_cst
invalid:
  call void @llvm.trap()
  unreachable
}

; NOVA_ATOMIC std__abi__llvm__atomic_fetch_xor_i64
define i64 @std__abi__llvm__atomic_fetch_xor_i64(ptr %pointer, i64 %mask, i32 %order) {
entry:
  %is_null = icmp eq ptr %pointer, null
  br i1 %is_null, label %invalid, label %check_order
check_order:
  switch i32 %order, label %invalid [
    i32 0, label %case_0
    i32 1, label %case_1
    i32 2, label %case_2
    i32 3, label %case_3
    i32 4, label %case_4
  ]
case_0:
  %v_monotonic = atomicrmw xor ptr %pointer, i64 %mask monotonic, align 8
  ret i64 %v_monotonic
case_1:
  %v_acquire = atomicrmw xor ptr %pointer, i64 %mask acquire, align 8
  ret i64 %v_acquire
case_2:
  %v_release = atomicrmw xor ptr %pointer, i64 %mask release, align 8
  ret i64 %v_release
case_3:
  %v_acq_rel = atomicrmw xor ptr %pointer, i64 %mask acq_rel, align 8
  ret i64 %v_acq_rel
case_4:
  %v_seq_cst = atomicrmw xor ptr %pointer, i64 %mask seq_cst, align 8
  ret i64 %v_seq_cst
invalid:
  call void @llvm.trap()
  unreachable
}

; NOVA_ATOMIC std__abi__llvm__atomic_compare_exchange_i64
define i32 @std__abi__llvm__atomic_compare_exchange_i64(ptr %pointer, i64 %expected, i64 %desired, i32 %success, i32 %failure) {
entry:
  %is_null = icmp eq ptr %pointer, null
  br i1 %is_null, label %invalid, label %check_order
check_order:
  %success_valid = icmp ule i32 %success, 4
  %failure_valid = icmp ule i32 %failure, 4
  %valid_orders = and i1 %success_valid, %failure_valid
  br i1 %valid_orders, label %dispatch, label %invalid
dispatch:
  %pair = shl i32 %success, 3
  %key = or i32 %pair, %failure
  switch i32 %key, label %invalid [
    i32 0, label %case_0_0
    i32 8, label %case_1_0
    i32 9, label %case_1_1
    i32 16, label %case_2_0
    i32 24, label %case_3_0
    i32 25, label %case_3_1
    i32 32, label %case_4_0
    i32 33, label %case_4_1
    i32 36, label %case_4_4
  ]
case_0_0:
  %pair_0_0 = cmpxchg ptr %pointer, i64 %expected, i64 %desired monotonic monotonic, align 8
  %ok_0_0 = extractvalue { i64, i1 } %pair_0_0, 1
  %converted_0_0 = zext i1 %ok_0_0 to i32
  ret i32 %converted_0_0
case_1_0:
  %pair_1_0 = cmpxchg ptr %pointer, i64 %expected, i64 %desired acquire monotonic, align 8
  %ok_1_0 = extractvalue { i64, i1 } %pair_1_0, 1
  %converted_1_0 = zext i1 %ok_1_0 to i32
  ret i32 %converted_1_0
case_1_1:
  %pair_1_1 = cmpxchg ptr %pointer, i64 %expected, i64 %desired acquire acquire, align 8
  %ok_1_1 = extractvalue { i64, i1 } %pair_1_1, 1
  %converted_1_1 = zext i1 %ok_1_1 to i32
  ret i32 %converted_1_1
case_2_0:
  %pair_2_0 = cmpxchg ptr %pointer, i64 %expected, i64 %desired release monotonic, align 8
  %ok_2_0 = extractvalue { i64, i1 } %pair_2_0, 1
  %converted_2_0 = zext i1 %ok_2_0 to i32
  ret i32 %converted_2_0
case_3_0:
  %pair_3_0 = cmpxchg ptr %pointer, i64 %expected, i64 %desired acq_rel monotonic, align 8
  %ok_3_0 = extractvalue { i64, i1 } %pair_3_0, 1
  %converted_3_0 = zext i1 %ok_3_0 to i32
  ret i32 %converted_3_0
case_3_1:
  %pair_3_1 = cmpxchg ptr %pointer, i64 %expected, i64 %desired acq_rel acquire, align 8
  %ok_3_1 = extractvalue { i64, i1 } %pair_3_1, 1
  %converted_3_1 = zext i1 %ok_3_1 to i32
  ret i32 %converted_3_1
case_4_0:
  %pair_4_0 = cmpxchg ptr %pointer, i64 %expected, i64 %desired seq_cst monotonic, align 8
  %ok_4_0 = extractvalue { i64, i1 } %pair_4_0, 1
  %converted_4_0 = zext i1 %ok_4_0 to i32
  ret i32 %converted_4_0
case_4_1:
  %pair_4_1 = cmpxchg ptr %pointer, i64 %expected, i64 %desired seq_cst acquire, align 8
  %ok_4_1 = extractvalue { i64, i1 } %pair_4_1, 1
  %converted_4_1 = zext i1 %ok_4_1 to i32
  ret i32 %converted_4_1
case_4_4:
  %pair_4_4 = cmpxchg ptr %pointer, i64 %expected, i64 %desired seq_cst seq_cst, align 8
  %ok_4_4 = extractvalue { i64, i1 } %pair_4_4, 1
  %converted_4_4 = zext i1 %ok_4_4 to i32
  ret i32 %converted_4_4
invalid:
  call void @llvm.trap()
  unreachable
}
