"""Compare ch9 and ch9-rattle on private copies of two identical easy-fs images."""

import argparse
from concurrent.futures import ThreadPoolExecutor
from contextlib import closing, contextmanager
from http.client import HTTPConnection
import json
import os
from pathlib import Path
import re
import selectors
import shutil
import socket
import subprocess
import tempfile
import time

from gdb_common import ROOT, env, qemu_args

TARGET = Path("target/riscv64gc-unknown-none-elf/release")
PROMPT = b">> "
HOST = "127.0.0.1"


def snapshot(work):
    """Archive the reference and copy the working tree without build artifacts."""
    ref = work / "ch9"
    ref.mkdir()
    for branch in ("ch9", "origin/ch9"):
        if not subprocess.run(["git", "rev-parse", "--quiet", "--verify", branch],
                              cwd=ROOT, stdout=subprocess.DEVNULL).returncode:
            break
    else:
        raise RuntimeError("Need a local ch9 or origin/ch9 reference")
    tree = subprocess.check_output(["git", "archive", branch, "os", "easy-fs",
                                    "rust-toolchain.toml", "bootloader"], cwd=ROOT)
    subprocess.run(["tar", "-xf", "-"], cwd=ref, input=tree, check=True)
    current = work / "ch9-rattle"
    current.mkdir()
    shutil.copy(ROOT / "rust-toolchain.toml", current)
    for name in ("os", "bootloader", "easy-fs", "easy-fs-fuse", "user-ch9"):
        shutil.copytree(ROOT / name, current / name,
                        ignore=shutil.ignore_patterns("target", ".git", "virt.out"))
    return ref, current


def build(root, *args):
    # Keep the checkout's normal shell image and build products untouched.
    subprocess.run(["make", "--no-print-directory", "MODE=release", "USER_MODE=release", *args], cwd=root / "os",
                   env=dict(env(), LOG="", MAKEFLAGS="", CARGO_TARGET_DIR="target",
                            CARGO_TERM_QUIET="true"), check=True)


def pack(current, test):
    build(current, "fs-img", f"TEST={int(test)}")
    disk = current / "user-ch9" / TARGET / "fs.img"
    return disk.rename(current.parent / ("tests.img" if test else "shell.img"))


def command(root, disk):
    private = root / disk.name
    shutil.copyfile(disk, private)
    return qemu_args(private, root / "os")


def usertests(root, disk, cases):
    p = subprocess.run(command(root, disk), cwd=root / "os", env=env(), stdin=subprocess.DEVNULL,
                       stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=300)
    log = p.stdout.decode(errors="replace").replace("\0", "")
    got = re.findall(r"Usertests: Test (\w+) in Process \d+ exited with code (-?\d+)", log)
    if (p.returncode or got != cases or "Usertests passed!" not in log
            or "Idle process exit with exit_code 0" not in log):
        raise RuntimeError(f"{root.name} usertests failed {got}\n{log[-1400:]}")
    print(f"{root.name} matched all {len(got)} expected exit codes", flush=True)
    return got


class Guest:
    def __init__(self, proc, events, qmp):
        self.proc = proc
        self.events = events
        self.qmp = qmp
        self.pending = bytearray()

    def expect(self, marker, timeout=15):
        deadline = time.monotonic() + timeout
        while marker not in self.pending:
            if not self.events.select(max(0, deadline - time.monotonic())):
                break
            chunk = os.read(self.proc.stdout.fileno(), 8192)
            if not chunk:
                break
            self.pending.extend(chunk)
        if marker not in self.pending:
            raise RuntimeError(f"Missing {marker!r} at {self.pending[-900:]!r}")
        end = self.pending.index(marker) + len(marker)
        data = bytes(self.pending[:end])
        del self.pending[:end]
        if b"panicked" in data.lower() or b"Error when executing" in data:
            raise RuntimeError(f"Guest failure {data[-900:]!r}")
        return data

    def issue(self, cmd):
        self.proc.stdin.write(cmd.encode() + b"\r")
        self.proc.stdin.flush()

    def execute(self, name, **args):
        payload = {"execute": name, "arguments": args}
        self.qmp.write(json.dumps(payload).encode() + b"\n")
        self.qmp.flush()
        while True:
            msg = json.loads(self.qmp.readline())
            if "error" in msg:
                raise RuntimeError(f"QMP {name} failed {msg}")
            if "return" in msg:
                return msg["return"]


@contextmanager
def session(root, args):
    sock = root / "qmp"
    cmd = args + ["-qmp", f"unix:{sock},server=on,wait=off"]
    with subprocess.Popen(cmd, cwd=root / "os", env=env(), stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                          stderr=subprocess.STDOUT) as p, selectors.DefaultSelector() as events:
        try:
            events.register(p.stdout, selectors.EVENT_READ)
            with socket.socket(socket.AF_UNIX) as conn:
                conn.settimeout(10)
                deadline = time.monotonic() + 10
                while not sock.exists() and p.poll() is None and time.monotonic() < deadline:
                    time.sleep(0.01)
                conn.connect(str(sock))
                with conn.makefile("rwb") as stream:
                    banner = json.loads(stream.readline())
                    if "QMP" not in banner:
                        raise RuntimeError("Missing QMP greeting")
                    q = Guest(p, events, stream)
                    q.execute("qmp_capabilities")
                    boot = q.expect(PROMPT)
                    if b"Rust user shell" not in boot:
                        raise RuntimeError(f"Unexpected shell output {boot[-1000:]!r}")
                    listing = re.search(rb"/\*+ APPS \*+\n(.*?)\n\*+/", boot.replace(b"\r", b""), re.S)
                    if not listing:
                        raise RuntimeError(f"Missing app directory {boot[-1000:]!r}")
                    # The reference initializes the block device lazily, after
                    # printing the directory header. Ignore its colored INFO lines.
                    lines = listing[1].decode().splitlines()
                    yield q, sorted(line for line in lines if not line.startswith("\x1b[34m[ INFO] "))
        finally:
            if p.poll() is None:
                p.terminate()
                try:
                    p.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    p.kill()


def inputs(q):
    def move(delta):
        q.execute("input-send-event", events=[{"type": "rel", "data": {"axis": "x", "value": delta}}])

    def key(code):
        q.execute("send-key", keys=[{"type": "qcode", "data": code}], **{"hold-time": 30})
        time.sleep(0.1)  # Wait for the scheduled release before the next key.

    # Both queues already contain data when the first event_get executes.
    move(4)
    time.sleep(0.08)
    key("a")
    q.issue("inputdev_event")
    q.expect(b"Input device event test")
    data = q.expect(b"Mouse(X(4))")
    move(7)
    data += q.expect(b"Mouse(X(7))")
    key("b")
    data += q.expect(b"Key(B, Release)")
    key("ret")
    data += q.expect(PROMPT)
    got = re.findall(rb"(?:Key|Mouse)\([^\r\n]+\)", data)
    expected = [b"Key(A, Press)", b"Key(A, Release)", b"Mouse(X(4))", b"Mouse(X(7))",
                b"Key(B, Press)", b"Key(B, Release)", b"Key(Enter, Press)"]
    if got != expected:
        raise RuntimeError(f"Input ordering or event loss {got!r}")
    return got


def graphics(q, path):
    q.issue("gui_shape")
    q.expect(PROMPT)
    q.execute("screendump", filename=str(path))
    with path.open("rb") as image:
        if [image.readline().strip() for _ in range(3)] != [b"P6", b"1280 800", b"255"]:
            raise RuntimeError("Unexpected framebuffer geometry")
        pixels = image.read()
    # Count aligned RGB triples. The full image is compared across kernels too.
    colors = (b"\xff\x00\x00", b"\x00\xff\x00", b"\x00\x00\xff")
    counts = [sum(pixels[i:i + 3] == c for i in range(0, len(pixels), 3)) for c in colors]
    if len(pixels) != 1280 * 800 * 3 or counts != [30000, 27640, 88460]:
        raise RuntimeError(f"Unexpected RGB counts {counts}")
    return pixels


def datagram(q):
    with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as server:
        server.bind((HOST, 26099))  # The destination hard-coded in udp.rs.
        server.settimeout(10)
        q.issue("udp")
        request, peer = server.recvfrom(1024)
        if request != b"Hello rCoreOS user program!":
            raise RuntimeError(f"Unexpected UDP output {request!r}")
        server.sendto(b"rCore ch9 reply", peer)
        if b"receive reply <rCore ch9 reply>" not in q.expect(PROMPT):
            raise RuntimeError("Missing UDP reply")
        return request


def http(q, port):
    q.issue("tcp_simplehttp")
    q.expect(b"accepting port")
    nic = next(item["path"] for item in q.execute("x-query-virtio") if item["name"] == "virtio-net")
    # accept() logs before the first VirtIO receive initializes the NIC.
    deadline = time.monotonic() + 10
    while "DRIVER_OK" not in str(q.execute("x-query-virtio-status", path=nic)["status"]):
        if time.monotonic() >= deadline:
            raise RuntimeError("VirtIO net driver did not become ready")
        time.sleep(0.01)
    bodies = []
    for path in ("/", "/close"):
        with closing(HTTPConnection(HOST, port, timeout=12)) as client:
            client.request("GET", path, headers={"Connection": "close"})
            reply = client.getresponse()
            body = reply.read()
            if reply.status != 200 or not body or (b"server closed" in body) != (path == "/close"):
                raise RuntimeError(f"Invalid HTTP response to {path}")
            bodies.append(body)
        q.expect(b"accepting port" if path == "/" else b"finish tcp test")
    q.expect(PROMPT)
    return bodies


def devices(root, disk):
    args = command(root, disk)
    with socket.socket() as reservation:
        reservation.bind((HOST, 0))
        port = reservation.getsockname()[1]
    args[args.index("-netdev") + 1] = f"user,id=net0,hostfwd=tcp:{HOST}:{port}-:80"
    with session(root, args) as (q, names):
        source = root.parent / "ch9-rattle/user-ch9/src/bin"
        if names != sorted(p.stem for p in source.glob("*.rs")):
            raise RuntimeError(f"Unexpected directory {names}")
        tree = q.execute("human-monitor-command", **{"command-line": "info qtree"})
        slots = re.findall(r"mmio (0*1000[0-9]000)/[^\n]+\s+bus: virtio-mmio-bus\.(\d+)"
                           r"\s+type virtio-mmio-bus\s+dev: virtio-([a-z]+)-device", tree)
        mapping = sorted((int(addr, 16), int(slot), name) for addr, slot, name in slots)
        virtio = ["net", "mouse", "keyboard", "gpu", "blk"]
        if mapping != [(0x10001000 + 4096 * i, i, name) for i, name in enumerate(virtio, 3)]:
            raise RuntimeError(f"Unexpected device layout {mapping}")
        q.issue("hello_world")
        if b"Hello world from user mode program!" not in q.expect(PROMPT):
            raise RuntimeError("Shell command failed")
        observed = dict(events=inputs(q), display=graphics(q, root / "screen.ppm"),
                        udp=datagram(q), http=http(q, port))
    print(f"{root.name} directory ({len(names)} apps), shell, keyboard/mouse, framebuffer, UDP and HTTP passed", flush=True)
    return observed


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--devices-only", action="store_true", help="skip the 43 usertest cases")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="rcore-ch9-") as tmp, ThreadPoolExecutor(2) as pool:
        ref, current = snapshot(Path(tmp))
        kernels = [pool.submit(build, root, str(TARGET / "os.bin")) for root in (ref, current)]
        normal = pack(current, False)
        if not args.devices_only:
            tests = pack(current, True)
        for future in kernels:
            future.result()
        # The UDP applications use the same port. Serialize the device sessions
        # and diagnose setup errors before starting both long test suites.
        expected = devices(ref, normal)
        got = devices(current, normal)
        for item in expected:
            if expected[item] != got[item]:
                raise RuntimeError(f"ch9 discrepancy in {item}")
        if not args.devices_only:
            source = (current / "user-ch9/src/bin/usertests.rs").read_text()
            cases = re.findall(r'^\s*\("([^"]+)\\0".*?, (-?\d+)\),', source, re.M)
            if len(cases) != 43:
                raise RuntimeError(f"Expected 43 usertests, found {len(cases)}")
            runs = [pool.submit(usertests, root, tests, cases) for root in (ref, current)]
            if runs[0].result() != runs[1].result():
                raise RuntimeError("ch9 discrepancy in usertest exit codes")
        print("ch9 differential regression passed")


if __name__ == "__main__":
    main()
