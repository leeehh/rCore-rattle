"""Optional GDB check of the release kernel's startup stack and volatile BSS writes."""

import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import time

from qemu import ELF, IMAGE, OS, kernel_symbols, qemu_command


def commands(socket, symbols):
    return f"""set pagination off
set confirm off
set print frame-arguments none
target remote {socket}
thbreak *{symbols["rust_main"]:#x}
continue
python
ram = gdb.selected_inferior()
def read(address, count):
    return bytes(ram.read_memory(address, count))
def reg(name):
    return int(gdb.parse_and_eval("$" + name))
assert reg("pc") == {symbols["rust_main"]}, "did not reach rust_main"
assert reg("sp") == {symbols["boot_stack_top"]}, "wrong entry stack"
first, last = {symbols["sbss"]}, {symbols["ebss"]}
# Reserve the lower guard before the prologue. Otherwise the live stack
# can hold the BSS cursor here and legitimately change during clearing.
guard = b'X' * 64
gdb.execute("set $sp = " + hex(reg("sp") - len(guard)))
assert reg("sp") % 16 == 0 and reg("sp") <= first - len(guard)
pattern = b'Z' * (last - first)
ram.write_memory(first - len(guard), guard)
ram.write_memory(first, pattern)
ram.write_memory(last, guard)
assert read(first, len(pattern)) == pattern
end
set language c
watch -location *(unsigned char *){symbols["sbss"]:#x}
set $watch = $bpnum
thbreak *{symbols["log::set_logger"]:#x}
continue
python
assert reg("pc") != {symbols["log::set_logger"]}, "logger reached before first store"
assert read(first, 1) == bytes(1), "first store did not clear BSS"
end
delete $watch
continue
python
assert reg("pc") == {symbols["log::set_logger"]}, "logger was not reached"
assert read(first, len(pattern)) == bytes(len(pattern)), "BSS not fully cleared"
assert read(first - len(guard), len(guard)) == guard, "bytes immediately before BSS changed"
assert read(last, len(guard)) == guard, "bytes immediately after BSS changed"
print(len(pattern), "BSS bytes cleared before logger initialization, adjacent guards intact")
end
detach
quit
"""


def run_probe(probe, *, fresh_disk=False):
    subprocess.run(["make", "--quiet", IMAGE, "LOG="], cwd=OS, check=True)
    with tempfile.TemporaryDirectory() as tmp:
        socket = Path(tmp) / "boot.sock"
        script = Path(tmp) / "probe.gdb"
        script.write_text(probe(socket, kernel_symbols()))
        disk = Path(tmp) / "probe.img"
        source = OS.parent / "user" / ELF.parent / "fs.img"
        if source.exists() and not fresh_disk:
            shutil.copyfile(source, disk)
        else:
            from qemu import prepare_apps, package
            prepare_apps(Path(tmp))
            disk = package(Path(tmp), 1)
        command = [*qemu_command(IMAGE, disk), "-S", "-chardev",
                   f"socket,path={socket},server=on,wait=off,id=probe", "-gdb", "chardev:probe"]
        with subprocess.Popen(command, cwd=OS, stdout=subprocess.DEVNULL) as qemu:
            try:
                deadline = time.monotonic() + 5
                while not socket.exists():
                    if qemu.poll() is not None or time.monotonic() >= deadline:
                        raise SystemExit("QEMU debug socket did not open")
                    time.sleep(0.02)
                subprocess.run([os.environ.get("GDB", "gdb-multiarch"), "-nx", "-q",
                                "-batch", ELF, "-x", script], cwd=OS, timeout=20, check=True)
                # The chapter 7 shell is persistent after detach.
                qemu.terminate()
                qemu.wait(timeout=5)
            finally:
                if qemu.poll() is None:
                    qemu.kill()


if __name__ == "__main__":
    run_probe(commands)
