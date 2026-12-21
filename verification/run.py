"""Run the shared verification framework with the chapter 3 regression cases."""

from concurrent.futures import ThreadPoolExecutor
from copy import copy
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent


def rust_witness(test, function):
    """Check an actual failing Rust execution when AnTT omits a numeric witness."""
    def check(out, goal, diagnostics):
        if f"error: `{function}` has goals" not in diagnostics:
            raise SystemExit(f"Expected {function} to fail {goal}\n{diagnostics}")
        tests = out / "verification/tests.rs"
        tests.parent.mkdir()
        for module in ("tests.rs", "scheduler_tests.rs", "syscall_tests.rs"):
            shutil.copyfile(HERE / module, tests.parent / module)
        binary = out / "tests"
        # Removing an operation can make a binding or import unused in the mutant.
        subprocess.run(["rustc", "--edition=2021", "--test", "-A", "unused",
                        tests, "-o", binary], check=True)
        result = subprocess.run([binary, "--exact", test], capture_output=True, text=True)
        if (result.returncode != 101 or f"test {test} ... FAILED" not in result.stdout
                or "panicked at" not in result.stdout):
            raise SystemExit(f"Expected {test} to fail {goal}\n{result.stdout}{result.stderr}")

    return check


def check_mutations(project):
    # Change only an executable expression. A frontend error, timeout, or an
    # unrelated proof error cannot count as rejecting a counterexample.
    trap = "syscall_tests::trap_matrix"
    schedule = "scheduler_tests::every_live_set"
    find_next = rust_witness(schedule, "kernel-task-impl-Scheduler-find_next")
    context = rust_witness("initial_context", "kernel-context-initial")
    dispatch = rust_witness("dispatch_events", "kernel-dispatch-on_trap")
    handle = rust_witness(trap, "kernel-trap-handle")
    yielding = "action == WRITE || action == TIME || action == TRACE"
    cases = [
        # Boot, panic and initialization order.
        ("bss.rs", "port.write(address, 0);", "if offset + 1 < count { port.write(address, 0); }",
         "loop-offset-preserved"),
        ("boot.rs", "port.init_heap();", "", "init_trap-requires-clause-heap",
         rust_witness("normal_boot", "kernel-boot-run")),
        ("boot.rs", "super::loader::load_all(images, total);", "", "returns-clause-loaded"),
        ("boot.rs", "super::timer::init(clock);", "", "returns-clause-armed"),
        ("panic.rs", "port.request_exit(0x5352_5354)", "port.request_exit(0)",
         "request_exit-requires-clause-failure"),

        # An image must be cleared, copied into its own slot and fenced.
        ("loader.rs", "port.clear_byte(zero);",
         "if zero + 1 < APP_SIZE_LIMIT { port.clear_byte(zero); }", "loop-zero-preserved"),
        ("loader.rs", "port.write_byte(offset, byte);", "port.write_byte(offset, 0);",
         "loop-offset-preserved"),
        ("loader.rs", "port.install(index, entry(index));", "", "loop-index-preserved"),
        ("loader.rs", "port.install(index, entry(index));", "port.install(index, APP_BASE);",
         "install-requires-clause-place"),
        ("loader.rs", "port.fence_i();", "", "returns-clause-synced"),

        # Initial __switch and __restore frames, including SPP.
        ("context.rs", "ra: restore,", "ra: 0,", "returns-clause-saved", context),
        ("context.rs", "sp: kernel_sp - 272", "sp: kernel_sp - 264", "returns-clause-frame", context),
        ("trap/context.rs", "status & !0x100", "status", "returns-clause-user"),

        # Timer arithmetic, enable, rearm and round-robin scheduling.
        ("timer.rs", "        last\n", "        0\n", "returns"),
        ("timer.rs", "clock.enable();", "", "program-requires-clause-on"),
        ("timer.rs", "clock.set(deadline(ticks, span));", "clock.set(ticks);",
         "set-requires-clause-future"),
        ("task.rs", "checked < self.total", "checked + 1 < self.total", "returns-clause-first", find_next),
        ("task.rs", "self.current + checked + 1", "self.current + checked",
         "loop-checked-preserved", find_next),
        ("task.rs", "self.retired |= bit(self.current);", "", "returns-clause-step",
         rust_witness(schedule, "kernel-task-impl-Scheduler-schedule")),
        ("task.rs", "self.retired & bit(id) != 0", "self.retired & bit(id) == 0",
         "returns-clause-found", rust_witness(schedule, "kernel-task-impl-Scheduler-retired_at")),

        # Only a timer requires a new alarm. Yield suspends, exit retires.
        ("dispatch.rs", "timer::program(clock);", "", "returns-clause-alarm", dispatch),
        ("dispatch.rs", "trap::YIELD => tasks.schedule(false)", "trap::YIELD => tasks.schedule(true)",
         "returns-clause-decision", dispatch),
        ("dispatch.rs", "tasks.schedule(true)", "tasks.schedule(false)", "returns-clause-decision", dispatch),
        ("dispatch.rs", "_ => KEEP", "_ => tasks.schedule(false)", "returns-clause-decision", dispatch),

        # Full scause, ECALL return PC and the delayed write to a0 on yield.
        ("trap/mod.rs", "SUPERVISOR_TIMER => TIMER", "SUPERVISOR_TIMER => STORE", "returns-clause-choice"),
        ("trap/mod.rs", "cx.sepc += 4;", "cx.sepc += 2;", "returns-clause-frame", handle),
        ("trap/mod.rs", yielding, yielding + " || action == YIELD", "returns-clause-frame", handle),
        ("trap/mod.rs", "cx.a0 = 0;", "cx.a0 = 1;", "returns-clause-returned"),

        # Account at entry, including trace itself. Preserve the ABI operands.
        ("syscall/mod.rs", "count::record(port, id);", "", "returns-clause-recorded",
         rust_witness(trap, "kernel-syscall-syscall")),
        ("syscall/count.rs", "if id < 411 {\n        let value", "if id < 410 {\n        let value",
         "returns-clause-recorded", rust_witness(trap, "kernel-syscall-count-record")),
        ("syscall/process.rs", "value as u8", "0", "returns-clause-access"),
        ("syscall/process.rs", "us % 1_000_000", "0", "returns-clause-stamp"),
        ("syscall/fs.rs", "port.write_user(addr, len);", "port.write_user(len, addr);",
         "returns-clause-output"),
        # Check that the hardware *implementations* are constrained too.
        ("csr.rt", "else { preserve | 0x20 }", "else { preserve | 0x40 }",
         "returns-clause-packed"),
        ("csr.rt", "else { preserve | 0x22 }", "else { preserve | 0x20 }",
         "returns-clause-packed"),
        ("timer.rt", "timer.enabled && timer.pending && (!supervisor || status & 2 == 2)",
         "timer.enabled && timer.pending && status & 2 == 2", "returns-clause-deliver"),
        ("timer.rt", "self.ticks >= self.deadline", "self.ticks > self.deadline",
         "returns-clause-expiry"),
        ("trap.rt", "cpu.sepc = cpu.pc;", "cpu.sepc = cpu.stvec;", "returns-clause-entry"),
    ]

    def reject(case):
        file, *args = case
        if file.endswith(".rs"):
            project.reject(f"kernel/{file}", *args)
            return
        # The shared driver mutates Rust. Redirect only this model case to a
        # private chapter tree, keeping all contracts and proofs unchanged.
        original, changed, goal = args
        with tempfile.TemporaryDirectory(dir=project.build) as tmp:
            out = Path(tmp)
            mutant = copy(project)
            mutant.chapter = shutil.copytree(project.chapter, out / "verification")
            path = mutant.chapter / "platform" / file
            source = path.read_text()
            if source.count(original) != 1:
                raise SystemExit(f"Update the test mutation for {file}")
            path.write_text(source.replace(original, changed))
            mutant.compile(project.source, out, rejection=goal)

    # Each mutation has a private source tree, MIR and proof files.
    with ThreadPoolExecutor(max_workers=int(os.environ.get("RCORE_CHECK_JOBS", 1))) as pool:
        list(pool.map(reject, cases))
    print(f"Rejected {len(cases)} mutations")


def main():
    # Load the driver, runtime and converter from the same local main snapshot.
    with tempfile.TemporaryDirectory() as tmp:
        if "RCORE_TOOLS" in os.environ:
            tools = Path(os.environ["RCORE_TOOLS"]).resolve()
        else:
            tools = Path(tmp)
            archive = subprocess.check_output(["git", "archive", "main:tools"], cwd=ROOT)
            subprocess.run(["tar", "-x", "-C", tools], input=archive, check=True)
        sys.path.insert(0, str(tools / "verification"))
        from driver import Verification

        Verification(ROOT, name="ch3", modules=("hal", "kernel")).run(check_mutations)


if __name__ == "__main__":
    main()
