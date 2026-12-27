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

## Result, as far as it is built

The report, ahead of the rest (`leaving`, migration 0022), because the console put one together from the newest entries of the log, which left apps out and said things that were not so.

- **Made once, in the change that ends the membership,** and kept as long as the log (`departures`). Nobody can put it together afterwards: with the membership go the groups, the access and what the apps are called. `DELETE /people/{person}` answers with it, `GET .../departure` gives it again, and `?before=true` gives it beforehand, refused in the same words as the end would be. `hallkeep person end` shows it, and does it with `--yes`.
- **Every app that they could open or that they opened,** as far as the log goes. When somebody opened an app last is written beside the log as they do (`last_opened`), since finding that in the log takes reading all of a person's entries.
- **Whether an app was told is known for this person's own sign-ins.** The job that tells it names the departure (`jobs.departure_id`) and leaves behind what came of it (`departure_apps`). A sign-in counts for the first departure after it began, so whoever comes back and leaves again has two that do not mix.
- **Which files name somebody** is written when a plan is applied (`named_in_files`), and looked up when the report is read. It is not known of a file that was applied last before 0022.
- **The end does not wait for the report.** Each part has 300 ms and all together 800, and one that takes longer is named in `unread`. What could not be read is not told as if it were known.
- *Measured* with 230 apps, 50 groups, 5,000 people and 300,000 entries, while Postgres still took the tables for empty: 205 ms for what would end, 290 ms for the end with its report, 34 ms to read it later, on a machine with fifty things to do.
- *Left for this ticket:* `account` says `by_hand` for every app, and gets more words with 33. Lines that somebody can tick, leaving on a date, and several people at once. Agents have no person of their own yet, so only keys are listed.
