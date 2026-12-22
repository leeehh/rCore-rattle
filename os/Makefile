# Building
TARGET := riscv64gc-unknown-none-elf
MODE := release
USER_MODE ?= release
KERNEL_ELF := target/$(TARGET)/$(MODE)/os
KERNEL_BIN := $(KERNEL_ELF).bin
DISASM_TMP := target/$(TARGET)/$(MODE)/asm

# Keep the caller's PATH first, then look for QEMU, Rattle and cargo-binutils.
export PATH := $(PATH):/usr/local/bin:$(HOME)/.local/bin:$(or $(CARGO_HOME),$(HOME)/.cargo)/bin

# BOARD
BOARD := qemu
SBI ?= rustsbi
BOOTLOADER := ../bootloader/$(SBI)-$(BOARD).bin

# Building mode argument
ifeq ($(MODE), release)
	MODE_ARG := --release
endif

# KERNEL ENTRY
KERNEL_ENTRY_PA := 0x80200000

# Binutils
OBJDUMP := rust-objdump --arch-name=riscv64
OBJCOPY := rust-objcopy --binary-architecture=riscv64

CHAPTER ?= 7
TEST ?= $(CHAPTER)
BASE ?= 1

# Disassembly
DISASM ?= -x

FS_IMG := ../user/target/$(TARGET)/$(USER_MODE)/fs.img
DRIVE := -drive file=$(FS_IMG),if=none,format=raw,id=x0 -device virtio-blk-device,drive=x0,bus=virtio-mmio-bus.0

build: env $(KERNEL_BIN) fs-img

env:
ifeq ($(OFFLINE),)
	(rustup target list | grep "riscv64gc-unknown-none-elf (installed)") || rustup target add $(TARGET)
	@command -v rust-objcopy >/dev/null || cargo install cargo-binutils --locked
	rustup component add rust-src
	rustup component add llvm-tools-preview
endif

$(KERNEL_BIN): kernel
	@$(OBJCOPY) $(KERNEL_ELF) --strip-all -O binary $@

fs-img:
	@$(MAKE) -C ../user build TEST=$(TEST) CHAPTER=$(CHAPTER) BASE=$(BASE) MODE=$(USER_MODE)
	@test -f ../user/build/app/ch7b_initproc.rs
	@rm -f $(FS_IMG)
	@cd ../easy-fs-fuse && cargo run --release -- -s ../user/build/app/ -t ../user/target/$(TARGET)/$(USER_MODE)/

kernel:
	@echo Platform: $(BOARD)
	@cargo build $(MODE_ARG)

clean:
	@cargo clean

disasm: kernel
	@$(OBJDUMP) $(DISASM) $(KERNEL_ELF) | less

disasm-vim: kernel
	@$(OBJDUMP) $(DISASM) $(KERNEL_ELF) > $(DISASM_TMP)
	@vim $(DISASM_TMP)
	@rm $(DISASM_TMP)

run: run-inner

run-inner: build
	@qemu-system-riscv64 \
		-machine virt \
		-nographic \
		-bios $(BOOTLOADER) \
		-device loader,file=$(KERNEL_BIN),addr=$(KERNEL_ENTRY_PA) $(DRIVE)

debug: build
	@tmux new-session -d \
		"qemu-system-riscv64 -machine virt -nographic -bios $(BOOTLOADER) -device loader,file=$(KERNEL_BIN),addr=$(KERNEL_ENTRY_PA) $(DRIVE) -s -S" && \
		tmux split-window -h "riscv64-unknown-elf-gdb -ex 'file $(KERNEL_ELF)' -ex 'set arch riscv:rv64' -ex 'target remote localhost:1234'" && \
		tmux -2 attach-session -d

gdbserver: build
	@qemu-system-riscv64 -machine virt -nographic -bios $(BOOTLOADER) -device loader,file=$(KERNEL_BIN),addr=$(KERNEL_ENTRY_PA) $(DRIVE) -s -S

gdbclient:
	@riscv64-unknown-elf-gdb -ex 'file $(KERNEL_ELF)' -ex 'set arch riscv:rv64' -ex 'target remote localhost:1234'

.PHONY: build env fs-img kernel clean disasm disasm-vim run run-inner gdbserver gdbclient

# Verify the production kernel and HAL contracts using a model of board requests.
.PHONY: mir verify dual check check-bss check-trap
mir verify:
	python3 ../verification/run.py $@

dual: build verify

check:
	python3 ../verification/run.py check
	rustc --edition=2021 --test ../verification/tests.rs -o target/verification/tests
	target/verification/tests
	cd ../easy-fs && cargo test --release
	cd ../easy-fs-fuse && cargo test --release
	python3 ../verification/qemu.py

check-bss:
	python3 -B ../verification/bss_gdb.py

check-trap:
	python3 -B ../verification/trap_gdb.py

.PHONY: check-block
check-block: build
	python3 -B ../verification/block_gdb.py

.PHONY: check-signal
check-signal: $(KERNEL_BIN)
	python3 -B ../verification/signal_gdb.py

.PHONY: check-pipe
check-pipe: $(KERNEL_BIN)
	python3 -B ../verification/qemu.py --pipe-stress
