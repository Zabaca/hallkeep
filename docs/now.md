# Now

Rewritten by the lead at each step. Git wins where they disagree.

**Stage 0 and 1.** One builder at a time until ticket 07 is in.

| Ticket | Branch | Worktree | Agent | State |
|---|---|---|---|---|
| 01 | `01-workspace` | `../hallkeep-wt/01` | builder | sent |
| 20 | `20-design-a`, `-b`, `-c` | `../hallkeep-wt/20a`, `20b`, `20c` | three designers, who do not see each other's | sent |

**Next:** merge 01 on green CI, then send 02. When the three designs are in, pick one before ticket 04 starts, since the sign-in pages use it. The designs stay on their branches, not on `main`.

**Waits on the owner:** nothing.

**Held:** nothing.
