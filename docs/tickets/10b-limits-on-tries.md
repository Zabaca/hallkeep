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
