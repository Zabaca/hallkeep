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

## Result

Built 2026-12-28. `scripts/touched` says what a change needs and runs it, `scripts/check` has the parts, `scripts/test-touched` holds the places. `touched.yml` runs on pull requests, `sweep.yml` on `main`, `judges.yml` has the nine programs of others for both. Seven workflows are gone.

**The limit of 3 minutes is not met.** Measured on trial pull requests with up to 12 machines each, on GitHub's machines, without the wait for one:

| A change of | What ran | Longest machine | All machines |
|---|---|---|---|
| A document | what always runs | 5.7 min | 5.9 min |
| One page | that, `console/`, and 6 files of pages, 99 tests | 6.5 min | 13.0 min |
| `keys` | that, and the tests of all that is built on it, on 6 machines | 6.0 min | 34.8 min |
| `store` | that, its whole suite on 4 machines, `busy`, and all that is built on it on 6 | 6.8 min | 53.9 min |
| Before, whatever changed | nearly everything | 19.6 min on average | 107 min on average |

**With eight machines at most, as it runs now: the first three real pull requests** (2026-12-28, each changes `store` and what is built on it):

| Pull request | Longest machine | All machines | From the push to `verdict` |
|---|---|---|---|
| 165, begun together with 154, no cache yet | 10.0 min | 64.3 min | 13.5 min |
| 154 | 9.5 min | 62.4 min | 14.6 min |
| 170, alone, with the cache of `main` | 8.7 min | 61.3 min | 12.5 min |

- **So about 9 minutes and not 6:** the limit of eight holds the last part back by 4.6 to 5.9 min. The cache took `source` from 5.6 to 3.2 min, and compiling from 4.0 to 2.2 (crates) and 2.1 to 1.0 (`store`).
- **The first whole sweep of `main` is green** (52278478762, 261c707): 37.5 min from the push, 147 min of machines, five at a time, the longest 19.9 (authentik 2026.8). It started the large database by itself, green too.
- **170 was red for a fault of its own** that no reader had seen, found by a test of a page.

- **Compiling is a quarter to a third of it:** on the longest machines 1.5 min for `store` and 2.1 min for the other crates, with the cache, and then 4 min of tests. More machines would not help much, since each compiles for itself and GitHub gives 20 to all of the owner's repositories.
- **What always runs takes 4 to 6 min and had no cache in any of the trials.** GitHub keeps 10 GB and held 10.9. From now on only `main` writes, so it should have one; not measured.
- **The wait for a machine was longer than the work:** up to 47 min that morning, behind the old workflows of the other pull requests.
- **The first tier:** `oidc` 4 s, `core` 8 s, `store` 10 s on the builder's machine at a load of 50.
- **A whole sweep:** 149 min of machines, the longest 21, with `conformance` cut short (below).

**Shown:**

- *A fault in one crate is found by the one above it.* In `oidc`, an app without a secret could ask about tokens. The 46 tests of `oidc` stayed green, and `ended::an_app_gives_back_and_asks_about_its_own_tokens_only` of `hallkeep` turned the pull request red.
- *What has no place runs everything.* `scripts/test-touched` says so, and turned red with that rule taken out, and with the rule taken out that reaches the crates above.
- *Two pushes within 23 seconds led to one sweep, of the second.* The first ended as cancelled. All parts of that sweep were green but `conformance`, for which Docker Hub answered 502, and its summary named what had come in.

**Decided here:**

- *No list of crates that decide who gets in.* All that is built on a changed crate runs in full, whichever it is. So a new crate needs no word from anybody, and point 4 holds for the ordinary ones too.
- *`keys` does not run the suite of `store`,* against the table above: `store` neither uses it nor reads it, so nothing there could turn red. `sign-up` does not run `hallkeep`'s for the same reason, since the program does not use it yet. That follows the workspace by itself: `scim` came into the program while this was built, and has run them since.
- *`walls.rs` does not run always,* but with each change of `store` or `core`: it takes minutes, and reads only the tables of `store`.
- *The judges of SAML, SCIM and outside sign-ins also run before a merge* when their crate changes: 2 to 4 min each.
- *A page's test that is named after no folder of the console goes with every page.*

**Not seen at work yet,** because it happens only on `main`: that the sweep starts the mutants. It has given way when only documents came in, and started the large database.

**A possible saving, not built:** seven tests of `store` (`changes::`) opened 5,151 connections of their own, at about 12 ms of Postgres each.
