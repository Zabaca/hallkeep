# 01. Workspace, one check script, CI with Postgres

**Outcome:** an empty but real workspace where every later ticket adds code without fighting the setup, and one command says whether a change is good.

**Owns:** `Cargo.toml`, `Cargo.lock`, `deny.toml`, `clippy.toml`, `scripts/`, `.github/`, `crates/*/Cargo.toml`, the empty crates.

## Build

- Library crates, each with a one-paragraph doc comment saying what it holds and what it may depend on: `core`, `store`, `keys`, `oidc`, `signin`, `api`; the binary `hallkeep`; `cli` (the commands that talk to a running server). Package names are `hallkeep-core` and so on. Crates for later stages come with them.
- Who may depend on whom: `core` on no other crate of ours; `store` and `keys` on `core`; `oidc`, `signin`, `api` on `core` (and `keys` to sign) and never on each other or on `store`; `hallkeep` wires them. A small test reads `cargo metadata` and fails when this is broken.
- Every dependency version lives in `[workspace.dependencies]`. Choose from `docs/research/libraries.md`; check crates.io for the current patch release. Add only what stage 1 needs (axum, tokio, sqlx, serde, utoipa, askama, webauthn-rs, jsonwebtoken, aws-lc-rs, time, uuid, thiserror, tracing, clap, reqwest with rustls, and the like). `deny.toml` allows MPL-2.0 for `webauthn-rs` and what it brings, by name, not in general.
- Lints for request code: no `unwrap`, `expect`, `panic`, indexing or slicing that can panic, outside tests. Release profile keeps unwinding (never `panic = "abort"`), so one bad request cannot end the program. Debug profile is slim: `debug = "line-tables-only"`, none for dependencies.
- `scripts/check`: format, clippy, tests, `cargo deny` when installed. It uses `HALLKEEP_TEST_DATABASE_URL` if set; otherwise it starts one shared throwaway Postgres 18 container with a fixed name, tuned for tests (no fsync), and reuses it. Each test gets a database of its own and drops it. `scripts/check <crate>` checks one crate and what depends on it. Several worktrees may run it at once.
- CI runs `scripts/check` with a Postgres service, on Ubuntu, with every action pinned by commit and its version in a comment. A second job runs `cargo-mutants` on the pull request's diff and fails on a mutant that survives in `core`, `keys`, `oidc`, `store`, `signin`; `.cargo/mutants.toml` holds what is skipped and why. A third runs `cargo deny`.

## Done when

`scripts/check` is clean on a fresh clone with Docker and nothing else set up, twice at once from two worktrees; CI is green on the pull request; the dependency test fails when you add a forbidden dependency.

## Result

Built 2026-12-23. All of the above, with three scripts: `scripts/check`, `scripts/test-postgres` (starts the shared Postgres and prints its URL, for running one test by hand) and `scripts/mutants` (what CI's second job runs).

**Measured** on an arm64 Mac with 28 cores:

| | |
|---|---|
| Two fresh checkouts running `scripts/check` at once, no container yet | both clean, 53 s |
| `scripts/check` again with nothing changed | 7 s |
| `scripts/mutants` on this branch | 9 mutants, 54 s: 7 caught, 2 did not compile |
| `target` in one worktree | 1.1 GB |
| 12 simultaneous first starts of the container, 8 rounds | 96 of 96 got the URL |

Broken on purpose, and refused: `oidc` using `store`, also only for its tests; `panic!`, `unwrap`, `expect`, indexing and string slicing in `core`; building with `panic = "abort"`.

**Decided here**

- The dependency rule counts dependencies for tests too, so no crate but `hallkeep` can use the store's test database. Tests that need both the store and another crate go in `crates/hallkeep/tests` (or in `store`, for `core`). For the same reason `scripts/mutants` runs every crate's tests for each mutant.
- `hallkeep_store::testing::TestDatabase` exists already, because "each test gets a database of its own" is this ticket's. Not `#[sqlx::test]`: it names a database after the test, so two worktrees would share one.
- Each crate already lists the outside crates its stage 1 tickets need, though nothing uses them yet. That is how the licences, the advisories and the build were checked together now.
- TLS trusts the machine's own certificates, not a list compiled in, so a company's own authority works. The container image therefore has to hold a certificate bundle (ticket 07).
- `cargo deny` looks only at Linux and macOS, and does not report two versions of one crate.
- A mutant that runs into the time limit counts as noticed.

**For later tickets**

- Ticket 06 wants the `openidconnect` crate in its test. Version 4.1.0 fails `cargo deny`: it needs `rsa` 0.9 (RUSTSEC-2023-0071, timing of private keys, which a test app does not have) and brings `webpki-roots` under CDLA-Permissive-2.0 with its default features. It needs an exception with that reason, or another crate.
- No limit was put on arithmetic that overflows or on `assert!` in request code. Neither is covered by the lints.
