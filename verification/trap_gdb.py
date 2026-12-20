"""Observe the real assembly-to-Rust handoff for the seven chapter 2 apps."""

from bss_gdb import run_probe


def commands(socket, symbols):
    apps = [(symbols[f"app_{i}_start"], symbols[f"app_{i}_end"]) for i in range(7)]
    return rf"""set pagination off
set confirm off
set print frame-arguments none
target remote {socket}
python
import struct
ram = gdb.selected_inferior()
trap, restore = {symbols["trap_handler"]}, {symbols["__restore"]}
for addr in (trap, restore):
    bp = gdb.Breakpoint("*" + hex(addr), type=gdb.BP_HARDWARE_BREAKPOINT, internal=True)
    bp.silent = True

def reg(name):
    return int(gdb.parse_and_eval("$" + name))

def frame_at(entry):
    gdb.execute("continue", to_string=True)
    assert reg("pc") == entry, "unexpected trap/restore order"
    addr = reg("a0")
    assert addr == {symbols["first_trap_frame"]}, "a0 does not point to the trap frame"
    return list(struct.unpack("<34Q", ram.read_memory(addr, 34 * 8)))

base, size = 0x80400000, 0x20000
writes = exits = faults = 0
for i, (start, end) in enumerate({apps}):
    initial = frame_at(restore)
    assert initial[33] == base and initial[32] & 0x100 == 0, "wrong entry PC or SPP"
    assert initial[:32] == [0, 0, {symbols["user_stack_top"]}] + [0] * 29, "stale GPR or SP"
    image = bytes(ram.read_memory(start, end - start))
    assert bytes(ram.read_memory(base, size)) == image.ljust(size, b'\x00'), "bad image or tail"
    while True:
        saved = frame_at(trap)
        cause = reg("scause")
        if i < 3:
            assert cause == (7, 2, 2)[i], "unexpected application fault"
            faults += 1
            break
        assert cause == 8, "expected a user ecall"
        if saved[17] == 93:
            assert saved[10] == 0, "nonzero exit status"
            exits += 1
            break
        assert saved[17] == 64 and saved[10] == 1, "expected write to stdout"
        # Only a0 and sepc may change before the same app resumes.
        saved[10] = saved[12]
        saved[33] += 4
        assert frame_at(restore) == saved, "wrong return frame after write"
        writes += 1

assert (faults, writes, exits) == (3, 61, 4), "unexpected trap counts"
# Keep both breakpoints armed until QEMU exits instead of restoring the last frame.
gdb.execute("continue", to_string=True)
assert gdb.selected_thread() is None, "application resumed after final exit"
print("7 fresh images and frames, 3 faults, 61 write returns, 4 exits, no final restore")
end
quit
"""


if __name__ == "__main__":
    run_probe(commands)
