"""Observe both trampoline paths and check the live interrupt return frame."""
from pathlib import Path
import re
import shutil
import subprocess
import tempfile

from gdb_common import ELF, IMAGE, OS, env, run, symbols


def returns():
    asm = subprocess.check_output(
        ["rust-objdump", "--arch-name=riscv64", "--disassemble-symbols=__restore,__restore_k", ELF],
        cwd=OS, env=env(), text=True,
    )
    pcs = [int(pc, 16) for pc in re.findall(
        r"^\s*([0-9a-f]+):\s+\w+\s+sret\b", asm, re.M
    )]
    image = symbols()
    if len(pcs) != 2 or not (image["__restore"] <= pcs[0] < image["__alltraps_k"]
                             < image["__restore_k"] <= pcs[1] < image["strampoline"] + 4096):
        raise SystemExit("expected user and supervisor sret instructions in the trampoline")
    return pcs


def observe(image, exits):
    """Executed in GDB. The kernel identity maps physical page-table frames."""
    import gdb

    ram = gdb.selected_inferior()
    bridge = (1 << 64) - 4096

    def reg(name):
        return int(gdb.parse_and_eval("$" + name)) & ((1 << 64) - 1)

    def registers():
        return [reg(f"x{i}") for i in range(32)] + [reg("sstatus"), reg("sepc")]

    def words(va, count):
        data = bytes(ram.read_memory(va, count * 8))
        return [int.from_bytes(data[i:i + 8], "little") for i in range(0, len(data), 8)]

    def walk(token, va):
        assert token >> 60 == 8, "Sv39 required"
        ppn = token & ((1 << 44) - 1)
        for shift in (30, 21, 12):
            pte = words((ppn << 12) + 8 * ((va >> shift) & 511), 1)[0]
            if not pte & 1:
                return None
            if shift > 12:
                assert not pte & 0x1e, "non-leaf expected"
            ppn = (pte >> 10) & ((1 << 44) - 1)
        return ppn << 12, pte & 31

    def va(pa):
        return bridge + pa - image["strampoline"]

    def breakpoint_at(pc, temporary=True):
        bp = gdb.Breakpoint(f"*{pc:#x}", type=gdb.BP_HARDWARE_BREAKPOINT,
                            internal=True, temporary=temporary)
        bp.silent = True
        return bp

    def hit(pc):
        breakpoint_at(pc)
        gdb.execute("continue", to_string=True)
        assert reg("pc") == pc, ("unexpected stop", hex(reg("pc")), hex(pc))

    def check(saved, live, skip):
        for i in range(34):
            if i not in skip:
                assert saved[i] == live[i], ("frame", i, hex(saved[i]), hex(live[i]))

    # First user return. The active kernel root can inspect the user root's
    # mappings and the complete private trap frame before switching satp.
    hit(va(image["__restore"]))
    kernel = reg("satp")
    user, scratch = reg("a1"), reg("a0")
    assert user != kernel and scratch == bridge - 4096
    assert reg("stvec") == bridge
    assert walk(kernel, bridge) == walk(user, bridge) == (image["strampoline"], 11)
    for device in [0x0c000000, 0x10000000, *(0x10000000 + i * 4096 for i in range(4, 9))]:
        assert walk(kernel, device) == (device, 7)
        assert walk(user, device) is None
    page, flags = walk(user, scratch)
    assert flags == 7
    initial = words(page, 37)
    root, top, handler = initial[34:]
    assert root == kernel and handler == image["trap_handler"]
    assert top - 8192 <= reg("sp") <= top and walk(kernel, top - 12288) is None
    hit(va(exits[0]))
    assert reg("satp") == user and reg("sscratch") == scratch
    check(initial, registers(), {0, 4})
    assert initial[32] & 0x100 == 0, "first sret must select U-mode"

    hit(va(image["__alltraps"]))
    live = registers()
    assert reg("satp") == user and reg("sscratch") == scratch
    assert live[32] & 0x122 == initial[32] & 0x20, "invalid SPP, SIE or SPIE after user trap"
    hit(handler)
    assert reg("sp") == top and reg("satp") == kernel
    saved = words(page, 37)
    check(saved, live, {0, 4})
    assert saved[34:] == initial[34:]
    print("User trap and return matched 37-word frame, roots, stack guard and MMIO mappings.")

    # An S-mode timer can make a thread ready, but must never switch away.
    # Verify the same rule during an S-mode external interrupt.
    entry = va(image["__alltraps_k"])
    seen = set()
    for _ in range(128):
        hit(entry)
        cause = reg("scause")
        assert cause in ((1 << 63) | 5, (1 << 63) | 9)
        if cause in seen:
            continue
        live = registers()
        assert reg("satp") == kernel and reg("stvec") == entry
        assert reg("sscratch") == image["trap_from_kernel"]
        assert live[32] & 0x122 == 0x120, "expected SPP=SPIE=1 and SIE=0"
        frame = live[2] - 34 * 8
        guard = breakpoint_at(image["__switch"], temporary=False)
        hit(image["trap_from_kernel"])
        assert reg("a0") == reg("sp") == frame
        saved = words(frame, 34)
        check(saved, live, {0, 2, 4})
        hit(va(image["__restore_k"]))
        assert reg("sp") == frame and words(frame, 34) == saved
        hit(va(exits[1]))
        assert reg("satp") == kernel and reg("stvec") == entry
        assert reg("sscratch") == image["trap_from_kernel"]
        check(registers(), live, set())
        # Stop at sepc directly. Some GDB versions cannot single-step sret.
        hit(live[33])
        guard.delete()
        assert reg("sp") == live[2] and reg("satp") == kernel
        assert reg("pc") == live[33] and reg("sstatus") & 0x122 == 0x22
        print(f"Supervisor scause={cause:#x}: 34-word frame, no switch, "
              f"resumed at {live[33]:#x} with SIE set.")
        seen.add(cause)
        if len(seen) == 2:
            return
    raise AssertionError(f"missing timer or external supervisor trap: {seen}")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(prefix="ch9-trap-") as tmp:
        disk = Path(tmp) / "fs.img"
        shutil.copyfile(IMAGE, disk)
        run(disk, observe, returns(), b"sleep_simple", b"r_sleep passed!")
