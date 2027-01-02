# The plan

One page: what is built, in what order, and where it stands. What is happening right now is in [now.md](now.md); a ticket's spec and result are in [tickets](tickets).

**Done** means: on a clean machine, a fresh agent with only the docs, and separately a person at the console, each go from nothing to signed in to a real Grafana in under ten minutes; every row of [refusals.md](refusals.md) has a test; and the outside judges pass (OpenID conformance, `xmlsec1`, real proxies, real apps).

Status: `todo`, `doing`, `review`, `merged`, `held`.

| # | Ticket | Needs | Status |
|---|---|---|---|
| | **0. Ground** | | |
| 00 | State files, agents, research, decisions 0006 to 0008 | | merged |
| 01 | Workspace, `scripts/check`, CI with Postgres, pinned actions | 00 | merged |
| 01b | [Checks in tiers](tickets/01b-checks-in-tiers.md): what is touched before a merge, everything on `main` | 01 | merged d94e975 |
| | **1. One thread, end to end** (one builder at a time) | | |
| 02 | Schema, organization walls, two-organization fixture | 01 | merged |
| 03a | The keys crate | 01 | merged |
| 03 | Sessions and `decide_access` | 02, 03a | merged |
| 04 | First admin with a passkey, sign-in pages | 03 | merged |
| 05 | API and command line: add an app, give access | 03 | merged |
| 05b | Changes never hold up signing in | 05 | merged |
| 06 | OpenID Connect: code flow, discovery, userinfo | 05 | merged |
| 07 | Container image, real Grafana, OpenID suite | 06 | merged |
| | **2. Company login** | | |
| 10 | Contract: schema, types, routes, dependencies for stage 2 | 07 | merged |
| 10b | Limits on tries: nobody is kept out by a stranger | 10 | merged |
| 11 | OIDC complete: refresh, revocation, both logouts | 10 | merged |
| 12 | Passwords with a second step, emailed codes, recovery | 10b | merged |
| 13 | People, invitations and mail | 10b, 11 | merged |
| 14 | Groups, roles, access and audit log in the API | 10 | merged |
| 15 | Front check behind nginx, Caddy, Traefik, Envoy | 10 | merged |
| 15b | The front check keeps the idle limit; whose host it is | 15, 10b, 14 | merged |
| 16 | Configuration files: export, plan, apply | 14 | merged |
| 17 | Agent keys, approval | 14 | merged 4e2eb62 |
| 17b | MCP over HTTP, signed in through Hallkeep, and over stdio | 17 | merged 577b192 |
| 18 | Sign-in explainer and test sign-in | 11, 14 | merged |
| | **3. Console** | | |
| 20 | Three design directions, one chosen | 00 | merged |
| 21a | The console's kit: tokens, frame, parts | 20 | merged |
| 21 | Console ground: generated client, signing in, built into the program | 21a, 05 | merged |
| 22 | Apps and test sign-in | 21, 18 | merged |
| 23 | People, groups, offboarding | 21, 12, 13 | merged |
| 24a | Audit log, settings | 21, 12, 13 | merged |
| 24b | Agents, approvals, plans | 24a, 17 | merged 131bc3c |
| 25 | Sign-in pages in the chosen look, own page for a person | 20, 12 | merged |
| 25b | Asking for access | 13, 14, 22 | merged |
| 26 | Browser tests: passkey, phone, dark, keyboard, screen reader | 22 to 25 | merged |
| 26b | What the second fresh look found | 26 | merged |
| 26c | [What the third fresh look found](tickets/26c-third-fresh-look.md) | 26, 17b | merged a34ac59 |
| 27 | Private trial with a real Grafana (its files are written and reviewed, outside this repository, and the owner has said yes); it goes on running | 24b, 26, 15b | merged |
| | **4. SAML, provisioning, moving in** | | |
| 30 | SAML library decision | 00 | merged |
| 31 | Contract for stage 4, what is left of it | 27, 30 | merged 0738443 |
| 32a | The SAML crate alone, ahead of 31 | 30 | merged 84b2f1f |
| 32 | SAML sign-in, checked by outside judges, in the console too (32g-3, who was there before, is left to agents and the command) | 32a | merged b2f7e31 |
| 33a | SCIM alone, ahead of 31: look up, preview, make, change, close | 11 | merged fe6ca66 |
| 33 | Jobs, provisioning over SCIM, with a preview | 31, 33a | merged aee2d02 |
| 34 | Offboarding with its report | 33 | merged 14413f8 |
| 35a | The data of the templates, ahead of 35, ten of them tried with the real app | 22 | merged b6a3bbf |
| 35b | [An app can get the address in its ID token](tickets/35b-address-in-the-id-token.md) | 17, 35a | merged 58ca771 |
| 35c | First and last name, beside the name (`given_name`, `family_name`, SAML) | 32c | merged d0fdfaa |
| 35 | Templates: 25 apps and two general ones, picked and tried (those of OpenID Connect first) | 35a, then 32 | merged 1dc49a9 |
| 36a | Reading an authentik, ahead of 31 | 16 | merged 2b698a6 |
| 36 | Importer from authentik | 31, 36a | merged 85245c3 |
| | **5. App login** | | |
| 40a | The large database, ahead of 40 | 17 | merged 7de643f |
| 40b | The wall on apps, written so that it reads only what is asked for | 40a | merged ff4ae82 |
| 40c | The rest of what is slow in a large organization, or fails there | 40a | merged cb30be2 |
| 44a | Outside logins, the crate alone, ahead of 40 | 11 | merged 06019c3 |
| 40 | [Contract for stage 5](tickets/40-contract-for-stage-5.md), in three parts | 40b | merged ed2920e |
| 41a | Throwaway domains, ahead of 40 (a sum for the browser was measured and left out) | 11 | merged a215cc0 |
| 43a | Pictures made harmless, and the shades of a colour, ahead of 40 | 25 | merged 263fc44 |
| 45a | The decision on reading a customer's signed XML, by trying, ahead of 40 | 32a | merged 86ffc9e |
| 46a | The TypeScript library over what 11 has, ahead of 40 | 11 | merged 101a6c7 |
| 41 | Open sign-up, protection from fake sign-ups | 40 | merged 85245c3 |
| 42 | Customer organizations | 40 | merged 14413f8 |
| 43 | Look for each organization and app | 40 | merged 91bbfd9 |
| 44 | Outside logins: Google, GitHub, any OIDC | 40, 44a | merged 14413f8 |
| 45b | Reading a customer's signed answer, the crate alone, ahead of 45 | 45a | merged d7b7d40 |
| 45 | A customer's own SAML login, with its decision | 44, 32 | merged 6c4c265 |
| 46 | TypeScript library and example app | 41 | merged aee2d02 |
| | **6. Hardening** (the owner, 2027-01-01: "lets proceed with 6") | | |
| 50 | Attackers, one for each area | 46 | on hold: areas 1, 2, 3 and 6 had their pass; 4, 5 and 7 wait for the owner's word |
| 51 | Fuzzing, all mutants, every conformance plan, weekly | 46 | building |
| 52 | Memory and speed beside authentik | 46 | building |
| 53 | Database lost and restored; upgrades | 46 | building |
| 54 | Docs for people and agents, one-command install | 50 | todo |
| 55 | Cold start by a fresh agent and by a browser | 54 | todo |
| | **7. Hand over** | | |
| 60 | Demo with sample data, guided tour, honest list of what is weak | 55 | todo |
