# 0018: The server cannot sign, and can be told no

Status: accepted (2026-12-23)

Three things about access had been left as they were in the first draft.
The server was started with the seed that signs capabilities, though all
it ever does is check them. A capability was good until it expired,
whatever had happened to it. And the policy, written in Cedar so that
people other than programmers could own it, was compiled into the binary.

**Keys.** The server takes the public key. Accepting the seed as well, for
convenience, would have left every existing set-up as it was, so it does
not start with the seed in its environment and says what to do instead.

**Revocation.** A list in a file, one line per grant or per holder. The
alternatives were a call to some service on every request, which makes
that service part of every answer, and very short lives with renewal,
which needs an issuer online. A file can be written by hand at two in the
morning. The server asks for its time stamp before each request, and reads
it again when that has changed.

A grant is named by a digest of what it says and not of the token's text:
the text is hex, and a holder could change its case. When the list cannot
be read nobody is served. That turns a slip of the pen into an outage, and
the other choice turns it into a revocation that silently did not happen.

**Policy.** A deployment's file takes the place of the shipped permits. The
forbids are separate, compiled in, and read together with whatever file is
given. Cedar lets no permit override a forbid, so this needs no code of
ours to hold. An office that wants agents to post will have to build its
own binary, and can then answer for it.

What this costs: no renewal, and no way for one server to tell another.
Both are for the day a deployment has more than one.
