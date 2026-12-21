"""Run the same ELF images through two independent, persistent RV64 shells."""

from concurrent.futures import ThreadPoolExecutor
import os
from pathlib import Path
import re
import selectors
import shutil
import struct
import subprocess
import tempfile
import time

ROOT = Path(__file__).resolve().parents[1]
OS = ROOT / "os"
ELF = Path("target/riscv64gc-unknown-none-elf/release/os")
IMAGE = ELF.with_suffix(".bin")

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


def build(kernel, apps):
    subprocess.run(["cargo", "build", "--quiet", "--release"], cwd=kernel,
                   env=dict(os.environ, LOG=""), check=True)
    subprocess.run(["rust-objcopy", "--binary-architecture=riscv64", ELF, "--strip-all",
                    "-O", "binary", IMAGE], cwd=kernel, check=True)
    syms = kernel_symbols(kernel)
    blob = (kernel / IMAGE).read_bytes()
    table = syms["_num_app"] - syms["_start"]
    bounds = struct.unpack_from(f"<{len(apps) + 2}Q", blob, table)
    names = b"".join(app.stem.encode() + b"\0" for app in apps)
    if bounds[0] != len(apps) or not blob.startswith(names, syms["_app_names"] - syms["_start"]):
        raise SystemExit(f"{kernel.name} stale application directory")
    for i, app in enumerate(apps):
        start = syms[f"app_{i}_start"]
        stop = syms[f"app_{i}_end"]
        if not (bounds[i + 1] == start < stop <= bounds[i + 2] and
                blob[start-syms["_start"]:stop-syms["_start"]] == app.read_bytes()):
            raise SystemExit(f"{kernel.name} bad embedded ELF for {app.name}")


def session(kernel, tests):
    records = {}
    reaped = 0
    with subprocess.Popen(qemu_command(IMAGE), cwd=kernel, stdin=subprocess.PIPE,
                          stdout=subprocess.PIPE, stderr=subprocess.STDOUT) as guest, \
            selectors.DefaultSelector() as events:
        events.register(guest.stdout, selectors.EVENT_READ)
        try:
            for name, expected, markers in tests:
                if name:
                    guest.stdin.write(name.encode() + b"\r")
                    guest.stdin.flush()
                deadline = time.monotonic() + 60
                data = bytearray()
                while b">> " not in data:
                    if not events.select(max(0, deadline - time.monotonic())):
                        break
                    chunk = os.read(guest.stdout.fileno(), 16384)
                    if not chunk:
                        break
                    data.extend(chunk)
                    if b"panicked" in data[-2000:].lower():
                        break
                log = data.decode(errors="replace").replace("\r", "").replace("\0", "")
                result = re.findall(r"Shell: Process (\d+) exited with code (-?\d+)", log)
                codes = [int(code) for _, code in result]
                if (codes != expected or ">> " not in log or "panicked" in log.lower()
                        or any(marker not in log for marker in markers)):
                    raise SystemExit(f"{kernel.name} failed at {name or 'boot'}\n{log[-1800:]}")
                reaped += log.count("[initproc] Released a zombie process")
                if name == "ch5b_forktree":
                    # Children can still be reaped after the root returns.
                    if len(re.findall(r"pid\d+: [01]*\n", log)) != 31:
                        raise SystemExit("Incomplete depth-four fork tree")
                if name in ("ch5_stride", "ch5_usertest"):
                    priorities = sorted(map(int, re.findall(r"priority = (\d+),", log)))
                    if priorities != list(range(5, 11)):
                        raise SystemExit(f"Missing stride child: {priorities}")
                if name == "rv64_process":
                    reports = re.findall(r"image pid=(\d+) heap=(0x[0-9a-f]+)", log)
                    caller = re.search(r"caller heap=(0x[0-9a-f]+)", log)
                    if (len(reports) != 2 or not caller or reports[0][1] != reports[1][1]
                            or int(reports[0][1], 16) <= int(caller[1], 16) + 3 * 4096
                            or reports[1][0] != result[0][0] or reports[0][0] == reports[1][0]):
                        raise SystemExit(f"exec inherited a stale break or changed PID\n{log}")
                # Check each nested process, including deliberate page faults.
                outcomes = sorted(re.findall(
                    r"Usertests: Test (\w+) in Process \d+ exited with code (-?\d+)", log))
                if name.endswith("_usertest"):
                    faults = {"ch4b_sbrk"} if name == "ch5b_usertest" else {"ch4_mmap1", "ch4_mmap2"}
                    count = 11 if name == "ch5b_usertest" else 19
                    if (len(outcomes) != count or {t for t, c in outcomes if c == "-2"} != faults
                            or any(c not in ("0", "-2") for t, c in outcomes)):
                        raise SystemExit(f"{kernel.name}: unexpected exit statuses {outcomes}")
                records[name] = codes, outcomes
        finally:
            # Reaching the shell again is success. Only PID zero exiting would
            # take the completion panic, so shut down the emulator ourselves.
            if guest.poll() is None:
                guest.terminate()
                try:
                    guest.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    guest.kill()
    if "ch5b_forktree" in records and reaped != 30:
        raise SystemExit(f"initproc reaped {reaped} of 30 orphaned descendants")
    return records


BOOT = ("", [], ["remap_test passed!", "after initproc!", "Rust user shell"])
BASIC = [
    BOOT,
    ("ch5b_forktest_simple", [0], ["exit code = 100"]),
    ("ch5b_exit", [0], ["exit pass."]),
    ("ch5b_usertest", [0], ["Basic usertests passed!", "forktest pass."]),
    ("ch5b_forktest2", [0], ["forktest2 test passed!"]),
    ("ch5b_forktree", [0], ["[initproc] Released a zombie process"]),
    ("missing_image", [-4], ["Error when executing!"]),
    ("ch2b_hello_world", [0], ["Hello, world from user mode program!"]),
]
EXTENDED = [
    BOOT,
    ("ch5_spawn1", [0], ["Test wait OK!", "Test waitpid OK!"]),
    ("ch5_setprio", [0], ["Test set_priority OK!"]),
    ("ch5_getpid", [0], ["Test getpid OK!"]),
    ("ch5_stride", [0], []),
    ("ch5_usertest", [0], ["ch5 Usertests passed!", "Test spawn0 OK!"]),
]


def main():
    os.environ["CARGO_TARGET_DIR"] = "target"
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp)
        shutil.copy(ROOT / "rust-toolchain.toml", work)
        (work / "bootloader").symlink_to(ROOT / "bootloader")
        branch = next((b for b in ("ch5", "origin/ch5") if not subprocess.run(
            ["git", "rev-parse", "--quiet", "--verify", b], cwd=ROOT,
            stdout=subprocess.DEVNULL).returncode), None)
        if not branch:
            raise SystemExit("Differential test needs a local ch5 or origin/ch5")
        archive = subprocess.check_output(["git", "archive", f"{branch}:os"], cwd=ROOT)
        reference = work / "ch5"
        reference.mkdir()
        subprocess.run(["tar", "-x", "-C", reference], input=archive, check=True)
        ignore = shutil.ignore_patterns(".git", "target", "build", "link_app.S")
        candidate = shutil.copytree(OS, work / "ch5-rattle", ignore=ignore)
        user = shutil.copytree(ROOT / "user", work / "user", ignore=ignore)
        for base, total, tests in ((1, 19, BASIC), (2, 43, EXTENDED)):
            subprocess.run(["make", "--quiet", "build", "CHAPTER=5", "TEST=5", f"BASE={base}"],
                           env=dict(os.environ, MAKEFLAGS=""), cwd=user, check=True)
            apps = sorted((user / "build/elf").glob("*.elf"))
            if len(apps) != total:
                raise SystemExit(f"Expected {total} apps, got {len(apps)}")
            # Serialize Cargo's shared cache updates. Only the guests run in parallel.
            for kernel in (reference, candidate):
                build(kernel, apps)
            with ThreadPoolExecutor(max_workers=2) as pool:
                jobs = [pool.submit(session, kernel, tests) for kernel in (reference, candidate)]
                if jobs[0].result() != jobs[1].result():
                    raise SystemExit("Shell exit codes differ from ch5")
            print(f"Matched ch5 for {total} ELFs, {len(tests)-1} shell commands", flush=True)

        # The checked error paths and exec correction deliberately extend ch5.
        for name in ("rv64_process", "rv64_image"):
            shutil.copy(ROOT / f"verification/{name}.rs", user / f"src/bin/{name}.rs")
            subprocess.run(["cargo", "build", "--quiet", "--release", "--bin", name],
                           cwd=user, check=True)
            shutil.copy(user / ELF.parent / name, user / f"build/elf/{name}.elf")
        build(candidate, sorted((user / "build/elf").glob("*.elf")))
        session(candidate, [BOOT, ("rv64_process", [0], ["界\n", "isolated fork, wait retry and PID reuse OK"])])
        print("RV64 fork isolation, PID reuse, wait retry, cross-page name/status and exec heap passed")


if __name__ == "__main__":
    main()
