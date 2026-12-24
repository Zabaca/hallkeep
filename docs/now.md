# Now

Rewritten by the lead at each step. Git wins where they disagree.

**Stage 0 and 1.** One builder at a time until ticket 07 is in.

| Ticket | Branch | Worktree | Agent | State |
|---|---|---|---|---|
| 02 | `02-schema`, PR 3 | `../hallkeep-wt/02` | builder done; two reviewers (organization walls) | in review |
| 03 | `03-decision` | `../hallkeep-wt/03` | builder, on top of `02-schema` | sent |
| CI | `ci-shards`, PR 5 | `../hallkeep-wt/ci` | lead | waits for CI |

**Next:** fixes from 02's reviews go to its builder, merge 02, bring `main` into 03, two reviewers for 03, then 04.

**Waits on the owner:** nothing.

**Held:** nothing.
