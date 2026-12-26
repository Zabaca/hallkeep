# Now

Rewritten by the lead at each step. Git wins where they disagree.

**Stage 2, first wave.** Stage 1, the console's ground and stage 2's shared ground are done.

| Ticket | Branch | Worktree | Agent | State |
|---|---|---|---|---|
| 10b | merged: PR 19, and its mends for small servers PR 28 and PR 29 (a18b69a). Next `refresh-one-turn` | `../hallkeep-wt/10b-steady` | far past what a server carries, a refresh waits in the line twice and is cut after its token was used, so the sign-in is lost (800 at once: 521 and 596; main before: 62 and 73). hk-b10b: one turn for the whole refresh. hk-r11-1 is to review it | doing |
| 16 | `16-files`, PR 22 at 234d929; 9ed1b3d in the worktree, not pushed | `../hallkeep-wt/16` | mutants: 12 shares judged, 2 and 5 (cut off) judged here on the new code, 14 and 15 still run in CI. The counting of a plan's work is one function now, the rest has tests. hk-r16-1 reads those six commits; hk-b16 joins main and pushes as a draft. Then merge, without another full run | at its end |
| 18 | `18-explain`, PR 23 (draft) at bdc948e; 6de7b00 in the worktree, not pushed | `../hallkeep-wt/18` | cleared by all reviewers. Goes before 16 now: joins main with 16's bfa3e3f, pushes, has its turn for mutants as soon as PR 30 is on main; begins with them locally | its turn |
| 15b | `15b-front-check-idle`, PR 27 (draft) at a01909d7; 01a4359 in the worktree, not pushed | `../hallkeep-wt/15b` | cleared by both reviewers, their last points built and read by the lead. When 13 is on main it joins that, pushes once and has its turn for mutants | waits for 16, 18, 13 |
| 12 | `12-passwords`, PR 26 (draft) at d9714c2; joined with 13 (abe4567) on the local branch `12-with-13` at 6d6dce9 | `../hallkeep-wt/12` | hk-r12-1 says merge for 12; hk-r12-2 (hashing: its two, what the cure costs people with a hash from elsewhere, an office behind one address; pages) looks again at 86a0d0d. The join changes rules of recovery, so it is reviewed for itself: hk-r12-1 (recovery, becoming someone else) holds: a mailbox that changed hands made its new reader into the one who left. Rule now: a mailed link never opens a person who belongs nowhere; an invitation offers them signing in as before or a new start as a new person, who takes the address over. hk-r13-1 (invitations, letters) said merge, the lead holds for one: an admin has a mailbox of their own verified by a forwarded invitation and enters another organization as that person. Whoever joins a further organization now says which addresses are still theirs, and the others stop counting (hk-b12 builds it). For ticket 36: imported passwords need the moment they were set | review |
| 13 | `13-people`, PR 25 (draft) at 5ef9d5f, joined with main (4bdbf15) | `../hallkeep-wt/13` | cleared by both reviewers. Local at abe4567, read by the lead: `vouch` takes an address that only an organization shows only for someone who belongs to it alone, and it stops counting with the next join; refused letters are tried 21 times in all. Turn after 18 | waits for 16, 18 |

**Mutants hold everything up:** 748, 825 and 861 of them at 16, 18 and 12, each with all tests. hk-bmut (`mutants-faster`, PR 30, `../hallkeep-wt/mutants`): stops at the first failing test, those likeliest to notice first; same verdicts on one share, 11 to 22 s for a caught one instead of 85 to 140. Merged when a bigger share and one of 18 are shown. 16's run of 234d929 goes on the old way: 17 survivors so far, all in `core/src/plans`, hk-b16 has them and pushes once. After that hk-bmut makes a ready-made template database for the tests.

**Next:** one pull request at a time gets its mutants and is merged: 18, 16, 13, 15b, 12 (whichever is ready goes, nobody waits for the order). 12 takes the join with 13 (21 files, mostly mail) and puts the password on the invitation page, since without it nobody new can join where passkeys do not count; that join needs a review. Tell the others each time that main moved; whoever joins second makes `openapi.json` and `schema.ts` again. 12 and 13 are built on 10b before it is on main, and join main when it is; 17 (it and 10b change `store/src/keys.rs`) and 15b follow once 10b is on main. 22 to 24 build on 21 and on those routes.

**To keep in mind:** the claim `organization` costs one warning in the OpenID suite (`oidcc-server`, a claim not asked for), kept on purpose, since many apps read only the ID token. The console's kit is at 143 KB of its 150 (`console/scripts/size.ts`): what one area alone needs is loaded with that area. All specs to the end are written; a spec is brought up to date before its builder starts.

**Waits on the owner:** nothing.

**Held:** nothing.
