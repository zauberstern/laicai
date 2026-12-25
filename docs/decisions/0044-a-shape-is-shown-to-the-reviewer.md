# 0044: The shape a payment completes is shown to its reviewer, and to nobody else

Status: accepted (2026-12-25), and built.

Laundered money moves in shapes that no single payment shows. It comes
back round a loop, it goes from one source to one target by several
accounts, or it arrives small and leaves large. Banks look for these
afterwards, in batches. laicai holds every payment back until a person
has approved it, so it can look before.

## What was decided

1. **Three shapes, counted exactly.** `laicai_lens::shapes` keeps a
   sliding window of payments and says, for the next one, which loops,
   spreads and gatherings it is the last part of, and which payments make
   them. They are whole numbers from an exhaustive search and no score
   comes out. The work for one payment has a hard bound; an answer that
   met it says that there may be more.

2. **It is a reason to look and nothing else.** Rent from three tenants
   that is passed on to a bank is a gathering. So a shape refuses nothing
   and routes nothing; it adds one thing, that the approval has to say
   the reviewer looked. The words shown are about the payments and not
   about the client.

3. **The agent is not told, by any way.** The agent talks to the client,
   and in many places telling a client that a payment of theirs looks like
   laundering is an offence of its own. A sealed notice (I4) is a second
   reason: that it names an account the client has dealt with is something
   the notice says. The first version worked the shapes out when the agent
   proposed and logged them with the proposal. A review found that this
   told the agent twice over. A receipt carries hashes of the entries beside
   the answer, and an agent that knows all of its own proposal can hash it
   with and without a shape and compare. And the time an answer took told
   how much there was to search.

4. **So the search runs when a person looks**, and not before. It reads the
   payments the book had when the proposal was reserved, which the book
   knows, so the answer does not change with what is booked later or with a
   restart, and nothing about it is stored. What the reviewer was shown is
   logged with their decision, beside a salt made from the server's own
   secret, so that no guess can be tried against its hash. It costs one
   pass over the client's cash movements, 50,000 an account at most, the
   first time somebody looks. An agent cannot make it run.

5. **Only a bank's statement says when.** The window ends at the latest
   line on the client's statements. A payment that came through the queue
   counts as made on the day of the latest line there was when it was
   booked, whatever day the proposal gave. Otherwise one small approved
   call due in 2099 would put every other payment out of reach.

6. **`laicai shapes` asks the same code about a file of payments.** A bank
   has both ends of its payments and sees loops that no one client's
   statement shows. No new edge between crates was needed for either.

## What it does not do

- In the review queue it sees one client's own payments. A loop through
  accounts of strangers that never touches the client's statements cannot
  be seen from there, and looking across clients would break I1 and I2.
- Only capital calls and fees are looked at: they are the proposals that
  send money out. A loop back to a holding on file is left out, because
  calling again what was sent back is what such holdings do. Nobody says
  whom a fee pays, so for a fee only gatherings are looked for.
- A call with no document behind it is taken as paid to the holding, and
  the reviewers are told that no loop was looked for. They decide whether a
  call nobody can show a letter for is one to approve.
- A call that two people approved to an account that is not on file is
  booked as paid to the holding, and later shapes take it as that.
- Where statements stop coming, every payment through the queue falls on
  the last day they had. That shows too much rather than too little.
- Loops are found where each payment is later than the one before.
  Statements have days and no hours, so payments of one day are taken in
  the order they were booked.
- Somebody who knows the window waits thirty-one days.

## What would change our minds

Reviewers who approve everything with a shape unread because too many
have one. The queue would then have to say how rare a shape is for this
client, which needs a longer memory than thirty days.
