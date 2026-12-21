# 0005: Witnesses countersign heads

Status: accepted (2026-12-21)

A witness is a second key holder who remembers the last head it accepted
and countersigns a new one only after checking a consistency proof from
the old to the new. `laicai witness` does this offline from an archive;
`laicai_seal::witness` is the library.

A signed head proves what the notary said, not that it said the same
thing to everyone. A notary can keep two histories and show each party
the one that suits. Checking one history never finds this. A witness
does, and when it does it holds two heads that carry the notary's
signature and cannot both be true: evidence anyone can verify with the
notary's public key alone.

A head has a one-line text form so it can be anchored wherever the
operator of the log has no write access.

Cost: someone has to run a witness, and a client has to decide how many
cosignatures it wants. One witness run by the client's own auditor is
already a different world from none.

Not covered: the freshness root is a function of the entries and is
checked by replaying the archive, not by the cosignature.

Would change if: we adopted an existing witness network's formats
wholesale, which is the likely next step, not a reversal.
