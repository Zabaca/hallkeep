# Now

Rewritten by the lead at each step. Git wins where they disagree.

**Stage 2, first wave.** Stage 1, the console's ground and stage 2's shared ground are done.

| Ticket | Branch | Worktree | Agent | State |
|---|---|---|---|---|
| 10b | `10b-limits` | `../hallkeep-wt/10b` | hk-b10b; migration 0008; two reviewers | building |
| 11 | `11-oidc-complete` | `../hallkeep-wt/11` | hk-b11; migration 0009; two reviewers (it decides what a sign-out ends) | building |
| 14 | `14-organization-api` | `../hallkeep-wt/14` | hk-b14; migration 0010; two reviewers (roles) | building |
| 15 | `15-front-check` | `../hallkeep-wt/15` | hk-b15; migration 0011; two reviewers (it lets people in) | building |

**Next:** review each as it comes, merge one at a time, and tell the others that main moved. Whoever merges second makes `openapi.json` and `schema.ts` again. 11 takes its "Not yet" sentences out of two files that 14 owns. Second wave: 12, 13, 16, 17; then 18. 22 to 24 build on 21 and on those routes. The kit is at 143 KB of its 150 (`console/scripts/size.ts`): what one area alone needs is loaded with that area. All specs to the end are written; a spec is brought up to date before its builder starts.

**Waits on the owner:** nothing.

**Held:** nothing.
