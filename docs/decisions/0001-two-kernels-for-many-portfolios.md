# 0001: Two kernels for many portfolios

Status: accepted (2026-12-21), superseded by
[0061](0061-one-look-through-and-a-plain-one-to-judge-it.md) (2026-12-30)

Look-through for one portfolio is one walk over its holdings. For ten
thousand portfolios there are two ways to go faster, and we ship both.

`lens::many` gives each core a run of portfolios. They do not interact,
so the output is the same bytes for any number of workers, and a property
test holds it to that. This is the default: it helps every shape of book.

`lens::batch` lays the same holding of many portfolios side by side and
lets the compiler's vectoriser multiply a row at a time. It needs values
below 2⁴⁷ minor units, split into two limbs, and it only pays where
portfolios share instruments: model portfolios, a house view applied to
many clients. It has no `unsafe` and no intrinsics, so it is as portable
as the rest.

Both are exact. Neither is a second definition of exposure: each is held
equal to the scalar kernel, to the unit, by a property test.

Why keep the vector kernel when cores usually win: the machines differ.
On Apple silicon the scalar 64 × 64 → 128 multiply is already fast and
the gain is small; on x86 with AVX2 the balance is different, and whoever
runs a model-portfolio book on one should be able to choose. Measurements
are in [`../BENCHMARKS.md`](../BENCHMARKS.md).

Cost: two kernels to keep equal to a third. The property tests are what
make that affordable; without them this decision should be reversed.
