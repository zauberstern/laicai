# 0071: A figure belongs to the day it was served for

Status: accepted (2026-12-31). Builds on
[0056](0056-a-letter-may-round.md).

An agent is given the value of the tenth and writes that it was the value on the
fifteenth. Every digit is true, so the check of drafts let it through. A paper that
sorts the mistakes of such texts counts the wrong period as a kind of its own
([sources](../design/0002-sources.md)).

## Decision

**A session remembers the day of each figure it hands out**, and a draft is read
sentence by sentence. A figure beside a day it was never served for is listed
under `for_another_day`, with the days it was.

**It is pointed out, not refused.** "On the fifteenth we wrote that the value was
2,100" is right, and only a reader can tell.

**Two dates with no figure between them are a period.** `From the tenth to the
twentieth it returned 4 %` holds the return to both ends, and `4 % by the tenth
and 5 % by the twentieth` each to its own. A payment may be named with a period it
fell in, and what the client is worth now with an old date if the sentence says "now".

**Only days.** "In June" and "last quarter" say too little to hold a figure to.

## What was not taken

A language model as the judge. laicai signs what it says, and an opinion is not
something to sign. So a wrong definition ("net" for "gross") still passes.

## What it costs

A sentence has to be told from the next, in German and in English, where a full stop
also ends a day's number. "On the tenth and the twentieth it returned 4 % and 5 %" is
read as one period, and marked though it is right. The [campaign](../design/0007-the-campaign.md) found
that wrong on its first evening.
