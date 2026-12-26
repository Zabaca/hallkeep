# Now

Rewritten by the lead at each step. Git wins where they disagree.

**Stage 2, the last three pieces (12, 17, 17b), and stage 3 begun.** Stage 1 and the console's ground are done.

| Ticket | Branch | Worktree | Agent | State |
|---|---|---|---|---|
| 17 | `17-agents`, PR 36 (draft) at d5878ee, joined with main 67838d9 (13), migration 0015; then `17b-mcp` on it, 0018 | `../hallkeep-wt/17` | approvals, narrower keys, ending an agent; mended in one round for all that hk-r11-1 (held: an agent renames an app and then asks about the harmless name) and hk-r16-1 found, with three decisions of the lead. hk-b17 adds `launch_address` on a new host, then goes on with MCP. At d5878ee hk-r11-1 holds for two: an agent takes an invitation's link itself and becomes the person it then asks a role for; and that an app was ever given is read from a log that is cut. hk-r16-1 holds for one: with a long log the question for old names takes seconds. Decided: an agent's invitation is made at once, and the agent is not handed its link; asking for it waits. This is the second and last round of mending (`/tmp/hk-17-mending.md`, L to U), then the last look of both. The trial with a real agent is run by the lead when MCP stands | review |
| for 22 | `for-the-console`, from main | `../hallkeep-wt/18` | hk-b18, small: an app says whether it works (never tried, works, stopped), `/me` whether the caller's address is known to be theirs. First it judges the mutants of 18's last lines | building |
| 22 | `22-console-apps`, from main d5d4491 | `../hallkeep-wt/22` | hk-b22 (Sonnet, high effort): the first walk works (add, copy, try, a wrong path mended, access) and the lead has looked at it. Now the page changes with where the person is: new, stuck, working; a first try that stops at the app's own path is a question and no error | building |
| 12 | `12-passwords`, PR 26 (draft) at d9714c2; joined with 13 on the local branch `12-with-13` at 86778c1 | `../hallkeep-wt/12` | cleared by hk-r12-1 and hk-r13-1, the version number for changed ways in included. hk-b12 joins main 67838d9 locally and mends five small points of hk-r12-1 (a code typed as its address goes over; the second look at an address for a password; two tests; notes for 36 and for updates), which the lead reads. Then, when PR 34 and 18 are there: one join, migration 0019, one push, its mutants in CI, merge | after 18 |

**Mutants:** nextest stops at the first failing test, then the tests of documentation for what is left; the tests that look at the changed file, and since PR 40 the programs that go through its whole crate, come first. A share took 14 to 114 minutes before that; one change took half as long with it. 16 shares, 8 at once from PR 39 on; measured again with the turn of 12. On Linux each program gets 4 GiB at most.

**On main since 33:** a failed browser test leaves its evidence (PR 32), and each test copies a ready-made database (PR 33): a test that reads `pg_locks` must name its database, since a table has the same id in each copy.

**The machine crashed on 2026-12-26 at 07:57:** a test that takes turns until none is left ran ten times at once with its guard broken by hand, and took 180 GB. Since then `scripts/guarded` ends such a test (cargo starts it on macOS). Those loops have an end of their own (PR 38): `all_turns`, `until` and `within_a_minute` in `store/src/testing.rs`, which new tests use. Nothing committed was lost. After such a crash an agent answers no longer to its name; it goes on, with all it knew, when it is written to by the id of its record (`subagents/agent-<id>.jsonl` in the session's folder).

**Tests that fail now and then:** thirteen are mended for their causes (PR 37, 42); none had found a fault of the program. A test that holds a lock until it has seen who waits uses `testing::patient`. hk-b10b goes on with eight more names (`steady-tests-3`, `../hallkeep-wt/steady`), four of which say `Unavailable`, so perhaps one cause.

**A passkey button without its script** (PR 39, draft, `button-without-script` at 14cb6ab, `../hallkeep-wt/button`, hk-bmut): cleared by hk-r13-1; five little ones in one more push (what to do when the script stays blocked, JavaScript off, an outline on `join.html`). Green: merge, before 12.

**Open question:** the browser test `console.spec.ts:74` hung once for 30 s in CI. hk-r10b-2 looked: the program cannot hold a session's row for more than some seconds (limits of 4 s for a lock, 5 s for an idle transaction; cut requests tried), and Postgres's log of that run shows no lock. What hung is not known. hk-bmut has CI keep the page's snapshot and Postgres say who waits, so that the next time tells.

**Next:** 10b, 16, 15b, 13, PR 34 and 18 (ce45e04) are on main. The order from here: PR 39, then 12 (one full turn of mutants in CI), 17 when both reviewers agree. Tell the others each time that main moved; whoever joins second makes `openapi.json` and `schema.ts` again. 23 begins when 12 is on main (it shows recovery and the ways in), 24 after 17.

**To keep in mind:** the claim `organization` costs one warning in the OpenID suite (`oidcc-server`, a claim not asked for), kept on purpose, since many apps read only the ID token. The console's kit is at 143 KB of its 150 (`console/scripts/size.ts`): what one area alone needs is loaded with that area. All specs to the end are written; a spec is brought up to date before its builder starts.

**Waits on the owner:** nothing.

**Held:** nothing.
