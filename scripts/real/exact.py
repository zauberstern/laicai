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

With `truth`, no line is rounded at any level, and the lines may be any
engine's, in parts per billion with or without decimals. What is printed
instead is how far the furthest of them is from that, how far a fund's
lines together are from what those lines should come to, and how many funds
with any issuer at all have no line. A file that never says what a fund
leaves out (`u`) is not held to it.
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
            if not int(ppb):
                continue  # what a fund holds none of, it does not hold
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
    """`right` divided by `matrix`: the determinant, and then a line of
    numerators over it at a time, since one may be large.

    The matrix is turned over once, beside the identity; `right` has many
    more columns than the matrix, and most of what is in them is nothing."""
    n = len(matrix)
    m = [list(row) + [0] * n for row in matrix]
    last = 1
    for k in range(n):
        # The identity's column k is all zeros below until now, and on the
        # diagonal it has been multiplied like everything else.
        m[k][n + k] = last
        pivot = m[k][k]
        assert pivot != 0, "a ring that holds nothing else"
        here = slice(k + 1, n + k + 1)
        for i in range(n):
            if i != k:
                by = m[i][k]
                m[i][here] = [(pivot * a - by * b) // last for a, b in zip(m[i][here], m[k][here])]
        last = pivot
    yield last
    for row in m:
        line = {}
        for times, held in zip(row[n:], right):
            for k, v in held.items():
                line[k] = line.get(k, 0) + times * v
        yield line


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
            outside = solve(matrix, outside)
            whole = next(outside)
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


def given(found):
    """Each fund of a file of lines, with every line it has."""
    seen, fund, here = set(), None, []
    with open(found, encoding="utf-8") as rows:
        for row in rows:
            at, kind, issuer, ppb = row.split("\t")
            if int(at) != fund:
                if fund is not None:
                    yield fund, here
                fund, here = int(at), []
                assert fund not in seen, "a fund's lines stand together"
                seen.add(fund)
            here.append((NOBODY if kind == "u" else int(issuer), Fraction(ppb.strip()) if "." in ppb or "e" in ppb else int(ppb)))
    if fund is not None:
        yield fund, here


def compare(lines, found):
    compared = differ = 0
    missing = set(lines)
    for fund, here in given(found):
        missing.discard(fund)
        meant = lines.get(fund, {NOBODY: ONE})
        compared += len(here)
        differ += len(here) - len(dict(here))
        here = dict(here)
        if meant != here:
            differ += sum(meant.get(k) != here.get(k) for k in meant.keys() | here.keys())
    return {"lines": compared, "differ": differ + len(missing)}


def distance(lines, found):
    with open(found, encoding="utf-8") as rows:
        says_left_out = any("\tu\t" in row for row in rows)
    counts = lambda line: {k: v for k, v in line.items() if says_left_out or k != NOBODY}
    furthest = apart = Fraction(0)
    compared = 0
    missing = {fund for fund, line in lines.items() if counts(line)}
    for fund, here in given(found):
        missing.discard(fund)
        meant = counts(lines.get(fund, {NOBODY: ONE}))
        compared += len(here)
        assert len(here) == len(dict(here)), "one line for each issuer"
        here = dict(here)
        for k in meant.keys() | here.keys():
            furthest = max(furthest, abs(Fraction(meant.get(k, 0)) - here.get(k, 0)))
        apart = max(apart, abs(sum(map(Fraction, meant.values())) - sum(here.values())))
    return {"lines": compared, "furthest_ppb": float(furthest), "together_ppb": float(apart), "missing": len(missing)}


def main(edges, found, truth):
    lines, rings = work_out(*read(edges), truth)
    out = distance(lines, found) if truth else compare(lines, found)
    print(json.dumps({"funds": len(lines), "rings": sorted(rings, reverse=True)} | out))


if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2], sys.argv[3:] == ["truth"])
