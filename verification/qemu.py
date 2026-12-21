"""Boot the local ch3 reference and working kernel with identical user binaries."""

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
COMPLETE = "All applications completed!"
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


def qemu_command(image):
    return ["qemu-system-riscv64", "-machine", "virt", "-nographic",
            "-bios", "../bootloader/rustsbi-qemu.bin",
            "-device", f"loader,file={image},addr=0x80200000"]


def objcopy(directory, source, output):
    subprocess.run(["rust-objcopy", "--binary-architecture=riscv64", source,
                    "--strip-all", "-O", "binary", output], cwd=directory, check=True)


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
    for i, app in enumerate(apps):
        start, end = symbols[f"app_{i}_start"], symbols[f"app_{i}_end"]
        if (not symbols["sdata"] <= start < end <= symbols["edata"]
                or end != boundaries[i + 1] or image[start - base:end - base] != app.read_bytes()):
            raise SystemExit(f"{kernel.name}: app_{i} does not match {app.name}")
    users, stacks = symbols["user_stacks"], symbols["kernel_stacks"]
    if not (symbols["sbss"] <= users and users % 4096 == 0
            and users + 65536 == stacks and stacks + 131072 == symbols["ebss"]
            and symbols["__alltraps"] % 4 == 0):
        raise SystemExit("Invalid stack layout or stvec alignment")
    return "\n".join(lines) + "\n"


def boot(kernel, level="", trace=True, panic=COMPLETE):
    apps = sorted((kernel.parent / "user/build/bin").glob("*.bin"))
    subprocess.run(["cargo", "build", "--quiet", "--release"], cwd=kernel,
                   env=dict(os.environ, LOG=level), check=True)
    objcopy(kernel, ELF, IMAGE)
    cmd = qemu_command(IMAGE)
    if trace:
        cmd.extend(["-d", "int"])
    result = subprocess.run(cmd, cwd=kernel, check=True, timeout=25, capture_output=True)
    log = result.stdout.decode().replace("\r", "")
    log = log[log.index("[kernel] Hello, world!"):]
    if kernel.name != "ch3" and not log.startswith(expected_prefix(kernel, level, apps)):
        raise SystemExit(f"Invalid boot log for {level}\n{log[:700]}")
    # SRST can leave a partial ANSI escape on the serial line. Match the
    # complete diagnostic, still rejecting any extra kernel or user panic.
    reports = re.findall(r"^\[kernel\] Panicked at \S+:\d+ (.*)$", log, re.M)
    if reports != [panic] or log.lower().count("panicked") != 1:
        raise SystemExit(f"{kernel.name}: unexpected termination\n{log[-1200:]}")
    events = [(int(pc, 16), kind) for pc, kind in
              re.findall(r"epc:0x([a-f0-9]+), .*?desc=(\w+)", result.stderr.decode())
              if 0x80400000 <= int(pc, 16) < 0x80600000]
    return log, events


def workload(kernel, level, extended):
    # Compare each application's results. Global interleaving and clock samples vary.
    out, events = boot(kernel, level, trace=not extended)
    expected = [HELLO, "PageFault in application, bad addr = 0x0",
                "Test write A OK!", "Test write B OK!", "Test write C OK!"]
    for p, count in ((3, 200000), (5, 140000), (7, 160000)):
        expected += [f"Test power_{p} OK!", f"{p}^{count} = {pow(p, count, 998244353)}(MOD 998244353)"]
        progress = re.findall(rf"power_{p} \[(\d+)/{count}\]", out)
        if list(map(int, progress)) != list(range(10000, count + 1, 10000)):
            raise SystemExit(f"Bad power_{p} progress: {progress}")
    for c in "ABC":
        if re.findall(rf"{c * 10} \[(\d)/5\]", out) != list("12345"):
            raise SystemExit(f"Missing or unordered yield output for {c}")
    if extended:
        expected += ["Test sleep OK!", "Test sleep1 passed!", "Test trace OK!",
                     "string from task trace test"]
        delta = re.search(r"delta = (\d+)ms!", out)
        if not delta or int(delta[1]) < 100:
            raise SystemExit(f"Invalid sleep interval\n{out}")
    if (any(out.count(line) != 1 for line in expected)
            or out.count("IllegalInstruction in application") != 2
            or out.count("kernel killed it.") != 3
            or out.count("kernel: sys_yield") != (15 if level else 0)
            or out.count("Application exited with code 0") != (7 if level else 0)):
        raise SystemExit(f"{kernel.name}: unexpected application results\n{out}")
    # For the basic workload compare exact, ordered trap sites within each slot.
    paths = [[] for _ in range(10)]
    for pc, kind in events:
        if kind != "s_timer":
            paths[(pc - 0x80400000) // 0x20000].append((pc, kind))
    if not extended:
        for i, path in enumerate(paths):
            wanted = ["fault_store", "illegal_instruction", "illegal_instruction"]
            if not path or (i < 3 and [k for _, k in path] != [wanted[i]]) or (
                    i >= 3 and any(k != "user_ecall" for _, k in path)):
                raise SystemExit(f"Unexpected trap sites for task {i}: {path}")
    return paths


def reject(kernel, reason):
    result = subprocess.run(["cargo", "build", "--quiet", "--release"], cwd=kernel,
                            capture_output=True, text=True)
    if not result.returncode or reason not in result.stderr:
        raise SystemExit(f"Expected build failure: {reason}\n{result.stderr}")


def fixture(user, index, words, *, bss=0, entry=None):
    """Minimal single-segment RV64 task with a matching flat image."""
    data = struct.pack(f"<{len(words)}I", *words)
    base = 0x80400000 + index * 0x20000
    elf = struct.pack("<16sHHIQQQIHHHHHH", b"\x7fELF\x02\x01\x01", 2, 243, 1,
                      base if entry is None else entry, 64, 0, 0, 64, 56, 1, 0, 0, 0)
    segment = struct.pack("<II6Q", 1, 7, 120, base, base, len(data), len(data) + bss, 4)
    (user / f"build/bin/{index:02}.bin").write_bytes(data)
    (user / f"build/elf/{index:02}.elf").write_bytes(elf + segment + data)


def boundaries(kernel, user):
    bins = user / "build/bin"
    shutil.rmtree(bins)
    bins.mkdir()
    reject(kernel, "empty application set")
    leave = [0x00000513, 0x05d00893, 0x00000073]  # li a0, 0; li a7, 93; ecall
    for i in range(16):
        fixture(user, i, leave)
    _, events = boot(kernel)
    exits = sorted(pc for pc, kind in events if kind == "user_ecall")
    if exits != [0x80400008 + 0x20000 * i for i in range(16)]:
        raise SystemExit(f"Full table did not run every task: {events}")
    fixture(user, 16, leave)
    reject(kernel, "too many applications")
    shutil.rmtree(bins)
    bins.mkdir()
    for size in (0, 0x20001):
        (bins / "00.bin").write_bytes(bytes(size))
        reject(kernel, f"invalid size {size}")
    fixture(user, 0, leave, entry=0x80420000)
    reject(kernel, "linked to wrong task slot")
    fixture(user, 0, leave, bss=0x20000)
    reject(kernel, "would overrun its slot")
    fixture(user, 0, leave)
    (bins / "00.bin").write_bytes(bytes(12))
    reject(kernel, "ELF and binary differ")
    fixture(user, 0, [0x30900893, 0x73])
    boot(kernel, panic="Unsupported syscall_id: 777")
    fixture(user, 0, [0x04000893, 0x73])
    boot(kernel, panic="Unsupported fd in sys_write!")
    fixture(user, 0, [0x07c00893, 0x73, *leave])
    _, events = boot(kernel)
    if [pc for pc, kind in events if kind == "user_ecall"] != [0x80400004, 0x80400010]:
        raise SystemExit(f"Single-task yield did not resume: {events}")
    print("Full table, self-switch, panic paths and invalid application checks passed")

    # No yield. Each task stores 1 in its own flag then waits for its peer.
    # auipc t0,0; li t1,1; sw t1,256(t0); auipc t0,+/-0x20;
    # lw t1,244(t0); beqz t1,.-4. The second auipc is at PC + 12.
    for i, peer in enumerate([0x00020297, 0xfffe0297]):
        fixture(user, i, [0x297, 0x100313, 0x1062a023, peer, 0x0f42a303,
                          0xfe030ee3, *leave], bss=256)
    _, events = boot(kernel)
    if (not any(k == "s_timer" for _, k in events)
            or sorted(pc for pc, k in events if k == "user_ecall") != [0x80400020, 0x80420020]):
        raise SystemExit(f"Preemption did not complete the rendezvous: {events}")
    print("Two tasks without yield made progress through timer preemption")


def main():
    os.environ["CARGO_TARGET_DIR"] = "target"
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp)
        dtb = work / "virt.dtb"
        subprocess.run(["qemu-system-riscv64", "-nographic", "-machine", f"virt,dumpdtb={dtb}"],
                       check=True, stderr=subprocess.DEVNULL)
        frequency = subprocess.check_output(["fdtget", "-t", "u", dtb, "/cpus", "timebase-frequency"])
        if int(frequency) != 10_000_000:
            raise SystemExit(f"Unexpected QEMU timebase: {frequency!r}")
        shutil.copy(ROOT / "rust-toolchain.toml", work)
        (work / "bootloader").symlink_to(ROOT / "bootloader")
        branch = next((b for b in ("ch3", "origin/ch3") if not subprocess.run(
            ["git", "rev-parse", "--quiet", "--verify", b], cwd=ROOT,
            stdout=subprocess.DEVNULL).returncode), None)
        if not branch:
            raise SystemExit("Differential test needs a local ch3 or origin/ch3 reference")
        archive = subprocess.check_output(["git", "archive", f"{branch}:os"], cwd=ROOT)
        reference = work / "ch3"
        reference.mkdir()
        subprocess.run(["tar", "-x", "-C", reference], input=archive, check=True)
        ignore = shutil.ignore_patterns(".git", "target", "build", "link_app.S")
        candidate = shutil.copytree(OS, work / "ch3-rattle", ignore=ignore)
        user = shutil.copytree(ROOT / "user", work / "user", ignore=ignore)
        for project in (user, reference, candidate):
            if not (project / "Cargo.lock").exists():
                subprocess.run(["cargo", "generate-lockfile", "--offline", "--quiet"],
                               cwd=project, stderr=subprocess.DEVNULL)
        for base, total in ((1, 10), (2, 13)):
            subprocess.run(["make", "--quiet", "build", "CHAPTER=3", "TEST=3", f"BASE={base}"],
                           env=dict(os.environ, MAKEFLAGS=""), cwd=user, check=True)
            if len(list((user / "build/bin").glob("*.bin"))) != total:
                raise SystemExit(f"Expected {total} chapter 3 applications")
            for level in (("", "TRACE") if base == 1 else ("",)):
                expected = workload(reference, level, base == 2)
                actual = workload(candidate, level, base == 2)
                if expected != actual:
                    raise SystemExit(f"Per-task trap sites differ\n{expected}\n{actual}")
                print(f"Matched ch3 for {total} tasks, LOG={level or 'off'}")
        boundaries(candidate, user)


if __name__ == "__main__":
    main()
