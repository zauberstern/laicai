# Handles, not text

The most dangerous text in a wealth manager's books is the text nobody in
the building wrote: payment memos, counterparty names, the free-text field
on a corporate-action notice. A language model reads all text as
potential instructions. So laicai does not let it read that text.

## Sealed

Memo lines live in a vault. The agent sees `memo:1:7`: client 1, memo 7.
It can cite the handle in a proposal ("this fee is the one in memo:1:7"),
and a person reviewing the proposal can open it. The agent never can. This
is the quarantine half of [CaMeL](https://arxiv.org/abs/2503.18813),
without needing a second model.

Counterparty names and account numbers are replaced by keyed pseudonyms
(`cp:5ef7d7e6`), stable within one client so the agent can still notice
"the same payer as last month".

## Labelled

Every value carries two labels, following
[FIDES](https://arxiv.org/abs/2505.23643): how confidential it is, and
whether it can be trusted. Combining values combines labels, and labels
only tighten. A proposal that cites a sealed memo is *untrusted*, and the
policy has one rule about that: untrusted text never posts unless the
reviewer says they read it. It is never routed as routine.

## And if something slips through

Every answer is scanned, byte for byte, for any string registered as
sensitive for that client: names, IBANs. If one appears, the answer is
withheld. It exists for the day someone adds a field and forgets.
