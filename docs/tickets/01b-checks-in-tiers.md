# 01b. Checks in tiers

**Why:** each push to a pull request runs nearly everything, about 100 minutes of machines (18 to 24 minutes for the longest), again after each mend, and once more on `main`. On 2026-12-28 that filled the queue for hours: 34 runs waited, and what was cleared waited behind what was still being read. The owner decided on tiers that day. `main` serves nobody by itself and the trial runs a fixed version, so a fault found some hours after a merge costs little.

**Outcome:** a piece is judged by what it touches, within minutes; everything else is judged on `main`, always at its newest, without anybody starting it.

| Tier | When | Limit |
|---|---|---|
| Plain logic of what is touched, no database | Each edit, on the builder's machine | 10 s |
| The real database, what is touched. **For signing in, sessions, keys, walls, `scope`, `decide_access` and migrations: the whole suite of `store`** | Before a merge | 3 min; the whole suite takes 9 to 12 today, measure how much of that is compiling |
| The touched page in one browser (Chromium) | Before a merge, only when a page, the console or a template changed | About 3 min, to be measured |
| Three browsers, journeys, containers, conformance, SAML, SCIM, outside, authentik, all of the tests | On `main`, the newest version only, one sweep at a time; and before a release | None |
| Mutants, the large database | Each night, each week | None |

## What to build

- **`scripts/touched [--quick] [<base>]`:** says what a change touches and runs just that, the same here and in CI. `--quick` is the first tier. What touches what comes from the workspace itself (`cargo metadata`, crates that depend on the changed ones) and from what `scripts/mutants` knows already about each file's own tests. A file it cannot place means the whole suite, never nothing. Format, clippy, `cargo deny` for a changed lock file, the API's description and types, and the tests that read the whole source (`forms.rs`, `dependencies.rs`, `walls.rs`) always run: they are short.
- **Pull requests** run that and nothing else, also as drafts.
- **`main`** runs the sweep at each push, in one group: one runs, the newest waits, what stood between is dropped. It does not lean on GitHub's timer: the first two timed runs that were due here never started, and in another repository they come hours late.
- **The night's mutants and the week's large database** start from the sweep when the last one is older than a day (a week), beside the timer, and never twice.
- **A red sweep** names the pull requests that came in since the last green one, in its summary. Until it is mended or taken back, nothing is merged on top that touches the same.
- **A release** needs a green sweep of exactly its commit. Write it where the release will be made (54) and into `lead.md`.
- `CLAUDE.md`, `lead.md`, `builder.md`, `reviewer.md` say it as it is then; "green CI" in them means the tiers.

## Done when

- A change of one page, one of `store`, one of `keys` and one of a document each run what the table says, shown on a pull request with the minutes each took.
- A fault put into a crate is found by the tier for the crate that depends on it.
- Two merges within a minute lead to one sweep of the second.
- The minutes of machines for a pull request before and after stand here.

**Owns:** `.github/workflows/`, `scripts/check`, `scripts/touched`, the four documents above.
