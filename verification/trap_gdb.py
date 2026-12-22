"""Observe Sv39 page walks and the RV64 user→kernel→user handoff in QEMU."""

from pathlib import Path
import re
import subprocess
import tempfile

from shell_gdb import run
from qemu import ELF, IMAGE, OS, kernel_symbols, prepare_apps, package


def points(symbols):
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
    return returns[0], switch_ret


def observe(symbols, exits):
    """Runs inside GDB. Read the actual physical PTEs, including V/R/W/X/U."""
    import gdb

    sret, switch_ret = exits
    ram = gdb.selected_inferior()
    bridge, scratch = (1 << 64) - 4096, (1 << 64) - 8192
    base = symbols["strampoline"]
    devices = (0x100000, 0x101000, 0x10001000, *(symbols["VIRTIO_ARENA"] + off for off in range(0, 12288, 4096)))
    points = {
        bridge + symbols["__restore"] - base: "restore",
        bridge + sret - base: "sret",
        bridge: "trap",
        symbols["trap_handler"]: "handler",
        symbols["__switch"]: "switch",
        switch_ret: "switched",
    }
    boot_breaks = []
    for pc in points:
        bp = gdb.Breakpoint(f"*{pc:#x}", type=gdb.BP_HARDWARE_BREAKPOINT, internal=True)
        bp.silent = True
        boot_breaks.append(bp)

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

    # Leave the persistent shell running until it actually creates the first
    # worker. Inspect both live mappings at the end of thread_create, before
    # any user instruction can release either thread's resources.
    for bp in boot_breaks:
        bp.delete()

    def hit(pc):
        bp = gdb.Breakpoint(f"*{pc:#x}", type=gdb.BP_HARDWARE_BREAKPOINT,
                            internal=True, temporary=True)
        bp.silent = True
        gdb.execute("continue", to_string=True)
        assert reg("pc") == pc, hex(reg("pc"))

    hit(symbols["os::platform::syscall::thread::sys_thread_create"])
    entry, argument = reg("a0"), reg("a1")
    hit(bridge + symbols["__restore"] - base)
    assert reg("satp") == kernel and reg("a0") == scratch
    root = reg("a1")
    assert root != kernel

    # The kernel identity maps all the RAM pages visited by walk and words.
    # No GDB read through a user VA is needed here.
    def frame(tid):
        page, flags = walk(root, scratch - tid * 4096)
        assert flags == 7
        context = words(page << 12, 37)
        assert context[34] == kernel and context[36] == symbols["trap_handler"]
        stack = context[35]
        assert stack <= bridge and (bridge - stack) % 69632 == 0
        assert walk(kernel, stack - 69632) is None
        return page, context

    main_page, main = frame(0)
    child_page, child = frame(1)
    assert main_page != child_page and main[35] != child[35]
    assert main[17] == 460 and main[10] == 1
    assert child[33] == entry and child[10] == argument and argument != 0
    assert child[2] % 4096 == 0
    main_top = child[2] - 12288
    assert main_top - 8192 <= main[2] <= main_top
    assert walk(root, main_top) is None, "user stack guard was mapped"
    for top in (main_top, child[2]):
        for offset in (4096, 8192):
            assert walk(root, top - offset)[1] == 23

    userret = bridge + sret - base
    hit(userret)
    assert reg("satp") == root and reg("sscratch") == scratch
    check(main, registers())
    # The parent may issue further ECALLs and timer interrupts may dispatch
    # unrelated processes before the FIFO reaches TID 1.
    for _ in range(256):
        hit(bridge + symbols["__restore"] - base)
        selected = reg("a1") == root and reg("a0") == scratch - 4096
        hit(userret)
        if selected:
            assert reg("satp") == root and reg("sscratch") == scratch - 4096
            check(child, registers())
            assert reg("a0") == argument and reg("sepc") == entry
            print(f"Shared satp {root:#x}, TIDs 0 and 1. Distinct sscratch, "
                  f"Trap PPNs {main_page:#x}/{child_page:#x}, kernel stacks "
                  f"{main[35]:#x}/{child[35]:#x}, matching restore registers.")
            return
    raise AssertionError("did not observe the first worker return")


if __name__ == "__main__":
    subprocess.run(["make", "--quiet", IMAGE, "LOG="], cwd=OS, check=True)
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp)
        prepare_apps(work)
        disk = package(work, 1)
        run(disk, observe, points(kernel_symbols()), b"ch8b_threads_arg",
            b"threads with arg test passed!")
