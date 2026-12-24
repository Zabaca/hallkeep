# Running many agents on one build

> Research from 2026-12-23, shortened. Drawn from earlier builds by the same owner and from their recorded measurements.

- **Keep state in files, take status from git.** Lists of open work went stale within weeks when nothing forced them closed. A design file that grew to a megabyte was too big for a fresh lead. A commit at each step means a lost agent costs little.
- **Land the contract first.** Two builders once named the same keys differently and both passed their own tests. The contract commit carries the schema, core types, error type, route table and every new dependency, because `Cargo.lock` conflicts.
- **Look at the whole after each wave.** Side by side, agents can each be right and be wrong together.
- **Merge only after the builder has reported.** Two branches once needed a second merge for commits that came late.
- **One outcome, one branch, one builder.** The fastest wave on record landed its contract and merged its five slices within 42 minutes.
- **Put the checks in one script.** Agents keep the steps a command enforces and drift on those a document only states.
- **Models.** Sonnet at high effort built as completely as Opus for about three quarters of the price (one run each on two large jobs). Opus was much faster on a deep bug. One review round caught every planted fault that two did, at 0.69 of the time; sign-in and organization separation still get two reviewers here, because a miss there is silent.
- **Traps.** Each worktree has its own `target`, so check the disk before a wave. A subagent is not woken by its own background job, so it waits in the foreground. Read the checks before merging.
