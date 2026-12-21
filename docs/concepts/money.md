# Money without floats

Ask a computer for `0.1 + 0.2` and it will tell you `0.30000000000000004`.
That is not a bug; binary floating point simply cannot write a tenth
exactly, the same way decimal cannot write a third. ([The classic
explanation](https://floating-point-gui.de/).) For physics this is fine.
For a client's cash balance it is not.

laicai stores every amount as a whole number of the currency's smallest
unit, tagged with the currency: `250 252,96 €` is `25 025 296` cents of
EUR. The workspace lints *deny* floating-point arithmetic, so nobody can
sneak one in by accident.

Three other scales cover what money is not:

| Type | One unit means | Example |
|---|---|---|
| `Rate` | 10⁻¹⁰ | an FX rate of 1.0842 |
| `Units` | 10⁻⁶ of a share | 150.5 shares after a split |
| `Ppb` | one part per billion | a fund's 3.2 % weight |

## Rounding happens once, and has a name

Converting, applying a rate or computing withholding produces a fraction
of a cent; laicai rounds it exactly once, with a rule you can see in the
code. The default is half-to-even ([banker's
rounding](https://en.wikipedia.org/wiki/Rounding#Rounding_half_to_even)),
which does not drift upward over millions of operations.

## Splitting without losing a cent

Split 100.00 € three ways and naive rounding gives 33.33 three times:
one cent has vanished. laicai uses the [largest remainder
method](https://en.wikipedia.org/wiki/Largest_remainder_method): give
everyone the rounded-down share, then hand the leftover cents to the
largest fractional remainders. 33.34, 33.33, 33.33. A property test checks
that the parts always add up to the whole.
