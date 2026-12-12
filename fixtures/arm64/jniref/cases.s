// JNI reference lifetime on the ARM64 path, as this runner defines it (docs/DECISIONS.md entry 234). Every case
// is called with the JavaVM in x0 and reaches the environment through the JavaVM's own table, so the calls go
// through the interface the runner builds rather than through a direct call. Each case is a separate entry point
// because the two failures stop the run.
//
// The offsets are the interface's: GetEnv is 6 in the JavaVM's invoke table, and in the environment's table
// FindClass is 6, NewGlobalRef 21, DeleteGlobalRef 22, DeleteLocalRef 23 and GetObjectClass 31, which is what
// chapter 4 of the JNI specification prints.

    .include "data-ranges.inc"
    .text
    .align 4

// A local reference is promoted, the local is deleted, and the global still answers with its class.
case_jni_global_survives:
    adr x9, stack_top
    mov sp, x9
    adr x10, case_lr
    str x30, [x10]
    bl  env_from_vm
    ldr x9, [x20]
    mov x0, x20
    adr x1, class_name
    ldr x9, [x9, #48]
    blr x9
    mov x21, x0
    ldr x9, [x20]
    mov x0, x20
    mov x1, x21
    ldr x9, [x9, #168]
    blr x9
    mov x22, x0
    ldr x9, [x20]
    mov x0, x20
    mov x1, x21
    ldr x9, [x9, #184]
    blr x9
    ldr x9, [x20]
    mov x0, x20
    mov x1, x22
    ldr x9, [x9, #248]
    blr x9
    mov x23, x0
    ldr x9, [x20]
    mov x0, x20
    mov x1, x22
    ldr x9, [x9, #176]
    blr x9
    mov x0, x23
    adr x10, case_lr
    ldr x30, [x10]
    ret

// A local reference is deleted and then used, which is the stale case.
case_jni_stale:
    adr x9, stack_top
    mov sp, x9
    adr x10, case_lr
    str x30, [x10]
    bl  env_from_vm
    ldr x9, [x20]
    mov x0, x20
    adr x1, class_name
    ldr x9, [x9, #48]
    blr x9
    mov x21, x0
    ldr x9, [x20]
    mov x0, x20
    mov x1, x21
    ldr x9, [x9, #184]
    blr x9
    ldr x9, [x20]
    mov x0, x20
    mov x1, x21
    ldr x9, [x9, #248]
    blr x9
    adr x10, case_lr
    ldr x30, [x10]
    ret

// A local reference passed to DeleteGlobalRef, which is the wrong-kind case.
case_jni_wrong_kind_local:
    adr x9, stack_top
    mov sp, x9
    adr x10, case_lr
    str x30, [x10]
    bl  env_from_vm
    ldr x9, [x20]
    mov x0, x20
    adr x1, class_name
    ldr x9, [x9, #48]
    blr x9
    mov x21, x0
    ldr x9, [x20]
    mov x0, x20
    mov x1, x21
    ldr x9, [x9, #176]
    blr x9
    adr x10, case_lr
    ldr x30, [x10]
    ret

// A global reference passed to DeleteLocalRef, which is the other wrong-kind case.
case_jni_wrong_kind_global:
    adr x9, stack_top
    mov sp, x9
    adr x10, case_lr
    str x30, [x10]
    bl  env_from_vm
    ldr x9, [x20]
    mov x0, x20
    adr x1, class_name
    ldr x9, [x9, #48]
    blr x9
    mov x21, x0
    ldr x9, [x20]
    mov x0, x20
    mov x1, x21
    ldr x9, [x9, #168]
    blr x9
    mov x22, x0
    ldr x9, [x20]
    mov x0, x20
    mov x1, x22
    ldr x9, [x9, #184]
    blr x9
    adr x10, case_lr
    ldr x30, [x10]
    ret

// GetObjectClass with a null object, which the interface forbids.
case_jni_null_class:
    adr x9, stack_top
    mov sp, x9
    adr x10, case_lr
    str x30, [x10]
    bl  env_from_vm
    ldr x9, [x20]
    mov x0, x20
    mov x1, xzr
    ldr x9, [x9, #248]
    blr x9
    adr x10, case_lr
    ldr x30, [x10]
    ret

// A null passed to both delete calls does nothing, which the interface does allow, and the run carries on.
case_jni_null_delete:
    adr x9, stack_top
    mov sp, x9
    adr x10, case_lr
    str x30, [x10]
    bl  env_from_vm
    ldr x9, [x20]
    mov x0, x20
    mov x1, xzr
    ldr x9, [x9, #176]
    blr x9
    ldr x9, [x20]
    mov x0, x20
    mov x1, xzr
    ldr x9, [x9, #184]
    blr x9
    mov x0, #1
    adr x10, case_lr
    ldr x30, [x10]
    ret

// GetEnv through the JavaVM's table, leaving the environment pointer in x20. The call clobbers the link
// register, so the caller's own return address is kept in a slot the first version forgot, which sent every case
// back into this routine instead of back to itself.
env_from_vm:
    adr x10, lr_slot
    str x30, [x10]
    ldr x9, [x0]
    ldr x9, [x9, #48]
    adr x1, env_slot
    mov w2, #0x0006
    movk w2, #0x0001, lsl #16
    blr x9
    adr x10, lr_slot
    ldr x30, [x10]
    adr x9, env_slot
    ldr x20, [x9]
    ret

    # The slots and the class name are data. They stay in .text, and the AA_DATA pair around each block declares them
    # so the refusals row can tell them from encodings (docs/DECISIONS.md entry 300).
    .align 3
env_slot:
    AA_DATA jniref_1
    .space 8
    AA_DATA_END jniref_1
lr_slot:
    AA_DATA jniref_2
    .space 8
    AA_DATA_END jniref_2
case_lr:
    AA_DATA jniref_3
    .space 8
    AA_DATA_END jniref_3
stack_top:
    AA_DATA jniref_4
    .space 256
    AA_DATA_END jniref_4
class_name:
    AA_DATA jniref_5
    .asciz "java/lang/String"
    AA_DATA_END jniref_5
