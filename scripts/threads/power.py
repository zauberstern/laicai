#!/usr/bin/env python3
"""Cuts the power on a server and its replicas, again and again.

    scripts/threads/power.py [--rounds 24] [--seed 1] [--binary target/release/laicai]

Three machines on this one: a server and two replicas, each with its own
directory, and `--agree majority`. Sixteen clients ask and propose bookings
without a pause. At a moment drawn from the seed some of the machines are
killed, and lose what they had written and not synced: the end of a file,
or any 512 bytes of it, or all of it, or by luck nothing (power.c keeps the
list). Then:

- whatever a client was answered has to be on two of the three machines;
- the server starts again on what it has left, with the same replicas, and
  neither of them may be left standing as one with another history;
- every fifth round one replica's copy is served instead, the longer of
  the two, and has to know everything that was answered;
- a person approves bookings that were reserved before the cut. One is
  approving when the power goes, too.

At the end the log and the journal are audited. Ends with 1 if anything was
lost. Linux and a C compiler.
"""

import argparse
import contextlib
import http.client
import json
import os
import pathlib
import random
import re
import shutil
import signal
import socket
import subprocess
import sys
import tempfile
import threading
import time

HERE = pathlib.Path(__file__).resolve().parent
ROOT = HERE.parent.parent
FEE = {"kind": "fee", "currency": "EUR", "amount": "0.01", "effective": "2026-06-02"}
CLIENTS = 16
SECTOR = 512


def port():
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


class Machine:
    """A directory, what is unsynced in it, and the process that writes there."""

    running = []

    def __init__(self, home, name, shim, listing=True):
        self.name, self.dir, self.lost = name, home / name, home / f"{name}.unsynced"
        self.dir.mkdir()
        self.lost.mkdir()
        self.said = home / f"{name}.said"
        self.shim, self.process, self.port = shim, None, None
        self.listing = listing

    def start(self, *command, slow):
        self.port = port()
        env = dict(os.environ, LD_PRELOAD=str(self.shim), SLOW_US=str(slow))
        if self.listing:
            env["POWER_DIR"] = str(self.lost)
        words = [str(word).replace("PORT", str(self.port)) for word in command]
        with open(self.said, "a", encoding="utf-8") as said:
            self.process = subprocess.Popen(words, stdout=subprocess.DEVNULL, stderr=said, env=env, cwd=ROOT)
        Machine.running.append(self.process)
        until = time.time() + 20
        while time.time() < until and self.process.poll() is None:
            try:
                socket.create_connection(("127.0.0.1", self.port), timeout=1).close()
                return
            except OSError:
                time.sleep(0.02)
        raise SystemExit(f"{self.name} did not start: {self.said.read_text(encoding='utf-8')[-2000:]}")

    def end(self):
        if self.process:
            self.process.send_signal(signal.SIGKILL)
            self.process.wait()
        self.process = None

    def lose(self, chance):
        """Takes away some of what no sync covered. Returns how many bytes."""
        gone = 0
        for path in self.dir.rglob("*"):
            listed = self.lost / str(path.stat().st_ino)
            if not path.is_file() or not listed.exists():
                continue
            raw = listed.read_bytes()
            size = path.stat().st_size
            writes = [
                (int.from_bytes(raw[n : n + 8], "little"), int.from_bytes(raw[n + 8 : n + 16], "little"))
                for n in range(0, len(raw) - 15, 16)
            ]
            how = chance.choices(["all", "end", "sectors", "nothing"], [4, 2, 2, 1])[0]
            first = min((at for at, _ in writes), default=size)
            if how == "end" and first < size:
                keep = chance.randint(first, size)
                os.truncate(path, keep)
                gone += size - keep
            elif how in ("all", "sectors"):
                with open(path, "r+b") as file:
                    for at, much in writes:
                        end = min(at + much, size)
                        for sector in range(at // SECTOR * SECTOR, end, SECTOR):
                            if how == "all" or chance.random() < 0.5:
                                here = max(sector, at)
                                length = min(sector + SECTOR, end) - here
                                file.seek(here)
                                file.write(bytes(length))
                                gone += length
                if how == "all" and chance.random() < 0.7:
                    os.truncate(path, first)
        for listed in self.lost.iterdir():
            listed.unlink()
        return gone


class Office:
    """The clients, and what they were answered."""

    def __init__(self, binary):
        def token(*more):
            said = subprocess.run([binary, "token", "--demo-keys", "--cell", "1", *more], capture_output=True, text=True, check=True)
            return said.stdout.strip()

        self.agent, self.person = token(), token("--reviewer", "ben")
        self.number, self.lock = 0, threading.Lock()
        self.heads, self.reserved, self.approved, self.failed = set(), [], set(), []
        # Approvals the power went during. They may count or not.
        self.unsure = set()

    @staticmethod
    def ask(line, path, token, body):
        line.request("POST", path, json.dumps(body), {"Authorization": f"Bearer {token}", "Content-Type": "application/json"})
        said = line.getresponse()
        return said.status, said.read()

    def call(self, line, tool, arguments):
        body = {"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": tool, "arguments": arguments}}
        status, said = self.ask(line, "/mcp", self.agent, body)
        head = re.search(rb'"root":"([0-9a-f]{64})"', said)
        if status == 200 and head:
            with self.lock:
                self.heads.add(bytes.fromhex(head[1].decode()))
        return status, said

    def client(self, at, proposes):
        line = http.client.HTTPConnection("127.0.0.1", at, timeout=30)
        try:
            while True:
                if not proposes:
                    self.call(line, "nav", {})
                    continue
                with self.lock:
                    self.number += 1
                    number = self.number
                status, said = self.call(line, "propose_booking", {"id": number, "reading": FEE, "second_reading": FEE})
                if status == 200 and b"reserved" in said:
                    with self.lock:
                        self.reserved.append(number)
        except (OSError, http.client.HTTPException):
            pass

    def person_at_work(self, at, chance):
        """Approves one booking after another, until the power goes."""
        with contextlib.suppress(OSError, http.client.HTTPException):
            while True:
                self.failed += self.approve(at, chance, 1)
                time.sleep(0.001)

    def approve(self, at, chance, most):
        """Approves some of what was reserved, and returns what could not be."""
        line = http.client.HTTPConnection("127.0.0.1", at, timeout=30)
        open_ones = [n for n in self.reserved if n not in self.approved | self.unsure]
        failed = []
        for number in chance.sample(open_ones, min(most, len(open_ones))):
            self.unsure.add(number)
            status, said = self.ask(line, "/review", self.person, {"reservation": number, "decision": "approve", "reviewed": True})
            self.unsure.remove(number)
            if b"posted" in said:
                self.approved.add(number)
            else:
                failed.append((number, status, said[:200]))
        return failed


def held(binary, machine):
    """What a replica's log counts, by its own word."""
    said = subprocess.run([binary, "replica", "--to", machine.dir], capture_output=True, text=True, check=True).stdout
    journal, log = map(int, re.search(r"(\d+) bytes of the journal and (\d+) of the log", said).groups())
    return journal, (machine.dir / "answers.log").read_bytes()[:log]


def main():
    want = argparse.ArgumentParser()
    want.add_argument("--rounds", type=int, default=24)
    want.add_argument("--seed", type=int, default=1)
    want.add_argument("--binary", default=str(ROOT / "target/release/laicai"))
    want.add_argument("--slow", type=int, default=1500, help="microseconds each sync takes longer")
    want = want.parse_args()
    chance, binary = random.Random(want.seed), want.binary
    home = pathlib.Path(tempfile.mkdtemp(prefix="laicai-power-"))
    shim = home / "power.so"
    subprocess.run(["cc", "-shared", "-fPIC", "-O2", "-o", shim, HERE / "power.c", "-ldl"], check=True)
    server, *replicas = (Machine(home, name, shim) for name in ("server", "one", "two"))
    office, wrong = Office(binary), []

    def serve(machine, *more):
        machine.start(
            binary, "serve", "--listen", "127.0.0.1:PORT", "--office", "examples/office.json", "--demo-keys",
            "--archive", machine.dir / "answers.log", "--journal", machine.dir / "books.journal", *more, slow=want.slow,
        )

    def replica(machine):
        machine.start(binary, "replica", "--listen", "127.0.0.1:PORT", "--to", machine.dir, slow=want.slow)

    for each in replicas:
        replica(each)
    lost, known = 0, set()
    for number in range(want.rounds):
        before = {each.name: len(each.said.read_text(encoding="utf-8")) if each.said.exists() else 0 for each in (server, *replicas)}
        serve(server, "--replicas", ",".join(f"127.0.0.1:{each.port}" for each in replicas))
        failed = office.approve(server.port, chance, 10)
        crowd = [threading.Thread(target=office.client, args=(server.port, n % 2 == 1)) for n in range(CLIENTS)]
        crowd.append(threading.Thread(target=office.person_at_work, args=(server.port, random.Random(chance.random()))))
        for one in crowd:
            one.start()
        # Sometimes a replica goes first, and the server goes on without it.
        early = chance.choice([None, None, None, *replicas])
        time.sleep(0.2 + chance.random() * 0.8)
        dead = [server]
        if early:
            early.end()
            dead.append(early)
            time.sleep(0.1 + chance.random() * 0.4)
        everybody = chance.random() < 0.5
        if everybody:
            dead += [each for each in replicas if each not in dead]
        server.process.send_signal(signal.SIGKILL)
        for each in dead:
            each.end()
        for one in crowd:
            one.join()
        lost_now = sum(each.lose(chance) for each in dead)
        lost += lost_now

        copies = [held(binary, each) for each in replicas]
        logs = [(server.dir / "answers.log").read_bytes(), *(log for _, log in copies)]
        # What was answered lately is near the end.
        fresh, known = office.heads - known, set(office.heads)
        few = [head for head in fresh if sum(log.rfind(head) >= 0 for log in logs) < 2]
        taken_over = ""
        if number % 5 == 4:
            longest = max(range(2), key=lambda n: (len(copies[n][1]), copies[n][0]))
            copy = Machine(home, f"over{number}", shim)
            for file in replicas[longest].dir.iterdir():
                shutil.copy(file, copy.dir)
            serve(copy)
            said = copy.said.read_text(encoding="utf-8")
            log = (copy.dir / "answers.log").read_bytes()
            missing = [head for head in office.heads if log.rfind(head) < 0]
            approved = set(office.approved)
            bad = office.approve(copy.port, chance, 10)
            office.approved = approved
            copy.end()
            taken_over = f", {replicas[longest].name} took over"
            if missing or bad or "dropped" in said:
                wrong.append((number, "taking over", len(missing), bad, said[-500:]))
        for each in replicas:
            if each in dead:
                replica(each)
        said = "".join(each.said.read_text(encoding="utf-8")[before[each.name]:] for each in (server, *replicas))
        refused = [line for line in said.splitlines() if "another history" in line or "one never had" in line or "less than it said" in line]
        failed += office.failed
        office.failed = []
        if failed or few or refused:
            wrong.append((number, failed, len(few), refused))
        print(
            f"round {number}: {'all three' if everybody else ' and '.join(each.name for each in dead)} down, {lost_now} bytes lost; "
            f"{len(office.heads)} heads and {len(office.reserved)} bookings answered so far, {len(office.approved)} approved{taken_over}"
            + (f"; WRONG {wrong[-1]}" if wrong and wrong[-1][0] == number else ""),
            flush=True,
        )

    # Once more, whole, and then the auditors.
    serve(server, "--replicas", ",".join(f"127.0.0.1:{each.port}" for each in replicas), "--agree", "all")
    wrong += office.approve(server.port, chance, 10**6)
    for each in (server, *replicas):
        each.end()
    notary = re.search(r"notary ([0-9a-f]{64})", server.said.read_text(encoding="utf-8"))[1]
    log, journal = server.dir / "answers.log", server.dir / "books.journal"
    for audit in (["verify-log", log, "--notary", notary], ["check-journal", journal, "--archive", log, "--notary", notary]):
        said = subprocess.run([binary, *audit], capture_output=True, text=True)
        print((said.stdout + said.stderr).strip()[:300])
        if said.returncode:
            wrong.append(audit)
    raw = log.read_bytes()
    missing = sum(raw.rfind(head) < 0 for head in office.heads)
    print(f"{want.rounds} cuts, {lost} bytes lost, {len(office.heads)} heads answered, {missing} missing; "
          f"{len(office.reserved)} bookings answered, {len(office.approved)} approved; {len(wrong)} wrong")
    if wrong or missing:
        print(wrong[:5], f"kept in {home}")
        return 1
    shutil.rmtree(home)
    return 0


if __name__ == "__main__":
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(2))
    try:
        sys.exit(main())
    finally:
        for left in Machine.running:
            left.kill()
