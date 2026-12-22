"""Follow the boot superblock read and a file write on a private image."""

import inspect
import os
from pathlib import Path
import selectors
import shutil
import subprocess
import tempfile
import time

from qemu import ELF, IMAGE, OS, kernel_symbols, qemu_command


def observe(sym, image):
    """Executed by GDB, with CPU and guest-attributed DMA state frozen."""
    import gdb

    def raw(addr, size):
        return bytes(gdb.selected_inferior().read_memory(addr, size))

    def read(addr, size=4):
        return int.from_bytes(raw(addr, size), "little")

    def stop(entry, when=""):
        gdb.execute(f"thbreak *{sym[entry]:#x}{when}", to_string=True)
        gdb.execute("continue", to_string=True)
        assert int(gdb.parse_and_eval("$pc")) == sym[entry]

    base = sym["VIRTIO_ARENA"]
    assert sym["sbss"] <= base and base + 12288 <= sym["ebss"]
    assert base % 4096 == 0
    mmio, head, status, payload = 0x10001000, base + 8192, base + 8208, base + 8704

    def mappings():
        satp = int(gdb.parse_and_eval("$satp")) % (1 << 64)
        assert satp >> 44 == 8 << 16
        for va in (mmio, base, base + 4096, base + 8192):
            ppn = satp % (1 << 44)
            for shift in (30, 21, 12):
                pte = read((ppn << 12) + 8 * ((va >> shift) & 511), 8)
                assert pte & 31 == (7 if shift == 12 else 1)
                ppn = (pte >> 10) % (1 << 44)
            assert ppn == va >> 12

    with open(image, "rb", buffering=0) as disk:
        for out in (0, 1):
            # Skip intervening reads as the loader starts the file test.
            stop("virtio_submit", f" if *(unsigned int*){head:#x} == 1" if out else "")
            mappings()
            assert read(mmio + 8) == 2 and read(mmio + 0x40) << 12 == base
            cap = read(mmio + 0x100, 8)
            assert cap * 512 == disk.seek(0, 2)
            assert read(base + 256, 2) == 1
            prev, avail = read(base + 4098, 2), read(base + 258, 2)
            slot = prev % 16
            assert avail == (prev + 1) % 65536 and read(base + 260 + 2 * slot, 2) == 0
            for i, expected in enumerate([
                (head, 16, 1, 1), (payload, 512, 1 if out else 3, 2), (status, 1, 2, 0),
            ]):
                p = base + 16 * i
                assert (read(p, 8), read(p + 8), read(p + 12, 2), read(p + 14, 2)) == expected
            sector = read(head + 8, 8)
            assert read(head, 8) == out and sector < cap
            assert read(status, 1) == 255
            if not out:
                assert sector == 0
            disk.seek(sector * 512)
            before = raw(payload, 512) if out else disk.read(512)
            stop("virtio_complete")
            assert read(base + 4098, 2) == avail and read(base + 4100 + 8 * slot) == 0
            assert read(status, 1) == 0
            after = disk.read(512) if out else raw(payload, 512)
            assert before == after
            print(f"Verified VirtIO {'write' if out else 'read'} sector {sector}, "
                  f"used {prev} -> {avail}, 512 bytes, supervisor DMA arena {base:#x}")


def main():
    source = OS.parent / "user" / ELF.parent / "fs.img"
    with tempfile.TemporaryDirectory() as tmp:
        disk = Path(tmp) / "probe.img"
        shutil.copyfile(source, disk)
        sock = Path(tmp) / "virtio.sock"
        script = Path(tmp) / "virtio.gdb"
        script.write_text(f"""set pagination off
set confirm off
set print frame-arguments none
target remote {sock}
set language c
python
{inspect.getsource(observe)}
observe({kernel_symbols()!r}, {str(disk)!r})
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
                                if b"file_test passed!" in log and b"exited with code 0" in log:
                                    if gdb.wait(timeout=5) == 0:
                                        return
                                break
                            guest.stdin.write(b"ch6b_filetest_simple\r")
                            guest.stdin.flush()
                            sent = True
                            log.clear()
                        raise SystemExit("Block probe failed\n" + log[-1000:].decode(errors="replace"))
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


if __name__ == "__main__":
    main()
