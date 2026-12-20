"""Optional GDB check of the release kernel's startup stack and volatile BSS writes."""

import os
from pathlib import Path
import subprocess
import tempfile
import time

from qemu import ELF, IMAGE, OS, kernel_symbols, qemu_command


def commands(socket, symbols):
    # rust_main legitimately saves registers on the stack. Take the stack
    # snapshot when the first BSS byte changes, after the prologue.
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
pattern = b'Z' * (last - first)
ram.write_memory(first, pattern)
ram.write_memory(last, b'X')
assert read(first, len(pattern)) == pattern
end
watch -location *({symbols["sbss"]:#x} as *mut u8)
set $watch = $bpnum
thbreak *{symbols["log::set_logger"]:#x}
continue
python
assert reg("pc") != {symbols["log::set_logger"]}, "logger reached before first store"
assert read(first, 1) == bytes(1), "first store did not clear BSS"
stack = read(first - 64, 64)
end
delete $watch
continue
python
assert reg("pc") == {symbols["log::set_logger"]}, "logger was not reached"
assert read(first, len(pattern)) == bytes(len(pattern)), "BSS not fully cleared"
assert read(first - 64, 64) == stack, "bytes immediately before BSS changed"
assert read(last, 1) == b'X', "end sentinel changed"
print(len(pattern), "BSS bytes cleared before logger initialization, adjacent guards intact")
end
detach
quit
"""


def main():
    subprocess.run(["make", "--quiet", IMAGE, "LOG="], cwd=OS, check=True)
    with tempfile.TemporaryDirectory() as tmp:
        socket = Path(tmp) / "boot.sock"
        script = Path(tmp) / "probe.gdb"
        script.write_text(commands(socket, kernel_symbols()))
        command = [*qemu_command(IMAGE), "-S", "-chardev",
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
                if qemu.wait(timeout=5):
                    raise SystemExit(f"QEMU exited with status {qemu.returncode}")
            finally:
                if qemu.poll() is None:
                    qemu.kill()


if __name__ == "__main__":
    main()
