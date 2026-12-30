# Looking through

Familie Adler owns some Rheinwerk shares. It also owns two funds, and
both of those own Rheinwerk too, one of them through a third fund. How
much Rheinwerk does the family really hold?

That is a *look-through*, and it is how risk limits, concentration rules
and regulators want exposure counted. laicai computes it as a pass over a
graph: instruments point to what they contain, with weights; the leaves
are issuers.

## Exact, even when the fund is vague

A fund's published weights rarely add to 100 %: there is cash,
derivatives, things that did not make the factsheet. The remainder goes to
an explicit `UNMAPPED` issuer instead of vanishing, so the exposures of a
portfolio always add up to its value. Weights are parts per billion, and
each flattened instrument's weights sum to exactly one billion.

## Fast

The graph is flattened once into
[compressed sparse rows](https://en.wikipedia.org/wiki/Sparse_matrix#Compressed_sparse_row_(CSR,_CRS_or_Yale_format)),
in [topological order](https://en.wikipedia.org/wiki/Topological_sorting),
so computing a client's exposure is one pass of multiply-and-add over flat
arrays. About 21 000 weighted leaves take a fifth of a millisecond.

## Incremental

When one trade happens, recomputing everything is wasteful. Because the
exposure of a sum is the sum of the exposures, the change in exposure is
just the trade looked through. This is the core idea of
[DBSP](https://arxiv.org/abs/2203.16684). A small cost model, in the spirit
of Databricks' Enzyme, decides whether to apply the delta, rebuild one
client, or recompute everything. Correctness wins over cost: a change of
rules forces a full rebuild. A property test checks that incremental and
full always agree to the unit.
