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

- *Turns.* A change waits in memory, before it takes a connection, until no other change of its organization is under way in this copy. At most 100 of an organization are in line, for at most 5 of the 10 seconds a change has. After that the answer is `database_busy` with `Retry-After: 5`. A change gives up a lock after 2 s, and a statement of it after 4.
- *What takes something away goes first:* ending a key, removing an app, a group, access or someone from a group, turning an app off, a new app secret. It is not counted among the 100, and waits in this copy only for the change under way and for other ends. A higher role goes first, and of the same role a person before a key; then each key or session has one turn and goes behind the others, with at most 100 waiting each. A change that hangs does not begin again while an end waits. After half a second of ends without a pause, one change goes first.
- *Nobody waits for a change to sign in, to sign out or to prove something more,* not even whoever makes it. A change no longer holds the person and their session from beginning to end. It looks at both once more right before it is saved, and only from there on whoever ends one of them waits. So a change that hangs while its session ends is refused when it goes on, and nothing is saved after an end was answered.
- *Whoever ends something of a person's waits only for what is under way.* Postgres lets any number share a row past someone who waits to have it alone, so whoever had a stolen session could keep it by opening apps without a pause. There is a queue for each person now.
- *No code outlives what it was given for.* Whoever gives an app a code holds the person and their session until it is saved. So whoever ends the session or the membership, or disables the person, waits for that and finds the sign-in to the app that was begun meanwhile. Exchanging a code holds that sign-in before the code, in the order in which a membership ends: before, the two could wait for each other when a code was sent twice at that moment, until Postgres noticed after a second.
- *Four sets of connections:* two fifths for signing in, and a fifth each for changes, for what the API reads, and for finding out who calls it. No list and no change is in the way of that. One organization reads over half of its fifth at most, higher roles first and then each key or session in turn, and its keys are looked up over half of theirs.
- *The log is read by index* (migration 0006): by time, kind, who did it, the reference someone was shown, and what it is about, for which a table of its own holds the ids that each entry names. A list that takes more than a second is stopped, and the answer, `too_much_to_read`, says how to ask for less.
- *At most 200 keys of an organization work at once, and 10 of an agent.* One more is `too_many_keys`, which says what to end. Whoever is at the machine can always make one.
- *A setting,* `HALLKEEP_DATABASE_CONNECTIONS` or `--database-connections`: 20 unless said otherwise, 8 at least. The README says how to choose it.
- Noting that someone is there, or that a key was used, skips a session or key that is held. Changing an app, or turning it off, no longer waits for those who sign in to it.
- `GET /api/v1/me` refuses a body. `faults.truncate` and `FOR SHARE` in `enabled` have a test each.

**Measured**

78 sign-ins over 2 seconds, at A, by its busy admin too, and at B. Each is a new session, the end of the one that the browser had, two decisions and two apps opened, in a debug build on a busy machine. Before is from several runs without that end, after from the last three with it.

| | Before: failed | Before: longest | After: failed | After: longest | Quiet server, same moment |
|---|---|---|---|---|---|
| One stuck change, 50 behind it | 0 to 64 | 2.9 to 3.8 s | 0 | 85 to 121 ms | 83 to 127 ms |
| The same in each of two copies | 21 to 77 | 3.1 to 3.2 s | 0 | 104 to 171 ms | 101 to 141 ms |
| 10 keys, 100 changes each | 74 to 75 | 5.8 to 6.0 s | 0 | 100 to 150 ms | 100 to 128 ms |
| The same over two copies | 75 | 5.8 to 6.0 s | 0 | 117 to 176 ms | 96 to 141 ms |

Since ticket 06 each of them also signs in to the app over OpenID Connect: a request that waits, a code, its exchange, and what the app asks with the token. In three runs of that, on a machine that was busier with other things, none of the 936 failed. The longest took 201 to 746 ms, and 175 ms to 1.1 s on the quiet server at the same moment: 63 ms more at most.

Before the last round the first of these took 2.6 s once each browser also ended the session it had before. And of 12 browsers in which the admin with the stuck change signed in again, 10 to 11 failed, and a member of B waited 3 s. Now all 12 are done in 45 ms, and so is the member of B.

How long until an end is answered, while others keep Hallkeep busy:

| | Before | After |
|---|---|---|
| 10 keys send changes and ends from 800 loops, an admin ends one after the other | refused, `database_busy` | the longest 46 to 60 ms, 10 to 34 ms on a quiet server |
| The same over two copies | refused, `database_busy` | the longest 58 to 96 ms, 12 to 17 ms on a quiet server |
| 200 keys ask the log, which has 200,000 entries, about something that is not there. An admin signs in to the API, lists the keys and ends one | 10.7 s, and a list in B the same | 29 to 40 ms, and a list in B 5 to 6 ms |
| 199 keys take things away from 800 loops, over one copy and over two | with 3000 keys refused, `database_busy` | an admin's end 9 to 15 ms, the end by a key of the same role, which has its turn among them, 270 ms to 1.6 s, a change by the admin 13 to 16 ms |
| The real program over HTTP, 10 keys with 500 requests at once | 1.7 s for the first | 20 to 34 ms |
| The same with 40 keys that also read the audit log, 2000 requests at once | not measured | 60 to 125 ms |
| The same with 180 keys, 9000 requests at once | not measured | 42 to 733 ms, and the list of keys 618 ms |
| Signing out, while the session opens apps from 40 loops over two copies, each time with a code | 1.5 s | 15 to 40 ms |
| Ending the membership meanwhile | 16 s | 65 to 126 ms |
| Disabling the person meanwhile | 60 s | 41 ms |
| A change hangs on a locked row in each of two copies, with more behind it | refused after 5 s | 1.7 to 3.7 s |

After an end was answered, the audit log had nothing more by that key, in each run. The first two were refused in this branch as it was before ends went first.

**At most** an end waits 2 s for each copy of the program in which a change hangs on a lock, and 4 s for each in which a statement of a change goes on and on. After 10 s it is told `database_busy`. That was measured with two copies and not with more. While nothing hangs, it waits for about one change in each copy, and for one end of each other key or session of the same role, of which there are 200 keys at most, and none of those comes before a person. Signing out waits for no change.

| What | Result |
|---|---|
| What it costs | Of the 1000 changes sent at once, 206 to 264 are saved and the rest are told to try again. Before, most runs saved nearly all of them, in the time in which nobody could sign in |
| The real program over HTTP, with 8 connections | 25 sign-ins with a passkey, one after another: the longest took 38 ms on a quiet server, 110 ms with 1000 changes sent at once, 127 ms with those and a stuck one. Every change was answered with 200 or `database_busy` |
| Codes against ends | Eight browsers over two copies open an app without a pause and exchange each code, every other one twice at once, while in a third copy the person signs out, is disabled, or loses the membership or the access. 16 runs in a row: no code and no token worked after the answer where it takes the app away, none was given out after signing out, and Postgres found no two that waited for each other. Before the locks were put in order it did, in one run of ten |
| Lines broken by hand | In the last round 6, the locks around giving out a code: one was noticed by no test at first, and has one now. In the third round 12: the last look before saving, the two limits, the halves, who goes first, the change let through, and the connections for finding out who calls. Three were noticed by no test at first, and have one now. In the first two 17: the locks, the queue for each person, who goes first and who comes next, giving way, the connections for changes, the half of the time, and the two in the API. Three were noticed by no test at first, and have one now. One of those showed that turning an app off did wait for sign-ins |
| Mutants | In the first round 64 on this ticket's lines: 33 caught, 30 did not compile, none ran into the time limit. One survived: connections of one kind counted with those of another, which would call a database that is away busy. It is looked at now. In the second round one survived, `<=` for `<` at the end of a wait, which changes nothing; the line does without it now |

**Decided here**

- *Whoever goes away in the middle of a change keeps their turn* while the connection they left still waits for an answer. Otherwise a caller who gives up again and again takes one connection after another.
- *It is the key or session that counts, not whose it is.* A new key for the same agent is not behind the stolen one. And no admin's key goes before an owner's, however many an admin's key has made.
- *The turn of someone who gave up is free as soon as their connection is,* 2 s at most. Otherwise ends that are given up on would hold up the admin's for 2 s each.
- *8 is the least,* because with fewer there is one connection for changes, and one organization would have it. Of 8, three are for signing in, one for finding out who calls, and two each for the others.
- *200 and 10 keys.* An agent needs two while it changes from one to the next. The limit is on keys that work: those that ended or expired do not count, so an admin can make room by ending some. That is no answer to a thief with 190 stolen keys, who can fill the places again as fast as an owner makes room. Ending all of them did work when the reviewer tried it, with 397 ends in 40 s, and whoever is at the machine can always make a key. Ticket 10b ends every key in one step.
- *The log is in the order of time and not of ids any more,* which are the same for all that Hallkeep wrote. Whoever asks for the page after an entry that is gone gets an empty one.
- *Searching people, groups and apps by what they are called* (ticket 06) goes through all of an organization's. It has the same second.
- *The ids of an entry are found by the database as it is written,* so that nothing that writes to the log can forget them, and they go with it.
- *Whose a key is, is remembered in memory* (10,000 keys), and only to say in which line it waits. Each request looks the key up.
- *The tests that compare times are a program of their own* (`tests/busy.rs`), one at a time. One of three tries has to be within the quarter of a second, since anything else on the machine can take that long; that nobody fails is asked in each.
- *The tests of the locks in the database use two or three copies now,* since the changes of one copy no longer meet there.

**Changed outside this ticket's files**

- `store`: in `oidc.rs`, exchanging a code holds the sign-in to the app first; `turns.rs` is new; the locks above in `sessions.rs`, `roles.rs` and `apps.rs`; which connections are used in `access.rs`, `keys.rs` and `manage.rs`; how the log is read in `audit.rs`; `error.rs`, `lib.rs`, `walls.rs` and the fixture. **Migration 0006**, after ticket 06's 0005.
- `core`: `MOST_KEYS`, `MOST_KEYS_OF_AGENT` and three kinds of `Failure`. `api`: the codes `too_many_keys` and `too_much_to_read`, in the description too. `cli`: `"limit"`, `"from"` and `"until"` in a fix are told as flags. `console`: the types made from the description.
- `api`: `route.rs`, for the body of `/me`. `hallkeep`: `Opened::with_connections` in `keys.rs`, one line in `serve.rs`. The README.

**Left**

- Signing out ends no sign-in to an app, as ADR 0007 says, so a code given before the answer can still be exchanged within its minute, and its tokens work. Ticket 11 changes that. It can rely on this: whoever ends a session finds every sign-in to an app that was begun with it, and none is begun after.
- Taking someone's access away marks no sign-in to an app as ended. Each use of a code or token asks again and is refused, and would be let in again if the access came back meanwhile.
- Asking the log for two things at once, such as an app and who opened it, reads along one index. When both are common and never come together, that is a long way, which ends after a second. Meanwhile it has one of the two connections of its organization.
- Two organizations that read as much as they can fill the connections for reading. Others then wait behind at most two lists of each.
- Requests with made-up keys are looked up one by one, each over a line of its own, since nobody knows whose they are. That can slow down the API of others, and nobody who signs in: the reviewer measured an admin's end at 0.7 s with 500 of them at once, 2.2 s with 2000, 9 s with 8000 and 20 s with 30,000. It succeeded each time. Ticket 10b limits them; until then the proxy in front can limit each address.
- A key that is about to be ended can make another until then, and ending it does not end those (ticket 17).
- Removing an app waits for those who are signing in to it at that moment: 1.6 s in the worst case tried, four copies with 40 loops. Turning it off does not.
- Roles, memberships and disabling someone have no way in yet. Whoever builds it uses `Store::take_away`, and `hold` before anything of a person's ends.
- Several organizations with a stuck change each can take all connections for changes: five, with the usual 20. Others' changes then wait or are told to try again.
- Ending a membership holds the person while it is saved. If something outside Hallkeep held that membership's row, the person could not sign in anywhere until that let go. Nothing in Hallkeep holds it for long.
- Disabling someone has no way in yet, as below. It needs no lock on changes: one under way is refused when it is about to be saved.
- The cookie of the console is looked up over the connections for signing in, as on every page. That is short, waits for no lock, and is limited for each session.
