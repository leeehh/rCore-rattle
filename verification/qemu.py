"""Compare ch6 and ch6-rattle on private clones of the same easy-fs images."""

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
IGNORE = shutil.ignore_patterns(".git", "target", "build", "link_app.S")
BLOCK = 512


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
    subprocess.run(["make", "--quiet", "build", "CHAPTER=6", "TEST=6", f"BASE={base}"],
                   cwd=work / "user", check=True, stdout=subprocess.DEVNULL,
                   env=dict(os.environ, MAKEFLAGS="", CARGO_TERM_QUIET="true",
                            CARGO_TARGET_DIR="target"))
    return pack(work)


def bitmaps(disk):
    with disk.open("rb") as image:
        magic, total, ib, inodes, db, data = struct.unpack("<6I", image.read(24))
        if (magic != 0x3b800001 or total != 1 + ib + inodes + db + data
                or not ib or not db or total * BLOCK != disk.stat().st_size):
            raise SystemExit("Invalid easy-fs superblock")
        image.seek(BLOCK)
        inode_bits = image.read(ib * BLOCK)
        image.seek((1 + ib + inodes) * BLOCK)
        return inode_bits, image.read(db * BLOCK)


def session(kernel, disk, tests, directory):
    apps = sorted(p.stem for p in directory.glob("*.rs"))
    records = []
    with subprocess.Popen(qemu_command(IMAGE, disk), cwd=kernel, stdin=subprocess.PIPE,
                          stdout=subprocess.PIPE, stderr=subprocess.STDOUT) as guest, \
            selectors.DefaultSelector() as events:
        events.register(guest.stdout, selectors.EVENT_READ)
        try:
            for name, expected, markers in tests:
                if name == "rv64_files":
                    before = bitmaps(disk)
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
                    raise SystemExit(f"{kernel.parent.name} failed at {name or 'boot'}\n{log[-1800:]}")
                if not name:
                    listing = re.search(r"/\*+ APPS \*+\n(.*?)\n\*+/", log, re.S)
                    if not listing or sorted(listing[1].splitlines()) != apps:
                        raise SystemExit(f"{kernel.parent.name}: wrong root directory\n{log[-1800:]}")
                if name == "rv64_files" and bitmaps(disk) != before:
                    raise SystemExit("rv64_files leaked or modified inode/data allocation bits")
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
                    source = (directory / f"{name}.rs").read_text()
                    children = re.findall(r'"(ch\w+)\\0"', source)
                    faults = {"ch4b_sbrk", "ch4_mmap1", "ch4_mmap2"}
                    wanted = sorted((t, "-2" if t in faults else "0") for t in children)
                    if len(children) != (13 if name == "ch6b_usertest" else 27) or outcomes != wanted:
                        raise SystemExit(f"{kernel.parent.name}: unexpected exit statuses {outcomes}")
                records.append((name, codes, outcomes))
        finally:
            # Reaching the shell again is success. Only PID zero exiting would
            # take the completion panic, so shut down the emulator ourselves.
            if guest.poll() is None:
                guest.terminate()
                try:
                    guest.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    guest.kill()
    return records


BOOT = ("", [], ["remap_test passed!", "ch6b_initproc", "Rust user shell"])
BASIC = [
    BOOT,
    ("ch6b_filetest_simple", [0], ["file_test passed!"]),
    ("ch6b_cat", [0], ["Hello, world!"]),
    ("ch6b_usertest", [0], ["Basic usertests passed!", "forktest pass."]),
    ("missing_image", [-4], ["Error when executing!"]),
    ("ch2b_hello_world", [0], ["Hello, world from user mode program!"]),
]
EXTENDED = [
    BOOT,
    ("ch6_file0", [0], ["Test file0 OK!"]),
    ("ch6_file0", [0], ["Test file0 OK!"]),
    ("ch6_file1", [0], ["Test fstat OK!"]),
    ("ch6_file2", [0], ["Test link OK!"]),
    ("ch6_file3", [0], ["test iteration 9", "Test mass open/unlink OK!"]),
    ("ch6_usertest", [0], ["ch6 Usertests passed!", "Test spawn0 OK!"]),
    ("ch6b_cat", [0], ["Hello, world!"]),
]
EXTRA = [
    BOOT,
    ("rv64_process", [0], ["界\n", "isolated fork, wait retry and PID reuse OK"]),
    ("rv64_files", [0], ["RV64 files, offsets, generations, buffers and 284 blocks OK"]),
]


def main():
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp)
        candidate, reference = work / "ch6-rattle", work / "ch6"
        candidate.mkdir()
        reference.mkdir()
        branch = next((b for b in ("ch6", "origin/ch6") if not subprocess.run(
            ["git", "rev-parse", "--quiet", "--verify", b], cwd=ROOT,
            stdout=subprocess.DEVNULL).returncode), None)
        if not branch:
            raise SystemExit("Differential test needs a local ch6 or origin/ch6")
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
        for base, total, tests in ((1, 24, BASIC), (2, 53, EXTENDED)):
            disk = package(candidate, base)
            apps = list(directory.glob("*.rs"))
            if len(apps) != total:
                raise SystemExit(f"Expected {total} apps, got {len(apps)}")
            # Each kernel gets a fresh writable clone of the same packed image.
            with ThreadPoolExecutor(max_workers=2) as pool:
                jobs = [pool.submit(session, tree / "os", shutil.copyfile(disk, tree / "fs.img"),
                                    tests, directory) for tree in trees]
                if jobs[0].result() != jobs[1].result():
                    raise SystemExit("Shell or nested exit codes differ from ch6")
            print(f"Matched ch6 for {total} ELFs, {len(tests)-1} shell commands", flush=True)

        # Feed the probes to the same packer without touching the external user tree.
        args = ["cargo", "build", "--quiet", "--release"]
        for name in ("rv64_process", "rv64_image", "rv64_files", "rv64_child"):
            src = ROOT / f"verification/{name}.rs"
            shutil.copy(src, user / "src/bin")
            shutil.copy(src, directory)
            args.extend(["--bin", name])
        subprocess.run(args, cwd=user, env=dict(os.environ, CARGO_TARGET_DIR="target"), check=True)
        session(candidate / "os", pack(candidate), EXTRA, directory)
        print("RV64 process and file probes passed, inode and data bitmaps restored")


if __name__ == "__main__":
    main()
