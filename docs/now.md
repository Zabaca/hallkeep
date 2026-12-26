# Now

Rewritten by the lead at each step. Git wins where they disagree.

**Stage 2, first wave.** Stage 1, the console's ground and stage 2's shared ground are done.

| Ticket | Branch | Worktree | Agent | State |
|---|---|---|---|---|
| 03, a mend | `first-key`, PR 34 (draft) at 34fa941, green | `../hallkeep-wt/first-key` | a new installation has its first signing key at once, and says "starting" until then. Mutants judged here, none of its lines left. both reviewers say merge. hk-b16 makes one push of what they found: a stored key that never opens has words of its own instead of "starting", a change worked out more than a minute ago is not stored, readiness and what works agree. The lead reads it. Then merge | at its end |
| 17 | `17-agents`, PR 36 (draft) at 9031267, joined with main 092c401, migration 0015; then `17b-mcp` on it, 0018 | `../hallkeep-wt/17` | first part built: approval, narrower keys, ending an agent, what 12, 14 and 16 left. hk-b17 adds three decisions of the lead on top (an agent's own person may say yes; a redirect address on a new host waits; somebody's address and recovery wait), then MCP. At 9031267: hk-r16-1 (store, plans, the person's side) says merge, with two for before it: a file applied again and again asks each time, and one entry that cannot be read breaks the list. hk-r11-1 (getting round an approval) holds for one: an agent renames an app and then asks about the harmless name. hk-b17 mends all of it in one round (every point in full: `/tmp/hk-17-mending.md` on the lead's machine), then both look once more. MCP stands on `17b-mcp`, local. The trial with a real agent is run by the lead when MCP stands | review |
| 18 | `18-explain`, PR 23 at c057010, ready, joined with main (16, 32, 33) | `../hallkeep-wt/18` | cleared; its mutants run in CI. hk-b18 deals with survivors in one push; then merge | at its end |
| 15b | `15b-front-check-idle`, PR 27 at 21bb172, ready, all 16 shares ended, 2 with survivors | `../hallkeep-wt/15b` | cleared; the join with 16 read by the lead (the front check's own address is in no list, a file that names one is refused as a request is). hk-b15b marks it ready itself when no share of 18 is queued, deals with survivors in one push; then merge | at its end |
| 12 | `12-passwords`, PR 26 (draft) at d9714c2; joined with 13 on the local branch `12-with-13` at 34509dc | `../hallkeep-wt/12` | cleared by itself. The join is built anew after two holds: a mailbox shows who reads it now, not who somebody was; whoever joins a further organization is asked about everything that opens their account and that they did not show in this sign-in; the pages are cut from 219 words to 59. Last look at 34509dc: hk-r12-1 found a fourth way in (a session whose passkey was removed again) and its cure in one line, joining ends every other session; hk-b12 builds it and the lead reads it. hk-r13-1 says merge: joining is simple now; the lead looked at the pages. All built at c435ba2 but the last small words. One more before the merge: an old password that signs in while its change waits for a lock could still get in after it; hk-b12 has sign-ins carry a version instead of a time, and hk-r12-1 reads that alone. Then: join main once 13 is there, its migration becomes 0019, 0014 stays as main has it, and the forms take what `button-without-script` brings | at its end |
| 13 | `13-people`, PR 25 (draft) at 7f0f9b2, joined with main d375f91, green | `../hallkeep-wt/13` | all 16 shares ended, 16 lines survived, all dealt with. A file makes no owner of somebody who came back, `give-role … owner` takes an id alone, and who last changed a name or address is kept (three columns in 0014). hk-r16-1 says merge. hk-b13's last push: who invited somebody back stands in that column too, joined with PR 31, its lines judged here. Then merge, without another full run | at its end |

**Mutants:** the faster way is on main since 070fdf0 (PR 30): nextest, stops at the first failing test, then the tests of documentation for what is left. 18 is the first to run it in CI; hk-bmut reads its first shares, proposes how many shares there should be, watches main's ci after that merge, and then makes a ready-made template database for the tests of `store` in a PR of its own.

**On main since 33:** a failed browser test leaves its evidence (PR 32), and each test copies a ready-made database (PR 33): a test that reads `pg_locks` must name its database, since a table has the same id in each copy.

**Tests that fail now and then:** hk-b10b (`steady-tests`, `../hallkeep-wt/steady`) looks for the cause of about twelve; one of them may be a fault (`whatever_ends_while_a_code_is_given_out_takes_it_along`).

**A passkey button without its script** (`button-without-script`, hk-bmut): when a browser loses `passkey.js` while loading a page, the button sent a plain form with what was typed in the address. Now it loses nothing, says why, and nothing typed goes into an address. One reviewer. Main itself is green (277f0cb).

**Open question:** the browser test `console.spec.ts:74` hung once for 30 s in CI. hk-r10b-2 looked: the program cannot hold a session's row for more than some seconds (limits of 4 s for a lock, 5 s for an idle transaction; cut requests tried), and Postgres's log of that run shows no lock. What hung is not known. hk-bmut has CI keep the page's snapshot and Postgres say who waits, so that the next time tells.

**Next:** 10b with all its mends (PR 19, 28, 29, 31) and 16 are on main. One pull request at a time gets its mutants and is merged: 18, 13, 15b, 12 with 13 (whichever is ready goes). Tell the others each time that main moved; whoever joins second makes `openapi.json` and `schema.ts` again. 22 to 24 build on 21 and on those routes.

**To keep in mind:** the claim `organization` costs one warning in the OpenID suite (`oidcc-server`, a claim not asked for), kept on purpose, since many apps read only the ID token. The console's kit is at 143 KB of its 150 (`console/scripts/size.ts`): what one area alone needs is loaded with that area. All specs to the end are written; a spec is brought up to date before its builder starts.

**Waits on the owner:** nothing.

**Held:** nothing.
