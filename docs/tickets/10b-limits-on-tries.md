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
- *Made-up keys* are counted by network, and all that are sent at one moment are looked for with one question. A key that there is then goes on in a line of its own. So all 200 agents of an organization can come back at once to a copy that was just started.
- *Every key of an organization, or of a person, ends in one step:* `Approvals::end_keys`. A person's are those they made, those made with one of these, and so on. It has no way in yet; 17 gives it one.
- *Refusals are one entry* for each kind and copy, `tries_refused`, written every ten minutes. What apps send wrong makes 300 entries at once and one more each 10 s, for each organization and for each person who is signed in; the rest is counted into that entry.
- *Connections:* 4000 at most, or what the system allows less 256. When there are more, whoever has the most gives way, one that asks for nothing first. 15 s to say something, 60 s to read an answer.
- *`HALLKEEP_PROXIES`* names the proxies whose `X-Forwarded-For` is believed, read from its end. Without it nobody is. IPv6 counts by its /64.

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

- *An office:* **500 people behind one address, all at the same moment,** 6 tries each over two copies: nobody was refused, and all were done in 247 to 285 ms. That is counting alone, in the store. 500 real browsers were not tried. With more than 500 at the same moment, some are told to wait, for 20 seconds at most.
- *The log:* 545,000 wrong requests of apps made 1208 entries.
- *Before the look-ups were put together,* the same kind of flood made a new sign-in take 2.6 to 4.7 s. The limits were right by then; what a page asks before it gets to them was not cheap.

**Decided here**

- *The wait grows for a person from one network,* not for the person. Someone with many networks gets ten free tries from each. A password has at least 12 characters and is on no list of common ones (12), so that is not enough to guess one; with a limit for the person a stranger could shut anyone out.
- *The second step has a limit over all networks,* 100 and one more each 10 minutes, since it is six digits. No stranger can use it up as long as **12 asks for it only after the first step was right.**
- *A letter with a code has one too,* 40 and one more each 14 minutes, since letters go to someone who did not ask. See Left.
- *Ending all keys ends nothing when one is above the asker's role.* An admin who ends half of them would think it was done.
- *Counts do not wait for the disk.* If Postgres itself crashes, those of the last moment are forgotten.
- *The tests ask for an end in under a second, or as soon as on a quiet server at the same moment.* On CI's machines a sign-in takes 6 s while 78 others do the same, with nobody trying anything.
- *Whoever tries is told something within 20 seconds.* That is twice as long as a lost database is waited for: once for the round of counting under way, and once for their own. Then the database counts as away.
- *`Error::TooManyWaiting` is gone,* since nobody is turned away for want of a place.

**Changed outside this ticket's files**

- `store`: migration 0008; `together.rs` is new; `oidc.rs`, `signin.rs` and `sessions.rs` look up with it; `scope.rs`, `setup.rs`, `error.rs`, `manage.rs`, `lib.rs`, `Cargo.toml`.
- `hallkeep`: `connections.rs` is new; `config.rs`, `serve.rs`, `main.rs`, `Cargo.toml`, and tests. `api`: `lib.rs`. `oidc`: the session in the tries of `authorize.rs`, `token.rs` and `tries.rs`. `signin`: `site.rs`. `console`: `signing_in.rs`. The README, ADR 0007, and `rustix` in the workspace, for the limit on open files.

**Left**

- A stranger with several networks can use up someone's letters with codes. A browser that knows the person, and a passkey, still work; a new browser waits up to 14 minutes for each letter.
- Someone in a **new** browser at the attacker's own address, who uses a password, can be held back by failures about them from there, up to 15 minutes at a time. Passkeys and browsers that know the person are not.
- Behind a proxy that was not named, everyone is one address, and a stranger is in the way of all who are new to their browser. The log says so once.
- One machine with many /64 networks counts as many.
- With made-up keys from thousands of networks at once, a good key that is new to that copy can be told to come back in a second.
- When an app's wrong requests are over the limit of the log, the reference that the visitor is shown has no entry.
- Whoever can read the database can find out by trying which IPv4 address a count is for: the hash has no secret in it. Counts go with the upkeep once they are over.
