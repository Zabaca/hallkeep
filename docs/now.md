# Now

Rewritten by the lead at each step. Git wins where they disagree.

**Stage 0 and 1.** One builder at a time until ticket 07 is in.

| Ticket | Branch | Worktree | Agent | State |
|---|---|---|---|---|
| 05b | `05b-connections` | `../hallkeep-wt/05b` | 05's builder; before 06 is merged | sent |
| 06 | `06-openid-connect`, PR 10 | `../hallkeep-wt/06` | builder, on top of `05-api`; built, judging its mutants again | finishing |
| 07 | `07-container-grafana-conformance` | `../hallkeep-wt/07` | builder, on top of 06 | sent |
| 04 | `04-unjudged` | `../hallkeep-wt/04b` | 04's builder judges 15 mutants that CI had only cut off | sent |

**Next:** two reviewers for 06 when its builder reports; merge 05b, then 06, then 07; then 10. All specs to the end are written; a spec is brought up to date before its builder starts.

**Waits on the owner:** nothing.

**Held:** nothing.
