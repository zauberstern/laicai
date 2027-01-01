# Keeping it

A long history, an auditor, a standby copy, and machines that must agree. [The rest of the manual](../RUNNING.md).

## A long history

A book of millions of transfers wants `--history <directory>` as well.
Settled transfers then live in files there instead of in memory, and a
restart reads the journal from the last checkpoint instead of from the
first transfer:

```sh
laicai serve --listen 127.0.0.1:7878 --archive answers.log \
    --journal books.journal --history books.history
```

The signed log is held to its own record at every start. It writes down its
digest every 2,048 entries, and a start that finds the file unchanged up to
the last of those checks the signatures after it: 0.2 seconds for a log of
200,000 answers on a four-core machine. If the file has changed, or an
earlier version wrote it, all of it is audited, which takes about 5 seconds
for the same log and once only. `verify-log` always audits all of it.

The history directory can be deleted while the server is stopped; it is
built again from the journal. The same happens at the first start after an
upgrade that changes its format. The server says so, takes about a second
for each million transfers, and keeps the old files until the new ones
count, so there has to be room for both.

## What an auditor runs

With the notary's public key and copies of the two files, an auditor can
run these. Whoever witnesses a log signs with a seed of their own,
`LAICAI_WITNESS_SEED`:

```sh
laicai verify-log answers.log --notary <public key>
laicai read-log answers.log --notary <public key> --agent copilot
laicai witness answers.log --notary <public key> --state witness.state
laicai check-journal books.journal --archive answers.log --notary <public key>
```

`read-log` prints who asked what, for which client, and what they were
told. `witness` is for an auditor who wants to be sure they are being
shown the same history as everyone else. `check-journal` replays a
journal without touching it and prints one digest for the whole book.
Both files only ever grow, so a backup is a copy, and a copy is good when
these commands say of it what they say of the original. What `verify-log`
alone cannot see is a log cut off just after a signed head: compare its last
head with one you kept, which is what `witness` does.

A person's decision and what led to it are entries far apart. `--flow` with
the number of any of them prints them together:

```sh
laicai read-log answers.log --notary <public key> --flow 13
```

To show a client, or their lawyer, everything they were told in answer to one question,
nobody has to hand over the log. `history` takes the number of any of the
answers and writes a file with all of them, and a proof that none is missing. The
other side needs that file and the public key:

```sh
laicai history answers.log --notary <public key> --entry 2 > worth.json
laicai check-history worth.json --notary <public key>
```

If the last answer is from version 0.3.0 or older, ask the question once more
first: only a newer entry can show that none came after it. The file then begins with
that last one, since older entries do not say what came before them.

`--since <seconds>`, in Unix time, begins later, and the check then says that
there was an earlier answer. A question is a tool with its arguments, so `nav` and
`nav` with `top` are two of them. **Give the file to the client or their
auditor, not to an agent:** it has the secret salt of that question in it, with
which guesses at other answers to it could be checked.

A journal put back from an older copy lacks commands the log vouches for,
and `serve` refuses it. If that copy is all there is, `--adopt-journal`
takes it as it is and writes in the log that it did.

To know what one account holds, nobody has to wait for all the others:

```sh
laicai balance books.journal --history books.history --account <number>
```

`laicai report`, below, prints the numbers of a client's accounts.

It takes the account from the last checkpoint and looks through what the
journal has since, which takes a millisecond or so however long the history
is. Where that is not enough to be sure, it reads the whole journal, and it
says which of the two it did. It writes nothing and a server can be running.
It does not look at the signed log; `check-journal` does.

And when somebody asks about a figure from last spring, the books can be
asked again as they stood. `reproduce` takes an archived answer, replays
the journal to the moment it was signed and puts the same question;
`report` gives what a client held on a day, as known then, and says what
has been restated since. For a quarter's end, `--every-client` in place of
`--cell` prints them all, one after another, from one reading of the
journal. `read-log` numbers the entries:

```sh
laicai reproduce answers.log --entry 2 --notary <public key> --journal books.journal
laicai report --journal books.journal --cell 1 --on 2026-03-31 --known-at 2026-04-01
```

Prices and names are not in the journal, so add to both the `--office` file
that was being served, unless it was the demo office. If a price the answer rests on has changed since,
`reproduce` fails and shows both answers.

## A standby copy

A second machine can keep a standby copy that grows only by what it
has checked: the journal must replay, the archive must audit, and both
must still begin with what was copied before.

```sh
laicai follow --journal books.journal --archive answers.log \
    --notary <public key> --to /var/lib/laicai-standby --every 5
```

## Machines that must agree

A standby copy is made after the fact. For a record to be on more than
one machine *before* anyone is told of it, start a replica on each of
the others:

```sh
laicai replica --listen 10.0.0.2:7800 --to /var/lib/laicai
```

and name them to the server, which needs both `--journal` and
`--archive`:

```sh
laicai serve ... --journal books.journal --archive answers.log \
    --replicas 10.0.0.2:7800,10.0.0.3:7800
```

It answers once more than half of the three machines hold the record,
itself included, so one replica may be away. `--agree all` waits for
every machine. With machines in two places, name each one's with `@`
and the server's own with `--group`, and `--agree group` waits only for
more than half of the server's own place:

```sh
laicai serve ... --group fra --agree group \
    --replicas 10.0.0.2:7800@fra,10.0.0.3:7800@fra,10.1.0.2:7800@muc
```

If too few machines answer within `--agree-within` seconds (5 unless
you say), the server stops and says which machines had the last
records. Nobody was told of them. A replica that was away is sent what
it missed when it is back, and nobody waits for a slow one where the
rest are enough. A server also waits for enough machines before it
serves anyone: one started alone, with the others away, does not start.

A replica keeps the two files and a note, `replica.held`, of how much
of both it last told the server it holds. Only that much counts. What
lies beyond it is the next flush, sent while the server's own disk was still
at work, and no part of the copy yet. To see what a copy holds:

```sh
laicai replica --to /var/lib/laicai
```

That changes nothing and can be asked while the replica runs. A server
with nothing to send asks each replica every second whether it is
there, so a line that broke overnight is mended before it is needed.

A replica that is far behind is brought up in the background. Where it
is needed for enough machines to agree, as when a server is started
with only that one reachable, the server waits `--agree-within`
seconds and stops; start it again, or give more seconds for that
start. What the replica was sent is kept between the two.

**Taking over is your decision, and laicai does not make it for you.**
Stop the old server, or be sure it is gone. Ask enough machines what
they hold, with `laicai replica --to` as above, that every agreeing set
has one among them: under `majority` any two of three, under `all` any
one, under `group` more than half of the old server's own place,
however many machines elsewhere you can reach. Take the one that holds
the most: of two copies of one server's files one always holds all the other
does. A machine that was itself the server before an earlier takeover is no
such copy until it has been emptied and sent everything again (see below),
and is not asked. Stop the
replica process on that machine, then start `laicai serve` there with
`--journal` and `--archive` naming `books.journal` and `answers.log` in
its directory, and `--replicas` naming the others. The server takes the
copy as the replica last said it was, removes the note, and serves once
enough of the others have caught up with it.

If the old server comes back, **empty its directory** (move the two files
away) and start it as a replica: the new server sends it everything. Its
old files may end in a last flush that nobody was told of, which can make
them the longest and still not the right ones. If you start it with them,
and there is such a flush, the new server says that it holds more or another
history, does not write to it and does not count it.

One replica counts once, by however many addresses it is reached, and one
process keeps a directory: a server does not start on the files of a
replica that still runs, nor a replica on a server's. The line between the machines is neither encrypted nor checked
for who is at the other end; keep it on a network of your own.
