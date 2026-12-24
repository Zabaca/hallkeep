# Hallkeep: one login server for a company's people and for the apps it builds

Written in Rust over Postgres. Company login comes first, app login second (ADR 0001). Nothing is built or deployed yet.

When weighing a change, favor what the product is for: a company of 5 to 100 people sets it up in ten minutes and likes using it. The interface is the bet. An error says what is wrong and what to do about it, and lightness is kept, not claimed: measure memory before saying a number.

## Domain docs

Single-context: one [`CONTEXT.md`](CONTEXT.md) (the glossary) and [`docs/adr/`](docs/adr/README.md) (the decisions) at the repo root. Read the glossary and the ADRs that touch your area before changing code. This field's usual words (user, account, client, tenant, provider) each mean several things, so use the glossary's instead, in code, screens, docs and messages. A new term, or a decision made or reversed, is written down in the same change. How: [`docs/agents/domain.md`](docs/agents/domain.md).

## Checking a change

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
```

CI runs these and `cargo deny check` (known vulnerabilities, licenses, where a crate comes from).

## Security

This program decides who gets in, so a mistake here is rarely visible.

- **Signatures, hashing and token formats come from established libraries** (ADR 0004). A new one that touches them is named in the pull request with why it can be trusted.
- **Test the refusal.** Every check that lets someone in has tests for what it must turn away: expired, replayed, altered, meant for another app, from another organization.
- **Secrets stay out of logs and errors:** passwords, tokens, codes, session ids, private keys.
- **Every query is scoped to an organization** (ADR 0002).

## Working here

- Change code on a branch in its own worktree. A change to how anyone signs in, or to how organizations are kept apart, is reviewed by an agent that did not write it.
- Moving or renaming something repoints every use and deletes the old path in the same change.
- **Written to be public.** The repository is private until its owner opens it, history included. No file or commit message names a real person, client, company that uses it, private host or private record: say "the owner". Other login products may be named.
- No em dashes, in docs, messages, screens or commits.
- Infrastructure goes through [zbc](https://github.com/Zabaca/zbc); it is added with the first thing that deploys.
