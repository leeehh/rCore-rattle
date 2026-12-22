"""Run the shared verification framework with the chapter 9 regression cases."""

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
        for module in HERE.glob("*tests.rs"):
            shutil.copyfile(module, tests.parent / module.name)
        (out / "easy-fs/src").mkdir(parents=True)
        (out / "easy-fs/src/verified").symlink_to(out / "os/src/verified")
        binary = out / "tests"
        # Removing an operation can make a binding or import unused in the mutant.
        subprocess.run(["rustc", "--edition=2024", "--test", "-A", "unused",
                        tests, "-o", binary], check=True)
        result = subprocess.run([binary, "--exact", test], capture_output=True, text=True)
        if (result.returncode != 101 or f"test {test} ... FAILED" not in result.stdout
                or "panicked at" not in result.stdout):
            raise SystemExit(f"Expected {test} to fail {goal}\n{result.stdout}{result.stderr}")

    return check


def check_mutations(verified):
    cases = [
        ("interrupt.rs", "p.arm(KEYBOARD_IRQ, 1);", "", "unmask-requires-clause-enabled",
         rust_witness("device_tests::configure", "kernel-interrupt-configure")),
        ("mm/pte.rs", "*word = 0;", "*word = 1;", "returns-clause-erased"),
        ("mm/walk.rs", "if next % 2 == 0 {", "if next % 2 == 1 {", "returns-clause-exact"),
        ("sync.rs", "if *count <= ZERO {", "if *count < ZERO {", "returns-clause-balance"),
        ("sync.rs", "m.reacquire();", "", "returns-clause-ownership"),
        ("sync.rs", "*held = false;", "*held = true;", "returns-clause-state"),
        ("bss.rs", "port.write(address, 0);", "if offset + 1 < count { port.write(address, 0); }",
         "loop-offset-preserved", rust_witness("device_tests::startup", "kernel-bss-clear")),
        ("boot.rs", "port.enable_async();", "", "returns-clause-initialized",
         rust_witness("device_tests::startup", "kernel-boot-run")),
        ("boot.rs", "port.create_init();", "", "enable_async-requires-clause-order",
         rust_witness("device_tests::startup", "kernel-boot-run")),
        ("interrupt.rs", "KEYBOARD_IRQ => KEYBOARD", "KEYBOARD_IRQ => MOUSE", "returns-clause-selected",
         rust_witness("device_tests::irq", "kernel-interrupt-route")),
        ("interrupt.rs", "p.complete(id);", "", "returns-clause-complete",
         rust_witness("device_tests::irq", "kernel-interrupt-service")),
        ("interrupt.rs", "0x1000_1000 +", "0x1000_2000 +", "returns-clause-address"),
        ("input.rs", "if keys { KEYBOARD }", "if keys { MOUSE }", "returns-clause-keyboard",
         rust_witness("device_tests::events", "kernel-input-select")),
        ("input.rs", "0x1_0000_0000 +", "0x1_0000_0001 +", "returns-clause-word",
         rust_witness("device_tests::events", "kernel-input-encode")),
        ("input.rs", "count != 0", "count > 1", "returns-clause-signal"),
        ("gpu.rs", "USER_RW: u8 = 0x16", "USER_RW: u8 = 0x1e", "map-requires-clause-permission",
         rust_witness("device_tests::display", "kernel-gpu-framebuffer")),
        ("gpu.rs", "port.flush();", "", "returns-clause-done",
         rust_witness("device_tests::display", "kernel-gpu-flush")),
        ("gpu.rs", "source != dest", "source == dest", "returns-clause-private"),
        ("net/mod.rs", "*armed = false;", "*armed = true;", "returns-clause-once"),
        ("net/mod.rs", "(1, ip, local, remote)\n}", "(1, ip, remote, local)\n}", "returns-clause-triple"),
        ("net/mod.rs", "offset + capacity\n", "offset\n", "returns-clause-exact"),
        ("dma.rs", "pages >= end - current", "pages > end - current", "returns-clause-accepted"),
        ("dma.rs", "ppn * 4096\n", "ppn * 2048\n", "returns-clause-start"),
        ("block.rs", "queue.signal(entry.1);", "queue.signal(0);", "signal-requires-clause-match_token"),
        ("block.rs", "request.block_on(token);", "request.block_on(0);", "block_on-requires-clause-match_token"),
        ("block.rs", "request.unlock();", "", "switch-requires-clause-released"),
        ("block.rs", "request.switch();", "", "successful-requires-clause-resumed"),
        ("block.rs", "request.successful()", "true", "returns-clause-status"),
        ("block.rs", "if !asynchronous {", "if asynchronous {", "returns-then-asynchronous-clause-finished"),
        ("block.rs", "512 + slot * 16)", "512 + slot * 8)", "returns-clause-header"),
        ("block.rs", "token < 15 &&", "token <= 15 &&", "returns-clause-valid"),
        ("block.rs", "cursor % 16, if", "cursor % 8, if", "returns-clause-index"),
        ("trap.rs", "if m.depth == 0 {", "if m.depth == 1 {", "returns-clause-remembered"),
        ("trap.rs", "m.depth == 0 && m.saved", "m.depth == 0 || m.saved", "returns-clause-enable"),
        ("trap.rs", "    pc + 4\n", "    pc + 2\n", "returns-clause-next"),
        ("syscall.rs", "1000 => THREAD_CREATE", "460 => THREAD_CREATE", "returns-clause-selected"),
        ("timer.rs", "ticks + frequency / 100\n", "ticks + frequency / 10\n", "returns-clause-exact"),
        ("timer.rs", "expiry <= now", "expiry < now", "returns-clause-expired"),
        ("timer.rs", "q.wake_first();", "", "loop-left-preserved",
         rust_witness("timer_tests::same_deadline", "kernel-timer-drain")),
        ("trap.rs", "if !supervisor {", "if supervisor {", "returns-clause-effect",
         rust_witness("trap_tests::modes", "kernel-trap-dispatch")),
        ("trap.rs", "0x8000_0000_0000_0009", "0x8000_0000_0000_0008", "returns-clause-choice",
         rust_witness("trap_tests::modes", "kernel-trap-classify")),
        ("syscall.rs", "frame.read_reg(12)", "frame.read_reg(13)", "returns-clause-args",
         rust_witness("syscall_tests::ecall", "kernel-syscall-prepare")),
        ("task.rs", "(true, code)", "(false, code)", "returns-clause-take",
         rust_witness("device_tests::lifetime", "kernel-task-wait")),
        ("task.rs", "base + tid * 12288;", "base + tid * 8192;", "returns-clause-bottom",
         rust_witness("device_tests::lifetime", "kernel-task-stack")),
        ("fs/pipe.rs", "if writing && used == 32", "if writing && used >= 31", "returns-then-used-ge31-clause-selected"),
        ("fs/pipe.rs", "cells.set(tail, byte);", "", "returns-clause-append",
         rust_witness("device_tests::pipes", "kernel-fs-pipe-push")),
        ("fs/pipe.rs", "(ring.head + 1) % 32", "(ring.head + 2) % 32", "returns-clause-advance",
         rust_witness("device_tests::pipes", "kernel-fs-pipe-pop")),
        ("verified/bitmap.rs", "if !bits.test(index)", "if bits.test(index)", "returns-then-test-clause-free",
         rust_witness("storage_tests::bitmap_capacity", "verified-bitmap-first")),
        ("verified/bitmap.rs", "bits.store(bit, true);", "", "returns-clause-claim",
         rust_witness("storage_tests::bitmap_capacity", "verified-bitmap-allocate")),
        ("verified/bitmap.rs", "bits.store(bit, false);", "", "returns-clause-released",
         rust_witness("storage_tests::bitmap_capacity", "verified-bitmap-release")),
        ("verified/cache.rs", "if !slot.1 && victim == count", "if slot.1 && victim == count", "loop-index-preserved",
         rust_witness("storage_tests::cache_priority", "verified-cache-select")),
        ("verified/cache.rs", "line.write_back();", "", "clean-requires-clause-written",
         rust_witness("storage_tests::cache_sync", "verified-cache-sync")),
        ("verified/layout.rs", "(available + 4096) / 4097", "(available + 4095) / 4097", "returns-clause-fits",
         rust_witness("storage_tests::volume_tail", "verified-layout-geometry")),
        ("verified/layout.rs", "(count - 156 + 127) / 128", "(count - 156 + 126) / 128", "returns-clause-exact",
         rust_witness("storage_tests::tree_slots", "verified-layout-physical")),
        ("verified/layout.rs", "(3, pos / 129, col - 1)", "(3, pos / 129, col)", "returns-clause-bounds",
         rust_witness("storage_tests::tree_slots", "verified-layout-slot")),
        ("verified/inode.rs", "tree.visit(layout::slot(rank));", "", "loop-rank-preserved",
         rust_witness("storage_tests::suffix", "verified-inode-visit")),
        ("verified/inode.rs", "addr / 512, offset, done, take", "addr / 512, 0, done, take", "fragment-requires-clause-sequential",
         rust_witness("storage_tests::sector_transfer", "verified-inode-transfer")),
    ]

    def reject(case):
        file, *args = case
        project.reject(file if file.startswith("verified/") else f"kernel/{file}", *args)

    # Keep the verdict under os/target. Use local temporary storage for
    # short-lived test executables and caches. On NFS deleting an executable
    # after wait() can leave a busy .nfs file during directory cleanup.
    project = copy(verified)
    with tempfile.TemporaryDirectory(prefix="rcore-ch9-") as scratch:
        project.build = Path(scratch)
        with ThreadPoolExecutor(max_workers=int(os.environ.get("RCORE_CHECK_JOBS", 4))) as pool:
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

        # Assemble the three real source roots for the common driver. Mutants
        # use private copies and never change the OS or the host image packer.
        project = Verification(ROOT, name="ch9", modules=("hal", "kernel", "verified"))
        project.source = Path(tmp) / "sources"
        project.source.mkdir()
        for module in project.modules:
            base = ROOT / ("easy-fs/src" if module == "verified" else "os/src")
            shutil.copytree(base / module, project.source / module)
        project.run(check_mutations)


if __name__ == "__main__":
    main()
