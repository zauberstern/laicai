# 0050: The shape a payment completes is shown to its reviewer, and to nobody else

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

4. **So the search runs when a person looks**, and not before. An agent
   cannot make it run. What the reviewer was shown is logged with their
   decision, beside a salt made from the server's own secret, so that no
   guess can be tried against its hash. Whoever approves without saying
   that they looked is asked to, and that is no entry of its own: every
   receipt says how long the log is, and one entry more would tell. The
   entry on the decision says who had to be asked, unless the server was
   restarted in between. An approval counts for what the queue last listed
   to that person: the agent decides when to propose, and could otherwise add the other half
   between the reviewer's look and their yes. It costs one pass over the
   client's cash movements each time somebody looks, 200,000 an account at
   most, and up to eight graphs for a proposal. Proposals of about one size
   share them, and no more than sixteen are held at a time.

   It looks twice. Once at what the book had when the proposal was
   reserved, which nothing booked later can change. And once at what it has
   now, with the client's other waiting calls as if they were paid: the
   agent decides when to propose, and could propose both halves of a spread
   before either is approved. Each time it also looks among the payments
   of some size in the same currency alone, since only the shortest loop
   and the widest spread are shown and somebody could send a cent round to
   be them. Whoever sends a tenth round can still be them, and is shown.

5. **Only a bank's statement says when.** The window begins thirty
   days before the latest line the client's statements had when the
   proposal was reserved. Of a payment that came through the queue the agent
   chose the day and the moment it was proposed, so it is taken to be where
   it can be part of most: in the window if it was booked in it, or is dated
   in it, or the statements only went on in it; before everything else if it
   came in and after everything if it went out. Otherwise one small approved
   call due in 2099 would put every other payment out of reach, and money
   booked a day late would no longer have paid for what it paid for.

   **The client is one party.** The first versions had each of their banks as
   one, and followed what went between them. A review then paid from the
   other bank, and the loop was gone. So for loops and gatherings the banks
   are one, and for spreads, where they are the way the money takes, they are
   not.

   **What is not certain can add and never hide.** One payment more never
   hides a loop or a spread. It can hide a gathering, which is the latest
   payments that cover this one. "Umbuchung IB-2" is a transfer from the
   client's other bank and "Kunde A, auf Konto IB-2" is A's money, "Familie
   Adler" may be the client or a cousin, and no rule tells all such lines
   apart. Nor does anything say when money from the queue came in. The
   first versions looked again with all of it taken the other way, and each
   review found another mixture that hid something. So now only what others
   are sure to have paid counts as covering the payment, and whatever is
   uncertain is taken to have come in beside it. That shows a few
   gatherings that were transfers; the reviewer sees the lines.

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
- Statements often name people and notices name accounts. "Max Muster" on a
  statement is not matched with Max Muster's IBAN in a notice, so a loop
  through him is seen only where the statement has the IBAN too. Lines that
  name nobody are in no shape, and the reviewers are told how many.
- An office file that is changed changes who is who, for proposals that
  wait as well. What the first of two reviewers was shown is in the log.
- A call with no document behind it is taken as paid to the holding, and
  the reviewers are told that no loop was looked for. They decide whether a
  call nobody can show a letter for is one to approve.
- The book has a call as paid to the holding, wherever its notice wanted the
  money. The accounts are remembered from the proposal in the log; a server
  started without its archive takes the holding.
- Where a payment through the queue was, in truth, is not known. That shows
  too much rather than too little. A transfer whose line has neither the
  client's name nor their account counts as somebody's payment, and can be
  the latest that covers another. The name is known in capitals, in any
  order and with ue for ü, and not where the bank cut it short.
- A spread needs a source that paid each of the client's banks itself. If it
  paid one, and the client moved the money to the other, that is none.
- In the queue a loop is a payment from whom the call would pay, since every
  payment on the client's statements has the client at one end. Longer ones
  are for `laicai shapes`, over the payments of a bank.
- A gathering is covered by one payment out. The same money sent on in two
  halves is not one, and laicai does not add up what waits.
- A line that names two accounts of others counts as from, or to, each of
  them, and may be in a gathering twice.
- Somebody who knows the window waits thirty-one days.
- A client's agent sees that somebody decided and when, as before, and no
  more.

## What would change our minds

Reviewers who approve everything with a shape unread because too many
have one. The queue would then have to say how rare a shape is for this
client, which needs a longer memory than thirty days.
