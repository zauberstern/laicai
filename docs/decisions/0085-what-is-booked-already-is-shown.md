# 0085: What is booked already is shown to the reviewer, and nothing is refused for it

Status: accepted (2027-01-01), and built. Proposed on 2026-12-28 by
[@kirillspv](https://github.com/kirillspv), who built most of it.

A notice stays listed after its booking is posted. The same notice can be
filed twice, or come once by post and once by mail in other words, and the
bank's statement has the dividend its notice was about. laicai knew none of
this: a second booking of one event looked to its reviewer like a first, and
the reviewer had to remember. Only a movement out of a bank's own file was
known again (F5).

## What was decided

1. **Two signs, both exact.** Another booking is shown if it was made from
   the same document, or if it has the same figures: the kind of event, the
   security or holding, the day and the cash that moved. The cash is after
   tax and costs, because a statement line often has nothing else. Nothing is
   scored, and one day or one cent of difference is a difference.

2. **It is a reason to look and nothing else,** as a shape is
   ([0050](0050-a-shape-is-shown-to-the-reviewer.md)). Two equal fees on one
   day do happen, and a dividend booked twice can be a correction. So the
   approval has to say that the reviewer looked, for what the queue last
   listed to them. What they saw is logged with the decision, and what they
   never listed is logged as that. It stands under `completes`, beside the
   shapes and the payments made before, so there is one thing to look at.

3. **What waits counts, and the question is asked when a person looks.** Of
   two copies proposed together each is shown beside the other. A proposal
   that was declined or has lapsed came to nothing and is not shown.

4. **The agent is not told.** A sealed notice (I4) is one reason: an agent
   could propose what it guesses, and hear whether the books have it. The
   other is that a refusal would teach it to change a figure. It loses
   little, since the reviewer can tell it.

5. **A capital call is known by its letter here, and by its figures in
   `paid_before`.** That one was built for 0.4.0 and knows more: a call of the
   same amount to the same holding is found on any day and under another
   account. Two lists of the same rows would be one too many.

6. **Fifty bookings are listed and the rest are counted,** those from the same
   document first. What a reviewer saw goes in the log with every decision,
   and a thousand equal fees made a log of 83 MB where it was 2.

7. **The digest of a document is keyed** with the server's own secret and
   the client. It goes in the log with the proposal, which is how a restart
   finds it, and an agent holds hashes of the log. Without the key it could
   try guessed texts against them.

## What it does not do

- Of the office file's own lines, only dividends and a holding's
  distributions say what they are, and its calls, which `paid_before` has. A fee, a purchase or a sale that was
  entered there is not compared; one that came through the queue is.
- The same event with another day on it, the value date on the notice and
  the booking date on the statement, is not shown. Neither is one whose tax
  was corrected.
- A document that a proposal names as a source and not as its evidence is
  not compared, since one short memo can stand behind many bookings. A
  bank's file is not either, since it has many bookings in it; its movements
  are known by F5, and by their figures.
- Another client's bookings are not looked at (I1, I2).
- A proposal logged before this was built has no digest. It is known by its
  figures.

## What would change our minds

Reviewers who approve these unread because too many are two honest
payments. Or doubles that got through because their days differ: then a few
days either side would have to count, with the difference shown.
