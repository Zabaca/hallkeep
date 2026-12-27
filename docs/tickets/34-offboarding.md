# 34. Someone leaves

**Outcome:** one action, and a report an auditor would accept: what ended, when, and what is still open.

**Read:** ADRs 0002, 0007; `docs/research/architecture-from-rivals.md` section 3; results of 11, 13, 23, 33.

**Owns:** its modules in `store`, `api`, `cli`, `mcp` and `console`.

## Build

- **Before:** what they have, what will end, which apps can only be closed by hand, whether they are the last owner, which agents' keys they made (each is given to somebody or ended).
- **The act,** in one transaction: membership, app sessions, refresh tokens, codes, groups, access, keys. Then jobs: telling the apps, closing accounts.
- **The report,** made as the jobs end: for each app one of *ended at 14:03*, *the app was told and agreed*, *up to five minutes*, *being tried again*, *by hand: here is where*. Each line that needs a person can be ticked, by whom is kept. It never says "done" of what it could not see.
- Leaving on a date, and at once. Several people at once from a list.
- The person's other organizations are not touched, and the report does not say that there are any.
- As a page to print and as JSON.

- **Somebody asks for their data to be gone** (from `leaving`): the log and the report keep name and address as long as the log is kept. Decide what can go sooner without the log losing what it is for, for instance the name and address in entries about somebody who left, in place of which stands "somebody who left".

## Done when

Someone with a Grafana session, a SAML app, a front-checked app and a provisioned account is offboarded, and a test looks in each app itself and holds what it finds against the report, also when one app does not answer.
