# Now

Rewritten by the lead at each step. Git wins where they disagree.

**Stage 2, first wave.** Stage 1, the console's ground and stage 2's shared ground are done.

| Ticket | Branch | Worktree | Agent | State |
|---|---|---|---|---|
| 10b | `10b-limits`, PR 19 | `../hallkeep-wt/10b` | hk-b10b; at f515c63 all green but one share of the mutants, which ran past its hour (100 minutes now). Then two reviewers | CI |
| 11 | `11-oidc-complete`, PR 18 | `../hallkeep-wt/11` | hk-b11, first fix round. hk-r11-2 holds: a member with very many sign-ins cannot be removed; one organization's silent apps hold up telling the others'. hk-r11-1 (protocol) holds for the same, and adds that access given back can revive a sign-in, that signing out after being away ends little, and that salts of refresh tokens are kept too long. Then both look again. The claim `organization` is built (0bc595a) and changed `conformance/judge.ts`: the second look reads that too | fixing |
| 14 | `14-organization-api`, PR 16 | `../hallkeep-wt/14` | hk-b14, first fix round, both reviews hold: a refused offer names who refused; a lowered owner came back with their own key (decided: a key never does more than its maker may now); rules judged by an old role; an export outlives access. Then hk-r14-1 and hk-r14-2 look again | fixing |
| 15 | `15-front-check`, PR 17 at 850a5bd | `../hallkeep-wt/15` | fix round one done, green: a proxy always has a key. hk-r15-2 looks again at that commit. hk-b15 adds the headers `Hallkeep-Organization` and `Hallkeep-Organization-Name`, which the lead reads; the name comes from 11's `Granted::organization()` | second look |

**Next:** review each as it comes, merge one at a time, and tell the others that main moved. Whoever merges second makes `openapi.json` and `schema.ts` again. 11 takes its "Not yet" sentences out of two files that 14 owns. 15 and 10b together: whoever goes second adds `session: None` in `of_a_proxy` (`crates/front-check/src/lib.rs`), which git does not flag, and keeps the rows of both in `docs/refusals.md`. Second wave: 12, 13, 16, 17; then 18 and 15b. 22 to 24 build on 21 and on those routes. The kit is at 143 KB of its 150 (`console/scripts/size.ts`): what one area alone needs is loaded with that area. All specs to the end are written; a spec is brought up to date before its builder starts.

**Waits on the owner:** nothing.

**Held:** nothing.
