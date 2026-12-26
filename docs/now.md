# Now

Rewritten by the lead at each step. Git wins where they disagree.

**Stage 2, first wave.** Stage 1, the console's ground and stage 2's shared ground are done.

| Ticket | Branch | Worktree | Agent | State |
|---|---|---|---|---|
| 10b | `10b-limits`, PR 19 at ba4a97f | `../hallkeep-wt/10b` | cleared, 11 joined, pushed; its mutants run. Merge on one full run, its survivors shown caught (`lead.md`, step 6), and green checks | mutants |
| 11 | merged at 808ca93; `11-steady-test` if it is needed | `../hallkeep-wt/11` | hk-b11 looks at three tests that depend on time: `whoever_ends_their_own_sign_in_does_not_wait_for_their_signing_out`, one of 14's in `tests/api.rs`, and `busy`; also the outdated comment on `record_in_others` in 0010. The worktree goes when it is done | small |
| 16 | `16-files`, PR 22 (draft) at c1a250c | `../hallkeep-wt/16` | cleared by all reviewers, main joined, checks green. hk-b16 joins 10b (ba4a97f) locally; pushes when 10b is on main, then its turn for mutants | waits for 10b |
| 18 | `18-explain`, PR 23 (draft) at bdc948e; f40dca8 in the worktree, not pushed | `../hallkeep-wt/18` | hk-r18-1 says merge at bdc948e; hk-r18-2 did and took it back for one line, to be settled: "Nothing is set up wrong" after the rules allow only passwords (12 brings those). 10b is joined locally at f40dca8, which changed 10b's counting of entries (for each network and app): hk-r10b-2 reads that. hk-b18 does six small points on top, which the lead reads. Then it joins 16 when that is on main, pushes, and has its turn for mutants | last review |
| 12 | `12-passwords`, from 10b's ba4a97f | `../hallkeep-wt/12` | hk-b12; migration 0013; needs the sending of mail from 13. Two reviewers | building |
| 13 | `13-people`, from 10b's ba4a97f | `../hallkeep-wt/13` | hk-b13; migration 0014; commits the sending of mail first and tells hk-b12. Two reviewers | building |

**Next:** one pull request at a time gets its mutants and is merged: 10b, 16, 18. Tell the others each time that main moved; whoever joins second makes `openapi.json` and `schema.ts` again. 12 and 13 are built on 10b before it is on main, and join main when it is; 17 (it and 10b change `store/src/keys.rs`) and 15b follow once 10b is on main. 22 to 24 build on 21 and on those routes.

**To keep in mind:** the claim `organization` costs one warning in the OpenID suite (`oidcc-server`, a claim not asked for), kept on purpose, since many apps read only the ID token. The console's kit is at 143 KB of its 150 (`console/scripts/size.ts`): what one area alone needs is loaded with that area. All specs to the end are written; a spec is brought up to date before its builder starts.

**Waits on the owner:** nothing.

**Held:** nothing.
