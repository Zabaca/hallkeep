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
