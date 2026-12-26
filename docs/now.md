# Now

Rewritten by the lead at each step. Git wins where they disagree.

**Stage 2, first wave.** Stage 1, the console's ground and stage 2's shared ground are done.

| Ticket | Branch | Worktree | Agent | State |
|---|---|---|---|---|
| 10b | merged: PR 19, 1366e2f, and PR 28, 6ac3d51. `10b-steady-test`, PR 29 (draft) at d204342 | `../hallkeep-wt/10b-steady` | measured: on a quarter of a processor 10b refused ordinary people (200 at one app: 392 and 238) where main before it did not. PR 29 lets an app's requests wait 12 s in its line: none refused at 350. hk-r10b-2 reviews the longer wait under a flood; on its word merge, its few mutants are judged locally | review |
| 16 | `16-files`, PR 22 at 234d929, joined with main | `../hallkeep-wt/16` | cleared by all reviewers, checks green, mutants running. Then merge | its turn |
| 18 | `18-explain`, PR 23 (draft) at bdc948e; 6de7b00 in the worktree, not pushed | `../hallkeep-wt/18` | cleared by all reviewers, 10b (ba4a97f) joined, their small points in and read by the lead, used by hand on a real server. When 16 is on main it joins that, pushes once, and has its turn for mutants | waits for 10b, 16 |
| 15b | `15b-front-check-idle`, PR 27 (draft) at a01909d7; 01a4359 in the worktree, not pushed | `../hallkeep-wt/15b` | cleared by both reviewers, their last points built and read by the lead. When 13 is on main it joins that, pushes once and has its turn for mutants | waits for 16, 18, 13 |
| 12 | `12-passwords`, PR 26 (draft) at d9714c2, joined with main (6b48703) | `../hallkeep-wt/12` | hk-r12-1 says merge; hk-r12-2 (its two, what the cure costs people with a hash from elsewhere, an office behind one address, pages) looks again at 86a0d0d. Meanwhile hk-b12 joins 13 (abe4567) on the local branch `12-with-13`: mail as 13 has it, a password on the invitation page, addresses shown by a code, `take_back` ends recoveries and codes under way, names that could be a link left out of letters. That join gets a review for itself. For ticket 36: imported passwords need the moment they were set | review, joining |
| 13 | `13-people`, PR 25 (draft) at 5ef9d5f, joined with main (4bdbf15) | `../hallkeep-wt/13` | cleared by both reviewers. Local at abe4567, read by the lead: `vouch` takes an address that only an organization shows only for someone who belongs to it alone, and it stops counting with the next join; refused letters are tried 21 times in all. Turn after 18 | waits for 16, 18 |

**Mutants hold everything up:** 748, 825 and 861 of them at 16, 18 and 12, each with all tests. hk-bmut (`mutants-faster`, PR 30, `../hallkeep-wt/mutants`): stops at the first failing test, those likeliest to notice first; same verdicts on one share, 11 to 22 s for a caught one instead of 85 to 140. Merged when a bigger share and one of 18 are shown. 16's run of 234d929 goes on the old way: 17 survivors so far, all in `core/src/plans`, hk-b16 has them and pushes once. After that hk-bmut makes a ready-made template database for the tests.

**Next:** one pull request at a time gets its mutants and is merged: 16, 18, 13, 15b, 12. 12 takes the join with 13 (21 files, mostly mail) and puts the password on the invitation page, since without it nobody new can join where passkeys do not count; that join needs a review. Tell the others each time that main moved; whoever joins second makes `openapi.json` and `schema.ts` again. 12 and 13 are built on 10b before it is on main, and join main when it is; 17 (it and 10b change `store/src/keys.rs`) and 15b follow once 10b is on main. 22 to 24 build on 21 and on those routes.

**To keep in mind:** the claim `organization` costs one warning in the OpenID suite (`oidcc-server`, a claim not asked for), kept on purpose, since many apps read only the ID token. The console's kit is at 143 KB of its 150 (`console/scripts/size.ts`): what one area alone needs is loaded with that area. All specs to the end are written; a spec is brought up to date before its builder starts.

**Waits on the owner:** nothing.

**Held:** nothing.
