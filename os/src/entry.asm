    .section .text.entry, "ax"
    .globl _start
    .type _start, @function
_start:
    # Do not deliver supervisor interrupts while the boot stack is live.
    csrci sstatus, 2
    la sp, boot_stack_top
    tail rust_main
    .size _start, . - _start
