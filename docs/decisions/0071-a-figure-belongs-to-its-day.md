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

**Only days.** "In June" and "last quarter" say too little to hold a figure to.

## What was not taken

A language model as the judge. laicai signs what it says, and an opinion is not
something to sign. So a wrong definition ("net" for "gross") still passes.

## What it costs

A sentence has to be told from the next, in German and in English, where a full stop
also ends a day's number. The [campaign](../design/0007-the-campaign.md) found
that wrong on its first evening.
