# Now

Rewritten by the lead at each step. Git wins where they disagree.

**Stage 2, first wave.** Stage 1, the console's ground and stage 2's shared ground are done.

| Ticket | Branch | Worktree | Agent | State |
|---|---|---|---|---|
| 10b | merged: PR 19, 28, 29. Now `refresh-one-turn`, PR 31 (draft) at 47e5cf5, green | `../hallkeep-wt/10b-steady` | one turn for a whole refresh and for a code's exchange, so no sign-in is lost on a server far past what it carries. hk-r11-1 says merge. hk-b10b adds: salts kept 20 s longer (`forget_salts` turned an honest second ask into a replay), two tests; joins main, runs the mutants here, pushes as a draft. All caught and green: merge | at its end |
| 03, a mend | `first-key`, from main | `../hallkeep-wt/first-key` | on a very slow machine a new installation had no signing key for a minute or more, so nobody could sign in to an app. hk-b16: the key is made before the transaction, and tried again after a second or two. Touches keys: two reviewers | doing |
| 17 | `17-agents`, from main e859c9b, migration 0015 | `../hallkeep-wt/17` | hk-b17 makes two pull requests of it: first approval, narrower keys, ending an agent and what 12, 14 and 16 left; then MCP on `17b-mcp`, built on the first, migration 0018 | doing |
| 18 | `18-explain`, PR 23 (draft) at 9331551, green | `../hallkeep-wt/18` | cleared by all reviewers. hk-b18 closes one survivor (`explain.rs:395:43`), joins main (e859c9b, with 16), pushes, marks it ready itself when the plain checks are green, and tells the lead | next in CI, after 13 |
| 15b | `15b-front-check-idle`, PR 27 (draft) at a01909d7; 01a4359 in the worktree, not pushed | `../hallkeep-wt/15b` | cleared by both reviewers, their last points read by the lead. hk-b15b joins main now, without waiting for 13, and pushes as a draft; mutants after 18, beside 13 whoever is ready first | next in CI |
| 12 | `12-passwords`, PR 26 (draft) at d9714c2; joined with 13 on the local branch `12-with-13` at 56f98ae | `../hallkeep-wt/12` | cleared by itself. The join was held for two: a mailbox that changed hands made its new reader into who left, and an admin's own mailbox, verified by a forwarded invitation, opened another organization. Both mended (a mailbox shows who reads it now, not who somebody was; whoever joins says what is theirs), read by the lead. hk-r12-1 holds 56f98ae for a third way into the same room (a passkey that an admin made as the person, whose address then went over). Rule now: whoever joins is asked about everything that opens their account and that they did not show in this sign-in; what is not ticked stops working; whoever has one passkey is asked nothing. hk-r13-1 found the same gap apart from it, and measured the words: somebody new reads 82, whoever joins a second organization 219 to 263. hk-b12 builds the rule and cuts the pages (under 100 words where nothing is asked, about 120 with rows). Then both look once more, the last round. Then: join main once 13 is there, its migration becomes 0019, 0014 stays as main has it | second look |
| 13 | `13-people`, PR 25 at bc86e28, ready, joined with 16, plain checks green | `../hallkeep-wt/13` | has the turn: its mutants run in CI. The join closed a hole that 13 and 16 made together (a file finds people by the address that an admin can change, so a new owner is named by id, `owners_by_id`); hk-r16-1 holds for one: a file with an owner's id makes them an owner again after they left and an admin brought them back. hk-b13 mends that and `give-role` by address, in one push with what the mutants show. Then hk-r16-1 looks once more, and it is merged | mutants |

**Mutants:** the faster way is on main since 070fdf0 (PR 30): nextest, stops at the first failing test, then the tests of documentation for what is left. 18 is the first to run it in CI; hk-bmut reads its first shares, proposes how many shares there should be, watches main's ci after that merge, and then makes a ready-made template database for the tests of `store` in a PR of its own.

**On main since 33:** a failed browser test leaves its evidence (PR 32), and each test copies a ready-made database (PR 33): a test that reads `pg_locks` must name its database, since a table has the same id in each copy.

**Open question:** the browser test `console.spec.ts:74` hung once for 30 s in CI. hk-r10b-2 looked: the program cannot hold a session's row for more than some seconds (limits of 4 s for a lock, 5 s for an idle transaction; cut requests tried), and Postgres's log of that run shows no lock. What hung is not known. hk-bmut has CI keep the page's snapshot and Postgres say who waits, so that the next time tells.

**Next:** 10b and 16 are on main. One pull request at a time gets its mutants and is merged: 18, 13, 15b, 12 with 13, and `refresh-one-turn` in between when it is judged here (whichever is ready goes). Tell the others each time that main moved; whoever joins second makes `openapi.json` and `schema.ts` again. 22 to 24 build on 21 and on those routes.

**To keep in mind:** the claim `organization` costs one warning in the OpenID suite (`oidcc-server`, a claim not asked for), kept on purpose, since many apps read only the ID token. The console's kit is at 143 KB of its 150 (`console/scripts/size.ts`): what one area alone needs is loaded with that area. All specs to the end are written; a spec is brought up to date before its builder starts.

**Waits on the owner:** nothing.

**Held:** nothing.
