"""Run the shared verification framework with the chapter 1 regression cases."""

import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent


def check_boot_mismatch(out, goal, diagnostics):
    if "error: `kernel-boot-run` has goals" not in diagnostics:
        raise SystemExit(f"Expected a boot proof error\n{diagnostics}")
    # With string arguments in boot::run the solver can omit concrete witnesses.
    # Reproduce the failure with rustc on the same changed kernel and macros.
    tests = out / "verification/tests.rs"
    tests.parent.mkdir()
    shutil.copyfile(HERE / "tests.rs", tests)
    binary = out / "tests"
    subprocess.run(["rustc", "--edition=2021", "--test", tests, "-o", binary], check=True)
    result = subprocess.run([binary, "--exact", "normal_boot"], capture_output=True, text=True)
    expected = ("BSS still contains nonzero bytes" if goal == "init_log-requires-clause-cleared"
                else "failed: ceiling=")
    if result.returncode != 101 or expected not in result.stdout:
        raise SystemExit(f"Expected a boot mismatch for {goal}\n{result.stdout}{result.stderr}")


def check_mutations(project):
    # Change only an executable expression. A frontend error, timeout, or an
    # unrelated proof error cannot count as rejecting a counterexample.
    zero = "port.write(address, 0);"
    clear = "bss::clear(port, start, end);"
    init = "port.init_log(ceiling);"
    exit_ok = "port.request_exit(exit::exit_word(exit::SUCCESS))"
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
        ("boot.rs", init, init + " " + exit_ok + ";", "request_exit-requires-clause-complete"),
        ("boot.rs", 'println!("[kernel] Hello, world!");', "",
         "layout-layout-requires-clause-initialized"),
        ("boot.rs", "Hello, world!", "Hello, Rust!", "console_out!print-requires-clause-message"),
        ("boot.rs", "90m[TRACE]", "32m[TRACE]", "console_out!print-then-enabled-requires-clause-message"),
        ("boot.rs", "layout.text.0", "layout.data.0", "console_out!print-then-enabled-requires-clause-first"),
        ("boot.rs", "layout.stack.1, layout.stack.0", "layout.stack.0, layout.stack.1",
         "console_out!print-then-enabled-4-requires-clause-first"),
        ("boot.rs", "enabled(1, ceiling)", "enabled(2, ceiling)", "request_exit-requires-clause-drained"),
        ("boot.rs", exit_ok, "", "returns-clause-sent"),
        ("boot.rs", exit_ok, exit_ok + "; " + exit_ok, "request_exit-2-requires-clause-complete"),
        ("panic.rs", "port.report_panic();", "", "request_exit-requires-clause-complete"),
        ("panic.rs", "exit::FAILURE", "exit::SUCCESS", "request_exit-requires-clause-failure"),
    ]
    for file, original, changed, goal in cases:
        witness = check_boot_mismatch if file == "boot.rs" else None
        project.reject(f"kernel/{file}", original, changed, goal, witness=witness)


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

        Verification(ROOT, name="ch1", modules=("hal", "kernel")).run(check_mutations)


if __name__ == "__main__":
    main()
