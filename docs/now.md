# Now

Rewritten by the lead at each step. Git wins where they disagree.

**Stage 0 and 1.** One builder at a time until ticket 07 is in.

| Ticket | Branch | Worktree | Agent | State |
|---|---|---|---|---|
| 05b | `05b-connections` | `../hallkeep-wt/05b` | 05's builder; before 06 is merged | sent |
| 06 | `06-openid-connect`, PR 10 | `../hallkeep-wt/06` | built, `main` merged in (5aa2729), reviewer a: no attack worked, five small fixes begun; reviewer b at work | review |
| 07 | `07-container-grafana-conformance` | `../hallkeep-wt/07` | both OpenID plans and the Grafana test pass on the Mac; CI jobs and docs next, on top of 06 | building |

**Next:** two reviewers for 06 when its builder reports; merge 05b, then 06, then 07; then 10. All specs to the end are written; a spec is brought up to date before its builder starts.

**Waits on the owner:** nothing.

**Held:** nothing.
