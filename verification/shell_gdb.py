"""Run one RV64 shell command on a private disk with GDB observing QEMU."""

import inspect
import os
import selectors
import subprocess
import time

from qemu import ELF, IMAGE, OS, kernel_symbols, qemu_command


def run(disk, observe, argument, command, marker):
    sock = disk.parent / "probe.sock"
    script = disk.parent / "probe.gdb"
    script.write_text(f"""set pagination off
set confirm off
set print frame-arguments none
target remote {sock}
set language c
python
{inspect.getsource(observe)}
observe({kernel_symbols()!r}, {argument!r})
end
detach
quit
""")
    args = [*qemu_command(IMAGE, disk), "-S", "-chardev",
            f"socket,path={sock},server=on,wait=off,id=probe", "-gdb", "chardev:probe"]
    with subprocess.Popen(args, cwd=OS, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                          stderr=subprocess.STDOUT) as guest, selectors.DefaultSelector() as poll:
        try:
            deadline = time.monotonic() + 5
            while not sock.exists():
                if guest.poll() is not None or time.monotonic() >= deadline:
                    raise SystemExit("QEMU GDB socket was not created")
                time.sleep(0.02)
            poll.register(guest.stdout, selectors.EVENT_READ)
            debugger = [os.environ.get("GDB", "gdb-multiarch"), "-nx", "-q", "-batch", ELF, "-x", script]
            with subprocess.Popen(debugger, cwd=OS) as gdb:
                try:
                    deadline = time.monotonic() + 60
                    sent = False
                    log = bytearray()
                    while time.monotonic() < deadline:
                        if not poll.select(0.2):
                            if gdb.poll() not in (None, 0):
                                break
                            continue
                        chunk = os.read(guest.stdout.fileno(), 16384)
                        if not chunk:
                            break
                        log.extend(chunk)
                        if b">> " not in log:
                            continue
                        if sent:
                            if marker in log and b"exited with code 0" in log:
                                if gdb.wait(timeout=5) == 0:
                                    return
                            break
                        guest.stdin.write(command + b"\r")
                        guest.stdin.flush()
                        sent = True
                        log.clear()
                    raise SystemExit("GDB probe failed\n" + log[-1000:].decode(errors="replace"))
                finally:
                    if gdb.poll() is None:
                        gdb.kill()
        finally:
            if guest.poll() is None:
                guest.terminate()
                try:
                    guest.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    guest.kill()
