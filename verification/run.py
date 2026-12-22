"""Run the shared verification framework with the chapter 8 regression cases."""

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
        subprocess.run(["rustc", "--edition=2021", "--test", "-A", "unused",
                        tests, "-o", binary], check=True)
        result = subprocess.run([binary, "--exact", test], capture_output=True, text=True)
        if (result.returncode != 101 or f"test {test} ... FAILED" not in result.stdout
                or "panicked at" not in result.stdout):
            raise SystemExit(f"Expected {test} to fail {goal}\n{result.stdout}{result.stderr}")

    return check


def check_mutations(verified):
    # Each change touches executable code only. The common driver requires the
    # specified failed goal with a counterexample, or a concrete Rust witness.
    cases = [
        ("sync.rs", "if *count <= ZERO {", "if *count < ZERO {", "returns-clause-balance"),
        ("sync.rs", "m.reacquire();", "", "returns-clause-ownership"),
        ("sync.rs", "*held = false;", "*held = true;", "returns-clause-state"),
        ("deadlock.rs", "!row.1 || row.2", "!row.1 || !row.2", "returns-then-not-row-clause-selected"),
        ("deadlock.rs", "!mutex_ok || !sem_ok", "!mutex_ok && !sem_ok", "returns-clause-accepts"),
        ("task.rs", "s.phase = READY;", "s.phase = RUNNING;", "returns-clause-enqueue",
         rust_witness("thread_tests::phases_and_entry", "kernel-task-wake")),
        ("trap.rs", "cx.a0 = arg;", "cx.a0 = 0;", "returns-clause-start",
         rust_witness("thread_tests::phases_and_entry", "kernel-trap-thread")),
        ("task.rs", "queue.take(0);", "", "returns-clause-size",
         rust_witness("thread_tests::fifo", "kernel-task-fetch")),
        ("task.rs", "(true, code)", "(false, code)", "returns-clause-take",
         rust_witness("thread_tests::lifetime", "kernel-task-wait")),
        ("task.rs", "base + tid * 12288;", "base + tid * 8192;", "returns-clause-bottom",
         rust_witness("thread_tests::lifetime", "kernel-task-stack")),
        ("timer.rs", "expiry <= now", "expiry < now", "returns-clause-expired"),
        ("timer.rs", "q.wake_first();", "", "loop-left-preserved",
         rust_witness("thread_tests::alarms", "kernel-timer-drain")),
        ("trap.rs", "0xffff_ffff_ffff_e000 - tid * 4096", "0xffff_ffff_ffff_e000 - tid * 2048",
         "returns-clause-address", rust_witness("switch_tests::sibling_traps", "kernel-trap-trap_va")),
        ("argv.rs", "stack.put(dst + i, bytes.load(pa.1));", "stack.put(dst + i, 0);",
         "loop-i-preserved", rust_witness("argv_tests::pack_strings", "kernel-argv-copy")),
        ("process.rs", "frame.a1 = argv;", "frame.a1 = 0;", "returns-clause-entry",
         rust_witness("process_tests::replace_image", "kernel-process-exec")),
        ("fs/pipe.rs", "if writing && used == 32", "if writing && used >= 31", "returns-then-used-ge31-clause-selected"),
        ("fs/pipe.rs", "cells.set(tail, byte);", "", "returns-clause-append",
         rust_witness("pipe_tests::ring_fifo", "kernel-fs-pipe-push")),
        ("fs/pipe.rs", "(ring.head + 1) % 32", "(ring.head + 2) % 32", "returns-clause-advance",
         rust_witness("pipe_tests::ring_fifo", "kernel-fs-pipe-pop")),
        ("syscall.rs", "trap::FAULT => 11", "trap::FAULT => 4", "returns-clause-signal",
         rust_witness("fault_signals", "kernel-syscall-fault_number")),
        ("fs/fd.rs", "if !table.occupied(i)", "if table.occupied(i)", "returns-then-occupied-clause-free",
         rust_witness("files_tests::descriptor_slots", "kernel-fs-fd-first")),
        ("fs/fd.rs", "table.install(slot);", "", "returns-clause-valid",
         rust_witness("files_tests::descriptor_slots", "kernel-fs-fd-publish")),
        ("fs/fd.rs", "table.remove(fd);", "", "returns-clause-effect",
         rust_witness("files_tests::descriptor_slots", "kernel-fs-fd-close")),
        ("fs/fd.rs", "table.append(i);", "", "loop-i-preserved",
         rust_witness("files_tests::descriptor_slots", "kernel-fs-fd-inherit")),
        ("fs/fd.rs", "table.clear();", "", "returns-clause-empty",
         rust_witness("files_tests::descriptor_slots", "kernel-fs-fd-release")),
        ("fs/open.rs", "name.put(i, byte);", "", "loop-i-preserved",
         rust_witness("walk_tests::user_path", "kernel-fs-open-path")),
        ("fs/open.rs", "if flags & 0x600", "if flags & 0x400", "returns-clause-action",
         rust_witness("files_tests::open_flags", "kernel-fs-open-intent")),
        ("fs/inode.rs", "        size - offset", "        len", "returns-clause-exact",
         rust_witness("files_tests::file_extent", "kernel-fs-inode-extent")),
        ("fs/inode.rs", "len <= 8_468_480 - offset", "len < 8_468_480 - offset", "returns-clause-exact",
         rust_witness("files_tests::file_extent", "kernel-fs-inode-allowed")),
        ("fs/inode.rs", "if writing { 2u8 } else { 4u8 }", "if writing { 4u8 } else { 2u8 }", "returns-then-not-accessible-clause-granted",
         rust_witness("walk_tests::file_fragments", "kernel-fs-inode-transfer")),
        ("fs/inode.rs", "    offset + got", "    got", "returns-clause-exact",
         rust_witness("files_tests::file_extent", "kernel-fs-inode-advance")),
        ("fs/stat.rs", "links as u64", "mode as u64", "returns-clause-encoding",
         rust_witness("files_tests::stat_bytes", "kernel-fs-stat-byte")),
        ("fs/stat.rs", "80, false, 80, 0", "80, false, 79, 0", "returns-clause-written",
         rust_witness("walk_tests::stat_destination", "kernel-fs-stat-store")),
        ("fs/stdio.rs", "!writing && len == 1", "!writing && len <= 1", "returns-clause-allowed",
         rust_witness("files_tests::stream_modes", "kernel-fs-stdio-accepts")),
        ("fs/stdio.rs", "if !walk::translate_user(mem, root, va, 4).0 {",
         "if !walk::translate_user(mem, root, va, 4).0 { source.poll();",
         "returns-then-not-translate_user-clause-denied",
         rust_witness("walk_tests::retry_input", "kernel-fs-stdio-input")),
        ("trap.rs", "cx.a3)", "cx.a1)", "returns-clause-abi",
         rust_witness("switch_tests::link_arguments", "kernel-trap-arguments")),
        ("block.rs", "&& base % 4096 == 0", "", "returns-clause-layout"),
        ("block.rs", "pte & 31 == 7", "pte & 15 == 7", "returns-clause-mapped"),
        ("block.rs", "(payload, 512, flags, 2)", "(payload, 512, 3, 2)", "returns-clause-payload", rust_witness("device_tests::pinned_layout", "kernel-block-descriptor")),
        ("block.rs", "&& status == 0", "", "returns-clause-chain"),
        ("block.rs", "if !idle || sector", "if sector", "submit-requires-clause-idle"),
        ("block.rs", "port.wait();", "", "consume-requires-clause-complete"),
        ("block.rs", "let flags = if writing { 1 } else { 3 };", "let flags = if writing { 3 } else { 1 };", "submit-requires-clause-direction"),
        ('verified/directory.rs', 'len > 27', 'len > 28', 'loop-index-init'),
        ('verified/directory.rs', 'cell.0 != 0 && cell.1', 'cell.1', 'returns-then-cell-clause-found'),
        ('verified/directory.rs', 'ch == 0 || ch == 47', 'ch == 0', 'loop-index-preserved'),
        ('verified/vfs.rs', 'opened == current', 'opened <= current', 'returns-clause-identity'),
        ('verified/vfs.rs', 'port.retire(id, generation + 1);', '', 'clear-requires-clause-dead'),
        ('verified/vfs.rs', 'if exists {', 'if !exists {', 'returns-then-not-exists-clause-fresh'),
        ('verified/vfs.rs', 'offset > 8_468_480 - length', 'offset >= 8_468_480 - length', 'returns-clause-fits'),
        ('verified/vfs.rs', 'port.increment(id, links + 1);', '', 'returns-clause-count',
         rust_witness('directory_tests::publish_link', 'verified-vfs-add')),
        ('verified/vfs.rs', 'port.free(id);', '', 'sync-requires-clause-committed',
         rust_witness('directory_tests::retire_before_reuse', 'verified-vfs-remove')),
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
        ("bss.rs", "port.write(address, 0);", "if offset + 1 < count { port.write(address, 0); }",
         "loop-offset-preserved"),
        ("boot.rs", "port.activate_kernel();", "", "init_trap-requires-clause-mapped",
         rust_witness("normal_boot", "kernel-boot-run")),
        ("boot.rs", "port.sync_stacks();", "", "returns-clause-initialized",
         rust_witness("normal_boot", "kernel-boot-run")),
        ("timer.rs", "clock.set(deadline(ticks, span));", "clock.set(ticks);",
         "set-requires-clause-future"),
        ("trap.rs", "1 | 5 | 7 | 12 | 13 | 15 => FAULT", "5 | 7 | 13 | 15 => FAULT", "returns-clause-choice"),
        ("trap.rs", "status & !0x100", "status", "returns-clause-user"),
        ("context.rs", "id * 69632\n}", "id * 8192\n}", "returns-clause-top"),
        ("switch/trap.rt", "cpu.synced = true;", "cpu.synced = false;", "returns-clause-ordered"),
        ("process.rs", "(head, cursor)", "(cursor, cursor)", "returns-clause-choice",
         rust_witness("process_tests::allocator", "kernel-process-allocate")),
        ("process.rs", "frame.a0 = 0;", "frame.a0 = 1;", "returns-clause-child",
         rust_witness("process_tests::child_return", "kernel-process-fork_frame")),
        ("process.rs", "port.link();", "", "enqueue-requires-clause-linked",
         rust_witness("process_tests::child_return", "kernel-process-publish")),
        ("process.rs", "port.adopt(index);", "", "loop-index-preserved",
         rust_witness("process_tests::adopt_in_order", "kernel-process-exit")),
        ("process.rs", "if child.1 {", "if !child.1 {", "loop-index-preserved",
         rust_witness("process_tests::first_waitable", "kernel-process-wait")),
        ("process.rs", "port.remove(index);", "", "returns-clause-committed",
         rust_witness("process_tests::copyout_before_reap", "kernel-process-collect")),
        ("process.rs", "fields.1, fields.2);", "fields.1, 0);", "returns-clause-reset",
         rust_witness("process_tests::replace_image", "kernel-process-exec")),
        ("process.rs", "port.retire();", "", "returns-clause-replaced",
         rust_witness("process_tests::replace_image", "kernel-process-exec")),
        ("syscall.rs", "221 => EXEC", "221 => SPAWN", "returns-clause-selected",
         rust_witness("syscall_routes", "kernel-syscall-operation")),
        ("fs/stdio.rs", "event == 0xffff_ffff_ffff_ffff", "event == 0", "returns-clause-idle",
         rust_witness("walk_tests::retry_input", "kernel-fs-stdio-input")),
        ("syscall.rs", "p.3, p.2, 4 - p.2", "p.3, 0, 4 - p.2", "returns-clause-effect",
         rust_witness("walk_tests::cross_page_wait", "kernel-syscall-write_exit")),
        ("mm/frames.rs", "port.cancel(vpn);", "", "returns-then-not-install-clause-claimed"),
        ("mm/frames.rs", "unmap(port, start, stop);", "", "returns-clause-rollback"),
        ("mm/frames.rs", "if pair.0 == pair.1", "if pair.0 != pair.1", "returns-then-pair-pair-clause-alias"),
        ("mm/frames.rs", "port.copy(vpn, pair.0, pair.1);", "", "loop-vpn-preserved"),
        ("mm/frames.rs", "super::elf::load(page, 4096);", "", "returns-clause-copied"),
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
        ("mm/walk.rs", "bytes.copy_le(p.3, p.2, 16 - p.2, sec, usec);",
         "bytes.copy_le(p.3, 0, 16 - p.2, sec, usec);", "returns-clause-effect"),
    ]

    def reject(case):
        file, *args = case
        if file.endswith(".rs"):
            project.reject(file if file.startswith("verified/") else f"kernel/{file}", *args)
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

    # Keep the verdict under os/target. Use local temporary storage for
    # short-lived test executables and caches. On NFS deleting an executable
    # after wait() can leave a busy .nfs file during directory cleanup.
    project = copy(verified)
    with tempfile.TemporaryDirectory(prefix="rcore-ch8-") as scratch:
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
        project = Verification(ROOT, name="ch8", modules=("hal", "kernel", "verified"))
        project.source = Path(tmp) / "sources"
        project.source.mkdir()
        for module in project.modules:
            base = ROOT / ("easy-fs/src" if module == "verified" else "os/src")
            shutil.copytree(base / module, project.source / module)
        project.run(check_mutations)


if __name__ == "__main__":
    main()
