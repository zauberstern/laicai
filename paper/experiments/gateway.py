"""A client for `laicai serve` over standard input: what an agent would see, and nothing more."""

import json
import pathlib
import subprocess

ROOT = pathlib.Path(__file__).resolve().parents[2]
LAICAI = ROOT / "target/release/laicai"
VERSION = {"io.modelcontextprotocol/protocolVersion": "2026-07-28"}


def office(clients, seed, to):
    """A synthetic office from scripts/corpus.py. Nothing in it is real."""
    made = subprocess.run(["python3", ROOT / "scripts/corpus.py", "--clients", str(clients), "--seed", str(seed)],
                          capture_output=True, check=True)
    pathlib.Path(to).write_bytes(made.stdout)
    return to


class Gateway:
    def __init__(self, cell=1, office=None, more=()):
        token = subprocess.run([LAICAI, "token", "--demo-keys", "--cell", str(cell)],
                               capture_output=True, text=True, check=True).stdout.strip()
        command = [LAICAI, "serve", "--demo-keys", "--token", token] + (["--office", office] if office else []) + list(more)
        self.child = subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                      stderr=subprocess.DEVNULL, text=True)

    def ask(self, tool, **arguments):
        """The answer's data, or the words of a refusal."""
        request = {"jsonrpc": "2.0", "id": 1, "method": "tools/call",
                   "params": {"name": tool, "arguments": arguments, "_meta": VERSION}}
        self.child.stdin.write(json.dumps(request) + "\n")
        self.child.stdin.flush()
        reply = json.loads(self.child.stdout.readline())
        result = reply.get("result")
        if result is None or result.get("isError"):
            return {"refused": json.dumps(reply.get("error") or result["content"][0]["text"])}
        return result["structuredContent"]["data"]

    def close(self):
        self.child.stdin.close()
        self.child.wait()
