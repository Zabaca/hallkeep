# Now

Rewritten by the lead at each step. Git wins where they disagree.

**Stage 2, first wave.** Stage 1, the console's ground and stage 2's shared ground are done.

| Ticket | Branch | Worktree | Agent | State |
|---|---|---|---|---|
| 10b | `10b-limits`, PR 19 | `../hallkeep-wt/10b` | hk-b10b, second and last fix round. Both first blockers held as fixed. hk-r10b-2 holds for one: keys that have ended get past the counting and delay an admin's end. Also: the timing tests in `busy.rs` come out of the mutants, for all tickets. Then hk-r10b-2 looks a third time at that point | fixing |
| 11 | `11-oidc-complete`, PR 18 at 54a8161 | `../hallkeep-wt/11` | jobs: merge (hk-r11-2, third look). hk-r11-1 looks a third time at how access ends; mutants run. Then hk-b11 takes 14 in, once that is on main, with five small points on jobs and the specs of 12 and 13; the lead reads that push | third look |
| 14-steady | `14-steady-test` | `../hallkeep-wt/14-steady` | hk-b14: 14 is merged; this mends two tests that could freeze themselves. The lead reads it and merges on green CI | CI |
| 16 | `16-files` | `../hallkeep-wt/16` | hk-b16; migration 0012 if it needs one; begun early, since it needs only 14; two reviewers (it changes everything at once) | building |

**Next:** review each as it comes, merge one at a time, and tell the others that main moved. Whoever merges second makes `openapi.json` and `schema.ts` again. 11 takes its "Not yet" sentences out of `api/src/apps.rs` and `cli/src/commands.rs`. 15 is merged. 10b adds `session: None` in `of_a_proxy` (`crates/front-check/src/lib.rs`), which git does not flag, and keeps the rows of both in `docs/refusals.md`. 11 and 10b: `session` in `Attempt` (`crates/oidc/src/authorize.rs`) belongs in 11's `keep_and_send`. 11 and any other: `OrganizationRow` in `core` has a new field `name`; 14 also changes `core/src/access.rs`. 14 and 10b: `KeyRow` has a new field `makers`, which 10b's `works(key)` must mind; `create_key` takes `&Acting`; `App` has a new field `exports`. 14 and 11: removing a role has to end admissions in the other organizations, and the place is `record_in_others` in 0010; one lock for the app, not one for each organization. The claim `organization` costs one warning in the OpenID suite (`oidcc-server`, a claim not asked for), kept on purpose: many apps read only the ID token. 11 makes `crates/front-check` (`tell`) send `Hallkeep-Organization-Name` and the claim `organization` in its token, by `Granted::organization()`, and takes "It is not sent yet" out of `docs/front-check/README.md`. Second wave: 12 and 13 after 10b and 11, 17 after 10b (both change `store/src/keys.rs`), 16 has begun; then 18 and 15b. 22 to 24 build on 21 and on those routes. The kit is at 143 KB of its 150 (`console/scripts/size.ts`): what one area alone needs is loaded with that area. All specs to the end are written; a spec is brought up to date before its builder starts.

**Waits on the owner:** nothing.

**Held:** nothing.
