# 0053: A payment waits or is final, and what waits is let go together

Status: accepted (2026-12-29), and built. The critique it came from is in
[design 0004](../design/0004-moving-money.md).

A house where payments are made one by one needs a great deal of money, or it
stands still: A waits for B, who waits for C, who waits for A. A house that
nets everything at night needs little, and until then nobody has been paid.
Systems in use do some of both.

## What was considered

| Idea | For | Against | |
|---|---|---|---|
| Net at the end of the day | Least money | A party that fails in the afternoon takes the day with it | No |
| One by one, refuse what there is no money for | Simple | Everybody keeps asking again | No |
| One by one with a queue, released by hand or by a rule of thumb | What many have | Can leave things stuck that need not be, and cannot say whether it did | No |
| Search for the set worth the most | The most value | Hard in general, and a payer's order is not kept | No |
| **One by one, with a queue, and the greatest set let go together** | Exact, quick, and keeps every payer's order | Less value now and then than a search that ignores the order | **Yes** |

## What was decided

1. **Money first.** An account in the house cannot go below nothing, and the
   book enforces it. So what settled is never undone.
2. **What waits is a reservation in the book.** All its terms are packed
   into it. The house in memory is rebuilt from the book at every start and
   nothing else is kept.
3. **What settles together is one linked chain.** Every payment is settled
   for its full amount under its own number, and money moves only for the
   difference.
4. **The solver is believed by nobody.** `verify` checks its answer before
   each booking, from the order in which payments were taken out.
5. **The time is an order like any other.** No clock is read, so the same
   lines write the same journal.
6. **Only rules under which there is one greatest set.** A new one has to
   show that first.
7. **A close-out is a clearing of fewer debts** and goes through the same
   proposal, proof and approval as any other.
8. **A node of the signed total commits to each half by itself.** Committing
   only to the sum lets a house leave the smaller of two parties out
   ([Hu, Zhang and Guo, 2018](https://eprint.iacr.org/2018/1139)).
9. **How far the house came in a file is in the book.** `close`, `limit` and
   the like have no key, and done twice they do something else than done
   once. So each order is marked before it is done and when it is answered:
   a digest of it and all before it, and whether it may do more a second
   time. A file that holds the last mark goes on from there, unless a line
   behind it was done earlier and may do more. A file that does not hold it
   is done from the start, unless one of its lines was done and may do more.
   In both cases somebody has to say what is meant.

## What it costs

- What settles together has to fit one frame of the journal, which is 70,000
  transfers. A payment that would make the queue too long for that is
  refused as crowded; 14,000 can always wait. The more parties and assets,
  the less room, so a house whose queue is nearly full may refuse to open
  with a party added. Its journal is untouched and opens with the old file.
- A payment at the head of a line holds up those behind it with the same
  payer. The payer can change its priority.
- An order that might set something free is answered after a look at all the
  payments that hang together with it. Usually that is few. With 16,000
  waiting behind one limit, whose payer has the money, it came to 0.8 ms an
  order.
- Every line is flushed to the disk by itself, and so is its mark. The next step would be to
  share a flush, as `serve` does.
- With the least money that is enough, most of the value settles late in
  the day. The money saved is paid for in waiting.

## What would change this

Agents that propose payments for a person to approve. Then the house would
stand behind `serve`. Orders can be signed by those who give them since
[0054](0054-an-order-is-signed-as-text.md).
