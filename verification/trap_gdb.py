"""Check the RV64 assembly boundaries on all ten chapter 3 basic programs."""

import inspect
import re
import subprocess

from bss_gdb import run_probe
from qemu import ELF, OS


def commands(socket, symbols):
    # Record each rdtime result before the compiler can reuse its register.
    # Observe the SBI arguments at the actual ECALL, after ABI setup.
    asm = subprocess.check_output(
        ["rust-objdump", "--arch-name=riscv64", "-d", ELF], cwd=OS, text=True
    )
    samples = {int(pc, 16) + 4: dest for pc, dest in re.findall(
        r"^\s*([0-9a-f]+):\s+\w+\s+rdtime\s+(\w+)", asm, re.M
    )}
    calls = [int(pc, 16) for pc in re.findall(
        r"^\s*([0-9a-f]+):\s+\w+\s+ecall\b", asm, re.M
    )]
    points = {symbols[name]: name for name in (
        "__alltraps", "trap_handler", "__switch", "__switch_return", "__restore", "__user_return"
    )}
    for name in ("set_timer", "shutdown"):
        addr = symbols[name]
        points[next(pc for pc in calls if addr <= pc < addr + 64)] = name
    points.update(dict.fromkeys(samples, "sample"))
    return f"""set pagination off
set confirm off
set print frame-arguments none
target remote {socket}
set language c
python
{inspect.getsource(observe)}
observe({symbols!r}, {points!r}, {samples!r})
end
quit
"""


def observe(symbols, points, samples):
    """Runs in GDB's Python interpreter. Check transitions, not wall time."""
    import gdb

    ram = gdb.selected_inferior()

    def reg(name):
        return int(gdb.parse_and_eval("$" + name)) & ((1 << 64) - 1)

    def words(address, count):
        data = bytes(ram.read_memory(address, count * 8))
        return [int.from_bytes(data[i:i+8], "little") for i in range(0, len(data), 8)]

    def continuation():
        return [reg("ra"), reg("sp")] + [reg(f"s{i}") for i in range(12)]

    def registers():
        return [reg(f"x{i}") for i in range(32)] + [reg("sstatus"), reg("sepc")]

    def slot(i):
        return symbols["TASK_CONTEXTS"] + i * 14 * 8

    def top(i):
        return symbols["kernel_stacks"] + (i + 1) * 8192

    def frame(i):
        return top(i) - 34 * 8

    for addr in points:
        bp = gdb.Breakpoint(f"*{addr:#x}", type=gdb.BP_HARDWARE_BREAKPOINT, internal=True)
        bp.silent = True

    def check_images():
        # Before any task runs, the destinations still equal the entire images.
        assert words(symbols["_num_app"], 1) == [10]
        for i in range(10):
            start = symbols[f"app_{i}_start"]
            size = symbols[f"app_{i}_end"] - start
            source = bytes(ram.read_memory(start, size))
            image = bytes(ram.read_memory(0x80400000 + i * 0x20000, 0x20000))
            assert image == source.ljust(0x20000, bytes(1)), ("bad image or tail", i)

    # Each task has a private pending frame until its own kernel continuation
    # returns to __restore. Exits and faults must never get there again.
    started, retired, yielding = set(), set(), set()
    frames = {}
    switches = ticks = yields = writes = arms = 0
    current = None
    expected = "sample"
    while True:
        gdb.execute("continue", to_string=True)
        pc = reg("pc")
        event = points[pc]
        assert event == expected, (current, expected, event, hex(pc))
        assert reg("sstatus") & 2 == 0, "SIE enabled inside the kernel"
        if event == "sample":
            sample = reg(samples[pc])
            expected = "set_timer"
        elif event == "set_timer":
            assert reg("sie") & 32, "STIE disabled"
            assert (reg("a7"), reg("a6"), reg("a0")) == (0, 0, sample + 100_000)
            arms += 1
            expected = "__switch"
        elif event == "__switch":
            src, dst = reg("a0"), reg("a1")
            saved = continuation()
            if current is None:
                check_images()
                assert symbols["boot_stack_lower_bound"] <= saved[1] < symbols["boot_stack_top"]
                target = 0
            else:
                assert src == slot(current)
                assert top(current) - 8192 <= saved[1] <= frame(current)
                assert words(frame(current), 34) == frames[current], "premature frame update"
                target = next((current + d) % 10 for d in range(1, 11)
                              if (current + d) % 10 not in retired)
            assert dst == slot(target), ("wrong round robin", current, target, hex(dst))
            loaded = saved if src == dst else words(dst, 14)
            expected = "__switch_return"
        elif event == "__switch_return":
            assert words(src, 14) == saved, "bad 14-word continuation save"
            assert continuation() == words(dst, 14) == loaded, "bad continuation restore"
            current = target
            assert top(current) - 8192 <= reg("sp") <= frame(current)
            if current not in started:
                assert loaded == [symbols["__restore"], frame(current)] + [0] * 12
            else:
                assert words(frame(current), 34) == frames[current], "suspended frame changed"
            switches += 1
            expected = "__restore"
        elif event == "__restore":
            assert reg("sp") == frame(current)
            tp = reg("tp")
            actual = words(frame(current), 34)
            if current not in started:
                sp = symbols["user_stacks"] + (current + 1) * 4096
                assert actual[:32] == [0, 0, sp] + [0] * 29
                assert actual[33] == 0x80400000 + current * 0x20000
                started.add(current)
                frames[current] = actual
            elif current in yielding:
                # The nonzero injected value survived suspension and the
                # continuation reload. Only resume_yield may replace it.
                assert frames[current][10] == 0x5A5A
                frames[current][10] = 0
                yielding.remove(current)
                yields += 1
            assert actual == frames[current], ("bad return frame", current)
            expected = "__user_return"
        elif event == "__user_return":
            assert reg("sscratch") == top(current) and reg("sstatus") & 0x100 == 0
            assert reg("tp") == tp, "__restore changed tp"
            returned = registers()
            assert all(returned[i] == frames[current][i] for i in range(34) if i != 4)
            expected = "__alltraps"
        elif event == "__alltraps":
            assert reg("sscratch") == top(current) and reg("sstatus") & 0x100 == 0
            assert reg("stvec") == symbols["__alltraps"]
            cause = reg("scause")
            if cause == 8 and reg("a7") == 124:
                gdb.execute("set $a0 = 0x5a5a")
            entry = registers()
            # The assembly leaves both x0 and tp slots untouched.
            previous = words(frame(current), 34)
            entry[0], entry[4] = previous[0], previous[4]
            expected = "trap_handler"
        elif event == "trap_handler":
            assert reg("sp") == reg("a0") == frame(current)
            assert reg("sscratch") == entry[2] and reg("scause") == cause
            assert words(frame(current), 34) == entry, ("bad 34-word trap save", current)
            frames[current] = entry
            expected = "__switch"
            if cause == ((1 << 63) | 5):
                assert reg("sie") & reg("sip") & 32, "expected pending enabled timer"
                ticks += 1
                expected = "sample"
            elif cause == 8:
                entry[33] += 4
                if entry[17] == 64:
                    assert entry[10] == 1
                    entry[10] = entry[12]
                    writes += 1
                    expected = "__restore"
                elif entry[17] == 124:
                    assert current in (7, 8, 9)
                    yielding.add(current)
                else:
                    assert current >= 3 and entry[17] == 93 and entry[10] == 0
                    retired.add(current)
            else:
                assert current < 3 and cause == (7, 2, 2)[current]
                retired.add(current)
            if len(retired) == 10:
                expected = "shutdown"
        else:
            assert event == "shutdown"
            assert (reg("a7"), reg("a6"), reg("a0"), reg("a1")) == (0x53525354, 0, 0, 0)
            assert started == retired == set(range(10)) and not yielding
            assert writes > 0 and yields == 15 and ticks > 0 and arms == ticks + 1
            assert switches == 10 + ticks + yields
            gdb.execute("continue", to_string=True)
            assert gdb.selected_thread() is None, "execution resumed after final SRST"
            print(f"10 images and initial frames, {switches} switches, {writes} writes, {yields} delayed "
                  f"yields, {ticks} timer traps, 3 faults, 7 exits, SRST")
            return


if __name__ == "__main__":
    run_probe(commands)
