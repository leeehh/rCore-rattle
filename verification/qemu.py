"""Exercise the deployment path, matching kernel output against its own ELF."""

from pathlib import Path
import re
import shutil
import subprocess
import tempfile

OS = Path(__file__).resolve().parents[1] / "os"
ELF = Path("target/riscv64gc-unknown-none-elf/release/os")
IMAGE = ELF.with_suffix(".bin")
LEVELS = ["ERROR", "WARN", "INFO", "DEBUG", "TRACE"]


def kernel_symbols():
    nm = subprocess.check_output(["rust-nm", "-C", ELF], cwd=OS, text=True)
    symbols = {name: int(address, 16) for address, name in
               re.findall(r"^([0-9a-f]+) . ([\w:]+)$", nm, re.M)}
    top = symbols["boot_stack_top"]
    bottom = symbols["boot_stack_lower_bound"]
    if not (symbols["_start"] == 0x80200000 and top - bottom == 65536
            and top <= symbols["sbss"] < symbols["ebss"]):
        raise SystemExit("Bad ELF entry, stack or BSS bounds")

    return symbols


def expected(level):
    symbols = kernel_symbols()
    top = symbols["boot_stack_top"]
    bottom = symbols["boot_stack_lower_bound"]

    def region(name):
        return f".{name} [{symbols['s' + name]:#x}, {symbols['e' + name]:#x})"

    details = [
        (31, region("bss")),
        (93, f"boot_stack top=bottom={top:#x}, lower_bound={bottom:#x}"),
        (34, region("data")),
        (32, region("rodata")),
        (90, region("text")),
    ]
    lines = ["[kernel] Hello, world!"]
    count = LEVELS.index(level) + 1 if level in LEVELS else 0
    for i in reversed(range(count)):
        color, text = details[i]
        lines.append(f"\x1b[{color}m[{LEVELS[i]:>5}] [kernel] {text}\x1b[0m")
    return lines


def qemu_command(image):
    return ["qemu-system-riscv64", "-machine", "virt", "-nographic",
            "-bios", "../bootloader/rustsbi-qemu.bin",
            "-device", f"loader,file={image},addr=0x80200000"]


def boot(image):
    result = subprocess.run(
        [*qemu_command(image), "-trace", "enable=memory_region_ops_write"],
        cwd=OS, timeout=15, capture_output=True,
    )
    # Keep original line endings when comparing the actual SBI stream.
    output = [line for line in result.stdout.decode().splitlines() if "[kernel]" in line]
    writes = re.findall(r"addr 0x100000 value (\w+) size (\d+)", result.stderr.decode())
    return result, output, writes


def check(level):
    subprocess.run(["make", "--quiet", IMAGE, f"LOG={level}"], cwd=OS, check=True)
    result, output, writes = boot(IMAGE)
    lines = expected(level)
    if (result.returncode or output != lines or writes != [("0x5555", "4")]
            or not result.stdout.endswith(("\n".join(lines) + "\n").encode())):
        raise SystemExit(f"LOG={level} exit={result.returncode} writes={writes}\n"
                         f"{result.stdout.decode()}\n{result.stderr[-500:].decode()}")
    print(f"LOG={level or 'off'}: {len(output)} kernel lines, exit write 0x5555")


def check_panic():
    # Trigger the real panic handler just before the kernel emits its greeting.
    with tempfile.TemporaryDirectory(dir=OS / "target") as tmp:
        kernel = Path(tmp)
        # Cargo inherits the target and linker flags from os/.cargo.
        shutil.copytree(OS / "src", kernel / "src")
        for file in ("Cargo.toml", "Cargo.lock", "Makefile"):
            shutil.copyfile(OS / file, kernel / file)
        boot_source = kernel / "src/kernel/boot.rs"
        source = boot_source.read_text()
        greeting = 'println!("[kernel] Hello, world!");'
        if source.count(greeting) != 1:
            raise SystemExit("Expected exactly one kernel greeting for panic injection")
        # Keep the rest of the kernel reachable under deny(warnings).
        fault = 'if core::hint::black_box(true) { panic!("injected panic"); }'
        boot_source.write_text(source.replace(greeting, fault + "\n        " + greeting))
        subprocess.run(["make", "--quiet", IMAGE], cwd=kernel, check=True)
        result, output, writes = boot(kernel / IMAGE)
        if (result.returncode != 1 or writes != [("0x13333", "4")]
                or not any("Panicked at" in s and "injected panic" in s for s in output)):
            raise SystemExit(f"Unexpected panic result: {result.returncode} {output} {writes}")
        print("Panic reported, exit write 0x13333, QEMU status 1")


if __name__ == "__main__":
    for setting in [*LEVELS, "unknown", ""]:
        check(setting)
    check_panic()
