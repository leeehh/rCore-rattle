OUTPUT_ARCH(riscv)
ENTRY(_start)

SECTIONS {
    . = 0x80200000;
    skernel = .;
    stext = .;
    .text : {
        KEEP(*(.text.entry))
        *(.text .text.*)
    }

    . = ALIGN(4096);
    etext = .;
    srodata = .;
    .rodata : { *(.rodata .rodata.* .srodata .srodata.*) }

    . = ALIGN(4096);
    erodata = .;
    sdata = .;
    .data : { *(.data .data.* .sdata .sdata.*) }

    . = ALIGN(4096);
    edata = .;
    /* The stack is live before the first Rust store to the BSS. */
    .stack (NOLOAD) : {
        boot_stack_lower_bound = .;
        . += 64K;
        boot_stack_top = .;
    }
    .bss (NOLOAD) : {
        sbss = .;
        *(.bss .bss.* .sbss .sbss.*)
        *(COMMON)
        . = ALIGN(4096);
        ebss = .;
    }
    ekernel = .;
    ASSERT(_start == 0x80200000, "entry must match the QEMU load address")
    ASSERT(boot_stack_top <= sbss && sbss <= ebss, "invalid boot stack or BSS")
    /DISCARD/ : { *(.eh_frame .eh_frame_hdr) }
}
