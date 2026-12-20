// The two libc helpers mbedtls_des3_crypt_ecb's path calls and the pinned object does not define (docs/DECISIONS.md entry
// 632): memset and memcpy. They are guest code in the image, not host code, because the interpreter runs guest bytes and has
// no other way to call a host function. Written in the simple forms the interpreter already executes.
        .text
        .global memset_stub
memset_stub:
        mov     x3, x0
        cbz     x2, memset_done
memset_loop:
        strb    w1, [x3]
        add     x3, x3, #1
        subs    x2, x2, #1
        b.ne    memset_loop
memset_done:
        ret
        .balign 16
        .global memcpy_stub
memcpy_stub:
        mov     x3, x0
        cbz     x2, memcpy_done
memcpy_loop:
        ldrb    w4, [x1]
        strb    w4, [x3]
        add     x1, x1, #1
        add     x3, x3, #1
        subs    x2, x2, #1
        b.ne    memcpy_loop
memcpy_done:
        ret
