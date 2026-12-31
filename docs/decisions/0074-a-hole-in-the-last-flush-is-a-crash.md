# 0074: A hole in the last flush is a crash

Status: accepted (2026-12-31), and built (`laicai-seal/src/archive.rs`).

A disk writes a flush sector by sector, in any order. When the power goes, the end of
it can be there and the middle not. The journal knew that. The log did not: it
found a signed head after a place it could not read, took that for damage, and the server
refused to start. Nothing was lost, but somebody had to come and cut the file by hand.
`scripts/threads/power.py` found it on its second run, on code that had been on
`main` for a while.

## Decision

**If a whole sector of the last flush is missing, the flush is dropped.** Nobody was
answered before all of it was on the disk. Missing means zeros where a
sector begins and ends, because the file did not reach that far before.

**Everything else is damage, as before,** and stops the restart:

- one flipped bit, wherever it is;
- a hole with anything written after the signed head that ends its flush. The next flush was
  begun, so the one with the hole had been stored, and somebody was answered;
- a hole in any flush but the last, as long as the signed head at its end is there.

**A flush has one signed head, at its end, where that is possible.** An approval, a call to another
vendor's server and every call over stdio used to be signed twice, once before the log's word on the journal and
once after it. With a hole before the first head the file looked just like one whose earlier flush was
damaged later. A person's approval always came out like this. `laicai proxy` signed for every changed tool, and now signs once
for each request.

**Where a flush needs a head in its middle, the log says so.** A question that gets two
different answers in one flush needs two, and so does the log's digest of itself. An entry,
`{"event":"more"}`, stands right before and right after such a head. Either is enough to know it by, and no sector has
room for a head and for neither of them. They are entries like all others, so whoever reads
or audits a log needs nothing new. An agent cannot write one: its key is a hash that no question has.

Some crashes still look like damage, and the server refuses to start after them:

- a missing sector in which the flush has only one or two bytes. One flipped bit can look the same;
- a hole before a head in the middle of a flush, where the file ends within 12 bytes after that head;
- the very first flush of a log, if both its beginning and its signed head are missing. Nothing then
  says that the file is a log.

Nobody was answered from such a flush. A replica's copy starts as before, and without
one somebody has to cut the file by hand, as after every such hole until now.

And one kind of damage looks like a crash. If a sector turns to zeros much later, and the signed head of the
last flush but one was in it, only one head is left after the hole. The log then goes back to before both flushes, and
says how many bytes it dropped. The journal shows it where both flushes had commands in them. A copy of the log, a replica or a witness shows it always.
That is the price of taking a hole for a crash: from the file alone the two cannot be told apart.

An answer that is itself full of zeros is no hole: then the signature fits, and the
flush is kept.

This gives nobody a way to take back an answer that they did not have. Whoever can write zeros to the file can
also cut it. What shows that is a head kept elsewhere, by a witness for one ([0005](0005-witnesses-countersign.md)).

## How it is tested

Every way in which some of the nine sectors of a flush can be missing, with and without unused room after it; the same
for the flush before, which has to stop the restart; every single flipped bit of a small archive, as before.
A flush with five heads loses every choice of its sectors, with sectors beginning in a dozen
different places. Through the binary, each sector of an approval is taken away in turn.
A reviewer found the approvals, after power cuts in which nobody was approving. Now somebody
always is, and that found the question with two answers. A reviewer also found that a flipped bit passed for a crash in one log of 512, where a sector began in the middle of a
head's length, which has three zeros in it. So a flipped bit is now also tried with a sector beginning at each of the 512 places.
