# Now

Rewritten by the lead at each step. Git wins where they disagree.

**Stage 2, first wave.** Stage 1, the console's ground and stage 2's shared ground are done.

| Ticket | Branch | Worktree | Agent | State |
|---|---|---|---|---|
| 10b | `10b-limits`, PR 19 at d5e1625; 9e81d60 in the worktree | `../hallkeep-wt/10b` | cleared by hk-r11-1 and hk-r10b-2. hk-b10b joins main (11 is in), pushes once and has its turn for mutants. Merge on one full run, its survivors shown caught (`lead.md`, step 6), and green checks | mutants |
| 11 | merged at 808ca93; `11-steady-test` if it is needed | `../hallkeep-wt/11` | hk-b11 looks at three tests that depend on time: `whoever_ends_their_own_sign_in_does_not_wait_for_their_signing_out`, one of 14's in `tests/api.rs`, and `busy`; also the outdated comment on `record_in_others` in 0010. The worktree goes when it is done | small |
| 16 | `16-files`, PR 22 (draft) at 90868f6; 5f8af0a in the worktree, not pushed | `../hallkeep-wt/16` | cleared by all three at 0ccf422, 11 joined locally; bfa3e3f (`hold_ways`, one order of locks for all plans) and 5f8af0a (what a plan says) after it are read by the lead. hk-b16 tries one advice that a plan prints, joins main, pushes once and stays a draft until its turn for mutants, after 10b (they meet in `changes`, `front_check`, `turns`) | waits for 10b |
| 18 | `18-explain`, PR 23 (draft) at 4c9d63c | `../hallkeep-wt/18` | first fix round done, checks green, mutants not run on it. Second look: hk-r18-1 (what it gives away) holds for one narrow thing, a link opened by someone signed in has a harmful command printed without a warning; hk-b18 has it, second and last fix round. hk-r18-2 (whether it is true) holds for one as well: a sign-in that the app itself ended (a refresh token used twice) is told as "Nothing is set up wrong". hk-b18 has both; then a last look at these two only. Its base is `main` now. Joining 10b: `app_refused` in the limit on entries, which should count for each network and app; `/oauth/try` and `/oauth/tried` in the list in `strangers.rs`; the second organization's entry only when the first is written. Mutants after 16 | second review |
| 12 | `12-passwords`, from 10b's ba4a97f | `../hallkeep-wt/12` | hk-b12; migration 0013; needs the sending of mail from 13. Two reviewers | building |
| 13 | `13-people`, from 10b's ba4a97f | `../hallkeep-wt/13` | hk-b13; migration 0014; commits the sending of mail first and tells hk-b12. Two reviewers | building |

**Next:** one pull request at a time gets its mutants and is merged: 10b, 16, 18. Tell the others each time that main moved; whoever joins second makes `openapi.json` and `schema.ts` again. 12 and 13 are built on 10b before it is on main, and join main when it is; 17 (it and 10b change `store/src/keys.rs`) and 15b follow once 10b is on main. 22 to 24 build on 21 and on those routes.

**To keep in mind:** the claim `organization` costs one warning in the OpenID suite (`oidcc-server`, a claim not asked for), kept on purpose, since many apps read only the ID token. The console's kit is at 143 KB of its 150 (`console/scripts/size.ts`): what one area alone needs is loaded with that area. All specs to the end are written; a spec is brought up to date before its builder starts.

**Waits on the owner:** nothing.

**Held:** nothing.
