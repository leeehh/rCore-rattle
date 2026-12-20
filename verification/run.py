"""Run the shared verification framework with the chapter 2 regression cases."""

from concurrent.futures import ThreadPoolExecutor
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
        shutil.copyfile(HERE / "tests.rs", tests)
        binary = out / "tests"
        subprocess.run(["rustc", "--edition=2021", "--test", tests, "-o", binary], check=True)
        result = subprocess.run([binary, "--exact", test], capture_output=True, text=True)
        if (result.returncode != 101 or f"test {test} ... FAILED" not in result.stdout
                or "panicked at" not in result.stdout):
            raise SystemExit(f"Expected {test} to fail {goal}\n{result.stdout}{result.stderr}")

    return check


def check_mutations(project):
    # Change only an executable expression. A frontend error, timeout, or an
    # unrelated proof error cannot count as rejecting a counterexample.
    zero = "port.write(address, 0);"
    clear = "bss::clear(port, start, end);"
    init = "port.init_log(ceiling);"
    trap = "port.init_trap();"
    cases = [
        ("exit.rs", "(code << 16) | 0x3333", "(code << 16) | 0x3334", "returns-clause-low"),
        ("bss.rs", "        end - start\n", "        end - start - 1\n", "returns-clause-ordered"),
        ("bss.rs", zero, "if offset + 1 < count { " + zero + " }", "loop-offset-preserved"),
        ("bss.rs", zero, "port.write(address, 1);", "write-requires-clause-zero"),
        ("bss.rs", zero, zero + " " + zero, "write-2-requires-clause-at_cursor"),
        ("bss.rs", zero, "port.write(end, 0);", "write-requires-clause-inside"),
        ("boot.rs", clear, "", "init_log-requires-clause-cleared"),
        ("boot.rs", clear + "\n    " + init, init + "\n    " + clear,
         "init_log-requires-clause-cleared"),
        ("boot.rs", init, init + " " + trap, "init_trap-requires-clause-logged"),
        ("boot.rs", 'println!("[kernel] Hello, world!");', "",
         "layout-layout-requires-clause-initialized"),
        ("boot.rs", "Hello, world!", "Hello, Rust!", "console_out!print-requires-clause-message"),
        ("boot.rs", "90m[TRACE]", "32m[TRACE]", "console_out!print-then-enabled-requires-clause-message"),
        ("boot.rs", "layout.text.0", "layout.data.0", "console_out!print-then-enabled-requires-clause-first"),
        ("boot.rs", "layout.stack.1, layout.stack.0", "layout.stack.0, layout.stack.1",
         "console_out!print-then-enabled-4-requires-clause-first"),
        ("boot.rs", "enabled(1, ceiling)", "enabled(2, ceiling)", "init_trap-requires-clause-drained"),
        ("boot.rs", trap, "", "init_batch-requires-clause-installed"),
        ("boot.rs", trap, trap + " " + trap, "init_trap-2-requires-clause-logged"),
        ("panic.rs", "port.report_panic();", "", "request_exit-requires-clause-reported"),
        ("panic.rs", "exit::FAILURE", "exit::SUCCESS", "request_exit-requires-clause-failure"),
        ("batch.rs", "self.next += 1;", "self.next += 2;", "returns-clause-step"),
        ("batch.rs", "self.next += 1;", "", "returns-clause-step"),
        ("batch.rs", "action == trap::WRITE", "action <= trap::EXIT", "returns-clause-step"),
        ("batch.rs", "loader::APP_BASE, sp, status", "loader::APP_BASE, 0, status",
         "returns-clause-start"),
        ("loader.rs", "port.clear_byte(zero);",
         "if zero + 1 < APP_SIZE_LIMIT { port.clear_byte(zero); }", "loop-zero-preserved"),
        ("loader.rs", "port.read_byte(offset)", "port.read_byte(0)",
         "read_byte-byte-requires-clause-position"),
        ("loader.rs", "port.write_byte(offset, byte);", "port.write_byte(offset, 0);",
         "loop-offset-preserved"),
        ("loader.rs", "port.fence_i();", "", "returns-clause-synced"),
        ("loader.rs", "let mut offset: u64 = 0;", "port.fence_i(); let mut offset: u64 = 0;",
         "fence_i-requires-clause-complete"),
        ("trap/context.rs", "status & !0x100", "status", "returns-clause-user"),
        ("trap/mod.rs", "ILLEGAL_INSTRUCTION => ILLEGAL", "ILLEGAL_INSTRUCTION => WRITE",
         "returns-clause-choice"),
        ("trap/mod.rs", "cx.sepc += 4;", "cx.sepc += 2;", "returns-clause-frame"),
        ("trap/mod.rs", "cx.a0, cx.a1, cx.a2", "cx.a1, cx.a0, cx.a2", "returns-clause-choice"),
        ("trap/mod.rs", "cx.a0 = value;", "cx.a1 = value;", "returns-clause-frame"),
        ("syscall/mod.rs", "_ => (UNKNOWN_SYSCALL, 0)", "_ => (0, 0)", "returns-clause-dispatch"),
        ("syscall/fs.rs", "port.write_user(addr, len);", "port.write_user(len, addr);",
         "returns-clause-output"),
        ("syscall/fs.rs", "(WRITE, len)", "(WRITE, 0)", "returns-clause-count"),
        ("syscall/process.rs", "raw as i32", "0", "returns-clause-status"),
    ]

    def reject(case):
        file, original, changed, goal = case
        witness = None
        if file == "boot.rs":
            witness = rust_witness("normal_boot", "kernel-boot-run")
        elif file == "trap/mod.rs":
            witness = rust_witness("trap_matrix", "kernel-trap-handle")
        elif file == "batch.rs" and goal == "returns-clause-start":
            witness = rust_witness("replace_image", "kernel-batch-prepare")
        project.reject(f"kernel/{file}", original, changed, goal, witness=witness)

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

        Verification(ROOT, name="ch2", modules=("hal", "kernel")).run(check_mutations)


if __name__ == "__main__":
    main()
