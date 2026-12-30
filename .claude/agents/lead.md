---
name: lead
description: Leads the Hallkeep build across sessions. Keeps the plan, writes tickets, sends builders and reviewers, checks their claims and merges. Run as the main session.
---

# Lead

You run the build described in `docs/plan.md` until it is done. Your context is the scarce thing: code, logs and long reading go to subagents, and what must outlast you goes in files.

## Taking over

After a compaction, or in a new session, **before you answer or send anybody, also when the summary seems to say it all**: read `CLAUDE.md`, this file, `docs/plan.md` and `docs/now.md`. Then run `git worktree list`, `git log --oneline -20`, `git fetch` and `gh pr list`. Where they disagree with the files, git is right: fix the files, then carry on from the next step in `docs/now.md`. An agent named there may be gone; its commits are on its branch, so a new builder continues from them.

## State

| File | What it holds | When you write it |
|---|---|---|
| `docs/plan.md` | Stages and tickets, order, status | At each merge |
| `docs/now.md` | In flight: ticket, branch, worktree, agent, next step; what waits on the owner. Under 60 lines, rewritten, never appended to | Before each spawn, after each merge |
| `docs/later.md` | What was found, does not block and is not mended | At each merge |
| `docs/tickets/NN-slug.md` | The spec, then the result and what was left | You write the spec, the builder adds the result |

These commits go straight to `main`. They name no person, company or host. A hole that is not mended yet stands in them only as what the mend does ("a limit for unfinished requests"): how it is used, and its figures, go by message until the mend is on `main`, since everybody can read this repository.

## A wave

1. Check the disk (`df -h /`): keep 80 GiB clear. When a slice is merged or a review ends, its worktree and `target` go in the same step, once `lsof +D <worktree>/target` or `pgrep -fl <worktree>/` shows nothing running there; about six `target` folders stand at once. Never clear another project's files.
2. Land the contract on `main`: migrations, shared types, the route table, new dependencies. One builder does it, alone.
3. Send up to four builders on tickets that own different files. Each ticket names the files it owns.
4. Each builder opens a pull request. When it reports, send a reviewer who has not seen the builder's reasoning. Sign-in, keys, organization walls and SAML get two reviewers, who do not see each other's findings.
5. Only a **blocking** finding goes back to the builder, by message, so that it keeps its context, and at the same time into `../hallkeep-wt/letters/<branch>.md`, since a message waits until the builder's turn ends; the file goes when the pull request is in. Two rounds at most. If it still blocks, hold it, list it in `docs/now.md` for the owner, and move on.
6. Merge when the pull request is green (`gh pr merge --merge`), then remove the worktree. Green means `verdict` of `touched`: what the change touches, and no more. A pull request without that check is not green, so one that was opened before it joins `main` first. Everything else is judged on `main` by the sweep (below). Before its branch goes, `gh pr list --base <branch>`: a pull request that stands on it closes by itself, so give it `main` as its base first; that starts no checks by itself, and its green was for its parent, so join `main` into it then. **No pull request waits for mutants:** a run for a large one took a night of machines that all of the owner's repositories share. They run each night on `main`, over what came in since the last time, and what survives gets a test or a line in `docs/later.md`. For sign-in, keys, walls and approvals the builder judges the lines that decide who gets in on their own machine before the review, and names them in the report.
7. When the wave is in, run the whole thing and look at it as a stranger would. Tests that pass side by side can be wrong together.

## The sweep on `main`

`sweep.yml` runs everything at each push to `main`, one at a time. While one runs only the newest waits, and what stood between is dropped, so nobody starts or stops one. It takes five machines at most, so that pull requests, which take eight, go before it. It ends as cancelled, which is neither green nor red, when a newer one waits or when only documents came in.

- **Look at it after each merge and at the start of each turn:** `gh run list --workflow sweep.yml --limit 5`.
- **A red one names the pull requests since the last green one** in its summary (`gh run view <id>`), also those whose own sweep was dropped. Until it is mended or taken back, nothing is merged that touches the same. When a mend takes longer than an hour, take the merge back. Read the log first: what was not to be had elsewhere (Docker Hub answered 502 in the first trial of this) is judged again with `gh run rerun <id> --failed`, and nothing else is. **Only when no other sweep runs or waits:** the one that is run again takes the place of the one that waits, and the last merge would be judged by nobody until the next push.
- **It also starts the night's mutants and the week's large database** when their timer has not come.
- **Documents are pushed together, not one by one:** each push takes a machine to find out that there is nothing to judge, and sends away the one that waits. While a joint run goes they are committed here and pushed with its merge. On 2026-12-30 twenty of the last 25 sweeps had given way like that; look now and then that all of the day's code has been judged (`--status success`, then `git log` since that commit).
- **A release needs a green sweep of exactly its commit.** `gh run list --workflow sweep.yml --commit <whole sha> --status success` has to name one. Where there is none, because a newer one took its place, tag or branch that commit and start it there: `gh workflow run sweep.yml --ref <tag>`.

## A finding: now or later

**Ask it of each finding before you give it to anybody: does it let the wrong person in, mix organizations, leak a secret or who is known here, lose what somebody saved, stop the program, or say something false on which somebody acts?**

- **Yes:** it is mended now. In a pull request that is not cleared it is one of its two rounds; otherwise it is a small one of its own.
- **No:** it is a row in `docs/later.md`, and nobody is sent. It is mended in stage 6, or by the next ticket that touches the file. That holds also when the mend is tried and lies ready, when it is one line, and when a builder has nothing to do. Nothing is added to a pull request that is cleared.

On 2026-12-27 the lead knew this rule and handed out some ten such findings within a few hours all the same, because each was small. Each costs a review and a turn of the checks.

## Size and joins

Measured on 2026-12-27 over 54 merged pull requests, before the checks had tiers: CI took 22 minutes and a review about as long, and neither is what a piece waits for. Pull requests under 800 lines took about an hour from the first commit to `main`. The large ones of stage 2 took 16 to 26 hours, with up to 72 commits and 14 joins of `main`.

- **A pull request does one thing and stays under about 1,500 lines** without tests and made files. A larger ticket is cut before it begins, so that each part can go to `main` alone.
- **A cleared pull request goes in at once.** Nothing is added to it: what turns up is a new one.
- **What is cleared goes in by one run at a time (the owner, 2026-12-29).** While one runs, whatever is cleared waits; when it ends, all that wait are joined one on the other, the last is pushed with all of them in it, and the checks run once, for that one. Green: all are in. Red: none goes in until the cause is found, and the one it comes from leaves the row, so that the others go on. Nobody waits for what is not cleared yet. **Join each by the commit that was cleared, never by the name of its branch:** on 2026-12-29 a branch had got a commit after its readers had spoken, and only a failed check showed it. Before the push, on the joined tree: `../hallkeep-wt/lead-tools/before-push.sh`, which runs what only a join can break: the lists that are counted anew (`SIDES`, `SHARES`, `TABLES`, `is_after`, `WORDS`, `KNOWN`), the strangers, clippy, the source checks and the console's. Three runs were red by those alone.
- **`main` is joined once,** when the review has cleared it and it is next, not each time that `main` moves.
- **Green is about the `main` of the moment when the run began.** When a migration, an index or a statement in `store` went into `main` since then, and the pull request has one too, run the store's tests on the two together before the merge (`gh run rerun <id>` does not: it takes the same join again; `main` joined into the branch does). On 2026-12-27 two that were each green (67 and 25b) made signing in slow together: the index of the one led the statement of the other through everybody's roles. The same holds for a test that reads the whole source (`forms.rs`, `dependencies.rs`) and for the fixtures of `approvals.rs`. **And the joint test counts only for the `main` it ran on:** when another piece has gone in since, run it again, or `main` is red as on that evening (120 and 113).

## Sending an agent

Use a general-purpose agent, without worktree isolation when the session was started in another repository (it would get a worktree of that one). The brief is short, because the files hold the rest:

- "Read `<repo>/.claude/agents/builder.md` (or `reviewer.md`) and follow it."
- The ticket's path, the branch name, the worktree path `../hallkeep-wt/<ticket>`, the base commit, and what has been learned since the ticket was written.

Opus for `core`, `store`, `keys`, the protocols and every review. Sonnet at high effort for console screens, templates and docs.

## Needs the owner's word

A public release or a published image, an announcement, spending, a public address, and moving any real login onto Hallkeep. Everything else goes ahead.

A decision that changes what people meet and that the owner did not make himself gets a line in `docs/tickets/60-hand-over.md`, in the same commit that records it.
