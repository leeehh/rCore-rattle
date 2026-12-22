"""Run the chapter's Makefile command on private disks, optionally with GDB."""

import inspect
import os
from pathlib import Path
import selectors
import shlex
import subprocess
import time

ROOT = Path(__file__).resolve().parents[1]
OS = ROOT / "os"
TARGET = "riscv64gc-unknown-none-elf"
ELF = OS / "target" / TARGET / "release/os"
IMAGE = ROOT / "user-ch9/target" / TARGET / "release/fs.img"


def env():
    e = os.environ.copy()
    home = Path.home()
    cargo = Path(e.get("CARGO_HOME", home / ".cargo"))
    e["PATH"] = os.pathsep.join(map(str, (home / ".local/bin", cargo / "bin", e["PATH"])))
    # Do not pass the caller's targets, TEST mode or closed jobserver fds
    # into a second make invocation.
    for key in ("MAKEFLAGS", "MFLAGS", "MAKELEVEL", "MAKEOVERRIDES", "CARGO_MAKEFLAGS"):
        e.pop(key, None)
    return e


def qemu_args(disk: Path, os_dir: Path = OS) -> list[str]:
    """Read device slots and kernel arguments from this tree's Makefile."""
    command = subprocess.check_output([
        "make", "-s", "--no-print-directory", "MODE=release", "USER_MODE=release",
        "GUI=off", f"FS_IMG={disk.resolve()}",
        "--eval=show-qemu: ; @echo $(QEMU) $(QEMU_ARGS)", "show-qemu",
    ], cwd=os_dir, env=env(), text=True)
    args = shlex.split(command)
    # Do not bind the interactive shell's public forwarding ports.
    args[args.index("-netdev") + 1] = "user,id=net0,restrict=on"
    return args


def symbols():
    found = {}
    for flags in ([], ["--demangle"]):
        listing = subprocess.check_output(["rust-nm", *flags, str(ELF)], env=env(), cwd=OS, text=True)
        for line in listing.splitlines():
            parts = line.split(None, 2)
            if len(parts) == 3 and parts[0] != "U":
                found[parts[2]] = int(parts[0], 16)
    return found


def gdb():
    return os.environ.get("GDB", "gdb-multiarch")


def run(disk, observe, argument, command, marker):
    """Issue one command after the shell starts. The probe runs inside GDB."""
    sock = disk.parent / "probe.sock"
    script = disk.parent / "probe.gdb"
    script.write_text(f"""set pagination off
set confirm off
set print frame-arguments none
target remote {sock}
set language c
python
import traceback
{inspect.getsource(observe)}
try:
    observe({symbols()!r}, {argument!r})
except Exception:
    traceback.print_exc()
    raise
end
detach
quit
""")
    args = [*qemu_args(disk), "-S", "-chardev",
            f"socket,path={sock},server=on,wait=off,id=probe", "-gdb", "chardev:probe"]
    with subprocess.Popen(args, cwd=OS, env=env(), stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                          stderr=subprocess.STDOUT) as guest, selectors.DefaultSelector() as poll:
        try:
            deadline = time.monotonic() + 5
            while not sock.exists():
                if guest.poll() is not None or time.monotonic() >= deadline:
                    raise SystemExit("QEMU GDB socket was not created")
                time.sleep(0.02)
            poll.register(guest.stdout, selectors.EVENT_READ)
            debugger = [gdb(), "-nx", "-q", "-batch", str(ELF), "-x", str(script)]
            with subprocess.Popen(debugger, cwd=OS, env=env()) as probe:
                try:
                    deadline = time.monotonic() + 60
                    sent = False
                    log = bytearray()
                    while time.monotonic() < deadline:
                        if not poll.select(0.2):
                            if probe.poll() not in (None, 0):
                                break
                            continue
                        chunk = os.read(guest.stdout.fileno(), 16384)
                        if not chunk:
                            break
                        log.extend(chunk)
                        if b">> " not in log:
                            continue
                        if sent:
                            if marker in log and probe.wait(timeout=5) == 0:
                                return
                            break
                        guest.stdin.write(command + b"\r")
                        guest.stdin.flush()
                        sent = True
                        log.clear()
                    raise SystemExit("GDB probe failed\n" + log[-1000:].decode(errors="replace"))
                finally:
                    if probe.poll() is None:
                        probe.kill()
        finally:
            if guest.poll() is None:
                guest.terminate()
                try:
                    guest.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    guest.kill()
