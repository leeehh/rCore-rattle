"""Observe Sv39 page walks and the RV64 user→kernel→user handoff in QEMU."""

import inspect
import re
import subprocess

from bss_gdb import run_probe
from qemu import ELF, OS


def commands(socket, symbols):
    # The trampoline is linked in .text but executes at the top of Sv39.
    asm = subprocess.check_output(
        ["rust-objdump", "--arch-name=riscv64", "-d", ELF], cwd=OS, text=True
    )
    returns = [int(pc, 16) for pc in re.findall(
        r"^\s*([0-9a-f]+):\s+\w+\s+sret\b", asm, re.M
    ) if symbols["__restore"] <= int(pc, 16) < symbols["strampoline"] + 4096]
    if len(returns) != 1 or symbols["__alltraps"] != symbols["strampoline"]:
        raise SystemExit("Expected one user return in the trampoline page")
    switch_ret = next(int(pc, 16) for pc in re.findall(
        r"^\s*([0-9a-f]+):\s+\w+\s+ret\b", asm, re.M
    ) if int(pc, 16) >= symbols["__switch"])
    return f"""set pagination off
set confirm off
set print frame-arguments none
target remote {socket}
set language c
python
{inspect.getsource(observe)}
observe({symbols!r}, {returns[0]}, {switch_ret})
end
detach
quit
"""


def observe(symbols, sret, switch_ret):
    """Runs inside GDB. Read the actual physical PTEs, including V/R/W/X/U."""
    import gdb

    ram = gdb.selected_inferior()
    bridge, scratch = (1 << 64) - 4096, (1 << 64) - 8192
    base = symbols["strampoline"]
    devices = (0x10001000, *(symbols["VIRTIO_ARENA"] + off for off in range(0, 12288, 4096)))
    points = {
        bridge + symbols["__restore"] - base: "restore",
        bridge + sret - base: "sret",
        bridge: "trap",
        symbols["trap_handler"]: "handler",
        symbols["__switch"]: "switch",
        switch_ret: "switched",
    }
    for pc in points:
        bp = gdb.Breakpoint(f"*{pc:#x}", type=gdb.BP_HARDWARE_BREAKPOINT, internal=True)
        bp.silent = True

    def reg(name):
        return int(gdb.parse_and_eval("$" + name)) & ((1 << 64) - 1)

    def words(address, count):
        data = bytes(ram.read_memory(address, count * 8))
        return [int.from_bytes(data[i:i + 8], "little") for i in range(0, len(data), 8)]

    def walk(token, va):
        assert token >> 44 == 8 << 16, ("expected Sv39 and ASID 0", hex(token))
        page = token & ((1 << 44) - 1)
        for shift in (30, 21, 12):
            index = (va >> shift) & 511
            pte = words((page << 12) + 8 * index, 1)[0]
            if not pte & 1:
                return None
            if shift > 12:
                assert not pte & 0x1e, "expected a non-leaf PTE"
            page = (pte >> 10) & ((1 << 44) - 1)
        return page, pte & 31

    def registers():
        return [reg(f"x{i}") for i in range(32)] + [reg("sstatus"), reg("sepc")]

    def check(saved, live):
        for i, value in enumerate(live):
            if i not in (0, 4):  # trap.S skips x0 and tp.
                assert saved[i] == value, (i, hex(saved[i]), hex(value))

    kernel = None
    seen = {}
    expected = "restore"
    entries = 0
    idle = True
    idle_slot = None
    switches = 0
    exec_owner = None
    old_root = None
    replaced = False
    roots = set()
    regs = ("ra", "sp", *(f"s{i}" for i in range(12)))

    def boot_stack(sp):
        return symbols["boot_stack_lower_bound"] <= sp <= symbols["boot_stack_top"]
    for _ in range(128):
        gdb.execute("continue", to_string=True)
        event = points[reg("pc")]
        active = reg("satp")
        if event == "switch":
            assert expected == "restore"
            if kernel is None:
                kernel = active
                idle_slot = reg("a0")
            assert active == kernel and boot_stack(reg("sp")) == idle
            src, dst = reg("a0"), reg("a1")
            assert (src == idle_slot) == idle and (dst == idle_slot) != idle
            # Both context pointers are kernel VAs under the active kernel root.
            outgoing = [reg(r) for r in regs]
            incoming = words(dst, len(regs))
            assert boot_stack(incoming[1]) != idle
            expected = "switched"
            continue
        assert event == expected, (event, expected)
        if event == "switched":
            assert active == kernel
            assert words(src, len(regs)) == outgoing, "incomplete kernel save"
            assert [reg(r) for r in regs] == incoming, "wrong kernel restore"
            idle = not idle
            switches += 1
            expected = "restore"
            continue
        # All PTE walks, TrapContext reads and guard checks below use PA.
        response = gdb.execute("maintenance packet Qqemu.PhyMemMode:1", to_string=True)
        assert "OK" in response, "QEMU physical memory mode unavailable"
        try:
            assert walk(active, bridge) == (base >> 12, 11), "wrong trampoline"
            if event == "restore":
                assert not idle, "idle attempted a user return"
                assert active == kernel and reg("a0") == scratch
                assert reg("stvec") == bridge
                user = reg("a1")
                assert user != kernel
                for va in devices:
                    assert walk(kernel, va) == (va >> 12, 7), "incorrect supervisor mapping"
                    assert walk(user, va) is None, "device visible in initial user address space"
                page, flags = walk(user, scratch)
                assert flags == 7 and walk(user, bridge) == (base >> 12, 11)
                saved = words(page << 12, 37)
                satp, top, handler = saved[34:]
                assert satp == kernel and handler == symbols["trap_handler"]
                assert top - 65536 <= reg("sp") <= top
                assert (bridge - top) % 69632 == 0 and top <= bridge
                assert walk(kernel, top - 69632) is None, "mapped stack guard"
                for depth in range(4096, 65537, 4096):
                    stack, flags = walk(kernel, top - depth)
                    assert flags == 7 and stack != page
                assert walk(kernel, page << 12) == (page, 7), "missing direct map"
                owner = (bridge - top) // 69632
                if exec_owner is not None:
                    assert owner == exec_owner and user != old_root
                    assert page != seen[owner][1] and saved[10] == 0
                    assert saved[32] & 0x100 == 0
                    seen[owner] = (user, page)
                    exec_owner = None
                    replaced = True
                assert user != old_root, "reactivated a retired root"
                assert seen.setdefault(owner, (user, page)) == (user, page)
                roots.add(user)
                assert len({v[0] for v in seen.values()}) == len(seen)
                assert len({v[1] for v in seen.values()}) == len(seen)
                expected = "sret"
            elif event == "sret":
                assert active == user and reg("sscratch") == scratch
                assert not reg("sstatus") & 0x100
                check(saved, registers())
                expected = "trap"
            elif event == "trap":
                assert active == user and reg("sscratch") == scratch
                assert reg("stvec") == bridge and not reg("sstatus") & 0x102
                live = registers()
                expected = "handler"
            else:
                assert active == kernel and reg("sp") == top
                assert reg("sscratch") == live[2]
                recorded = words(page << 12, 37)
                check(recorded, live)
                assert recorded[34:] == saved[34:], "changed protected Trap metadata"
                entries += 1
                if reg("scause") == 8 and recorded[17] == 221:
                    exec_owner, old_root = owner, user
                if replaced and reg("scause") == 8 and recorded[17] == 63:
                    break
                expected = "restore"
        finally:
            gdb.execute("maintenance packet Qqemu.PhyMemMode:0", to_string=True)
    assert replaced and len(roots) >= 3 and len(seen) >= 2 and switches >= 3
    assert recorded[17] == 63 and reg("scause") == 8, "did not reach shell input"
    print(f"{entries} RV64 trap entries, {switches} idle handoffs, {len(roots)} user roots. "
          "Verified kernel registers, 16-page stacks, guards, supervisor MMIO/DMA, trampoline and exec Trap replacement.")


if __name__ == "__main__":
    # A previous chapter may have left an image without ch7b_initproc.
    run_probe(commands, fresh_disk=True)
