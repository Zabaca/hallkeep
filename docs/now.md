# Now

Rewritten by the lead at each step. Git wins where they disagree.

**Stage 2, first wave.** Stage 1, the console's ground and stage 2's shared ground are done.

| Ticket | Branch | Worktree | Agent | State |
|---|---|---|---|---|
| 10b | `10b-limits`, PR 19 at ba4a97f | `../hallkeep-wt/10b` | cleared, 11 joined, pushed; its mutants run. Meanwhile hk-b10b looks at six tests that fail on a busy machine (`10b-steady-test`), and whether that is only the tests. Merge on one full run, its survivors shown caught (`lead.md`, step 6), and green checks | mutants |
| 16 | `16-files`, PR 22 (draft) at c1a250c | `../hallkeep-wt/16` | cleared by all reviewers, checks green. 10b (ba4a97f) is joined locally at ae343fc; it pushes when 10b is on main, then its turn for mutants | waits for 10b |
| 18 | `18-explain`, PR 23 (draft) at bdc948e; 18d6e86 in the worktree, not pushed | `../hallkeep-wt/18` | cleared by hk-r18-1 and hk-r18-2 at bdc948e. 10b is joined locally at f40dca8, which changed 10b's counting of entries (for each network and app); hk-r10b-2 says merge. 18d6e86 on top has six small points, read by the lead; one of them lets an app's owner know when it last got people in through any organization, and hk-r18-1 says merge for that too. hk-b18 has seven more, above all that the entry for a replayed refresh token is never crowded out. Then it joins 16 when that is on main, pushes, and has its turn for mutants | last review |
| 12 | `12-passwords`, from 10b's ba4a97f | `../hallkeep-wt/12` | hk-b12; migration 0013; built, at its last full check. Two reviewers | building |
| 13 | `13-people`, PR 25 (draft) at b7d7bfd, on 10b's ba4a97f | `../hallkeep-wt/13` | built, checks green, mutants not run. hk-r13-1 (who gets in as whom, walls) holds for one: an admin gets around the limit on letters through the installation's mail server. hk-b13 has it, with seven smaller ones, 26b38f3 local. hk-r13-2 (use, letters, load) still reviews. Joins main when 10b is there | review |

**Next:** one pull request at a time gets its mutants and is merged: 10b, 16, 18, 13, 12. 12 takes the join with 13 (21 files, mostly mail) and puts the password on the invitation page, since without it nobody new can join where passkeys do not count; that join needs a review. Tell the others each time that main moved; whoever joins second makes `openapi.json` and `schema.ts` again. 12 and 13 are built on 10b before it is on main, and join main when it is; 17 (it and 10b change `store/src/keys.rs`) and 15b follow once 10b is on main. 22 to 24 build on 21 and on those routes.

**To keep in mind:** the claim `organization` costs one warning in the OpenID suite (`oidcc-server`, a claim not asked for), kept on purpose, since many apps read only the ID token. The console's kit is at 143 KB of its 150 (`console/scripts/size.ts`): what one area alone needs is loaded with that area. All specs to the end are written; a spec is brought up to date before its builder starts.

**Waits on the owner:** nothing.

**Held:** nothing.
