# 0073: One helper shares work out, and two ideas stay on paper

Status: accepted (2026-12-31), and built (`laicai-core/src/share.rs`), as far
as it says so.

Three papers had something to say about where laicai uses threads, or could.

## Built: one helper

"When Is Parallelism Fearless and Zero-Cost with Rust?" (Abdi and others, SPAA 2024) finds
that most parallel code has one of a few simple shapes. Rust proves those free of races, and only the odd rest
needs care. laicai had written the simplest shape five times: some items, each worked on by itself,
and the results in order. Now `laicai_core::share::shared` does it for the book, the look-through,
the audit of a log and the simulator. What comes out does not depend on how many threads
there were.

Three places keep their own. The history on disk has threads that wait for work, because
starting one takes as long as reading a hundred kilobytes. The look-through keeps a table for each
thread from one level to the next. The market gives some desks two threads. In the market, sorting the
orders by desk and putting the answers back is done by one thread. On two million
orders of Hyperliquid's that is 3% of a round, so it stays.

Nothing became faster or slower: a quarter of fund filings takes 90 ms before and after.

## Not built: answers on every core

PaC-trees (Dhulipala and others, PLDI 2022) are maps that can be changed and still be read as
they were. With them, questions could be answered on all cores while one
thread books. [0058](0058-nobody-at-the-door-keeps-the-others-out.md) said "not now", and
that is still right. With 256 clients the thread with the books is busy 58% of the time, and the four
cores, which the clients share, are full. More threads for the books would
take their time from the threads that serve the connections.

What would change this: a machine with more cores, on which the books are
busy all the time. An answer takes them about 34 µs, so that begins near 29,000 answers a second.

## Not built: threads that run ahead through the levels

The look-through works out the funds that hold no funds, then those that hold only these, and so
on. After each level everybody waits for the last. Steiner, Matzoros, Papp, Böhnlein and Yzelman (*Elasticity in Parallel Sparse Triangular Solve*, ICPP 2026) says how threads can run ahead instead, and that is worth a lot with thousands of thin
levels. Real funds have eight. In a quarter of N-PORT filings the threads wait for each other
for less than 0.2 ms at the end of a level, because the largest fund is begun first. Starting
them takes 1 to 2 ms in all, and the last three levels, which are small, take one thread 3.5 ms.
All of it together is at most 4% of the 110 ms.
