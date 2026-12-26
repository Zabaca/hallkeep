# Now

Rewritten by the lead at each step. Git wins where they disagree.

**Stage 2, first wave.** Stage 1, the console's ground and stage 2's shared ground are done.

| Ticket | Branch | Worktree | Agent | State |
|---|---|---|---|---|
| 10b | merged: PR 19, 1366e2f | | open: does a loaded server answer 503 where main before it (99a022d) did not, and the tests that fail under load. hk-b10b looks; what it finds is a pull request of its own | after the merge |
| 16 | `16-files`, PR 22 (draft) at c1a250c; 710a374 in the worktree, joined with 10b's ba4a97f, not pushed | `../hallkeep-wt/16` | cleared by all reviewers. Its turn: hk-b16 joins main (1366e2f), checks, one push, ready, mutants, merge | joining main |
| 18 | `18-explain`, PR 23 (draft) at bdc948e; 6de7b00 in the worktree, not pushed | `../hallkeep-wt/18` | cleared by all reviewers, 10b (ba4a97f) joined, their small points in and read by the lead, used by hand on a real server. When 16 is on main it joins that, pushes once, and has its turn for mutants | waits for 10b, 16 |
| 15b | `15b-front-check-idle`, no pull request yet, from main | `../hallkeep-wt/15b` | hk-b15b builds; migration 0017. One reviewer for the hosts and one for the idle limit, since it decides who gets in | doing |
| 12 | `12-passwords`, PR 26 (draft) at fed70e3, on 10b's ba4a97f | `../hallkeep-wt/12` | first fix round under way, 73a5b78 local. hk-r12-1 held for three ways past the second step (mended); hk-r12-2 for two: how long ten tries take tells that a hash from elsewhere exists, and one member who changes their password without end keeps strangers' browsers out. Also: "Remove it" ends keys that the person made; rules no owner can meet are refused; a password proof older than the password counts for nothing. Then it joins main, one push, both reviewers look again. For ticket 36: imported passwords need the moment they were set. Then hk-b12 joins 13 when its fix round is done: mail as 13 has it (`NoMailServer` from `start_recovery`); the password on the invitation page; names left out of letters that could be a link (13's `could_be_a_link` to `core`); a code by mail for a membership's address without a row in `person_emails`; `take_back_address` ends recoveries to that address; API files. That join needs a review | review |
| 13 | `13-people`, PR 25 (draft) at 8f431c1, on 10b's ba4a97f | `../hallkeep-wt/13` | second and last fix round. hk-r13-1 held for two: an app was told an address the page had not named (rule now: the one the organization shows once verified, otherwise none), and the installation's mail server named as an organization's own, uncounted (rule now: an own server without a login counts). hk-b13 joins main with it; then hk-r13-1 looks at these alone, and it waits for its turn after 18 | fixing |

**Next:** one pull request at a time gets its mutants and is merged: 10b, 16, 18, 13, 12. 12 takes the join with 13 (21 files, mostly mail) and puts the password on the invitation page, since without it nobody new can join where passkeys do not count; that join needs a review. Tell the others each time that main moved; whoever joins second makes `openapi.json` and `schema.ts` again. 12 and 13 are built on 10b before it is on main, and join main when it is; 17 (it and 10b change `store/src/keys.rs`) and 15b follow once 10b is on main. 22 to 24 build on 21 and on those routes.

**To keep in mind:** the claim `organization` costs one warning in the OpenID suite (`oidcc-server`, a claim not asked for), kept on purpose, since many apps read only the ID token. The console's kit is at 143 KB of its 150 (`console/scripts/size.ts`): what one area alone needs is loaded with that area. All specs to the end are written; a spec is brought up to date before its builder starts.

**Waits on the owner:** nothing.

**Held:** nothing.
