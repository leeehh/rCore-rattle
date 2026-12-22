"""Observe an asynchronous read and write with the kernel and QEMU frozen."""

from pathlib import Path
import shutil
import tempfile

from gdb_common import IMAGE, run


def observe(sym, image):
    """Runs inside GDB. Command and queue offsets come from this ELF."""
    import gdb
    import re

    def raw(addr, size):
        return bytes(gdb.selected_inferior().read_memory(addr, size))

    def read(addr, size=4):
        return int.from_bytes(raw(addr, size), "little")

    def reg(name):
        return int(gdb.parse_and_eval("$" + name)) % (1 << 64)

    def stop(entry, when=""):
        gdb.execute(f"thbreak *{sym[entry]:#x}{when}", to_string=True)
        gdb.execute("continue", to_string=True)
        assert reg("pc") == sym[entry]

    def offsets(name):
        types = gdb.execute("info types virtio_blk::" + name, to_string=True)
        type_name = re.search(r"struct (\S+::virtio_blk::" + name + r")\b", types).group(1)
        return {field.name: field.bitpos // 8 for field in gdb.lookup_type(type_name).fields()}

    def physical(va):
        satp = reg("satp")
        assert satp >> 60 == 8
        ppn = satp % (1 << 44)
        for shift in (30, 21, 12):
            pte = read((ppn << 12) + 8 * ((va >> shift) & 511), 8)
            assert pte & 31 == (7 if shift == 12 else 1)
            ppn = (pte >> 10) % (1 << 44)
        return (ppn << 12) + va % 4096

    fields = offsets("Command")
    irq = offsets("Completions")
    mmio = 0x10008000
    with open(image, "rb", buffering=0) as disk:
        for out in (0, 1):
            stop("virtio_block_on", condition if out else "")
            cmd = reg("a0")
            sector = read(cmd + fields["sector"], 8)
            condvars = read(cmd + fields["condvars"], 8)
            resp = read(cmd + fields["response"], 8)
            assert reg("sstatus") & 2 == 0
            assert physical(mmio) == mmio and read(mmio + 8) == 2
            cap = read(mmio + 0x100, 8)
            assert sector < cap and cap * 512 == disk.seek(0, 2)
            base = read(mmio + 0x40) << 12
            assert 0x80200000 <= base <= 0x88000000 - 8192
            assert physical(base) == base and physical(base + 4096) == base + 4096
            avail = (read(base + 258, 2) - 1) % 65536
            old_used = avail
            token = reg("a1")
            assert reg("a0") == cmd and token < 16 and reg("sstatus") & 2 == 0
            assert read(base + 258, 2) == (avail + 1) % 65536
            assert read(base + 260 + 2 * (avail % 16), 2) == token
            desc = token
            buffers = []
            for length, flags in ((16, 1), (512, 1 if out else 3), (1, 2)):
                assert desc < 16
                addr = base + 16 * desc
                buffers.append(read(addr, 8))
                assert read(addr + 8) == length and read(addr + 12, 2) == flags
                desc = read(addr + 14, 2)
            header, payload, status = buffers
            assert header == base + 512 + 16 * (token // 3)
            assert read(header, 8) == out and read(header + 8, 8) == sector
            assert status == physical(resp) and physical(payload) == payload
            disk.seek(sector * 512)
            before = raw(payload, 512) if out else disk.read(512)
            for point in ("virtio_signal", "virtio_switch"):
                gdb.execute(f"thbreak *{sym[point]:#x}", to_string=True)
            seen = set()
            for _ in range(2):
                gdb.execute("continue", to_string=True)
                seen.add(reg("pc"))
                if reg("pc") == sym["virtio_signal"]:
                    assert reg("a1") == token and reg("sstatus") & 2 == 0
                    assert read(reg("a0") + irq["condvars"], 8) == condvars
                    assert read(base + 4098, 2) == (old_used + 1) % 65536
                    assert read(base + 4100 + 8 * (old_used % 16)) == token
                else:
                    assert reg("pc") == sym["virtio_switch"] and reg("a0") == cmd
                    context = read(cmd + fields["context"], 8)
                    assert context != 0
            assert len(seen) == 2
            stop("virtio_successful")
            assert reg("a0") == cmd and read(cmd + fields["context"], 8) == context
            assert read(resp, 1) == 0
            after = disk.read(512) if out else raw(payload, 512)
            assert before == after
            print(f"Verified asynchronous VirtIO {'write' if out else 'read'} sector {sector}, "
                  f"token {token}, 512 bytes, queue {base:#x}, context {context:#x}")
            # The command we launch opens and writes a file. Filter out the
            # preceding program loader reads via each chain's pinned header.
            condition = f" if *(unsigned int*)({base + 512} + 16 * ($a1 / 3)) == 1"


def main():
    with tempfile.TemporaryDirectory() as tmp:
        disk = Path(tmp) / "probe.img"
        shutil.copyfile(IMAGE, disk)
        run(disk, observe, str(disk), b"filetest_simple", b"file_test passed!")


if __name__ == "__main__":
    main()
