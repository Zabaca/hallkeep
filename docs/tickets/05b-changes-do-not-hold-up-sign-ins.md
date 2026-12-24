# 05b. An admin's changes never keep anyone from signing in

**Outcome:** however many changes one organization makes at once, or however long one of them hangs, everyone signs in as if nothing were happening.

**Why:** found by the second look at 05. All organizations share 10 database connections. Changes of one organization wait for each other while each holds a connection: with one stuck change and 12 behind it, a sign-in at another organization fails with `Busy` after 3 s, and 10 keys sending 99 changes each made 51 of 78 sign-ins fail. One admin key can make the other nine.

**Owns:** `Store::change`, `setup.rs` and `scope.rs` in `crates/store`, the settings for connections.

## Build

- A change waits **before** it takes a connection: one at a time for each organization in each copy of the program, with a limit on how many may wait and for how long, after which the answer is `database_busy` with `Retry-After`. The lock in the database stays, since there are several copies.
- **Connections kept for signing in** and for judging access that no change and no list can take. How many there are in all is a setting; the docs say how to choose it for the Postgres one has and for several copies.
- One organization cannot take all of what is there for changes either.
- Small, from the same review: `GET /api/v1/me` refuses a body like every other GET; `faults.truncate` in `problem.rs` and `FOR SHARE` in `enabled` each get a test that notices when they are gone, or go.

## Done when

Two tests that fail today pass: one stuck change with 50 waiting in A, and 10 keys of A sending 100 changes each, while people sign in at B and at A: none fails and none waits longer than a quarter of a second more than on a quiet server. With two copies of the program too. Numbers before and after are in the Result.

## Result

**Built**

- *Turns.* A change waits in memory, before it takes a connection, until no other change of its organization is under way in this copy. At most 100 of an organization are in line, for at most 5 of the 10 seconds a change has. After that the answer is `database_busy` with `Retry-After: 5`.
- *What takes something away goes first:* ending a key, removing an app, a group, access or someone from a group, turning an app off, a new app secret. It is not counted among the 100, and waits in this copy only for the change under way and for other ends. A higher role goes first; within a role each key or session has one turn and then goes behind the others, with at most 100 waiting each. A change that hangs does not begin again while an end waits.
- *Whoever ends something of a person's waits only for what is under way.* Postgres lets any number share a row past someone who waits to have it alone, so whoever had a stolen session could keep it by opening apps without a pause. There is a queue for each person now.
- *Each key or session reads one thing at a time,* and is looked up one request at a time.
- *Three sets of connections:* half for signing in and judging access, a quarter for changes, a quarter for what the API reads and for whom a key belongs to.
- *A setting,* `HALLKEEP_DATABASE_CONNECTIONS` or `--database-connections`: 20 unless said otherwise, 8 at least. The README says how to choose it.
- *An admin whose own change hangs signs in too.* Opening an app shares the lock on their session where it used to wait for it, and noting that they are there skips a session that is held. Changing an app, or turning it off, no longer waits for those who sign in to it.
- `GET /api/v1/me` refuses a body. `faults.truncate` and `FOR SHARE` in `enabled` have a test each.

**Measured**

78 sign-ins over 2 seconds, at A, by its busy admin too, and at B. Each is a new session, two decisions and two apps opened, in a debug build on a busy machine. Before is from several runs, after from the last three.

| | Before: failed | Before: longest | After: failed | After: longest | Quiet server, same moment |
|---|---|---|---|---|---|
| One stuck change, 50 behind it | 0 to 64 | 2.9 to 3.8 s | 0 | 65 to 78 ms | 71 to 86 ms |
| The same in each of two copies | 21 to 77 | 3.1 to 3.2 s | 0 | 56 to 70 ms | 64 to 81 ms |
| 10 keys, 100 changes each | 74 to 75 | 5.8 to 6.0 s | 0 | 74 to 86 ms | 70 to 85 ms |
| The same over two copies | 75 | 5.8 to 6.0 s | 0 | 71 to 97 ms | 71 to 72 ms |

How long until an end is answered, while others keep Hallkeep busy:

| | Before | After |
|---|---|---|
| 10 keys send changes and ends from 800 loops, an admin ends one after the other | refused, `database_busy` | the longest 27 to 57 ms, 6 to 9 ms on a quiet server |
| The same over two copies | refused, `database_busy` | the longest 59 to 75 ms, 7 to 9 ms on a quiet server. On CI's small machine 274 to 439 ms and 15 ms |
| The real program over HTTP, 8 connections, 10 keys with 500 requests at once | 1.7 s for the first | 42 to 64 ms |
| The same with 40 keys that also read the audit log, 2000 requests at once | not measured | 146 to 235 ms |
| Signing out, while the session opens apps from 40 loops over two copies | 1.5 s | 15 to 40 ms |
| Ending the membership meanwhile | 16 s | 90 to 106 ms |
| Disabling the person meanwhile | 60 s | 41 ms |
| A change hangs on a locked row in each of two copies, with more behind it | refused after 5 s | 7.8 s |

After an end was answered, the audit log had nothing more by that key, in each run. The first two were refused in this branch as it was before ends went first.

**At most** an end is answered after 10 s, and that only when changes hang: it waits up to 5 s for its turn in this copy, and then for the change under way in each other copy, which gives up a lock after 4 s. With more than two copies that all hang, it can be told `database_busy`. While nothing hangs, it waits for about one change in each copy.

| What | Result |
|---|---|
| What it costs | Of the 1000 changes sent at once, 206 to 264 are saved and the rest are told to try again. Before, most runs saved nearly all of them, in the time in which nobody could sign in |
| The real program over HTTP, with 8 connections | 25 sign-ins with a passkey, one after another: the longest took 38 ms on a quiet server, 110 ms with 1000 changes sent at once, 127 ms with those and a stuck one. Every change was answered with 200 or `database_busy` |
| Lines broken by hand | 17 in two rounds: the locks, the queue for each person, who goes first and who comes next, giving way, the connections for changes, the half of the time, and the two in the API. Three were noticed by no test at first, and have one now. One of those showed that turning an app off did wait for sign-ins |
| Mutants | In the first round 64 on this ticket's lines: 33 caught, 30 did not compile, none ran into the time limit. One survived: connections of one kind counted with those of another, which would call a database that is away busy. It is looked at now. In the second round one survived, `<=` for `<` at the end of a wait, which changes nothing; the line does without it now |

**Decided here**

- *Whoever goes away in the middle of a change keeps their turn* while the connection they left still waits for an answer. Otherwise a caller who gives up again and again takes one connection after another.
- *It is the key or session that counts, not whose it is.* A new key for the same agent is not behind the stolen one. And no admin's key goes before an owner's, however many an admin's key has made.
- *The turn of someone who gave up is free as soon as their connection is,* 2 s at most. Otherwise ends that are given up on would hold up the admin's for 2 s each.
- *8 is the least,* because with fewer there is one connection for changes, and one organization would have it.
- *The tests that compare times are a program of their own* (`tests/busy.rs`), one at a time. One of three tries has to be within the quarter of a second, since anything else on the machine can take that long; that nobody fails is asked in each.
- *The tests of the locks in the database use two or three copies now,* since the changes of one copy no longer meet there.

**Changed outside this ticket's files**

- `store`: `turns.rs` is new; the locks above in `sessions.rs` and `apps.rs`; which connections are used in `keys.rs` and `manage.rs`; `lib.rs`.
- `api`: `route.rs`, for the body of `/me`. `hallkeep`: `Opened::with_connections` in `keys.rs`, one line in `serve.rs`. The README.

**Left**

- Many keys of one organization, each with one question at a time, can still fill the connections for reading and slow down the API of others. Signing in is not touched.
- A key that is about to be ended can make another until then, and ending it does not end those (ticket 17).
- Removing an app waits for those who are signing in to it at that moment: 1.6 s in the worst case tried, four copies with 40 loops. Turning it off does not.
- Roles, memberships and disabling someone have no way in yet. Whoever builds it uses `Store::take_away`, and `hold` before anything of a person's ends.
- Several organizations with a stuck change each can take all connections for changes: five, with the usual 20. Others' changes then wait or are told to try again.
- Signing out, and proving something more in a session, still wait for a change that the same person has under way, so that it cannot be saved after them. Meanwhile that person's other sign-ins wait too.
- A session's API calls are judged over the connections for signing in. They are short, wait for no lock, and are limited for each session.
