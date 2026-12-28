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

## Where a fault could slip through (hk-r10b-2, before anything was built)

1. **Files that a crate reads and cargo does not name:** `templates/apps/*.json` in `cli`; `docs/signing-key.md`, `docs/api/openapi.json`, `docs/configuration-files/schema.json`, `tests/front-check/another-organization.sql` and two browser specs in `hallkeep`; `docs/roles.md` in `core`. A change of a document can turn a Rust test red, and `!**.md` passes over it. They are found by reading the source for them, not kept as a list by hand.
2. **The database is an edge that cargo does not show.** A migration, or a function in SQL, reaches `hallkeep`'s own tests: they run with the whole suite of `store`.
3. **`hallkeep`'s tests are where the refusals run against the real program,** and it uses nearly every crate. Decided: for the places of point 4 all of them run, also when that takes longer than 3 minutes. For everything else the tests that `docs/refusals.md` names for the touched crate, with those of the crates that use it.
4. **Who lets people in is decided by the crate, not by a file's name:** `core`, `store`, `keys`, `oidc`, `signin`, `saml`, `saml-sign-in`, `front-check`, `outside`, `scim`, `sign-up`, and the routes and approvals of `api` and `mcp`. A new crate counts as one until it is named otherwise, and a test says so.
5. **Three browsers and the journeys only on `main`:** borne. A page's policy that stops Safari is seen some hours later.
6. **Base and merge:** what is run is the merge with `main` of that moment, not the branch alone. A branch on top of another is held against its parent. A file that is removed or renamed counts as touched at both names.
7. **Nothing run is red.** A filter that meets no test, a skipped job, a missing bun or an empty list never counts as green. Each run says what it ran and why.
8. **What every test rests on runs everything:** `Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml`, `.cargo`, `.config`, `clippy.toml`, `scripts/`, `.github/`, the tests' own support files, `Dockerfile`, `compose.yaml`.
9. **A sweep that was cancelled or dropped is not green.** A red one names each pull request since the last green one, also those whose own sweep was dropped.

## Done when

- A change of one page, one of `store`, one of `keys` and one of a document each run what the table says, shown on a pull request with the minutes each took.
- A fault put into a crate is found by the tier for the crate that depends on it.
- Two merges within a minute lead to one sweep of the second.
- The minutes of machines for a pull request before and after stand here.

**Owns:** `.github/workflows/`, `scripts/check`, `scripts/touched`, the four documents above.
