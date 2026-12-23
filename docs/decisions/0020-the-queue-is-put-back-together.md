# 0020: The review queue is put back together, not stored

Status: accepted (2026-12-23)

The queue of proposals waiting for a person lived in memory. After a
restart it was empty, while the book still held the money of every one of
them until it lapsed, up to seven days later. The proposals could not be
approved, declined or seen.

The obvious repair is a third file with the queue in it. That file could
disagree with the other two, and something would have to decide who is
right. We did not add one. The journal already says what money is held.
The archive already says what was asked; it now also says what each
proposal reserved, with a digest of the legs. At the start the two are
joined. A reservation still open in the book whose legs match the digest
in the log goes back in front of a person, with the findings it had.

What only the book knows is shown and can only be declined. Posting it
would mean approving a booking nobody can explain. What only the log
knows has lapsed or been decided, and is left alone.

The same start now also opens clients the office file has gained since
the journal was begun. They are appended after everything recorded,
because a journal is a history and nothing can be put into its past. A
client whose opening changed is still refused: the book was built on the
old one.

What this costs: a start reads the whole archive, which it did already to
audit it, and a server run with a journal and no archive gets its queue
back as money that can only be let go.
