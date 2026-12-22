"""Follow the boot superblock read and a file write on a private image."""

from pathlib import Path
import shutil
import tempfile

from qemu import ELF, OS
from shell_gdb import run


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
        run(disk, observe, str(disk), b"ch6b_filetest_simple", b"file_test passed!")


if __name__ == "__main__":
    main()
