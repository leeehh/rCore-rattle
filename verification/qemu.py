"""Compare both kernels on exactly the same embedded chapter 4 ELFs."""

from collections import Counter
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
COMPLETE = "All applications completed!"


def kernel_symbols(kernel=OS):
    nm = subprocess.check_output(["rust-nm", "-C", ELF], cwd=kernel, text=True)
    symbols = {name: int(address, 16) for address, name in
               re.findall(r"^([0-9a-f]+) . ([\w:]+)$", nm, re.M)}
    if not (symbols["_start"] == 0x80200000
            and symbols["boot_stack_top"] - symbols["boot_stack_lower_bound"] == 65536
            and symbols["boot_stack_top"] <= symbols["sbss"] < symbols["ebss"] <= 0x88000000
            and symbols["strampoline"] == symbols["__alltraps"]
            and symbols["strampoline"] % 4096 == 0
            and 0 < symbols["__restore"] - symbols["strampoline"] < 4096):
        raise SystemExit("Invalid entry, stack, BSS or trampoline layout")
    return symbols


def qemu_command(image):
    return ["qemu-system-riscv64", "-machine", "virt", "-nographic",
            "-bios", "../bootloader/rustsbi-qemu.bin",
            "-device", f"loader,file={image},addr=0x80200000"]


def workload(kernel, apps, level):
    subprocess.run(["cargo", "build", "--quiet", "--release"], cwd=kernel,
                   env=dict(os.environ, LOG=level), check=True)
    subprocess.run(["rust-objcopy", "--binary-architecture=riscv64", ELF, "--strip-all",
                    "-O", "binary", IMAGE], cwd=kernel, check=True)
    syms = kernel_symbols(kernel)
    blob = (kernel / IMAGE).read_bytes()
    table = syms["_num_app"] - syms["_start"]
    bounds = struct.unpack_from(f"<{len(apps) + 2}Q", blob, table)
    if bounds[0] != len(apps):
        raise SystemExit("Stale application table")
    for i, app in enumerate(apps):
        start = syms[f"app_{i}_start"]
        stop = syms[f"app_{i}_end"]
        if not (bounds[i + 1] == start < stop <= bounds[i + 2] and
                blob[start-syms["_start"]:stop-syms["_start"]] == app.read_bytes()):
            raise SystemExit(f"Bad embedded ELF for {app.name}")
    result = subprocess.run(qemu_command(IMAGE) + ["-d", "int"], cwd=kernel,
                            capture_output=True, check=True, timeout=45)
    log = result.stdout.decode().replace("\r", "")
    log = log[log.index("[kernel] Hello, world!"):]
    reports = re.findall(r"^\[kernel\] Panicked at \S+:\d+ (.*)$", log, re.M)
    if reports != [COMPLETE] or log.lower().count("panicked") != 1 or "fail!" in log:
        raise SystemExit(f"{kernel.name} unexpected termination\n{log[-1200:]}")
    expected = ["remap_test passed!", f"num_app = {len(apps)}", "Test sbrk almost OK!"]
    if any(p.stem == "ch4_trace1" for p in apps):
        expected += ["Test trace_1 OK!", "Test 04_1 OK!", "Test 04_4 test OK!",
                     "Test 04_5 ummap OK!", "Test 04_6 ummap2 OK!"]
    if any(line not in log.splitlines() for line in expected):
        raise SystemExit(f"{kernel.name} missing test output\n{log[-1400:]}")
    # Timer interleavings, durations and polling counts depend on the host.
    # Compare the per-test markers, faulting user PCs and fault addresses.
    markers = Counter(re.findall(r"^Test [^\n]+(?:OK!|passed!)$", log, re.M))
    faults = Counter(re.findall(r"^\[kernel\] (?:PageFault|IllegalInstruction).*", log, re.M))
    exceptions = Counter((int(pc, 16), kind) for pc, kind in
                         re.findall(r"epc:0x([a-f0-9]+), .*?desc=(\w+)", result.stderr.decode())
                         if int(pc, 16) < 0x4000000000 and
                         kind in {"illegal_instruction", "load_page_fault", "store_page_fault"})
    if "bad addr = 0xc000" not in log or not exceptions:
        raise SystemExit("Expected a user fault after heap shrink")
    if level and "[TRACE]" not in log:
        raise SystemExit("Expected TRACE logs")
    return markers, faults, exceptions


def cross_page(candidate, user):
    """The private user checkout is disposable. Never write to ROOT/user."""
    shutil.copy(ROOT / "verification/rv64_buffer.rs", user / "src/bin/rv64_buffer.rs")
    subprocess.run(["cargo", "build", "--quiet", "--release", "--bin", "rv64_buffer"],
                   cwd=user, check=True)
    folder = user / "build/elf"
    shutil.rmtree(folder)
    folder.mkdir()
    shutil.copy(user / ELF.parent / "rv64_buffer", folder / "rv64_buffer.elf")
    subprocess.run(["cargo", "build", "--quiet", "--release"], cwd=candidate,
                   env=dict(os.environ, LOG=""), check=True)
    subprocess.run(["rust-objcopy", "--binary-architecture=riscv64", ELF, "--strip-all",
                    "-O", "binary", IMAGE], cwd=candidate, check=True)
    result = subprocess.run(qemu_command(IMAGE), cwd=candidate, check=True,
                            timeout=30, capture_output=True)
    log = result.stdout.decode().replace("\r", "")
    if ("Test ch4 cross-page buffer OK!" not in log or COMPLETE not in log
            or "PageFault" in log or log.lower().count("panicked") != 1):
        raise SystemExit(f"Cross-page regression failed\n{log[-1000:]}")
    print("RV64 cross-page writeback, denial, self-yield and frame reuse passed")


def main():
    os.environ["CARGO_TARGET_DIR"] = "target"
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp)
        shutil.copy(ROOT / "rust-toolchain.toml", work)
        (work / "bootloader").symlink_to(ROOT / "bootloader")
        branch = next((b for b in ("ch4", "origin/ch4") if not subprocess.run(
            ["git", "rev-parse", "--quiet", "--verify", b], cwd=ROOT,
            stdout=subprocess.DEVNULL).returncode), None)
        if not branch:
            raise SystemExit("Differential test needs a local ch4 or origin/ch4")
        archive = subprocess.check_output(["git", "archive", f"{branch}:os"], cwd=ROOT)
        reference = work / "ch4"
        reference.mkdir()
        subprocess.run(["tar", "-x", "-C", reference], input=archive, check=True)
        ignore = shutil.ignore_patterns(".git", "target", "build", "link_app.S")
        candidate = shutil.copytree(OS, work / "ch4-rattle", ignore=ignore)
        user = shutil.copytree(ROOT / "user", work / "user", ignore=ignore)
        for base, total in ((4, 8), (1, 11), (2, 21)):
            subprocess.run(["make", "--quiet", "build", "CHAPTER=4", "TEST=4", f"BASE={base}"],
                           env=dict(os.environ, MAKEFLAGS=""), cwd=user, check=True)
            apps = sorted((user / "build/elf").glob("*.elf"))
            if len(apps) != total:
                raise SystemExit(f"Expected {total} apps, got {len(apps)}")
            for level in (("", "TRACE") if base == 4 else ("",)):
                expected = workload(reference, apps, level)
                actual = workload(candidate, apps, level)
                if expected != actual:
                    raise SystemExit(f"ch4 mismatch\n{expected}\n{actual}")
                print(f"Matched ch4 for {total} tasks, LOG={level or 'off'}", flush=True)

        cross_page(candidate, user)


if __name__ == "__main__":
    main()
