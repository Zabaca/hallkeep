# Hallkeep: one login server for a company's people and for the apps it builds

Written in Rust over Postgres. Company login comes first, app login second (ADR 0001). What is built and what comes next: [`docs/plan.md`](docs/plan.md), and [`docs/now.md`](docs/now.md) for this moment.

When weighing a change, favor what the product is for: a company of 5 to 100 people sets it up in ten minutes and likes using it. The interface is the bet. An error says what is wrong and what to do about it, and lightness is kept, not claimed: measure memory before saying a number.

## Domain docs

Single-context: one [`CONTEXT.md`](CONTEXT.md) (the glossary) and [`docs/adr/`](docs/adr/README.md) (the decisions) at the repo root. Read the glossary and the ADRs that touch your area before changing code. This field's usual words (user, account, client, tenant, provider) each mean several things, so use the glossary's instead, in code, screens, docs and messages. A new term, or a decision made or reversed, is written down in the same change. How: [`docs/agents/domain.md`](docs/agents/domain.md).

## Checking a change

A change is judged in tiers, each by a list that is the same here and in CI. A run says what it ran and why.

| When | What | Command |
|---|---|---|
| At each edit | The plain logic of the crates you changed, without a database: about 10 seconds | `scripts/touched --quick` |
| Before a merge, and on each push to a pull request | What the change touches (`touched.yml`): the crates and all that is built on them, a changed page in Chromium, a changed `fuzz/` compiled, and always format, lints and the tests that read the whole source. Of the judges below only those that the files call for: authentik in its newest release alone, and conformance for the protocol, not for most pages of `signin` | `scripts/touched` |
| On `main`, at each push, one after the other and always the newest | Everything (`sweep.yml`): all tests, three browsers, and the judges from outside | `scripts/check`, and the judges below |
| Each night and each week, on `main` | `scripts/mutants` on what came in, which tells of every changed line that can be broken without a test noticing; `scripts/large`; `scripts/samael-newer`, whether there is a newer `samael` | `mutants.yml`, `large.yml`, `samael.yml` |

`scripts/touched --say` tells what a change needs and runs nothing. **A file that it cannot place means everything, never nothing:** give a new kind of file its place in `scripts/touched`, and a line in `scripts/test-touched`. "Green" on a pull request means the second row and no more, so a fault in the third is found on `main` some half an hour after the merge, and the run there names what came in since the last green one. `scripts/check` with the name of a part runs that part. Tests need nextest (`cargo install --locked cargo-nextest`), pages need bun.

`scripts/demo` starts a Hallkeep with made-up people in it beside a Grafana that does not know it, for whoever wants to try something by hand. Nothing in CI runs it.

The judges from outside need Docker, and `.github/workflows/judges.yml` runs them: `scripts/test-saml` shows what we sign for SAML to five programs of others, `scripts/test-scim` makes, changes and closes accounts in a SCIM server of others, `scripts/test-outside` has people come from a real Keycloak, `scripts/test-containers` has people sign in to a real Grafana, with the image as `compose.yaml` starts it, `scripts/test-authentik` fills two releases of a real authentik and holds what we read against what each says about who can open what, then moves the company to a Hallkeep and has somebody sign in to an app there as who they were, `scripts/rehearse-upgrade` changes two copies from the version before to this one while people sign in, for each change that brings a migration, `gitlab.yml` has people sign in to a real GitLab by SAML once a week, and `conformance/run` has the OpenID Foundation's suite judge the image. What the suite does not simply pass is in `conformance/expected.json` with its reason, and a change to that file is read line by line in review.

## Screens and words people read

[`docs/design.md`](docs/design.md) says how Hallkeep looks and speaks. Read it before drawing a screen or writing an error.

## Security

This program decides who gets in, so a mistake here is rarely visible.

- **Signatures, hashing and token formats come from established libraries** (ADR 0004). A new one that touches them is named in the pull request with why it can be trusted.
- **Test the refusal.** Every check that lets someone in has tests for what it must turn away: expired, replayed, altered, meant for another app, from another organization. The list is [`docs/refusals.md`](docs/refusals.md), and each row names its test.
- **Secrets stay out of logs and errors:** passwords, tokens, codes, session ids, private keys.
- **Every query is scoped to an organization** (ADR 0002).

## Working here

- The build is led by `.claude/agents/lead.md`; `builder.md` and `reviewer.md` beside it say how a ticket is built and reviewed, and `attacker.md` how one area is attacked (stage 6).
- Change code on a branch in its own worktree. A change to how anyone signs in, or to how organizations are kept apart, is reviewed by an agent that did not write it.
- A ticket's spec names the files that are its own (**Owns**). A migration has the next number in line, which the lead gives each ticket of a wave beforehand: 0008 is 10b, 0009 is 11, 0010 is 14, 0011 is 15, 0012 is 16, 0013 is 12, 0014 is 13, 0015 is 17, 0016 is 18. A statement in a migration that changes rows of a table with walls stands between `ALTER TABLE ... NO FORCE ROW LEVEL SECURITY` and `FORCE` again: without that it changes nothing, and says nothing, for a login that is no superuser. One that builds on a table made after 0050, and makes no removal policies itself, is named in `the_walls_are_the_same_whether_the_end_of_an_organization_came_first_or_last` (`store/src/setup.rs`), as 0077 is.
- **What is made is made again, never merged by hand.** Whoever merges second takes either side of `docs/api/openapi.json` and `console/src/api/schema.ts`, then runs `HALLKEEP_WRITE=1 cargo test -p hallkeep --test api description` and `HALLKEEP_WRITE=1 scripts/test-api-types`, in this order.
- Moving or renaming something repoints every use and deletes the old path in the same change.
- **This repository is public**, history included. No file or commit message names a real person, client, company that uses it, private host or private record: say "the owner". Other login products may be named.
- No em dashes, in docs, messages, screens or commits.
- Infrastructure goes through [zbc](https://github.com/Zabaca/zbc); it is added with the first thing that deploys.
