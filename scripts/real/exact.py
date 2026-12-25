#!/usr/bin/env python3
"""Works out what every fund holds in the end, a second time, and compares.

    python3 -I scripts/real/exact.py <edges.tsv> <laicai's lines.tsv> [truth]

Shares no code with laicai and rounds nothing on the way: whole numbers,
and fractions where funds hold each other. A fund's line is what it holds
times the finished lines of what it holds, plus what it leaves out,
rounded to parts per billion by the largest remainder, ties to the lower
issuer. Funds that hold each other are solved together by Bareiss's
elimination. Prints one line of JSON: how many lines were compared, how many
differ, and the rings.

With `truth`, no line is rounded at any level, and what is printed as well
is the furthest any of laicai's lines is from that, in parts per billion.
Standard library only.
"""

import json
import sys
from fractions import Fraction

ONE = 10**9
NOBODY = 2**32 - 1  # what is left out: after every issuer


def read(path):
    """Per fund: what it holds of issuers and of funds."""
    issuers, funds = {}, {}
    with open(path, encoding="utf-8") as rows:
        for row in rows:
            fund, kind, child, ppb = row.split("\t")
            into = (funds if kind == "f" else issuers).setdefault(int(fund), {})
            into[int(child)] = into.get(int(child), 0) + int(ppb)
    return issuers, funds


def components(funds):
    """Strongly connected components of the funds, held before holder (Tarjan)."""
    order, low, done, stack, out = {}, {}, set(), [], []
    for root in sorted(funds):
        if root in order:
            continue
        work = [(root, iter(funds.get(root, ())))]
        order[root] = low[root] = len(order)
        stack.append(root)
        while work:
            fund, children = work[-1]
            for child in children:
                if child not in order:
                    order[child] = low[child] = len(order)
                    stack.append(child)
                    work.append((child, iter(funds.get(child, ()))))
                    break
                if child not in done:
                    low[fund] = min(low[fund], order[child])
            else:
                work.pop()
                if work:
                    low[work[-1][0]] = min(low[work[-1][0]], low[fund])
                if low[fund] == order[fund]:
                    ring = []
                    while not ring or ring[-1] != fund:
                        ring.append(stack.pop())
                    done.update(ring)
                    out.append(sorted(ring))
    return out


def solve(matrix, right):
    """`right` divided by `matrix`, as numerators over one determinant."""
    n = len(matrix)
    keys = sorted({k for row in right for k in row})
    m = [list(row) + [r.get(k, 0) for k in keys] for row, r in zip(matrix, right)]
    last = 1
    for k in range(n):
        assert m[k][k] != 0, "a ring that holds nothing else"
        for i in range(n):
            if i == k:
                continue
            pivot, by = m[k][k], m[i][k]
            m[i] = [(pivot * a - by * b) // last for a, b in zip(m[i], m[k])]
        last = m[k][k]
    return [dict(zip(keys, row[n:])) for row in m], last


def rounded(line, whole):
    """`line` over `whole` in parts per billion, by the largest remainder."""
    out = {k: v // whole for k, v in line.items()}
    left = ONE - sum(out.values())
    if left:
        for k in sorted(line, key=lambda k: (-(line[k] % whole), k))[:left]:
            out[k] += 1
    return {k: v for k, v in out.items() if v}


def work_out(issuers, funds, truth):
    """Every fund's finished lines, and the rings."""
    lines, rings = {}, []
    for ring in components({**dict.fromkeys(issuers, ()), **funds}):
        inside = []
        outside = []
        for fund in ring:
            line = {k: v * ONE for k, v in issuers.get(fund, {}).items()}
            within = [0] * len(ring)
            left = ONE - sum(issuers.get(fund, {}).values())
            for child, w in funds.get(fund, {}).items():
                left -= w
                if child in ring:
                    within[ring.index(child)] += w
                    continue
                for k, v in lines.get(child, {NOBODY: ONE}).items():
                    line[k] = line.get(k, 0) + w * v
            line[NOBODY] = line.get(NOBODY, 0) + left * ONE
            inside.append(within)
            outside.append(line)
        looped = len(ring) > 1 or inside[0][0]
        if looped:
            rings.append(len(ring))
            matrix = [[(ONE if i == j else 0) - w for j, w in enumerate(row)] for i, row in enumerate(inside)]
            outside, whole = solve(matrix, outside)
        else:
            whole = ONE
        for fund, line in zip(ring, outside):
            if not truth:
                lines[fund] = rounded(line, whole)
            elif looped or funds.get(fund):
                lines[fund] = {k: Fraction(v) / whole for k, v in line.items() if v}
            else:
                lines[fund] = {k: v // ONE for k, v in line.items() if v}
    return lines, rings


def main(edges, found, truth):
    lines, rings = work_out(*read(edges), truth)
    compared = differ = 0
    furthest = Fraction(0)
    seen, fund, here = set(), None, {}

    def close():
        nonlocal differ, furthest, compared
        if fund is None:
            return
        meant = lines.get(fund, {NOBODY: ONE})
        seen.add(fund)
        compared += len(here)
        if truth:
            for k in meant.keys() | here.keys():
                furthest = max(furthest, abs(Fraction(meant.get(k, 0)) - here.get(k, 0)))
        elif meant != here:
            differ += sum(meant.get(k) != here.get(k) for k in meant.keys() | here.keys())

    with open(found, encoding="utf-8") as rows:
        for row in rows:
            at, kind, issuer, ppb = row.split("\t")
            if int(at) != fund:
                close()
                fund, here = int(at), {}
            here[NOBODY if kind == "u" else int(issuer)] = int(ppb)
    close()
    differ += len(lines.keys() - seen)
    out = {"funds": len(seen), "lines": compared, "rings": sorted(rings, reverse=True)}
    out |= {"furthest_ppb": float(furthest)} if truth else {"differ": differ}
    print(json.dumps(out))


if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2], sys.argv[3:] == ["truth"])
