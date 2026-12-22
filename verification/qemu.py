"""Compare ch8 and ch8-rattle on private clones of the same easy-fs images."""

import argparse
from concurrent.futures import ThreadPoolExecutor
import os
from pathlib import Path
import re
import selectors
import shutil
import subprocess
import tempfile
import time

ROOT = Path(__file__).resolve().parents[1]
OS = ROOT / "os"
ELF = Path("target/riscv64gc-unknown-none-elf/release/os")
IMAGE = ELF.with_suffix(".bin")
IGNORE = shutil.ignore_patterns(".git", "target", "build", "link_app.S")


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


def qemu_command(image, disk):
    return ["qemu-system-riscv64", "-machine", "virt", "-nographic",
            "-bios", "../bootloader/rustsbi-qemu.bin",
            "-device", f"loader,file={image},addr=0x80200000",
            "-drive", f"file={disk},if=none,format=raw,id=x0",
            "-device", "virtio-blk-device,drive=x0,bus=virtio-mmio-bus.0"]


def build(kernel):
    subprocess.run(["cargo", "build", "--quiet", "--release"], cwd=kernel,
                   env=dict(os.environ, LOG="", CARGO_TARGET_DIR="target"), check=True)
    subprocess.run(["rust-objcopy", "--binary-architecture=riscv64", ELF, "--strip-all",
                    "-O", "binary", IMAGE], cwd=kernel, check=True)
    kernel_symbols(kernel)


def prepare_apps(work):
    shutil.copy(ROOT / "rust-toolchain.toml", work)
    for name in ("user", "easy-fs", "easy-fs-fuse"):
        shutil.copytree(ROOT / name, work / name, ignore=IGNORE)


def pack(work):
    directory = work / "user" / ELF.parent
    disk = directory / "fs.img"
    disk.unlink(missing_ok=True)
    subprocess.run(["cargo", "run", "--quiet", "--release", "--", "-s",
                    "../user/build/app/", "-t", f"{directory}/"],
                   cwd=work / "easy-fs-fuse", check=True, stdout=subprocess.DEVNULL,
                   env=dict(os.environ, CARGO_TARGET_DIR="target"))
    return disk


def package(work, base):
    subprocess.run(["make", "--quiet", "build", "CHAPTER=8", "TEST=8", f"BASE={base}"],
                   cwd=work / "user", check=True, stdout=subprocess.DEVNULL,
                   env=dict(os.environ, MAKEFLAGS="", CARGO_TERM_QUIET="true",
                            CARGO_TARGET_DIR="target"))
    return pack(work)


def session(kernel, disk, tests, directory, timeout=60):
    apps = sorted(p.stem for p in directory.glob("*.rs"))
    records = []
    with subprocess.Popen(qemu_command(IMAGE, disk), cwd=kernel, stdin=subprocess.PIPE,
                          stdout=subprocess.PIPE, stderr=subprocess.STDOUT) as guest, \
            selectors.DefaultSelector() as events:
        events.register(guest.stdout, selectors.EVENT_READ)
        try:
            for name, expected, markers in tests:
                if name:
                    guest.stdin.write(name.encode() + b"\r")
                    guest.stdin.flush()
                deadline = time.monotonic() + timeout
                data = bytearray()
                while b">> " not in data:
                    if not events.select(max(0, deadline - time.monotonic())):
                        break
                    chunk = os.read(guest.stdout.fileno(), 16384)
                    if not chunk:
                        break
                    data.extend(chunk)
                    if b"panicked" in data[-2000:].lower() and b"\n" in data.lower().rsplit(b"panicked", 1)[1]:
                        break
                log = data.decode(errors="replace").replace("\r", "").replace("\0", "")
                result = re.findall(r"Shell: Process (\d+) exited with code (-?\d+)", log)
                codes = [int(code) for _, code in result]
                if (codes != expected or ">> " not in log or "panicked" in log.lower() or "unexpected stale wake" in log
                        or any(marker not in log for marker in markers)):
                    raise SystemExit(f"{kernel.parent.name} failed at {name or 'boot'}\n{log[-1800:]}")
                if not name:
                    listing = re.search(r"/\*+ APPS \*+\n(.*?)\n\*+/", log, re.S)
                    if not listing or sorted(listing[1].splitlines()) != apps:
                        raise SystemExit(f"{kernel.parent.name}: wrong root directory\n{log[-1800:]}")
                outcomes = sorted(re.findall(
                    r"Usertests: Test (\w+) in Process \d+ exited with code (-?\d+)", log))
                if name.endswith("_usertest"):
                    source = (directory / f"{name}.rs").read_text()
                    children = re.findall(r'"(ch\w+)\\0"', source)
                    wanted = sorted((t, "0") for t in children)
                    counts = {"ch8b_usertest": 20, "ch8_usertest": 23}
                    if len(children) != counts[name] or outcomes != wanted:
                        raise SystemExit(f"{kernel.parent.name}: unexpected exit statuses {outcomes}")
                if name == "ch8b_mpsc_sem":
                    values = re.findall(r"(?<![a-zA-Z0-9_])[0-3](?= )", log.split("mpsc_sem passed!")[0])
                    if sorted(values) != sorted("0123" * 100):
                        raise SystemExit(f"Lost or duplicated a producer value: {len(values)}")
                if name == "ch8b_sync_sem" and log.index("First work") > log.index("Second can work"):
                    raise SystemExit("Semaphore waiter resumed before up")
                if name == "ch7b_run_pipe_test":
                    # The user driver ignores wait status. Inspect every child,
                    # including both byte sums, before accepting its iteration.
                    chunks = re.split(r"^Iter (\d+) OK\.$", log, flags=re.M)
                    if len(chunks) != 2001:
                        raise SystemExit(f"Expected 1000 iterations, got {len(chunks)//2}")
                    for i in range(1000):
                        child, number = chunks[2*i:2*i+2]
                        parent = re.findall(r"sum = (\d+)\(parent\)", child)
                        received = re.findall(r"sum = (\d+)\(child\)", child)
                        if (int(number) != i or child.count("pipe_large_test passed!") != 1
                                or len(parent) != 1 or parent != received):
                            raise SystemExit(f"Pipe iteration {i} failed\n{child[-600:]}")
                if name == "ch7b_pipe_large_test":
                    sums = re.findall(r"sum = (\d+)\((?:parent|child)\)", log)
                    if len(sums) != 2 or sums[0] != sums[1]:
                        raise SystemExit(f"Pipe data mismatch\n{log}")
                if " > " in name and "Hello, world" in log:
                    raise SystemExit(f"Redirected output leaked to the terminal\n{log}")
                records.append((name, codes, outcomes))
        finally:
            # Reaching the shell again is success. Only PID zero exiting would
            # request board shutdown, so stop the interactive shell here.
            if guest.poll() is None:
                guest.terminate()
                try:
                    guest.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    guest.kill()
    return records


BOOT = ("", [], ["remap_test passed!", "ch8b_initproc", "Rust user shell"])
THREADS = [
    ("ch8b_threads", [0], ["threads test passed!"]),
    ("ch8b_threads_arg", [0], ["threads with arg test passed!",
                               *[f"thread#{i} exited with code {i}" for i in (1,2,3)]]),
    ("ch8b_sync_sem", [0], ["First work", "Second can work", "sync_sem passed!"]),
    ("ch8b_mpsc_sem", [0], ["mpsc_sem passed!"]),
    ("ch8b_test_condvar", [0], ["A is 1, Second can work now", "test_condvar passed!"]),
    ("ch8b_race_adder_mutex_spin", [0], ["race adder using spin mutex test passed!"]),
    ("ch8b_phil_din_mutex", [0], ["philosopher dining problem with mutex test passed!"]),
]
BASIC = [
    BOOT,
    ("ch6b_filetest_simple", [0], ["file_test passed!"]),
    ("ch2b_hello_world > audit8", [0], []),
    ("ch7b_cat audit8", [0], ["Hello, world from user mode program!"]),
    ("ch7b_pipe_large_test", [0], ["pipe_large_test passed!"]),
    *THREADS,
    ("ch8b_usertest", [0], ["Basic usertests passed!"]),
]
EXTENDED = [
    BOOT,
    ("ch8_deadlock_mutex1", [0], ["deadlock test mutex 1 OK!"]),
    ("ch8_deadlock_sem1", [0], ["Deadlock detected.", "deadlock test semaphore 1 OK!"]),
    ("ch8_deadlock_sem2", [0], ["deadlock test semaphore 2 OK!"]),
    ("ch8_usertest", [0], ["ch8 Usertests passed!"]),
]
EXTRA = [
    BOOT,
    ("ch6b_filetest_simple", [0], ["file_test passed!"]),
    ("rv64_ipc abc def < filea", [0], ["RV64 argv, stdin, pipe, dup and EOF OK"]),
    ("rv64_sync", [0], ["RV64 synchronization and detection OK"]),
    ("rv64_hold", [0], ["inflight writer preserved"]),
    ("rv64_threads", [0], ["RV64 thread slots, sleep and cancellation OK"]),
]


def add_probes(work, names):
    user = work / "user"
    args = ["cargo", "build", "--quiet", "--release"]
    for name in names:
        src = ROOT / f"verification/{name}.rs"
        shutil.copy(src, user / "src/bin")
        shutil.copy(src, user / "build/app")
        args.extend(["--bin", name])
    subprocess.run(args, cwd=user, env=dict(os.environ, CARGO_TARGET_DIR="target"), check=True)
    return pack(work)


def main():
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp)
        candidate, reference = work / "ch8-rattle", work / "ch8"
        candidate.mkdir()
        reference.mkdir()
        branch = next((b for b in ("ch8", "origin/ch8") if not subprocess.run(
            ["git", "rev-parse", "--quiet", "--verify", b], cwd=ROOT,
            stdout=subprocess.DEVNULL).returncode), None)
        if not branch:
            raise SystemExit("Differential test needs a local ch8 or origin/ch8")
        archive = subprocess.check_output(
            ["git", "archive", branch, "os", "easy-fs", "rust-toolchain.toml"], cwd=ROOT)
        subprocess.run(["tar", "-x", "-C", reference], input=archive, check=True)
        shutil.copytree(OS, candidate / "os", ignore=IGNORE)
        prepare_apps(candidate)
        trees = (reference, candidate)
        for tree in trees:
            (tree / "bootloader").symlink_to(ROOT / "bootloader")
            build(tree / "os")

        user = candidate / "user"
        directory = user / "build/app"
        for base, total, tests in ((1, 50, BASIC), (2, 84, EXTENDED)):
            disk = package(candidate, base)
            apps = list(directory.glob("*.rs"))
            if len(apps) != total:
                raise SystemExit(f"Expected {total} apps, got {len(apps)}")
            # Each kernel gets a fresh writable clone of the same packed image.
            with ThreadPoolExecutor(max_workers=2) as pool:
                jobs = [pool.submit(session, tree / "os", shutil.copyfile(disk, tree / "fs.img"),
                                    tests, directory) for tree in trees]
                if jobs[0].result() != jobs[1].result():
                    raise SystemExit("Shell or nested exit codes differ from ch8")
            print(f"Matched ch8 for {total} ELFs, {len(tests)-1} shell commands", flush=True)

        # Feed the probes to the same packer without touching the external user tree.
        disk = add_probes(candidate, ("rv64_ipc", "rv64_sync", "rv64_threads", "rv64_hold"))
        results = [session(tree / "os", shutil.copyfile(disk, tree / "fs.img"), EXTRA, directory)
                   for tree in trees]
        if results[0] != results[1]:
            raise SystemExit("Different RV64 probe results")
        print("Matched ch8 IPC, synchronization, thread slots and timer probes", flush=True)
        # Reference stacks can retain a process or a writer when abandoned.
        session(candidate / "os", disk, [
            BOOT,
            ("rv64_threads blocked", [0], ["RV64 blocked process reaped"]),
            ("rv64_hold cancel", [0], ["cancelled writer released and pipe drained"]),
        ], directory)
        print("Blocked worker teardown, parent collection and cancelled writer EOF passed")


def pipe_stress():
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp)
        prepare_apps(work)
        disk = package(work, 1)
        tests = [BOOT, ("ch7b_run_pipe_test", [0], ["Iter 999 OK."])]
        session(OS, disk, tests, work / "user/build/app", timeout=600)
        print("1000 pipe transfers passed with matching parent and child sums")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--pipe-stress", action="store_true")
    if parser.parse_args().pipe_stress:
        pipe_stress()
    else:
        main()
