# Now

Rewritten by the lead at each step. Git wins where they disagree.

**Stage 2, first wave.** Stage 1, the console's ground and stage 2's shared ground are done.

| Ticket | Branch | Worktree | Agent | State |
|---|---|---|---|---|
| 10b | `10b-limits`, PR 19 at ba4a97f | `../hallkeep-wt/10b` | cleared, 11 joined, pushed; its mutants run. Meanwhile hk-b10b looks at six tests that fail on a busy machine (`10b-steady-test`), and whether that is only the tests. Merge on one full run, its survivors shown caught (`lead.md`, step 6), and green checks | mutants |
| 16 | `16-files`, PR 22 (draft) at c1a250c | `../hallkeep-wt/16` | cleared by all reviewers, checks green. 10b (ba4a97f) is joined locally at ae343fc; it pushes when 10b is on main, then its turn for mutants | waits for 10b |
| 18 | `18-explain`, PR 23 (draft) at bdc948e; 6de7b00 in the worktree, not pushed | `../hallkeep-wt/18` | cleared by all reviewers, 10b (ba4a97f) joined, their small points in and read by the lead, used by hand on a real server. When 16 is on main it joins that, pushes once, and has its turn for mutants | waits for 10b, 16 |
| 12 | `12-passwords`, PR 26 (draft) at fed70e3, on 10b's ba4a97f | `../hallkeep-wt/12` | built, checks green, mutants not run. hk-r12-1 (becoming someone else, steps, recovery) holds for three, all where two steps are asked for: hk-b12 has them, works locally, pushes once. hk-r12-2 (who exists, lock-out, hashing load, pages) still reviews. For ticket 36: imported passwords need the moment they were set, or each counts as new for 15 minutes. Then hk-b12 joins 13 when its fix round is done: mail as 13 has it (`NoMailServer` from `start_recovery`); the password on the invitation page; names left out of letters that could be a link (13's `could_be_a_link` to `core`); a code by mail for a membership's address without a row in `person_emails`; `take_back_address` ends recoveries to that address; API files. That join needs a review | review |
| 13 | `13-people`, PR 25 (draft) at b7d7bfd, on 10b's ba4a97f | `../hallkeep-wt/13` | built, checks green, mutants not run. hk-r13-1 (who gets in as whom, walls) holds for one: an admin gets around the limit on letters through the installation's mail server. hk-r13-2 (use, letters, load) says merge, with four to be mended now. hk-b13 has all of both, first fix round, one push; then hk-r13-1 looks again. Joins main when 10b is there | review |

**Next:** one pull request at a time gets its mutants and is merged: 10b, 16, 18, 13, 12. 12 takes the join with 13 (21 files, mostly mail) and puts the password on the invitation page, since without it nobody new can join where passkeys do not count; that join needs a review. Tell the others each time that main moved; whoever joins second makes `openapi.json` and `schema.ts` again. 12 and 13 are built on 10b before it is on main, and join main when it is; 17 (it and 10b change `store/src/keys.rs`) and 15b follow once 10b is on main. 22 to 24 build on 21 and on those routes.

**To keep in mind:** the claim `organization` costs one warning in the OpenID suite (`oidcc-server`, a claim not asked for), kept on purpose, since many apps read only the ID token. The console's kit is at 143 KB of its 150 (`console/scripts/size.ts`): what one area alone needs is loaded with that area. All specs to the end are written; a spec is brought up to date before its builder starts.

**Waits on the owner:** nothing.

**Held:** nothing.
