# Now

Rewritten by the lead at each step. Git wins where they disagree.

**Stage 2, the last three pieces (12, 17, 17b), and stage 3 begun.** Stage 1 and the console's ground are done.

| Ticket | Branch | Worktree | Agent | State |
|---|---|---|---|---|
| 17 | `17-agents`, PR 36 (draft) at cf17514, on main 11a9024, migration 0015 | `../hallkeep-wt/17` | approvals, narrower keys, ending an agent. **Cleared by both reviewers** after three rounds, the last by the owner's word; the look-alike address is closed together with `plain-addresses`. It joins main when 12 and `plain-addresses` are there (13 files; `Event::risk` for 12's entries, two versions of `session_row`), runs the test that is ignored until then, has its turn in CI, merge | cleared |
| 17b | `17b-mcp`, PR 41 (draft, on `17-agents`) at 1883292, migration 0018 | `../hallkeep-wt/17` | MCP over stdio with a key and over HTTP with a person's yes, eleven tools, `scripts/demo`. Two trials with a real agent are passed (a real Grafana connected in 88 s from two public pages; an admin asked for, and an address noticed that belongs to somebody else). A plan over MCP is a change for once and takes nothing up. hk-r12-1 (the way in over HTTP) says merge, with two that the lead wants before it: a link alone makes Hallkeep fetch inside an allowed network, and a program can write who vouches for it (`/tmp/hk-17b-mending.md`). hk-r13-1 (the tools) holds it: of two people with the same name the first is taken without a word. A tool for somebody who leaves is missing. hk-b17 mends all of it in one round after 17's; 1 to 21 in that file | review |
| addresses | `plain-addresses`, PR 46 (draft) at e70664c, on `12-passwords`, migration 0020 | `../hallkeep-wt/plain-addresses` | cleared by hk-r11-1: no way in goes round it. Merge right after 12. Later: an address that the letter library refuses (`-a.example`), searching people for a domain as it is typed, the name of the address when the database holds an old one | cleared |
| for 22 | `for-the-console`, PR 44 (draft) at 5eb1e67 | `../hallkeep-wt/18` | hk-b18: an app says whether it works, `/me` whether the caller's address is known to be theirs; it still adds whether anybody ever got in. No migration so far. Then one reviewer; on main after 12 | building |
| 22 | `22-console-apps`, PR 43 (draft) at 39dde4f | `../hallkeep-wt/22` | cleared after two rounds: a stranger's request no longer makes the page ask, a press only ever adds, no offer to remove. Waits for `for-the-console` on main: `standing.ts` goes, the line on the console's home comes, one push, merge | cleared |
| 23 | `23-console-people`, PR 47 (draft), from `12-passwords` bf4b03e | `../hallkeep-wt/23` | hk-b23 (Sonnet, high effort): the first walk works (add, invitation, a person, leaving, the report) and the lead has looked at it. Now: the report becomes one list with a sentence to hold on to, leaving is no longer the first thing on a person's page. Then the groups. Four gaps in the API are hk-b18's next (`for-the-console-2`) | building |
| 12 | `12-passwords`, PR 26 at bf4b03e, joined with all that is on main, migration 0019 (0013 stays empty; 0015 and 0018 may land after it, tried on a database) | `../hallkeep-wt/12` | cleared, the join read by the lead, 1277 tests in one go. Its turn of mutants began 19:33 UTC (run 51997774775): 1157 of them, about 72 a share, 8 at once, so about three hours; watched by hk-bmut. Survivors in one push as a draft, then merge. `for-the-console` may go to main meanwhile, since 12 joins once more with its survivors | in CI |

**Mutants:** nextest stops at the first failing test, then the tests of documentation for what is left; the tests that look at the changed file, and since PR 40 the programs that go through its whole crate, come first. A share took 14 to 114 minutes before that; one change took half as long with it. 16 shares, 8 at once from PR 39 on; measured again with the turn of 12. On Linux each program gets 4 GiB at most.

**On main since 33:** a failed browser test leaves its evidence (PR 32), and each test copies a ready-made database (PR 33): a test that reads `pg_locks` must name its database, since a table has the same id in each copy.

**The machine crashed on 2026-12-26 at 07:57:** a test that takes turns until none is left ran ten times at once with its guard broken by hand, and took 180 GB. Since then `scripts/guarded` ends such a test (cargo starts it on macOS). Those loops have an end of their own (PR 38): `all_turns`, `until` and `within_a_minute` in `store/src/testing.rs`, which new tests use. Nothing committed was lost. After such a crash an agent answers no longer to its name; it goes on, with all it knew, when it is written to by the id of its record (`subagents/agent-<id>.jsonl` in the session's folder).

**A fault on main, found by a test that hung in 1 of 20 runs:** when Postgres counted `pending_requests` at 0 rows (30 visitors who begin and never finish are enough), `remove` in `store/src/waiting.rs` goes through the whole table once for each row until the next count, up to a minute later. While one network floods, a quiet visitor then waits up to 3 s (15 s only with 20,000 rows put in by hand). hk-b10b mends it (`old-counts`, `../hallkeep-wt/steady`): `id = ANY (ARRAY(...))`, under 1 ms each; then all other statements of that shape that a stranger can cause. First of all pieces, before 12.

**Tests that fail now and then:** mended for their causes (PR 37, 42, 45). Most of what said `Unavailable` had one root: a store in the tests had 10 s for everything, and `testing::open` now gives those of `store` a minute. A test that holds a lock until it has seen who waits uses `testing::patient`; one about giving up says its own limit.

**Open question:** the browser test `console.spec.ts:74` hung once for 30 s in CI. hk-r10b-2 looked: the program cannot hold a session's row for more than some seconds (limits of 4 s for a lock, 5 s for an idle transaction; cut requests tried), and Postgres's log of that run shows no lock. What hung is not known. hk-bmut has CI keep the page's snapshot and Postgres say who waits, so that the next time tells.

**Next:** 10b, 16, 15b, 13, 18, PR 34, 39 and 40 are on main. The order from here: `old-counts`, `for-the-console`, 12, `plain-addresses`, 22, 17, 17b. Tell the others each time that main moved; whoever joins second makes `openapi.json` and `schema.ts` again. 24 after 17.

**To keep in mind:** the claim `organization` costs one warning in the OpenID suite (`oidcc-server`, a claim not asked for), kept on purpose, since many apps read only the ID token. The console's kit is at 143 KB of its 150 (`console/scripts/size.ts`): what one area alone needs is loaded with that area. All specs to the end are written; a spec is brought up to date before its builder starts.

**Waits on the owner:** nothing.

**Held:** nothing.
