# Now

Rewritten by the lead at each step. Git wins where they disagree.

**Stage 1,** and the console's ground beside it.

| Ticket | Branch | Worktree | Agent | State |
|---|---|---|---|---|
| 05b | `05b-connections`, PR 11 | `../hallkeep-wt/05b` | fix round 1: someone with a hanging change could not sign in again; slow lists kept an admin from ending a stolen key | fixing |
| 06 | `06-openid-connect`, PR 10 | `../hallkeep-wt/06` | fixes in; two mutants survived in CI (`wanted.rs` "sub", `parameters.rs` a limit), the builder is on them; then a short second look and the merge | fixing |
| 07 | `07-container-grafana-conformance`, PR 12 (draft) | `../hallkeep-wt/07` | built; both OpenID plans and Grafana pass; waits for 06 on main, runs all again, then one reviewer | waiting |
| 21 | `21-console-ground`, PR 13 | `../hallkeep-wt/21` | fixes in at 39d122b, CI green; second look by the same reviewer. Then, once 06 is on main: the builder merges it, settles `signin`, and limits `/console/_sign-in` | review |

**Next:** two reviewers for 06 when its builder reports; merge 05b, then 06, then 07; then 10. All specs to the end are written; a spec is brought up to date before its builder starts.

**Waits on the owner:** nothing.

**Held:** nothing.
