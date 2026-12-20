"""Boot the local ch2 reference and working kernel with identical user binaries."""

import difflib
import os
from pathlib import Path
import re
import shutil
import struct
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
OS = ROOT / "os"
ELF = Path("target/riscv64gc-unknown-none-elf/release/os")
IMAGE = ELF.with_suffix(".bin")
LEVELS = ["ERROR", "WARN", "INFO", "DEBUG", "TRACE"]
COMPLETE = "All applications completed!\n"
HELLO = "Hello, world from user mode program!"


def kernel_symbols(kernel=OS):
    nm = subprocess.check_output(["rust-nm", "-C", ELF], cwd=kernel, text=True)
    symbols = {name: int(address, 16) for address, name in
               re.findall(r"^([0-9a-f]+) . ([\w:]+)$", nm, re.M)}
    top = symbols["boot_stack_top"]
    bottom = symbols["boot_stack_lower_bound"]
    if not (symbols["_start"] == 0x80200000 and top - bottom == 65536
            and top <= symbols["sbss"] < symbols["ebss"] <= 0x80400000):
        raise SystemExit("Bad ELF entry, stack or BSS bounds")
    return symbols


def expected_prefix(kernel, level, apps):
    """Check variable addresses against each ELF before comparing the rest verbatim."""
    symbols = kernel_symbols(kernel)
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

    image = (kernel / IMAGE).read_bytes()
    base = symbols["_start"]
    table = struct.unpack_from(f"<{len(apps) + 2}Q", image, symbols["_num_app"] - base)
    boundaries = [symbols[f"app_{i}_start"] for i in range(len(apps))]
    boundaries.append(symbols[f"app_{len(apps) - 1}_end"] if apps else 0)
    if table != (len(apps), *boundaries):
        raise SystemExit(f"{kernel.name}: malformed application table {table}")
    lines.append(f"[kernel] num_app = {len(apps)}")
    for i, app in enumerate(apps):
        start, end = symbols[f"app_{i}_start"], symbols[f"app_{i}_end"]
        if (not symbols["sdata"] <= start < end <= symbols["edata"]
                or end != boundaries[i + 1] or image[start - base:end - base] != app.read_bytes()):
            raise SystemExit(f"{kernel.name}: app_{i} does not match {app.name}")
        lines.append(f"[kernel] app_{i} [{start:#x}, {end:#x})")
    return "\n".join(lines) + "\n"


def qemu_command(image):
    return ["qemu-system-riscv64", "-machine", "virt", "-nographic",
            "-bios", "../bootloader/rustsbi-qemu.bin",
            "-device", f"loader,file={image},addr=0x80200000"]


def objcopy(directory, source, output):
    subprocess.run(["rust-objcopy", "--binary-architecture=riscv64", source,
                    "--strip-all", "-O", "binary", output], cwd=directory, check=True)


def boot(kernel, level="", panic=False):
    apps = sorted((kernel.parent / "user/build/bin").glob("*.bin"), key=lambda p: p.stem)
    subprocess.run(["cargo", "build", "--quiet", "--release"], cwd=kernel,
                   env=dict(os.environ, LOG=level), check=True)
    objcopy(kernel, ELF, IMAGE)
    prefix = expected_prefix(kernel, level, apps)
    result = subprocess.run(
        [*qemu_command(IMAGE), "-trace", "enable=memory_region_ops_write", "-d", "int"],
        cwd=kernel, timeout=15, capture_output=True,
    )
    trace = result.stderr.decode()
    writes = re.findall(r"addr 0x100000 value (\w+) size (\d+)", trace)
    # Include only traps taken while executing instructions in the user image.
    traps = [cause for pc, cause in re.findall(r"epc:0x(\w+), .*desc=(\w+)", trace)
             if 0x80400000 <= int(pc, 16) < 0x80420000]
    output = result.stdout.decode()
    firmware, separator, body = output.partition(prefix)
    loaded = re.findall(r"^\[kernel\] Loading app_(\d+)$", body, re.M)
    if (not separator or "[kernel]" in firmware or result.returncode != int(panic)
            or writes != [("0x13333" if panic else "0x5555", "4")]
            or loaded != [str(i) for i in range(1 if panic else len(apps))]
            or body.count(COMPLETE) != int(not panic)
            or (not panic and not body.endswith(COMPLETE))):
        raise SystemExit(f"{kernel.name} LOG={level} exit={result.returncode} "
                         f"writes={writes} traps={traps}\n{output}\n{trace[-500:]}")
    return body, traps


def compare(reference, candidate, level):
    original, traps = boot(reference, level)
    actual, observed = boot(candidate, level)
    if original != actual:
        raise SystemExit("".join(difflib.unified_diff(
            original.splitlines(True), actual.splitlines(True), "ch2", "ch2-rattle")))
    faults = ["fault_store", "illegal_instruction", "illegal_instruction"]
    if (traps != observed or traps != faults + ["user_ecall"] * 65
            or actual.count(HELLO) != 1
            or any(actual.count(f"Test power_{p} OK!") != 1 for p in (3, 5, 7))
            or actual.count("kernel: sys_write") != (61 if level == "TRACE" else 0)
            or actual.count("Application exited with code 0") != (4 if level == "TRACE" else 0)):
        raise SystemExit(f"Unexpected ch2 workload: {observed}\n{actual}")
    print(f"LOG={level or 'off'}: ch2 matches, 3 faults, 65 user ecalls, exit 0x5555")
    return original, traps


def reject_batch(kernel, reason):
    result = subprocess.run(["cargo", "build", "--quiet", "--release"], cwd=kernel,
                            capture_output=True, text=True)
    if not result.returncode or reason not in result.stderr:
        raise SystemExit(f"Expected build failure: {reason}\n{result.stderr}")


def check_boundaries(kernel, user):
    # Mutate only the temporary user build. No production source changes.
    bins = user / "build/bin"
    hello = (bins / "ch2b_hello_world.bin").read_bytes()
    shutil.rmtree(bins)
    bins.mkdir()
    if boot(kernel) != (COMPLETE, []):
        raise SystemExit("An empty batch must exit without entering user mode")
    for i in range(16):
        (bins / f"{i:02}.bin").write_bytes(hello)
    output, _ = boot(kernel)
    if output.count(HELLO) != 16:
        raise SystemExit("A full batch must execute all 16 applications")

    extra = bins / "16.bin"
    extra.write_bytes(hello)
    reject_batch(kernel, "too many applications")
    extra.unlink()
    for size in (0, 0x20001):
        (bins / "00.bin").write_bytes(bytes(size))
        reject_batch(kernel, f"invalid size {size}")

    # Chapter 3's yield is unsupported in ch2. The second app must never start.
    app = "ch3b_yield0"
    subprocess.run(["cargo", "rustc", "--quiet", "--release", "--bin", app,
                    "--", "-Clink-args=-Ttext=80400000"], cwd=user, check=True)
    shutil.rmtree(bins)
    bins.mkdir()
    objcopy(user, ELF.with_name(app), bins / "0.bin")
    (bins / "1.bin").write_bytes(hello)
    output, _ = boot(kernel, panic=True)
    if "Panicked at" not in output or "Unsupported syscall_id: 124" not in output:
        raise SystemExit(f"Expected an unsupported syscall panic\n{output}")
    print("Empty/full batches passed, excessive count and invalid sizes rejected")
    print("Unsupported syscall panicked and exited 0x13333")


def main():
    # External user/Makefile performs cargo clean on every build. Isolate all outputs.
    os.environ["CARGO_TARGET_DIR"] = "target"
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp)
        shutil.copy(ROOT / "rust-toolchain.toml", work)
        (work / "bootloader").symlink_to(ROOT / "bootloader")
        archive = subprocess.check_output(["git", "archive", "ch2:os"], cwd=ROOT)
        reference = work / "ch2"
        reference.mkdir()
        subprocess.run(["tar", "-x", "-C", reference], input=archive, check=True)
        ignore = shutil.ignore_patterns(".git", "target", "build", "link_app.S")
        candidate = shutil.copytree(OS, work / "ch2-rattle", ignore=ignore)
        user = shutil.copytree(ROOT / "user", work / "user", ignore=ignore)
        # The archived ch2 tree omits Cargo.lock. Prefer cached dependencies,
        # letting cargo build fetch them as usual on a fresh installation.
        for project in (user, reference, candidate):
            if not (project / "Cargo.lock").exists():
                subprocess.run(["cargo", "generate-lockfile", "--offline", "--quiet"],
                               cwd=project, stderr=subprocess.DEVNULL)
        subprocess.run(["make", "--quiet", "build", "CHAPTER=2", "TEST=2", "BASE=1"],
                       env=dict(os.environ, MAKEFLAGS=""), cwd=user, check=True)
        if len(list((user / "build/bin").glob("*.bin"))) != 7:
            raise SystemExit("Expected seven basic chapter 2 applications")
        quiet = compare(reference, candidate, "")
        compare(reference, candidate, "TRACE")
        for level in (*LEVELS[:-1], "unknown"):
            if boot(candidate, level) != quiet:
                raise SystemExit(f"LOG={level} changed the execution after boot")
        print("ERROR/WARN/INFO/DEBUG/unknown: boot logs match ELF, same application trace")
        check_boundaries(candidate, user)


if __name__ == "__main__":
    main()
