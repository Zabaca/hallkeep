# 10b. Limits on tries

**Outcome:** a stranger who tries without end keeps nobody else out, learns nothing, and fills nothing.

**Read:** ticket 10's result, the results of 05b and 06, ADR 0007, refusal R25.

**Owns:** in `core` and `store`: `tries.rs`, `waiting.rs`; in `store`: `keys.rs`, `turns.rs`, `tests/busy.rs`; in `api`: `caller.rs`, `limits.rs`; `crates/signin/src/tries.rs`; in `hallkeep`: `server.rs`, `proxies.rs`; refusals R20, R25. The way to end every key of a person or an organization goes into `approvals.rs` of `core` and `store`, where 17 goes on. The calls at each place that takes a try are there (ticket 10's result). Two reviewers, because it decides who is let in under attack.

## Build

- **One limit for all** (R25): 12, 13 and 15 use it too. Counted in the database, by what is tried (a person, an address, a key's hash) and by where it comes from, and the same whether the person exists or not. A delay that grows, never a lock that lets a stranger shut someone out. A passkey is not held back by failed passwords. A flood of refusals does not flood the audit log: they are counted into one entry. Also what a stranger can make without signing in: rows for a passkey's first step (4000 in 5 s today), views of the no access page, unknown API keys. And a ceiling on open connections, with a time limit for one that says nothing, so that 120 idle ones do not keep everyone out, and one for an answer that nobody reads. Limits hold over all copies of the program, and a new key's first burst is the size it says.
- One machine without cookies filled all 20,000 places for waiting sign-ins in 34 seconds, and then nobody could begin to sign in to any app for up to 70 minutes. The limits on tries (R25) hold here too: a share for each network, only what has not expired counts, and people who are signed in or already waiting are never turned away. Done when one machine, trying for as long as it likes, keeps nobody else out.
- Made-up keys need no key at all and delay an admin who wants to end a stolen one: 2 s with 2000 requests at once, 20 s with 30,000. Sessions are looked up before keys nobody knows, and unknown keys are limited by where they come from (R25). Done when an admin's end stays under a second with 30,000.
- Someone with 190 stolen admin keys makes new ones as fast as an owner makes room under the limit of 200. An owner can end every key of a person, or of the organization, in one step that no new key slips past (17 gives it a face).
- **Where a request comes from** (`CameFrom`, given by `Proxies::came_from`) is the address of the connection, unless the operator has named a proxy that may say otherwise. The connection's own address (`ConnectedFrom`) goes with each request beside it and stays what it is: 15 knows its proxies by it. Many people can share one address: an office must not shut itself out. IPv6 counts by its /64.

## Done when

R25 has its tests: 50 tries at once over two copies of the program, and one machine trying for as long as it likes while someone else signs in, an app's people sign in, and an admin ends a stolen key, each in under a second.

## Result

**Built**

- *One limit for all that is tried,* in `core`'s `tries.rs`, counted in the database, so it holds over all copies. Each kind of try has a rate for each network. What is about one person or one secret also has a wait that grows, for that person or secret **from that network**. For passwords, codes and recovery codes there is no limit over all networks together, since a stranger could use that up.
- *A browser in which someone signed in before is counted apart,* by its session's cookie, whether that session is still open or not. So nobody at the same address takes that person's tries.
- *A flood is cheap.* What has to wait is refused from memory for up to ten seconds (ADR 0007, amended). What comes at the same moment for the same count is one statement, and so are the look-ups that every page makes: the installation, an app by its client id, whose a cookie is. Counting has half of the connections for signing in, and each network goes in turn.
- *Places for those who wait to sign in:* 3000 for a network, 100 for a person who is signed in, 20,000 in all. Nobody is turned away. The oldest of the same share goes, and when all are taken, 100 of whoever has the most.
- *Keys that do not work* are counted by network, and all that are sent at one moment are looked for with one question, whether they were made up, ended, expired, or their maker is gone. The question brings all that says why, so each is still told its reason. Only a key that this copy has seen work waits in the line of its organization, and it is out of it with the first look that finds it ended. So all 200 agents of an organization can come back at once to a copy that was just started, and a thousand stolen keys are worth nothing after they were ended.
- *Secrets of apps and proxies* that were replaced, or whose app is off or front check has ended, were one question already. A code that was used waits in the line of its person.
- *What 11 added is held the same way:* a refresh token, a session to sign out of, and the sign-in that an ID token names are one question with all others of that moment. Whoever has one that was real, and sends it again without end, waits in a line.
- *Whose doing it is says in which line.* What an app asks with its secret, or anyone with an access token of such an app, waits in a line of that app (`Connections::asked_by`), whoever it is about, and takes half of the connections for signing in at most. So no app keeps a person out of another, of the same organization or not. Whatever comes through a browser waits in the line of its person, by its session or sign-in, and so does what is sent with a token of an app that has no secret, since anyone can ask in the name of one.
- *A secret that we made is looked at first,* and only a wrong one is counted: a key, an app's secret, a proxy's key. So a right one is never held back, whatever a stranger does at the same address. What people choose or read off a screen is still counted first.
- *What a stranger asks is counted, or is one question with all others of that moment.* Two tests walk through it and fail for what is new: `strangers` in `store` finds every function that asks as the program itself, and `strangers` in `hallkeep` finds every address in the source, sends 100 made-up requests at once to each, and counts the transactions that begin. It is 0 to 3 for each of them.
- *What holds someone who is signed in:* a line for each person (`Store::for_person`), over half of the connections for signing in at most, with their browsers and apps in turn, and 150 waiting for each of these. Whoever is known, there and when a try is counted, waits for a turn as long as for a connection, and not half as long as strangers do. With half, a slow server turned away people whom it would have let in. That is for the look-ups of their session, their access to an app, a code, and the front check. In the API it is 100 requests at once and ten more each second (`ASKS`). Several people who do it together have a line each.
- *Every key of an organization, or of a person, ends in one step:* `Approvals::end_keys`. A person's are those they made, those made with one of these, and so on. It has no way in yet; 17 gives it one.
- *Refusals are one entry* for each kind, app and copy, `tries_refused`, written every ten minutes and when the program stops. What was about an app is in the log of its organization, with the app's name. What apps send wrong makes 300 entries at once and one more each 10 s, for each organization and for each person who is signed in; the rest is counted into that entry.
- *Connections:* 4000 at most, or what the system allows less 256. When there are more, whoever has the most gives way, one that asks for nothing first. A connection of a believed proxy counts as the visitor's while it works for them, so one visitor does not use up a proxy's. 15 s to say something, 60 s to read an answer.
- *`HALLKEEP_PROXIES`* names the proxies whose `X-Forwarded-For` is believed, read from its end. Without it nobody is. IPv6 counts by its /64. The header is read as bytes, so nothing that a visitor writes spoils what the proxy adds. A network written as IPv4 inside IPv6 is taken as the IPv4 one, and a very wide one is warned of (`proxies_wide`). The reviewer found that it holds behind nginx, Caddy, Traefik and Envoy, also when the visitor names the header in `Connection`.

**Measured**

On a Mac that other builds kept busy (load 16 to 21), against the tests' Postgres, which keeps its data in memory and does not wait for a disk. The numbers over HTTP are from before made-up keys were looked for together, those of the store from after.

| | Under attack | Quiet |
|---|---|---|
| The real program over HTTP, two copies. One address sends about 76,000 requests a second of seven kinds from 1200 connections, for 25 s | | |
| A passkey sign-in to an app in a new browser, elsewhere, 20 times | 380 ms, the longest 429 ms | 219 ms, the longest 241 ms |
| Opening an app when signed in, elsewhere, 15 times | 125 ms, the longest 144 ms | not measured |
| The same from the attacker's own address, 10 times | 123 ms, the longest 142 ms | not measured |
| An admin ends a key | 29 and 37 ms | 9 ms |
| Memory of each copy | 99 to 103 MB | 18 to 22 MB |
| 6000 connections that say nothing: a sign-in in a new browser, 5 times | 227 ms, the longest 238 ms | as above |
| The store alone, two copies, debug build. 78 sign-ins while one machine tries everything from 600 tasks | none failed, the longest 264 to 300 ms | 272 to 685 ms |
| An admin's end meanwhile | 72 to 86 ms | 70 to 83 ms |
| 30,000 made-up keys at once from one network: the longest of 5 ends | 48 to 54 ms (300 keys were looked up) | 38 to 145 ms |
| The same from 3000 networks | 59 to 67 ms (7457 to 9186 were looked up) | 47 to 142 ms |

- *Floods that nothing counts* (after the first review; the real program, two copies, release build, 1200 connections from one address, 16 passkey sign-ins with the page of apps, from that same address):

| | The median | The longest | The reviewer saw before |
|---|---|---|---|
| Quiet | 15 ms | 30 ms | 10 to 38 ms |
| `GET /oauth/keys` with a made-up `Origin` | 159 ms | 204 ms | 1.7 to 9.4 s |
| `GET /sign-in?request=` with a made-up request | 122 ms | 152 ms | 0.7 to 1.7 s |
| `POST /oauth/token` with a made-up code | 107 ms | 123 ms | 0.6 to 2.4 s |
| `GET /apps` with a session, by the same person | 159 ms | 183 ms | not measured |
| `GET /oauth/authorize` with a session, by the same person | 97 ms | 121 ms | not measured |

- *A flood of keys that ended* (after the second review; the real program, release build, one address repeating `GET /api/v1/me` with 1000 ended keys, 20 ends by an admin and 16 sign-ins each time; the flood runs on the same machine):

| | An admin's end, the longest | A good key, the longest | A sign-in, the longest | The reviewer saw before, an admin's end |
|---|---|---|---|---|
| Quiet | 49 to 55 ms | 11 to 13 ms | 39 to 52 ms | |
| 1200 connections, one copy | 28 ms | 23 ms | 41 ms | 1.1 s |
| 3500 connections, one copy, twice | 64 and 142 ms | 36 and 68 ms | 63 and 128 ms | 0.5 to 4.5 s |
| 3500 connections, two copies | 130 ms | 37 ms | 212 ms | not measured |
| 3500 connections with made-up keys, one copy, twice | 299 and 301 ms | 103 and 107 ms | 505 and 536 ms | not measured |

- *One app that never stops,* asking about 600 people's refresh tokens with 500 requests at once (one copy, release build, inside one process, without connections; 120 openings of another app): each took 25 to 30 ms in the middle and 43 ms at the longest, against 20 and 48 ms quiet. In the lines of those people it was 504 to 630 ms and 2.2 s.
- *Someone signed in who never stops,* 1000 tasks over two copies, in the store: 78 sign-ins of others took 227 to 337 ms at the longest (235 to 316 ms quiet), and an app in another browser of theirs opened in 71 ms at most. Without the line for each person the others waited 12 s.
- *A slow server:* Postgres held to 0.7 of a processor, 78 sign-ins of three people while one machine tries everything: nobody turned away in 25 of 26 runs, 6 to 7 s for the longest, with or without the flood. In the other run everything on the machine took twice as long. At half a processor people begin to be told that Hallkeep is busy, as before the fixes. 78 different people at once at 0.7 are too many for it, before the fixes as well as after: some are told to come back in a second.
- *An office:* **500 people behind one address, all at the same moment,** 6 tries each over two copies: nobody was refused, and all were done in 247 to 285 ms. That is counting alone, in the store. 500 real browsers were not tried. With more than 500 at the same moment, some are told to wait, for 20 seconds at most.
- *The log:* 545,000 wrong requests of apps made 1208 entries.
- *Before the look-ups were put together,* the same kind of flood made a new sign-in take 2.6 to 4.7 s. The limits were right by then; what a page asks before it gets to them was not cheap.

**Decided here**

- *The wait grows for a person from one network,* not for the person. Someone with many networks gets ten free tries from each. A password has at least 12 characters and is on no list of common ones (12), so that is not enough to guess one; with a limit for the person a stranger could shut anyone out.
- *The second step has a limit over all networks,* 100 and one more each 10 minutes, since it is six digits. No stranger can use it up as long as **12 asks for it only after the first step was right.**
- *A letter with a code has one too,* 40 and one more each 14 minutes, since letters go to someone who did not ask. See Left.
- *Ending all keys ends nothing when one is above the asker's role.* An admin who ends half of them would think it was done.
- *Counts do not wait for the disk.* If Postgres itself crashes, those of the last moment are forgotten.
- *The tests ask for an end in under a second, or in five times as long as on a quiet server at the same moment.* On CI's machines a sign-in takes 6 s while 78 others do the same, with nobody trying anything. It was 250 ms more than on the quiet server at first, and two of 15 runs were red by that, both on slow machines: 1.0 to 1.3 s against 0.3 to 0.6 s.
- *Whoever tries is told something within 20 seconds.* That is twice as long as a lost database is waited for: once for the round of counting under way, and once for their own. Then the database counts as away.
- *Whoever waits in a line waits longer than for a connection,* since a line has half of them: 6 s for one person's requests to a page, 10 s to the API, which has 15 s for its whole answer, and 12 s for one app's. With 3 s, as this ticket was first merged, a small server refused people in ordinary use long before the version without the ticket did, because all who use one app wait in the line of that app. When the database is lost while a line is full, whoever waits in it hears so later than before.
- *What an app sends to `/oauth/token` waits in that line once.* The turn in which a refresh token or a code is used up is kept until it is known whether the person may still come in. With a turn for each step, a slow server cut requests in between, and the sign-in was lost though nobody stole anything. It is still two transactions: in one, the decision could rest on what was true before a wait. The turn is given back before waiting in any other line.
- *The 30 seconds in which an app may ask again begin when the token is used,* after the wait, and not when the request came. The second request counts from when it came, however long it waits. So the salt that the same answer is made with is kept for 20 s longer, the longest that a request may take; before that, upkeep could remove it while an honest app waited, and the sign-in ended.
- *A code that was turned away before anything was done with it still works,* so the app is told to try again (503), and not to begin again.
- *A good try is let in without its count.* Whoever was right is let in even if there is no turn to put the count right. They wait for one for half their patience (1.5 s for a page), and then the count goes on behind them, tried again for a minute. A shorter wait was worse on a slow server, which then had their next step to do as well.
- *The tests that compare times are not among the mutants.* `cargo test` leaves out `tests/busy.rs`, and `scripts/check` runs it alone, after all others. What only it noticed has a test that counts.
- *Nobody waits to make room.* Whoever finds a row held passes over it, since its holder removes it. Two who took the same rows in another order could wait for each other for ever. For that the sign-in may hold rows of the two tables (migration 0008), and still change none.
- *`Error::TooManyWaiting` is gone,* since nobody is turned away for want of a place.

**Changed outside this ticket's files**

- `core` `oidc.rs`: `Connections::asked_by`, and `profile` takes the session it is asked with. `oidc` `lib.rs`, `held.rs` and `userinfo.rs`: they ask in the app's line.
- `store`: migration 0008; `together.rs` is new; `oidc.rs`, `signin.rs` and `sessions.rs` look up with it; `scope.rs`, `setup.rs`, `error.rs`, `manage.rs`, `lib.rs`, `Cargo.toml`.
- `hallkeep`: `connections.rs` is new; `config.rs`, `serve.rs`, `main.rs`, `Cargo.toml`, and tests. `api`: `lib.rs`. `oidc`: the session and the app in the tries of `authorize.rs` (also for `sign_out.rs`), `token.rs` and `tries.rs`. `signin`: `site.rs`. `console`: `signing_in.rs`. `front-check`: whose app a wrong key was for. `core` `audit.rs` and `api` `log.rs`: the app in `tries_refused`. `store` `strangers.rs` and `hallkeep` `strangers.rs` are new, `store` `changes.rs` shares how functions are found, and `access.rs`, `front_check.rs`, `oidc.rs`, `sessions.rs` and `tokens.rs` look up in a person's line. `store` `roles.rs`: what a key's makers let it do is read in `keys.rs` now, in one trip. `scripts/check`. The README, ADR 0007, and `rustix` in the workspace, for the limit on open files.

**Ordinary use under load**

Everybody uses one app with their own passkey, address and session, and does one thing after another without a pause: of 15, ten pages, four refreshes, and one whole sign-in to the app. The program (a release build) and Postgres have a quarter of a processor each. Refused in 20 s, and the longest wait for one answer, in two rounds:

| At once | Before 10b (99a022d) | 10b as merged (1366e2f) | With the longer waits |
|---|---|---|---|
| 100 people | 0 and 0, 4.1 s | 21 and 0, 6.4 s | 0 and 0, 4.6 s |
| 200 people | 0 and 0, 9.5 s | 392 and 238, 8.4 s | 0 and 0, 9.4 s |
| 350 people | 1142 and 592, 12.9 s | 1138 and 1137, 10.2 s | 0 and 0, 16.5 s |

With half a processor each, 350 people were refused nothing before 10b, 343 and 137 times as merged, and nothing with the longer waits. About as much is answered in a second in all three. What changed with this ticket is who waits: at 100 people a page takes 0.2 to 0.3 s and not 0.8 to 1.0 s, and a refresh 3.3 to 4.0 s and not 0.8 to 1.1 s.

**Refreshes far past what a server carries**

Everybody only refreshes, at one app that has a secret, without a pause for 90 s. The program (a release build) and Postgres have a quarter of a processor each, or an eighth. Lost means that the sign-in ended with `refresh_replayed` though nobody stole anything. One run each, two where there are two numbers:

| At once | Lost with a turn for each step (a18b69a) | Lost with one turn | Answered with tokens, before and now | Told to try again, before and now | Cut after 20 s, before and now |
|---|---|---|---|---|---|
| 400 | 0 | 0 | 3605, 4297 | 0, 0 | 0, 0 |
| 650 | 0 | 0 | 4150, 4227 | 0, 1169 | 28, 0 |
| 800 | 20 | 0 and 0 | 3855, 3876 and 4332 | 162, 2747 and 2320 | 358, 0 and 0 |
| 800, an app that waits 5 s after a 503 | 63 | 0 | 4272, 4406 | 0, 1685 | 65, 0 |
| 800, an eighth of a processor | 754 | 0 | 442, 2054 | 1530, 4425 | 1044, 0 |

800 codes exchanged at once, each until it is answered: 14 of the sign-ins were lost before and none now, with an eighth of a processor 482 and none. For that the codes were made to last longer than they do.

The version as committed differs from the one in the table in how the wait is counted. It was run at 800 only, with a quarter and an eighth: none lost.

**Left**

- A server that is too slow says so more often than before, since a request that would have been cut after 20 s is now turned away after 12 s. An app that gives up at the first 503 fails sooner.
- A refresh can still be cut after its token was used, if the database itself takes many seconds for a step. The app then has 30 seconds from there to ask again.
- `/oauth/userinfo` still waits for each of its two steps. It uses nothing up, so an app can ask again.
- A request to the API can still take too long, and be told that and not that Hallkeep is busy, when it waits both in its person's line and for the database. That was not measured.
- A stranger with several networks can use up someone's letters with codes. A browser that knows the person, and a passkey, still work; a new browser waits up to 14 minutes for each letter.
- Someone in a **new** browser at the attacker's own address, who uses a password, can be held back by failures about them from there, up to 15 minutes at a time. Passkeys and browsers that know the person are not.
- Behind a proxy that was not named, everyone is one address, and a stranger is in the way of all who are new to their browser. The log says so once.
- One machine with many /64 networks counts as many.
- A machine inside an office that tries ever new addresses uses up the 500 wrong tries of that network in about 42 seconds (the reviewer of 12). For a while then a new browser there does not get in by password. Passkeys, browsers that know their person, and people elsewhere do. The page that says "That was tried too often" names the passkey.
- With made-up keys from thousands of networks at once, a good key that is new to that copy can be told that Hallkeep is busy.
- Many people who are signed in and act together without a pause still hold up others, since each has a line. The reviewer measured how long others wait: 1 s with 5 people, 10 s with 50, 17 s with 300, and nobody failed. With two processors each for Hallkeep and Postgres, 50 of them make a sign-in take up to 4.3 s, and nobody is refused.
- A flood of an address that does not exist, which asks nothing of the database, still slows sign-ins. The reviewer measured, with two processors, 0.9 to 3.1 s for a sign-in at 1200 connections and 2.5 to 7.2 s at 3500; with twelve, 2.7 to 4.6 s at 3500, so it is not the processor alone. Ticket 52 is to find the cause.
- When 1000 keys that worked end at one moment, the first end by another key waits up to 4.7 s (the reviewer), later ones do not.
- The floods over HTTP under Measured are from before 11 was joined, and from before 150 of one key could wait instead of 100. They were not run again. At 11's addresses (refresh, giving a token back, asking about one, signing out) only the walk was run: 100 made-up requests at once to each, which begin 0 to 3 transactions.
- Whoever sends a real refresh token of an app without a secret, or a real ID token, again without end waits in the line of its person. A test shows that they wait there and that others do not; how long that person's own browsers wait meanwhile was not measured.
- Two apps or more that never stop, also of one organization, take all connections for signing in together, since each has a line. So does a proxy with the cookies of many people at the front check: what it asks counts as those people's, because it comes from their browsers.
- The walk through what a stranger can ask does not see a question in the scope of a person or an organization whose id was made up. There is none today.
- When an app's wrong requests are over the limit of the log, the reference that the visitor is shown has no entry.
- Whoever can read the database can find out by trying which IPv4 address a count is for: the hash has no secret in it. Counts go with the upkeep once they are over.

**The way to go when a real mail server takes few connections**

Not built, and thought through on paper only. What there is today is in ticket 12 (`mail/at_once.rs`): each copy finds out from its own letters how many connections the server takes. Until somebody meets the limits of that, `HALLKEEP_LETTERS_AT_ONCE` stays a number for each copy, and whoever runs several divides what the mail server allows by the number of copies. This takes its place then:

1. *Hallkeep measures by its own clock, not from letters.* Shortly after the start, and then once an hour with a shift by chance, one copy opens connections one after another (connect, sign in, name a sender, take it back, no letter) until the first is refused. It counts how many it held, closes them, and keeps the number in the database. Only this ever asks the server for more than it takes. Nothing that a stranger asks for begins, moves or prevents it. A 421 or 432 to a letter changes only when that letter is tried again, and a letter for nobody makes no connection.
2. *One number for all copies together.* If each copy used the whole number, a letter would be turned away again, and that tells. Letters get their turns under one lock already (`TURNS_LOCK` in `store`). There it is written down how many got one in the last two seconds, for somebody or for nobody. It cannot be read from `next_at`, which a failed try changes. Letters to admins are shared out in the same way. `HALLKEEP_LETTERS_AT_ONCE` then means all copies together, and the guide has to say that it changed.
3. *No letters while it measures,* about 3 seconds in an hour, for all copies, set in the same row. Otherwise its connections would have letters turned away, and letters on their way would make the number too small.
4. *Before the first number two letters go at once.* A measurement that fails keeps the last number. The next comes after 1, 2, 4 minutes and so on up to an hour, by the same clock, each with one login, so a wrong login is not tried without end.
5. *What is borne:* a server that takes only one or two connections; one that says no only at the recipient or later; one that needs more than two seconds for a letter; one that other programs use too; and one that begins to take fewer in the middle of an hour, until the next measurement.

Why this closes it: no letter asks the server for more than it takes, so nothing that happens to a letter depends on who is known. In the cases of 5 it still can.
