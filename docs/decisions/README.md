# Decisions

One page per decision that constrains what comes after it. Each says what
was decided, what it cost, and what would make us change our minds. The
long-form reasoning for the original architecture is in
[`../design/0001-architecture.md`](../design/0001-architecture.md); these
are the decisions taken since.

A decision is added when a change makes a later change harder. It is
superseded by a new page, never edited into agreeing with the present.

| | |
|---|---|
| [0001](0001-two-kernels-for-many-portfolios.md) | Two kernels for many portfolios: cores first, vectors as an option (superseded by 0061) |
| [0002](0002-refusals-are-entries.md) | Refusals are entries in the signed log |
| [0003](0003-policies-are-validated-against-a-schema.md) | Policies are validated against a schema at load |
| [0004](0004-one-log-per-deployment.md) | One log per deployment, across restarts |
| [0005](0005-witnesses-countersign.md) | Witnesses countersign heads |
| [0006](0006-checks-for-us-not-for-dependencies.md) | Overflow checks for our arithmetic, not for dependencies |
| [0007](0007-a-second-model-reviews.md) | A second model reviews what the first one wrote |
| [0008](0008-gates-prove-they-can-fail.md) | Gates prove they can fail |
| [0009](0009-a-figure-has-a-kind.md) | A figure has a kind |
| [0010](0010-evidence-is-checked-not-trusted.md) | Evidence is checked, not trusted |
| [0011](0011-one-writer-many-agents.md) | One writer, many agents, and no TLS of our own |
| [0012](0012-a-person-has-their-own-door.md) | A person has their own door |
| [0013](0013-the-agent-writes-the-plan-the-gateway-reads-the-mail.md) | The agent writes the plan, the gateway reads the mail |
| [0014](0014-other-peoples-tools-are-pinned-before-they-are-shown.md) | Other people's tools are pinned before they are shown |
| [0015](0015-a-figure-can-be-worked-out-again-by-a-stranger.md) | A figure can be worked out again by a stranger |
| [0016](0016-the-log-is-the-commit-record.md) | The signed log is the commit record for the journal |
| [0017](0017-settled-history-lives-on-disk.md) | Settled history lives on disk |
| [0018](0018-proofs-are-about-the-code-that-runs.md) | Proofs are about the code that runs |
| [0019](0019-a-new-question-touches-one-path.md) | A new question touches one path |
| [0020](0020-the-queue-is-put-back-together.md) | The review queue is put back together, not stored |
| [0021](0021-the-server-cannot-sign-and-can-be-told-no.md) | The server cannot sign, and can be told no |
| [0022](0022-the-companys-login-is-checked-and-not-replaced.md) | The company's login is checked, and not replaced |
| [0023](0023-other-servers-share-the-door-and-not-the-books-thread.md) | Other servers share the door and not the books' thread |
| [0030](0030-five-upgrades-chosen-by-measurement.md) | Five upgrades to the book, chosen by measurement |
| [0031](0031-rows-are-packed-by-column.md) | Rows are packed by column |
| [0032](0032-where-laicai-still-lost.md) | What to do where laicai still lost |
| [0033](0033-an-open-order-is-an-open-reservation.md) | An open order is an open reservation |
| [0034](0034-a-trade-is-a-booking-and-opens-what-it-needs.md) | A trade is a booking like any other, and opens the accounts it needs |
| [0035](0035-one-account-before-the-rest.md) | One account can be asked for before the rest is back |
| [0036](0036-a-strange-account-takes-two-people.md) | A call to an account that is not on file takes two people |
| [0037](0037-a-day-is-valued-and-not-handed-in.md) | A day's value is worked out, and not handed in |
| [0038](0038-an-order-that-trades-pays-directly.md) | An order that trades pays what it meets directly |
| [0039](0039-kept-means-on-enough-machines.md) | A record is kept once enough machines hold it, and what is enough is one function |
| [0040](0040-records-as-tables.md) | The records are tables in DuckDB, read where they lie, by a crate outside the workspace |
| [0041](0041-what-is-kept-is-a-copy.md) | What is kept of a client's days is a copy, brought forward by what a change touches |
| [0042](0042-hot-code-is-rewritten-by-search.md) | Hot code is rewritten by search, and a judge decides |
| [0043](0043-the-longest-queue-goes-to-the-first-free-thread.md) | The longest queue goes to the first free thread |
| [0044](0044-agents-train-in-the-real-book.md) | Agents train among the orders of a recorded day, in the market's own book |
| [0045](0045-a-ring-of-funds-is-solved.md) | A ring of funds is solved, exactly, and only one that holds nothing else is refused |
| [0046](0046-a-transfer-is-one-cache-line.md) | A transfer in memory is one cache line, and a book that has done little is small |
| [0047](0047-a-clearing-carries-its-proof.md) | A clearing carries its proof, and is one booking |
| [0048](0048-an-agent-starts-as-a-rule.md) | An agent starts as a rule, and is kept only if it beats it on the same games |
| [0049](0049-a-large-clearing-is-several-fair-ones.md) | A large clearing is several chains, each of whole loops |
| [0050](0050-a-shape-is-shown-to-the-reviewer.md) | The shape a payment completes is shown to its reviewer, and to nobody else |
| [0051](0051-one-process-writes-a-file.md) | One process writes a file, and what is not understood is refused |
| [0052](0052-a-lag-is-judged-by-orders.md) | A lag is judged by the orders that would have caught it, and laicai sends none |
| [0053](0053-an-account-can-die.md) | A strategy's account is kept in the book, where it can die |
| [0054](0054-a-payment-waits-or-is-final.md) | A payment waits or is final, and what waits is let go together |
| [0055](0055-an-order-is-signed-as-text.md) | An order is signed as text, with a number that only rises |
| [0056](0056-a-letter-may-round.md) | A letter may round, and a name is not a figure |
| [0057](0057-the-edges-are-made-as-fast-as-the-core.md) | Five costs that grew with the office, chosen by measurement |
| [0058](0058-nobody-at-the-door-keeps-the-others-out.md) | Nobody at the door keeps the others out, and one signature covers a flush |
| [0059](0059-one-flow-answers-with-its-proof.md) | One flow answers what came from where, what is which and who pays what, with its proof |
| [0060](0060-the-best-price-is-kept-at-hand.md) | The best price is kept at hand, and an order without a ledger is matched in one walk |
| [0061](0061-one-look-through-and-a-plain-one-to-judge-it.md) | One look-through, and a plain one to judge it |
| [0062](0062-the-matcher-runs-ahead-of-the-ledger.md) | The matcher runs ahead of the ledger, with what is certain |
| [0063](0063-the-market-answers-if-asked.md) | The market answers an agent, if asked |
| [0064](0064-threads-take-turns-as-a-seed-says.md) | In tests, threads take turns as a seed says |
| [0065](0065-the-books-go-on-while-the-disk-syncs.md) | The books go on while the disk syncs, and nobody hears before it has |
| [0066](0066-everybody-waits-a-little-for-history.md) | Everybody waits a little for history, and not one batch for all of it |
| [0067](0067-an-instrument-has-two-threads-at-the-most.md) | An instrument has two threads at the most, because a third wins little |
| [0068](0068-what-a-stranger-can-check.md) | What a stranger can check: a policy, the gate's arithmetic and the two-thread market are proved |
| [0069](0069-a-reviewer-hears-whose-words.md) | A reviewer hears whose words shaped a proposal |
| [0070](0070-a-run-can-be-written-down.md) | A simulated run can be written down, and a fuzzer can write it |
| [0071](0071-a-flush-goes-out-before-this-disk-has-it.md) | A flush goes to the other machines before this disk has it, and counts only after |
| [0072](0072-the-freshness-map-is-hashed-once-for-each-head.md) | The freshness map is hashed once for each head |
| [0073](0073-one-helper-shares-work-out.md) | One helper shares work out, and two ideas stay on paper |
| [0074](0074-a-hole-in-the-last-flush-is-a-crash.md) | A hole in the last flush is a crash, and anywhere else it is damage |
| [0075](0075-bookings-are-tried-on-a-copy.md) | Bookings are tried on a copy, and a copy is never promoted |
| [0076](0076-an-entry-names-what-came-before.md) | An entry names what came before it, and that proves a history whole |
| [0077](0077-some-things-have-one-door.md) | Some things are done in one place, and the build says which |
| [0078](0078-one-book-explains-what-a-crowd-was-told.md) | One book has to explain what a crowd was told |
| [0079](0079-the-most-leveraged-give-way-first.md) | The most leveraged give way first, and an even cut is there for who asks |
| [0080](0080-odds-are-held-to-what-the-venue-says.md) | Odds are held to what the venue says, never to a guess |
| [0081](0081-a-lender-is-one-more-party.md) | A lender is one more party in the circle |
| [0082](0082-a-figure-belongs-to-its-day.md) | A figure belongs to the day it was served for |
| [0083](0083-judges-that-share-nothing.md) | Judges that share nothing with what they judge |
| [0084](0084-a-game-is-copied.md) | A game is copied, a gate counts every try, and the books can teach |
| [0085](0085-what-is-booked-already-is-shown.md) | What is booked already is shown to the reviewer, and nothing is refused for it |

Numbers 0024 to 0029 were never used.
