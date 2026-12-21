# 0013: The agent writes the plan, the gateway reads the mail

Status: accepted (2026-12-21)

Two tools arrive together because neither is much use alone.

`read_document` has the gateway read a sealed document. A fixed
procedure looks for a dividend notice's labelled figures: an ISIN we
hold on file, a gross amount after *brutto* or *gross*, tax after
*KapESt* or *tax withheld*, a date after *Valuta* or *payment date*. The
agent is told that a dividend notice was found and which fields, and is
shown no word and no figure of it.

`run_plan` runs up to sixteen tool calls as one. The agent writes every
step before any runs, and where an argument should be an earlier step's
result it writes a reference instead. So a plan can say: read this
document, and propose what it says. The figures go from the reader to
the gate inside the gateway. The gate holds them against the same
document (decision 0010) and sends the proposal to a person.

Why this shape:

- **A model that reads a document can be steered by it, and one that
  retypes a figure can mistype it.** Here it does neither. The reader is
  a page of string matching and cannot be argued with.
- **The plan is fixed before anything untrusted is read,** so nothing
  read can change what is done. This is the control-flow half of CaMeL
  (<https://arxiv.org/abs/2503.18813>). We have not taken its
  interpreter: no loops, no branches, no expressions. A plan is a list.
- **What a document said may go to `propose_booking` and nowhere
  else.** Not to `calculate`, whose result is shown; not to
  `verify_claims`, which would make it a figure the agent could quote. A
  plan that tries is refused before its first step.
- **A plan is refused whole or runs whole.** It is checked on paper
  first: tools, grants, references, where sealed values go. It may
  propose only as its last step, so no failure can leave a reservation
  behind with the rest undone.
- **Each step is still a tool call:** granted or not, permitted by the
  policy or not, in the log with its own receipt. A plan is a
  convenience for the agent and no shortcut around anything.

What the reader does not do. It knows one kind of document. It reads a
field only under its label and only when one figure follows; `1.234 EUR`
is ambiguous between two countries and is left unread. Real custodians
send PDFs, and their layouts vary. For those, bring a reader of your own
and pass its work as `evidence`; it will be checked the same way.

Cost: two more tools in the listing, one more action in the policy, and
a second way to do what two calls could do. We think the second way is
the one agents should be taught first.
