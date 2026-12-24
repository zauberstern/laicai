# 0036: A call to an account that is not on file takes two people

Status: accepted (2026-12-24), and built.

A capital call is a letter that says: send this much to this account by
this day. The commonest fraud against a family office changes one thing
in such a letter, the account. laicai books calls and pays nothing, but
the booking is what the office's payment follows, and the reviewer who
approves it is the last person to look. This is what was decided about
what that person is shown, and how many of them it takes.

## What was decided

1. **The reader takes a capital call as it takes a dividend notice.**
   In German or English, by its labels, timidly: the notice has to name
   one private holding on file and no other, and say one amount under a
   label for the amount called. The agent learns that it is a call and
   which fields were found. The figures go to `propose_booking` inside a
   plan.

2. **The office file says where each private holding is paid.** A
   holding's `pay_to` lists its accounts as IBANs, check digits and all.
   Nothing an agent can call changes that list. It changes when someone
   edits the office file, which is how the office changes everything
   else it vouches for.

3. **The gateway reads the account off the documents, and nobody has
   to ask it to.** When a capital call is proposed with a notice as its
   evidence, or with any document named as a source, the gateway
   searches each of them for IBANs. It searches the way a person reads:
   with everything but letters and digits taken out and in capitals, so
   dashes, line breaks and small letters hide nothing. One person may
   approve only if the proposal ties the holding and the amount to
   places in the notice, the documents name at least one account, every
   account they name is on file for the holding, and the word IBAN never
   stands without an account after it. In every other case two people
   have to approve: an account that is not on file, the right account
   beside a wrong one, a number that does not check out, no account at
   all, a holding with nothing on file, a notice cited for nothing.
   Searching that loosely finds, about once in a hundred notices, an
   account that nobody wrote. That costs a second approval.

4. **Two people are two login names.** The first approval is recorded
   in the signed log and books nothing. The second has to come under
   another name, capitals and blanks aside, from someone who has also
   read the findings; the first person asking again is refused. laicai
   cannot tell whether two logins are two people: that is for whoever
   hands out reviewer tokens. A restart remembers who was first. One person is enough
   to decline. An approval of a proposal whose deadline has passed is
   refused, the first of two as much as an only one: the simulator found
   that the first of two was not, before this was merged.

5. **The rule lives in the gateway, beside the policy and not in it.**
   The Cedar policy answers whether this person may approve this
   proposal, one request at a time, and each of the two approvals is put
   to it. That it takes two is a fact about the proposal, kept with the
   proposal and shown to its reviewers (`second_person`, and for every
   call with a document the `notice` that was searched, the accounts it
   names as `asks_payment_to`, and who approved first). A policy an office
   replaces cannot switch it off by accident.

## What it does not do

- It reads IBANs. A holding paid by account and routing number, as most
  American funds are, has nothing on file that a notice could match, so
  its calls always take two people. That is the safe side, and a cost.
- An account written so that no reader would find it (spelled out, split
  across lines, in a picture) is not found. If it stands beside the
  right account, one person may approve. The reviewer still reads the
  notice; this is a second pair of eyes for the commonest case and not a
  substitute for calling the manager on a number already known.
- An account written so that no search finds it and the on-file account
  mentioned beside it ("no longer pay to …") still reads as one account,
  on file.
- The check is of the documents the proposal names. An agent that reads
  one notice and cites another of the same holding, amount and day gets
  the answer for the one it cites; the reviewer is shown which notice
  that was and what it asks for, and the other notice is never booked.
- A capital call an agent types in with no document named is routed as
  it was before. There is nothing to compare it with.
- `PrivateHolding` gained a public field in the change that uses it.
  AGENTS.md asks for such a change to go to main first; no other open
  branch constructs one, so it went with the feature.
- Distributions, which pay in, are not checked.
