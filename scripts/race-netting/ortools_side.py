#!/usr/bin/env python3
"""OR-tools' side of the netting race: ortools_side.py <graph> <most|least>.

Its C++ solver, called through its own package. The arrays go over whole, so
Python is not in the time to speak of. See src/main.rs for the graph file.
"""

import sys
import time

import numpy as np
from ortools.graph.python import min_cost_flow

with open(sys.argv[1], "rb") as file:
    nodes, count = np.fromfile(file, "<u4", 2)
    debts = np.fromfile(file, np.dtype([("from", "<u4"), ("to", "<u4"), ("amount", "<u8")]))
assert len(debts) == count
most = sys.argv[2] == "most"
debtor, creditor = debts["from"].astype(np.int32), debts["to"].astype(np.int32)
amount = debts["amount"].astype(np.int64)
cost = np.full(count, -1 if most else 1, np.int64)
everybody = np.arange(nodes, dtype=np.int32)
supply = np.zeros(nodes, np.int64)
if not most:
    np.add.at(supply, debtor, amount)
    np.subtract.at(supply, creditor, amount)

for _ in sys.stdin:
    start = time.perf_counter_ns()
    solver = min_cost_flow.SimpleMinCostFlow()
    arcs = solver.add_arcs_with_capacity_and_unit_cost(debtor, creditor, amount, cost)
    solver.set_nodes_supplies(everybody, supply)
    status = solver.solve()
    flow = solver.flows(arcs)
    took = time.perf_counter_ns() - start
    assert status == solver.OPTIMAL, status
    left = int(flow.sum())
    print(left if most else int(amount.sum()) - left, took, 0, flush=True)
