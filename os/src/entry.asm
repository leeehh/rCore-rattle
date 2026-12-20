    .section .text.entry, "ax"
    .globl _start
    .type _start, @function
_start:
    la sp, boot_stack_top
    tail rust_main
    .size _start, . - _start
