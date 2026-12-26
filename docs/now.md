# Now

Rewritten by the lead at each step. Git wins where they disagree.

**Stage 2, first wave.** Stage 1, the console's ground and stage 2's shared ground are done.

| Ticket | Branch | Worktree | Agent | State |
|---|---|---|---|---|
| 10b | merged: PR 19, 1366e2f, and PR 28, 6ac3d51. `10b-steady-test`, PR 29 (draft) at d204342 | `../hallkeep-wt/10b-steady` | measured: on a quarter of a processor 10b refused ordinary people (200 at one app: 392 and 238) where main before it did not. PR 29 lets an app's requests wait 12 s in its line: none refused at 350. hk-r10b-2 reviews the longer wait under a flood; on its word merge, its few mutants are judged locally | review |
| 16 | `16-files`, PR 22 at 234d929, joined with main | `../hallkeep-wt/16` | cleared by all reviewers, checks green, mutants running. Then merge | its turn |
| 18 | `18-explain`, PR 23 (draft) at bdc948e; 6de7b00 in the worktree, not pushed | `../hallkeep-wt/18` | cleared by all reviewers, 10b (ba4a97f) joined, their small points in and read by the lead, used by hand on a real server. When 16 is on main it joins that, pushes once, and has its turn for mutants | waits for 10b, 16 |
| 15b | `15b-front-check-idle`, PR 27 (draft) at a01909d7, joined with main (76935c2) | `../hallkeep-wt/15b` | both reviewers said merge at cf74736; one round built since: being there counts only for the organization through which somebody came, a freed host is kept for the one it was freed for. Checks green, mutants not run. hk-r15b-1 looks at the first of these. Turn after 13 | review |
| 12 | `12-passwords`, PR 26 (draft) at 86a0d0d, joined with main (4266acd) | `../hallkeep-wt/12` | first fix round done, checks green, mutants not run. hk-r12-1 (its three ways past the second step, keys ended by a recovery, rules no owner can meet) and hk-r12-2 (its two, what the cure costs people with a hash from elsewhere, an office behind one address, pages) look again. For ticket 36: imported passwords need the moment they were set. Meanwhile hk-b12 joins 13 (abe4567) on the local branch `12-with-13`; the plan was: it joins 13 when its fix round is done: mail as 13 has it (`NoMailServer` from `start_recovery`); the password on the invitation page; names left out of letters that could be a link (13's `could_be_a_link` to `core`); a code by mail for a membership's address without a row in `person_emails`; `take_back_address` ends recoveries to that address; API files. That join needs a review | review |
| 13 | `13-people`, PR 25 (draft) at 5ef9d5f, joined with main (4bdbf15) | `../hallkeep-wt/13` | cleared by both reviewers. Local at abe4567, read by the lead: `vouch` takes an address that only an organization shows only for someone who belongs to it alone, and it stops counting with the next join; refused letters are tried 21 times in all. Turn after 18 | waits for 16, 18 |

**Mutants hold everything up:** 748, 825 and 861 of them wait at 16, 18 and 12, each with all tests. hk-bmut (`mutants-faster`, `../hallkeep-wt/mutants`) makes them faster: the crate's own tests first, all others for what those miss. 16's run of 234d929 goes on meanwhile; shares that are cut off are judged the new way.

**Next:** one pull request at a time gets its mutants and is merged: 16, 18, 13, 15b, 12. 12 takes the join with 13 (21 files, mostly mail) and puts the password on the invitation page, since without it nobody new can join where passkeys do not count; that join needs a review. Tell the others each time that main moved; whoever joins second makes `openapi.json` and `schema.ts` again. 12 and 13 are built on 10b before it is on main, and join main when it is; 17 (it and 10b change `store/src/keys.rs`) and 15b follow once 10b is on main. 22 to 24 build on 21 and on those routes.

**To keep in mind:** the claim `organization` costs one warning in the OpenID suite (`oidcc-server`, a claim not asked for), kept on purpose, since many apps read only the ID token. The console's kit is at 143 KB of its 150 (`console/scripts/size.ts`): what one area alone needs is loaded with that area. All specs to the end are written; a spec is brought up to date before its builder starts.

**Waits on the owner:** nothing.

**Held:** nothing.
