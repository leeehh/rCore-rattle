"""Observe the RV64 boot stack and BSS immediately before DTB parsing."""
from pathlib import Path
import shutil
import tempfile

from gdb_common import IMAGE, run


def observe(image, _):
    """Executed inside GDB on an isolated QEMU instance."""
    import gdb

    ram = gdb.selected_inferior()

    def reg(name):
        return int(gdb.parse_and_eval("$" + name)) & ((1 << 64) - 1)

    def read(address, count):
        return bytes(ram.read_memory(address, count))

    def until(pc):
        bp = gdb.Breakpoint(f"*{pc:#x}", type=gdb.BP_HARDWARE_BREAKPOINT,
                            internal=True, temporary=True)
        bp.silent = True
        gdb.execute("continue", to_string=True)
        assert reg("pc") == pc, ("unexpected stop", hex(reg("pc")), hex(pc))

    dtb, = [pc for name, pc in image.items() if name.endswith(">::read_dtb")]
    until(image["rust_main"])
    start, end = image["sbss"], image["ebss"]
    assert start < end and reg("sp") == image["boot_stack_top"] <= start
    assert reg("sp") - image["boot_stack_lower_bound"] == 16 * 4096
    # Reserve 64 bytes below sbss before the prologue uses the boot stack.
    # Otherwise live spills can legitimately modify the lower guard.
    guard = b"X" * 64
    gdb.execute(f"set $sp = {reg('sp') - len(guard):#x}")
    assert reg("sp") % 16 == 0 and reg("sp") <= start - len(guard)
    ram.write_memory(start - len(guard), guard)
    ram.write_memory(end, guard)
    chunk = 256 * 1024
    for base in range(start, end, chunk):
        pattern = b"Z" * min(end - base, chunk)
        ram.write_memory(base, pattern)
        assert read(base, len(pattern)) == pattern, "BSS seeding failed"

    # Observe a real store before the next initialization step.
    watch = gdb.Breakpoint(f"*(unsigned char *){start:#x}", type=gdb.BP_WATCHPOINT,
                           wp_class=gdb.WP_WRITE, internal=True)
    watch.silent = True
    gdb.execute("continue", to_string=True)
    assert read(start, 1) == b"\x00" and read(end - 1, 1) == b"Z"
    watch.delete()
    until(dtb)
    for base in range(start, end, chunk):
        size = min(end - base, chunk)
        assert read(base, size) == bytes(size), ("uncleared BSS chunk", hex(base))
    assert read(start - len(guard), len(guard)) == guard, "lower guard changed"
    assert read(end, len(guard)) == guard, "upper guard changed"
    print(f"BSS cleared {end - start} bytes before DTB parsing. "
          f"Boot stack and both {len(guard)}-byte guards checked.")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(prefix="ch9-bss-") as tmp:
        disk = Path(tmp) / "fs.img"
        shutil.copyfile(IMAGE, disk)
        run(disk, observe, None, b"hello_world", b"Hello world from user mode program!")
