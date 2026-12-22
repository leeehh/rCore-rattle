"""Inspect delivery and sigreturn at the last instruction before user mode."""

from pathlib import Path
import re
import subprocess
import tempfile

from qemu import ELF, OS, add_probes, prepare_apps, package
from shell_gdb import run


def observe(sym, sret):
    import gdb

    mask = sym["os::platform::syscall::signal::sys_sigprocmask"]
    restore = sym["os::platform::syscall::signal::sys_sigreturn"]
    trap = (1 << 64) - 8192
    userret = trap + 4096 + sret - sym["strampoline"]

    def reg(name):
        return int(gdb.parse_and_eval("$" + name)) % (1 << 64)

    def words(address, count):
        data = bytes(gdb.selected_inferior().read_memory(address, count * 8))
        return [int.from_bytes(data[i:i + 8], "little") for i in range(0, len(data), 8)]

    def hit(pc):
        gdb.execute(f"thbreak *{pc:#x}", to_string=True)
        gdb.execute("continue", to_string=True)
        assert reg("pc") == pc

    hit(mask)
    hit(userret)
    token = reg("satp")
    assert token >> 60 == 8 and reg("a0") == 0
    hit(mask)
    # Translate the user trap page under the previous SATP. The kernel has
    # an identity mapping for these physical pages during the system call.
    page = token & ((1 << 44) - 1)
    for shift in (30, 21, 12):
        pte = words((page << 12) + 8 * ((trap >> shift) & 511), 1)[0]
        assert pte & 31 == (7 if shift == 12 else 1)
        page = (pte >> 10) & ((1 << 44) - 1)
    before = words(page << 12, 37)
    assert before[17] == 135 and before[10] == 0 and before[33] == reg("sepc") + 4
    assert before[34] == reg("satp") and before[36] == sym["trap_handler"]
    hit(userret)
    during = words(trap, 37)
    assert reg("satp") == token and reg("a0") == during[10] == 10
    assert reg("sepc") == during[33] != before[33] and not reg("sstatus") & 0x100
    assert all(x == y for i, (x, y) in enumerate(zip(before, during)) if i not in (10, 33))
    hit(restore)
    assert words(page << 12, 37)[17] == 139
    hit(userret)
    # The backup is made *after* the original syscall writes the old mask.
    before[10] = 1 << 10
    assert reg("satp") == token and words(trap, 37) == before
    assert reg("a0") == before[10] and reg("sepc") == before[33]
    assert not reg("sstatus") & 0x100
    print(f"SIGUSR1 handler {during[33]:#x}, sigreturn PC {before[33]:#x}, "
          f"a0={before[10]}, 37 frame words and user satp matched")


def main():
    from qemu import kernel_symbols
    syms = kernel_symbols()
    asm = subprocess.check_output(
        ["rust-objdump", "--arch-name=riscv64", "-d", ELF], cwd=OS, text=True
    )
    sret, = [int(pc, 16) for pc in re.findall(
        r"^\s*([0-9a-f]+):\s+\w+\s+sret\b", asm, re.M
    ) if syms["__restore"] <= int(pc, 16) < syms["strampoline"] + 4096]
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp)
        prepare_apps(work)
        package(work, 1)
        disk = add_probes(work, ("rv64_signal",))
        run(disk, observe, sret, b"rv64_signal", b"RV64 mask, action, sigreturn")


if __name__ == "__main__":
    main()
