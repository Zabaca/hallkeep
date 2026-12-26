# Now

Rewritten by the lead at each step. Git wins where they disagree.

**Stage 2, first wave.** Stage 1, the console's ground and stage 2's shared ground are done.

| Ticket | Branch | Worktree | Agent | State |
|---|---|---|---|---|
| 03, a mend | `first-key`, PR 34 (draft) at 97276e5 locally | `../hallkeep-wt/first-key` | cleared by both reviewers; the last push is read by the lead and good. hk-b16 joins 13 (one conflict), then one push. Green: merge without another review | next |
| 17 | `17-agents`, PR 36 (draft) at 9031267, joined with main 092c401, migration 0015; then `17b-mcp` on it, 0018 | `../hallkeep-wt/17` | first part built: approval, narrower keys, ending an agent, what 12, 14 and 16 left. hk-b17 adds three decisions of the lead on top (an agent's own person may say yes; a redirect address on a new host waits; somebody's address and recovery wait), then MCP. At 9031267: hk-r16-1 (store, plans, the person's side) says merge, with two for before it: a file applied again and again asks each time, and one entry that cannot be read breaks the list. hk-r11-1 (getting round an approval) holds for one: an agent renames an app and then asks about the harmless name. hk-b17 mends all of it in one round (every point in full: `/tmp/hk-17-mending.md` on the lead's machine), then both look once more. MCP stands on `17b-mcp`, local. The trial with a real agent is run by the lead when MCP stands | review |
| 18 | `18-explain`, PR 23 (draft) at c057010; 20 survivors dealt with in the worktree, none a fault | `../hallkeep-wt/18` | cleared. hk-b18 joins main, 13 and PR 34, then one push. Green: merge | after PR 34 |
| 12 | `12-passwords`, PR 26 (draft) at d9714c2; joined with 13 on the local branch `12-with-13` at 86778c1 | `../hallkeep-wt/12` | cleared by hk-r12-1 and hk-r13-1, the version number for changed ways in included. hk-b12 joins main 67838d9 locally and mends five small points of hk-r12-1 (a code typed as its address goes over; the second look at an address for a password; two tests; notes for 36 and for updates), which the lead reads. Then, when PR 34 and 18 are there: one join, migration 0019, one push, its mutants in CI, merge | after 18 |

**Mutants:** nextest stops at the first failing test, then the tests of documentation for what is left. A share takes 14 to 114 minutes. 16 shares stay, 8 at once (hk-bmut changes `ci.yml` with its next pull request). After `button-without-script` it mends the order of the tests (`mutants-order`), where most of the time goes.

**On main since 33:** a failed browser test leaves its evidence (PR 32), and each test copies a ready-made database (PR 33): a test that reads `pg_locks` must name its database, since a table has the same id in each copy.

**The machine crashed on 2026-12-26 at 07:57:** a test that takes turns until none is left ran ten times at once with its guard broken by hand, and took 180 GB. Since then `scripts/guarded` ends such a test (cargo starts it on macOS). hk-b10b gives those loops an end first (`loops-end`). Nothing committed was lost. After such a crash an agent answers no longer to its name; it goes on, with all it knew, when it is written to by the id of its record (`subagents/agent-<id>.jsonl` in the session's folder).

**Tests that fail now and then:** nine are mended for their causes (PR 37). hk-b10b goes on with eight more (`steady-tests-2`, `../hallkeep-wt/steady`), after `loops-end`.

**A passkey button without its script** (`button-without-script`, hk-bmut): when a browser loses `passkey.js` while loading a page, the button sent a plain form with what was typed in the address. Now it loses nothing, says why, and nothing typed goes into an address. One reviewer. Main itself is green (277f0cb).

**Open question:** the browser test `console.spec.ts:74` hung once for 30 s in CI. hk-r10b-2 looked: the program cannot hold a session's row for more than some seconds (limits of 4 s for a lock, 5 s for an idle transaction; cut requests tried), and Postgres's log of that run shows no lock. What hung is not known. hk-bmut has CI keep the page's snapshot and Postgres say who waits, so that the next time tells.

**Next:** 10b, 16, 15b and 13 (67838d9) are on main. The order from here: PR 34, 18, then 12 (one full turn of mutants in CI). Tell the others each time that main moved; whoever joins second makes `openapi.json` and `schema.ts` again. PR 34 makes `KeysNow` hold a `Result`: tests that write `watch::channel(None)` change. 22 to 24 build on 21 and on those routes.

**To keep in mind:** the claim `organization` costs one warning in the OpenID suite (`oidcc-server`, a claim not asked for), kept on purpose, since many apps read only the ID token. The console's kit is at 143 KB of its 150 (`console/scripts/size.ts`): what one area alone needs is loaded with that area. All specs to the end are written; a spec is brought up to date before its builder starts.

**Waits on the owner:** nothing.

**Held:** nothing.
