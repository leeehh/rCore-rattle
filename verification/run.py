"""Run the shared verification framework with the chapter 4 regression cases."""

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
        for module in ("tests.rs", "switch_tests.rs", "walk_tests.rs", "frames_tests.rs"):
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
    # Each change touches executable code only. The common driver requires the
    # specified failed goal with a counterexample, or a concrete Rust witness.
    cases = [
        ("bss.rs", "port.write(address, 0);", "if offset + 1 < count { port.write(address, 0); }",
         "loop-offset-preserved"),
        ("boot.rs", "port.activate_kernel();", "", "init_trap-requires-clause-mapped",
         rust_witness("normal_boot", "kernel-boot-run")),
        ("boot.rs", "images.sync();", "", "returns-clause-ready",
         rust_witness("first_switch_after_new_stacks", "kernel-boot-prepare")),
        ("timer.rs", "clock.set(deadline(ticks, span));", "clock.set(ticks);",
         "set-requires-clause-future"),
        ("task.rs", "checked < self.total", "checked + 1 < self.total", "returns-clause-first",
         rust_witness("switch_tests::scheduling", "kernel-task-impl-Scheduler-find_next")),
        ("task.rs", "self.retired |= bit(self.current);", "", "returns-clause-step",
         rust_witness("switch_tests::scheduling", "kernel-task-impl-Scheduler-schedule")),
        ("trap.rs", "5 | 7 | 13 | 15 => FAULT", "7 | 13 | 15 => FAULT", "returns-clause-choice"),
        ("trap.rs", "status & !0x100", "status", "returns-clause-user"),
        ("context.rs", "id * 12288\n}", "id * 8192\n}", "returns-clause-top"),
        ("switch/trap.rt", "cpu.synced = true;", "cpu.synced = false;", "returns-clause-ordered"),
        ("syscall.rs", "id < 500\n}", "id < 499\n}", "returns-clause-valid"),
        ("syscall.rs", "222 => MMAP", "222 => MUNMAP", "returns-clause-selected",
         rust_witness("accounting", "kernel-syscall-enter")),
        ("syscall.rs", "row.put_count(id, next_count(value));", "row.put_count(id, value);",
         "returns-clause-recorded", rust_witness("accounting", "kernel-syscall-enter")),
        ("mm/elf.rs", "guard + 4096,", "guard + 8192,", "returns-clause-guard"),
        ("mm/elf.rs", "entry < end\n}", "entry <= end\n}", "returns-clause-executable"),
        ("mm/elf.rs", "page.write(offset, value);", "page.write(offset, 0);", "loop-offset-preserved",
         rust_witness("elf_tail_and_bss", "kernel-mm-elf-load")),
        ("mm/elf.rs", "flags += 8;", "flags += 4;", "returns-clause-exec"),
        ("trap.rs", "p.1 & 31 == flags", "p.1 & 15 == flags", "returns-clause-exact",
         rust_witness("switch_tests::checked_return", "kernel-trap-reserved")),
        ("mm/pte.rs", "(page << 10) + flags as u64", "(page << 9) + flags as u64", "returns-clause-packed"),
        ("mm/pte.rs", "*word = 0;", "*word = 1;", "returns-clause-erased"),
        ("mm/frames.rs", "if view.valid(vpn) != required", "if view.valid(vpn) == required",
         "returns-then-valid-required-clause-conflict"),
        ("mm/frames.rs", "port.install(vpn, flags | 1)", "port.install(vpn, flags)", "loop-vpn-preserved"),
        ("mm/frames.rs", "!recycled", "recycled", "returns-clause-issued"),
        ("mm/frames.rs", "(cursor, cursor + 1)", "(cursor, cursor)", "returns-clause-advance"),
        ("mm/frames.rs", "if amount > old - bottom", "if amount >= old - bottom", "returns-clause-shrink"),
        ("mm/frames.rs", "anonymous && a == start", "a == start", "returns-clause-matches"),
        ("mm/frames.rs", "port.clear_leaf(vpn);", "", "release-requires-clause-next"),
        ("mm/frames.rs", "port.clear_byte(offset);", "", "loop-offset-preserved"),
        ("mm/frames.rs", "16 + 2 * prot", "2 * prot", "returns-clause-flags"),
        ("mm/walk.rs", "((va >> 30) % 512,", "((va >> 29) % 512,", "returns-clause-fields"),
        ("mm/walk.rs", "if !last.0 {", "if last.0 {", "returns-clause-plan"),
        ("mm/walk.rs", "pte & 6 != 4", "pte & 6 != 2", "returns-clause-leaf"),
        ("mm/walk.rs", "va >= 0xffff_ffc0_0000_0000", "va > 0xffff_ffc0_0000_0000", "returns-clause-valid"),
        ("mm/walk.rs", "first % 2 == 0", "first % 2 == 1", "returns-clause-exact"),
        ("mm/walk.rs", "pte & mask == mask", "pte & mask != mask", "returns-clause-mask"),
        ("mm/walk.rs", "out.fragment(piece.1, n);", "out.fragment(0, n);", "loop-cursor-preserved"),
        ("mm/walk.rs", "bytes.write_user_byte(pa.1, value as u8);",
         "bytes.write_user_byte(pa.1, 0);", "returns-clause-effect"),
        ("mm/walk.rs", "bytes.copy_time(p.3, p.2, 16 - p.2, sec, usec);",
         "bytes.copy_time(p.3, 0, 16 - p.2, sec, usec);", "returns-clause-effect"),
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

        Verification(ROOT, name="ch4", modules=("hal", "kernel")).run(check_mutations)


if __name__ == "__main__":
    main()
