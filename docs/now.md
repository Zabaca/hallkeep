# Now

Rewritten by the lead at each step. Git wins where they disagree.

**Stage 2, first wave.** Stage 1, the console's ground and stage 2's shared ground are done.

| Ticket | Branch | Worktree | Agent | State |
|---|---|---|---|---|
| 10b | merged: PR 19, 1366e2f, and its mend for a very slow server with seven steadier tests: PR 28, 6ac3d51 | `../hallkeep-wt/10b-steady`, `10b-main` | hk-b10b measures ordinary load at rising levels on 99a022d, 1366e2f and the mend, and looks at the race test that failed for hk-b12. What it finds is a pull request of its own from main | measuring |
| 16 | `16-files`, PR 22 at 234d929, joined with main | `../hallkeep-wt/16` | cleared by all reviewers, checks green, mutants running. Then merge | its turn |
| 18 | `18-explain`, PR 23 (draft) at bdc948e; 6de7b00 in the worktree, not pushed | `../hallkeep-wt/18` | cleared by all reviewers, 10b (ba4a97f) joined, their small points in and read by the lead, used by hand on a real server. When 16 is on main it joins that, pushes once, and has its turn for mutants | waits for 10b, 16 |
| 15b | `15b-front-check-idle`, PR 27 (draft) at cf74736, joined with main (4bdbf15) | `../hallkeep-wt/15b` | built, checks green, mutants not run. hk-r15b-1 (the idle limit, who gets in) says merge; the lead decided that being there counts only for the organization through which somebody came, since another one could suspend a strict one's limit, and hk-b15b builds that. hk-r15b-2 (hosts, the address, migration 0017, cost) says merge; a freed host is to be kept for the one it was freed for. One round for both, then one push, and hk-r15b-1 looks at that part | review |
| 12 | `12-passwords`, PR 26 (draft) at fed70e3, on 10b's ba4a97f | `../hallkeep-wt/12` | first fix round under way, 73a5b78 local. hk-r12-1 held for three ways past the second step (mended); hk-r12-2 for two: how long ten tries take tells that a hash from elsewhere exists, and one member who changes their password without end keeps strangers' browsers out. Also: "Remove it" ends keys that the person made; rules no owner can meet are refused; a password proof older than the password counts for nothing. Then it joins main, one push, both reviewers look again. For ticket 36: imported passwords need the moment they were set. Then hk-b12 joins 13 when its fix round is done: mail as 13 has it (`NoMailServer` from `start_recovery`); the password on the invitation page; names left out of letters that could be a link (13's `could_be_a_link` to `core`); a code by mail for a membership's address without a row in `person_emails`; `take_back_address` ends recoveries to that address; API files. That join needs a review | review |
| 13 | `13-people`, PR 25 (draft) at 5ef9d5f, joined with main (4bdbf15) | `../hallkeep-wt/13` | cleared by both reviewers. Local at abe4567, read by the lead: `vouch` takes an address that only an organization shows only for someone who belongs to it alone, and it stops counting with the next join; refused letters are tried 21 times in all. Turn after 18 | waits for 16, 18 |

**Mutants hold everything up:** 748, 825 and 861 of them wait at 16, 18 and 12, each with all tests. hk-bmut (`mutants-faster`, `../hallkeep-wt/mutants`) makes them faster: the crate's own tests first, all others for what those miss. 16's run of 234d929 goes on meanwhile; shares that are cut off are judged the new way.

**Next:** one pull request at a time gets its mutants and is merged: 16, 18, 13, 15b, 12. 12 takes the join with 13 (21 files, mostly mail) and puts the password on the invitation page, since without it nobody new can join where passkeys do not count; that join needs a review. Tell the others each time that main moved; whoever joins second makes `openapi.json` and `schema.ts` again. 12 and 13 are built on 10b before it is on main, and join main when it is; 17 (it and 10b change `store/src/keys.rs`) and 15b follow once 10b is on main. 22 to 24 build on 21 and on those routes.

**To keep in mind:** the claim `organization` costs one warning in the OpenID suite (`oidcc-server`, a claim not asked for), kept on purpose, since many apps read only the ID token. The console's kit is at 143 KB of its 150 (`console/scripts/size.ts`): what one area alone needs is loaded with that area. All specs to the end are written; a spec is brought up to date before its builder starts.

**Waits on the owner:** nothing.

**Held:** nothing.
