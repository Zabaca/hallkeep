# Now

Rewritten by the lead at each step. Git wins where they disagree.

**Stage 2, first wave.** Stage 1, the console's ground and stage 2's shared ground are done.

| Ticket | Branch | Worktree | Agent | State |
|---|---|---|---|---|
| 10b | merged: PR 19, 28, 29. Now `refresh-one-turn`, PR 31 (draft) at 47e5cf5, green | `../hallkeep-wt/10b-steady` | one turn for a whole refresh and for a code's exchange, so no sign-in is lost on a server far past what it carries (800 at once: 0 lost). hk-r11-1 reviews it against 11's promises; then mutants, then merge | review |
| 16 | `16-files`, PR 22 at 234d929; 9ed1b3d in the worktree, not pushed | `../hallkeep-wt/16` | cleared, hk-r16-1 says merge for the six commits after the mutants too. hk-b16 adds one lock (`remove_apps`: a yes to an offer while the app is removed was in no log), joins main (070fdf0), pushes as a draft. Mutants: only share 15 is open in CI. When that is dealt with and the plain checks are green, merge without another full run | at its end |
| 18 | `18-explain`, PR 23 (draft) at 9331551; 0b011a6 in the worktree, not pushed | `../hallkeep-wt/18` | cleared by all reviewers. hk-b18 closes one survivor (`explain.rs:395:43`), joins main (070fdf0), pushes, marks it ready itself when the plain checks are green, and tells the lead | its turn |
| 15b | `15b-front-check-idle`, PR 27 (draft) at a01909d7; 01a4359 in the worktree, not pushed | `../hallkeep-wt/15b` | cleared by both reviewers, their last points built and read by the lead. When 13 is on main it joins that, pushes once and has its turn for mutants | waits for 16, 18, 13 |
| 12 | `12-passwords`, PR 26 (draft) at d9714c2; joined with 13 (abe4567) on the local branch `12-with-13`, hk-b12 at work past bfd31e3 | `../hallkeep-wt/12` | both reviewers say merge for 12 by itself. The join changes rules of recovery, so it is reviewed for itself: hk-r12-1 (recovery, becoming someone else) holds: a mailbox that changed hands made its new reader into the one who left. Rule now: a mailed link never opens a person who belongs nowhere; an invitation offers them signing in as before or a new start as a new person, who takes the address over. hk-r13-1 (invitations, letters) said merge, the lead holds for one: an admin has a mailbox of their own verified by a forwarded invitation and enters another organization as that person. Whoever joins a further organization now says which addresses are still theirs, and the others stop counting (hk-b12 builds it). For ticket 36: imported passwords need the moment they were set | review |
| 13 | `13-people`, PR 25 (draft) at 5ef9d5f, joined with main (4bdbf15) | `../hallkeep-wt/13` | cleared by both reviewers. Local at abe4567, read by the lead: `vouch` takes an address that only an organization shows only for someone who belongs to it alone, and it stops counting with the next join; refused letters are tried 21 times in all. Turn after 18 | waits for 16, 18 |

**Mutants:** the faster way is on main since 070fdf0 (PR 30): nextest, stops at the first failing test, then the tests of documentation for what is left. 18 is the first to run it in CI; hk-bmut reads its first shares, proposes how many shares there should be, watches main's ci after that merge, and then makes a ready-made template database for the tests of `store` in a PR of its own. 16's run of 234d929 still goes the old way, share 15 is open.

**Open question:** the browser test `console.spec.ts:74` hung once for 30 s in CI, perhaps because its `UPDATE sessions` waited for a lock that Hallkeep held. hk-r10b-2 looks whether the program can do that. If so, it is mended before the trial on the cluster.

**Next:** one pull request at a time gets its mutants and is merged: 18, 16, 13, 15b, 12 (whichever is ready goes, nobody waits for the order). 12 takes the join with 13 (21 files, mostly mail) and puts the password on the invitation page, since without it nobody new can join where passkeys do not count; that join needs a review. Tell the others each time that main moved; whoever joins second makes `openapi.json` and `schema.ts` again. 12 and 13 are built on 10b before it is on main, and join main when it is; 17 (it and 10b change `store/src/keys.rs`) and 15b follow once 10b is on main. 22 to 24 build on 21 and on those routes.

**To keep in mind:** the claim `organization` costs one warning in the OpenID suite (`oidcc-server`, a claim not asked for), kept on purpose, since many apps read only the ID token. The console's kit is at 143 KB of its 150 (`console/scripts/size.ts`): what one area alone needs is loaded with that area. All specs to the end are written; a spec is brought up to date before its builder starts.

**Waits on the owner:** nothing.

**Held:** nothing.
