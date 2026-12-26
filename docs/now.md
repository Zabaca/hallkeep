# Now

Rewritten by the lead at each step. Git wins where they disagree.

**Stage 2, first wave.** Stage 1, the console's ground and stage 2's shared ground are done.

| Ticket | Branch | Worktree | Agent | State |
|---|---|---|---|---|
| 10b | merged: PR 19, 28, 29. Now `refresh-one-turn`, PR 31 (draft) at 47e5cf5; 7373fe2 in the worktree, not pushed | `../hallkeep-wt/10b-steady` | hk-r11-1 says merge. 46 mutants judged here, none left. hk-b10b still keeps salts 20 s longer (`forget_salts` turned an honest second ask into a replay), then pushes as a draft. Green: merge | at its end |
| 03, a mend | `first-key`, PR 34 (draft) at 34fa941, green | `../hallkeep-wt/first-key` | a new installation has its first signing key at once, and says "starting" until then. Mutants judged here, none of its lines left. In review: hk-r11-1 (keys, tokens), hk-r10b-2 (starting, `/readyz`, the database). Both say merge: merge | review |
| 17 | `17-agents`, from main e859c9b, migration 0015 | `../hallkeep-wt/17` | hk-b17 makes two pull requests of it: first approval, narrower keys, ending an agent and what 12, 14 and 16 left; then MCP on `17b-mcp`, built on the first, migration 0018 | doing |
| 18 | `18-explain`, PR 23 at c057010, ready, joined with main (16, 32, 33) | `../hallkeep-wt/18` | cleared; its mutants run in CI. hk-b18 deals with survivors in one push; then merge | mutants |
| 15b | `15b-front-check-idle`, PR 27 (draft) at 21bb172, joined with main (16, 33), green | `../hallkeep-wt/15b` | cleared; the join with 16 read by the lead (the front check's own address is in no list, a file that names one is refused as a request is). hk-b15b marks it ready itself when no share of 18 is queued, deals with survivors in one push; then merge | next in CI after 18 |
| 12 | `12-passwords`, PR 26 (draft) at d9714c2; joined with 13 on the local branch `12-with-13` at 25fcb44 | `../hallkeep-wt/12` | cleared by itself. The join was held for two: a mailbox that changed hands made its new reader into who left, and an admin's own mailbox, verified by a forwarded invitation, opened another organization. Both mended (a mailbox shows who reads it now, not who somebody was; whoever joins says what is theirs), read by the lead. hk-r12-1 holds 56f98ae for a third way into the same room (a passkey that an admin made as the person, whose address then went over). Rule now: whoever joins is asked about everything that opens their account and that they did not show in this sign-in; what is not ticked stops working; whoever has one passkey is asked nothing. hk-r13-1 found the same gap apart from it, and measured the words: somebody new reads 82, whoever joins a second organization 219 to 263. The rule is built (25fcb44); hk-b12 cuts the pages (under 100 words where nothing is asked, about 120 with rows). Then both look once more, the last round. Then: join main once 13 is there, its migration becomes 0019, 0014 stays as main has it | second look |
| 13 | `13-people`, PR 25 at bc86e28, ready, joined with 16, plain checks green | `../hallkeep-wt/13` | has the turn: its mutants run in CI. The join closed a hole that 13 and 16 made together (a file finds people by the address that an admin can change, so a new owner is named by id, `owners_by_id`); hk-r16-1 holds for one: a file with an owner's id makes them an owner again after they left and an admin brought them back. hk-b13 mends that and `give-role` by address, in one push with what the mutants show. Then hk-r16-1 looks once more, and it is merged | mutants |

**Mutants:** the faster way is on main since 070fdf0 (PR 30): nextest, stops at the first failing test, then the tests of documentation for what is left. 18 is the first to run it in CI; hk-bmut reads its first shares, proposes how many shares there should be, watches main's ci after that merge, and then makes a ready-made template database for the tests of `store` in a PR of its own.

**On main since 33:** a failed browser test leaves its evidence (PR 32), and each test copies a ready-made database (PR 33): a test that reads `pg_locks` must name its database, since a table has the same id in each copy.

**Red on main:** containers at 8dcd099, on arm. Cause: the browser lost a part of the setup page, `passkey.js` with it; the button then sent a plain form, with what was typed in the address, and the test waited 20 minutes. PR 35 (`containers-evidence`) has the tests load again and keeps the evidence: merge when green. The program's own fault is mended in `button-without-script` by hk-bmut: without its script a passkey button loses nothing, says why, and nothing typed goes into an address. One reviewer.

**Open question:** the browser test `console.spec.ts:74` hung once for 30 s in CI. hk-r10b-2 looked: the program cannot hold a session's row for more than some seconds (limits of 4 s for a lock, 5 s for an idle transaction; cut requests tried), and Postgres's log of that run shows no lock. What hung is not known. hk-bmut has CI keep the page's snapshot and Postgres say who waits, so that the next time tells.

**Next:** 10b and 16 are on main. One pull request at a time gets its mutants and is merged: 18, 13, 15b, 12 with 13, and `refresh-one-turn` in between when it is judged here (whichever is ready goes). Tell the others each time that main moved; whoever joins second makes `openapi.json` and `schema.ts` again. 22 to 24 build on 21 and on those routes.

**To keep in mind:** the claim `organization` costs one warning in the OpenID suite (`oidcc-server`, a claim not asked for), kept on purpose, since many apps read only the ID token. The console's kit is at 143 KB of its 150 (`console/scripts/size.ts`): what one area alone needs is loaded with that area. All specs to the end are written; a spec is brought up to date before its builder starts.

**Waits on the owner:** nothing.

**Held:** nothing.
