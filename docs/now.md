# Now

Rewritten by the lead at each step. Git wins where they disagree.

**Stage 2, the last three pieces (12, 17, 17b), and stage 3 begun.** Stage 1 and the console's ground are done.

| Ticket | Branch | Worktree | Agent | State |
|---|---|---|---|---|
| 17 | `17-agents`, PR 36 (draft) at cf17514, on main 11a9024, migration 0015 | `../hallkeep-wt/17` | approvals, narrower keys, ending an agent. **Cleared by both reviewers** after three rounds, the last by the owner's word; the look-alike address is closed together with `plain-addresses`. It joins main when 12 and `plain-addresses` are there (13 files; `Event::risk` for 12's entries, two versions of `session_row`), runs the test that is ignored until then, has its turn in CI, merge | cleared |
| 17b | `17b-mcp`, PR 41 (draft, on `17-agents` fca88ca) at 7cd6d58, migration 0018 | `../hallkeep-wt/17` | MCP over stdio with a key and over HTTP with a person's yes, twelve tools, `scripts/demo`. **Three trials with a real agent are passed:** a real Grafana connected in 88 s from two public pages; an admin asked for; somebody leaves, 32 s. Both reviewers' points are mended in one round (1 to 22 in `/tmp/hk-17b-mending.md`), and they look once more. On top come: whoever a change is about does not answer it (an admin could refuse their own removal), and a program on a second computer does not end the one on the first | review |
| addresses | `plain-addresses`, PR 46 (draft) at e70664c, 5f688c7 locally, on `12-passwords`, migration 0020 | `../hallkeep-wt/plain-addresses` | cleared by hk-r11-1: no way in goes round it. Merge right after 12. The three small ones it left are done and read by the lead (5f688c7); one push when 12 is on main | cleared |
| for 22 | `for-the-console`, PR 44 (draft) at c57b42d, on main a4c3440, migration 0021 | `../hallkeep-wt/18` | an app says how signing in to it goes and whether anybody ever got in, `/me` whether the caller's address is known to be theirs. hk-r16-1 holds it: it says `works` while people have failed for days, and a stranger's link that somebody follows can stop an app. One rule for all states (`/tmp/hk-44-mending.md` on the lead's machine): the latest thing that counts wins, and only what no stranger can cause counts. Then hk-r16-1 looks once more; merge after `old-counts`, before 12 if it is ready. Then hk-b18 does `for-the-console-2` for the people pages, from `12-passwords` | review |
| 22 | `22-console-apps`, PR 43 (draft) at 39dde4f | `../hallkeep-wt/22` | cleared after two rounds: a stranger's request no longer makes the page ask, a press only ever adds, no offer to remove. Waits for `for-the-console` on main: `standing.ts` goes, the line on the console's home comes, one push, merge | cleared |
| 23 | `23-console-people`, PR 47 (draft) at b07392b, on `12-passwords` and main | `../hallkeep-wt/23` | built and mended after hk-r13-1's hold; its report on somebody who left shows what `leaving` will answer (`/tmp/hk-leaving.md`), against a made-up answer until then. **Not to be merged before `leaving`.** Then it takes the real answer, `for-the-console-2` (hk-b18, after PR 44), and hk-r13-1 looks once more | waits |
| 24a | `24a-console-log`, on 23 | `../hallkeep-wt/24a` | hk-b23: the audit log and the settings | building |
| leaving | `leaving`, from `plain-addresses` 5f688c7 | `../hallkeep-wt/leaving` | hk-b13: when somebody leaves, Hallkeep makes the report in the same transaction and keeps it, with a preview before (`/tmp/hk-leaving.md` on the lead's machine). For the console, the command and the MCP tool. Migration 0022 | building |
| 12 | `12-passwords`, PR 26 at bf4b03e, joined with all that is on main, migration 0019 (0013 stays empty; 0015 and 0018 may land after it, tried on a database) | `../hallkeep-wt/12` | cleared, the join read by the lead, 1277 tests in one go. Its turn of mutants began 19:33 UTC (run 51997774775): 1157 of them, about 72 a share, 8 at once, so about three hours; watched by hk-bmut. Survivors in one push as a draft, then merge. `for-the-console` may go to main meanwhile, since 12 joins once more with its survivors | in CI |

**Mutants:** nextest stops at the first failing test, then the tests of documentation for what is left; the tests that look at the changed file, and since PR 40 the programs that go through its whole crate, come first. A share took 14 to 114 minutes before that; one change took half as long with it. 16 shares, 8 at once from PR 39 on; measured again with the turn of 12. On Linux each program gets 4 GiB at most.

**On main since 33:** a failed browser test leaves its evidence (PR 32), and each test copies a ready-made database (PR 33): a test that reads `pg_locks` must name its database, since a table has the same id in each copy.

**The machine crashed on 2026-12-26 at 07:57:** a test that takes turns until none is left ran ten times at once with its guard broken by hand, and took 180 GB. Since then `scripts/guarded` ends such a test (cargo starts it on macOS). Those loops have an end of their own (PR 38): `all_turns`, `until` and `within_a_minute` in `store/src/testing.rs`, which new tests use. Nothing committed was lost. After such a crash an agent answers no longer to its name; it goes on, with all it knew, when it is written to by the id of its record (`subagents/agent-<id>.jsonl` in the session's folder).

**Old counts:** when Postgres counted a table at 0 rows and it then fills, a statement with `IN (SELECT ...)` can go through all of it once for each row. That made a quiet visitor wait seconds behind a flood; mended for keeping a request and a step (PR 48: 7.3 s to 52 ms at worst). hk-b10b goes through all others that a stranger can cause (`old-counts-2`, `../hallkeep-wt/steady`): what grows with the square, or with something a stranger can fill, is mended; what reads a table once stays. A new statement finds its rows with `id = ANY (ARRAY(...))`.

**Tests that fail now and then:** mended for their causes (PR 37, 42, 45). Most of what said `Unavailable` had one root: a store in the tests had 10 s for everything, and `testing::open` now gives those of `store` a minute. A test that holds a lock until it has seen who waits uses `testing::patient`; one about giving up says its own limit.

**Open question:** the browser test `console.spec.ts:74` hung once for 30 s in CI. hk-r10b-2 looked: the program cannot hold a session's row for more than some seconds (limits of 4 s for a lock, 5 s for an idle transaction; cut requests tried), and Postgres's log of that run shows no lock. What hung is not known. hk-bmut has CI keep the page's snapshot and Postgres say who waits, so that the next time tells.

**Next:** 10b, 16, 15b, 13, 18, PR 34, 39, 40 and 48 are on main. The order from here: `for-the-console`, 12, `plain-addresses`, 22, 17, 17b. Tell the others each time that main moved; whoever joins second makes `openapi.json` and `schema.ts` again. 24 after 17.

**To keep in mind:** the claim `organization` costs one warning in the OpenID suite (`oidcc-server`, a claim not asked for), kept on purpose, since many apps read only the ID token. The console's kit is at 143 KB of its 150 (`console/scripts/size.ts`): what one area alone needs is loaded with that area. All specs to the end are written; a spec is brought up to date before its builder starts.

**Waits on the owner:** nothing.

**Held:** nothing.
