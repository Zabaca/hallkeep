# 54. The docs, and one command to install

**Outcome:** a person, and an agent, get from nothing to a first app without asking anybody.

**Read:** what every ticket left in its Result.

## Build

- **One command:** `docker compose up` with the file from the repository, and a way for Kubernetes. Behind Caddy with a certificate, for a real address. No published image until the owner says so; the docs name the place where it goes.
- **For people:** start here; add your first app; add people; when someone cannot get in; when someone leaves; back up and restore; upgrade; what is safe and what is not yet. Each of one page, each run by a script that reads the commands out of it.
- **For agents:** `llms.txt`, one page with the whole model in 200 lines, the API and file references made from the code, and the list of error codes with their fixes.
- **Security:** what Hallkeep protects against and what not, how to report a fault, the table of refusals. "Alpha, not audited" on the first screen of the README, with what that means.
- The README: what it is, three pictures, one command, what it does not do. No claim without its number or test.
- **How big a machine:** two processors where people are moved in from elsewhere (36), until most have signed in once. With one, hundreds who come at once wait for each other, and some are told no at the first try (ticket 12, Left).
- **A release is made only of a commit whose sweep is green:** whatever makes it asks `gh run list --workflow sweep.yml --commit <whole sha> --status success` and stops when that names none. What a pull request runs is not enough (01b). How to start one for a commit: [`lead.md`](../../.claude/agents/lead.md), "The sweep on `main`".
- Words from the glossary everywhere; a check for dead links and for commands that no longer exist.

- **From 07:** the database of `compose.yaml` has a known password, and only its own network keeps other containers away. OrbStack, and whoever adds a container to that network, gets past it. Postgres listens on no network at all, only on a socket in a volume that it shares with Hallkeep; an installation from before moves over by itself, with its data. Done when the test that is skipped on OrbStack today passes there.

- **From 03, `first-key`:** `docs/signing-key.md` is one of the pages for people. When 53 has made its command, the page says that in place of the SQL.
- **From 35:** a page for each app, made from its template file and never written by hand: what is put where, what to know first, the plan it needs, and whether it was signed in to for real or only read about. A template that changes changes its page.

## Done when

Every command in the docs is run by CI. Someone who has not seen the project (an agent) reads the README and says rightly what it is, whom it is for and what it does not do.
