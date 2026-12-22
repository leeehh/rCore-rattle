# Building
TARGET := riscv64gc-unknown-none-elf
MODE := release
USER_MODE ?= release
# Keep the caller's PATH first and include user installations in non-login shells.
export PATH := $(PATH):$(HOME)/.local/bin:$(or $(CARGO_HOME),$(HOME)/.cargo)/bin:/usr/local/bin
KERNEL_ELF := target/$(TARGET)/$(MODE)/os
KERNEL_BIN := $(KERNEL_ELF).bin
DISASM_TMP := target/$(TARGET)/$(MODE)/asm
USER_DIR := ../user-ch9
USER_TARGET := $(USER_DIR)/target/$(TARGET)/$(USER_MODE)
FS_IMG := $(USER_TARGET)/fs.img

# BOARD
BOARD := qemu
QEMU ?= $(or $(wildcard $(HOME)/.local/bin/qemu-system-riscv64),qemu-system-riscv64)
GDB ?= gdb-multiarch
SBI ?= rustsbi
BOOTLOADER := ../bootloader/$(SBI)-$(BOARD).bin

# GUI
GUI ?= off
ifeq ($(GUI), off)
	GUI_OPTION := -display none
endif

# Building mode argument
ifeq ($(MODE), release)
	MODE_ARG := --release
endif

# KERNEL ENTRY
KERNEL_ENTRY_PA := 0x80200000

# Binutils
OBJDUMP := rust-objdump --arch-name=riscv64
OBJCOPY := rust-objcopy --binary-architecture=riscv64

# Disassembly
DISASM ?= -x

# TEST=1 boots usertests instead of the interactive shell.
TEST ?= 0

build: $(KERNEL_BIN) fs-img

ifeq ($(OFFLINE),1)
export CARGO_NET_OFFLINE := true
env:
else
env:
	@rustup target add $(TARGET)
	@rustup component add rust-src llvm-tools-preview
	@(command -v rust-objcopy >/dev/null && command -v rust-objdump >/dev/null) || \
		cargo install cargo-binutils --locked --version 0.4.0
endif

$(KERNEL_BIN): kernel
	@$(OBJCOPY) $(KERNEL_ELF) --strip-all -O binary $@

fs-img: | env
	@$(MAKE) -C $(USER_DIR) elf MODE=$(USER_MODE)
	+@cd ../easy-fs-fuse && cargo build --release --target-dir target
	@rm -f $(FS_IMG)
	@../easy-fs-fuse/target/release/easy-fs-fuse -s $(USER_DIR)/src/bin/ -t $(USER_TARGET)/ $(if $(filter 1,$(TEST)),--test)

kernel: | env
	@echo Platform: $(BOARD)
	+@cargo build $(MODE_ARG)

clean:
	@cargo clean

disasm: kernel
	@$(OBJDUMP) $(DISASM) $(KERNEL_ELF) | less

disasm-vim: kernel
	@$(OBJDUMP) $(DISASM) $(KERNEL_ELF) > $(DISASM_TMP)
	@vim $(DISASM_TMP)
	@rm $(DISASM_TMP)

run: run-inner

# Pin devices to the virtio-mmio slots used by src/platform/boards/qemu.rs.
QEMU_ARGS := -machine virt \
			 -bios $(BOOTLOADER) \
			 -serial stdio \
			 $(GUI_OPTION) \
			 -device loader,file=$(KERNEL_BIN),addr=$(KERNEL_ENTRY_PA) \
			 -drive file=$(FS_IMG),if=none,format=raw,id=x0 \
			 -device virtio-blk-device,bus=virtio-mmio-bus.7,drive=x0 \
			 -device virtio-gpu-device,bus=virtio-mmio-bus.6 \
			 -device virtio-keyboard-device,bus=virtio-mmio-bus.5 \
			 -device virtio-mouse-device,bus=virtio-mmio-bus.4 \
			 -device virtio-net-device,bus=virtio-mmio-bus.3,netdev=net0 \
			 -netdev user,id=net0,hostfwd=udp::6200-:2000,hostfwd=tcp::6201-:80

fdt:
	@$(QEMU) -m 128M -machine virt,dumpdtb=virt.out -display none -bios $(BOOTLOADER)
	fdtdump virt.out

run-inner: build
	@$(QEMU) $(QEMU_ARGS)

debug: build
	@tmux new-session -d \
		"$(QEMU) $(QEMU_ARGS) -s -S" && \
		tmux split-window -h "$(GDB) -ex 'file $(KERNEL_ELF)' -ex 'set arch riscv:rv64' -ex 'target remote localhost:1234'" && \
		tmux -2 attach-session -d

gdbserver: build
	@$(QEMU) $(QEMU_ARGS) -s -S

gdbclient:
	@$(GDB) -ex 'file $(KERNEL_ELF)' -ex 'set arch riscv:rv64' -ex 'target remote localhost:1234'

.PHONY: build env kernel clean disasm disasm-vim run run-inner debug fs-img gdbserver gdbclient fdt

.PHONY: mir verify dual check check-host check-qemu
mir verify:
	python3 -B ../verification/run.py $@

dual: build verify

check: check-host check-qemu

check-host:
	python3 -B ../verification/run.py check
	rustc --edition=2024 --test ../verification/tests.rs -o target/verification/tests
	target/verification/tests
	cd ../easy-fs && cargo test --release
	cd ../easy-fs-fuse && cargo test --release

check-qemu:
	python3 -B ../verification/qemu.py


# GDB reads release symbols and sends commands to the interactive shell.
# Share one build for all probes, including parallel make invocations.
.PHONY: gdb-image check-block check-trap check-bss
gdb-image:
	@$(MAKE) build MODE=release USER_MODE=release TEST=0

check-block check-trap check-bss: check-%: gdb-image
	python3 -B ../verification/$*_gdb.py
