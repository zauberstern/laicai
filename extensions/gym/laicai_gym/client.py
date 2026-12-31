"""Talks to `laicai gym serve` over its standard input and output."""

import json
import os
import shutil
import subprocess

import numpy as np

START, STEP, LOOK, CHECK, FORK, SOME = 1, 2, 3, 4, 5, 6


class Refused(Exception):
    """The server did not do what it was asked, and says why."""


def command():
    """The laicai binary: $LAICAI, or whatever `laicai` is on the path."""
    found = os.environ.get("LAICAI") or shutil.which("laicai")
    if not found:
        raise FileNotFoundError("no laicai on the path; set LAICAI to the binary")
    return found


class Server:
    """Many games at once, each on one market of one of `days`.

    Keyword arguments are the server's flags: `steps=300, step_ms=1000,
    taker_fee=70000, fee_curved=True, record="run.record"`. Everything that
    goes in and comes out is whole numbers. `sees` names the columns of
    what an agent sees, and `at["position"]` is that column's place.
    """

    def __init__(self, days, games=1, agents=1, **flags):
        args = [command(), "gym", "serve", "--games", str(games), "--agents", str(agents)]
        for day in days:
            args += ["--day", str(day)]
        for name, value in flags.items():
            if value is True:
                args.append("--" + name.replace("_", "-"))
            elif value is not None and value is not False:
                args += ["--" + name.replace("_", "-"), str(value)]
        self.process = subprocess.Popen(args, stdin=subprocess.PIPE, stdout=subprocess.PIPE)
        line = self.process.stdout.readline()
        if not line:
            raise Refused(f"laicai gym serve ended with {self.process.wait()}; it says why above")
        self.hello = json.loads(line)
        self.games, self.agents = games, agents
        self.days, self.sees, self.resumed = self.hello["days"], self.hello["sees"], self.hello["resumed"]
        self.at = {name: i for i, name in enumerate(self.sees)}

    def send(self, words):
        """Sends a request without waiting for its answer."""
        words = np.asarray(words, "<i8")
        self.process.stdin.write(np.uint32(words.nbytes).tobytes() + words.tobytes())
        self.process.stdin.flush()

    def answer(self):
        """The answer to the oldest request not answered yet."""
        length = self.process.stdout.read(4)
        if len(length) < 4:
            raise Refused(f"laicai gym serve ended with {self.process.wait()}")
        reply = self.process.stdout.read(int.from_bytes(length, "little"))
        if int.from_bytes(reply[:8], "little"):
            raise Refused(reply[8:].decode())
        return np.frombuffer(reply, "<i8", offset=8)

    def _seen(self, tables):
        return self.answer().reshape(tables, self.agents, len(self.sees))

    def start(self, starts):
        """Starts games. Each start is (table, day, market, at, seed, goals).
        Returns what the agents at those tables see: [start, agent, column]."""
        words = [START, len(starts)]
        for table, day, market, at, seed, goals in starts:
            seed = int(seed) & (1 << 64) - 1
            words += [table, day, market, at, seed - (seed >> 63 << 64), *goals]
        self.send(words)
        return self._seen(len(starts))

    def step(self, moves):
        """Plays a step of every game. `moves` is [game, agent, 5]: ticks
        better than the best bid, how much, ticks better than the best
        offer, how much, and whether it may trade on arriving."""
        self.send(np.concatenate([[STEP], np.asarray(moves, "<i8").ravel()]))
        return self._seen(self.games)

    def fork(self, copies):
        """Copies running games. Each copy is (the table it is at, the table
        it goes to); whatever was there is gone. Returns what the agents at
        the copies see."""
        copies = np.asarray(copies, "<i8").reshape(-1, 2)
        self.send(np.concatenate([[FORK, len(copies)], copies.ravel()]))
        return self._seen(len(copies))

    def step_at(self, tables, moves):
        """Plays a step at these tables and leaves the others as they are.
        `moves` is as in `step`, for these tables in this order."""
        self.send(np.concatenate([[SOME, len(tables)], tables, np.asarray(moves, "<i8").ravel()]))
        return self._seen(len(tables))

    def look(self):
        """What every agent sees now."""
        self.send([LOOK])
        return self._seen(self.games)

    def check(self, table):
        """Has the books of a game checked. Returns the digest of its book."""
        self.send([CHECK, table])
        return self.answer().tobytes().hex()

    def close(self):
        self.process.stdin.close()
        self.process.stdout.close()
        return self.process.wait()

    def __enter__(self):
        return self

    def __exit__(self, *_):
        self.close()
