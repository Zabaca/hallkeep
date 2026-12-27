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
- **Every app that they could open or that they opened,** as far as the log goes. When somebody opened an app last is written beside the log as they do (`last_opened`), since finding that in the log takes reading all of a person's entries. What the log had before 0022 is read by the program after its start, in parts and the newest first (`read_log_further`). Three things are told apart: all of it is read; the old log is still being read, `unread` has `apps_opened` and `log_since` says since when all is known; it could not be read, and `log_since` is null. An app that is still to be told of their sign-in is named in each of them.
- **Whether an app was told is known for this person's own sign-ins,** whichever end it was: also one from before they left, of which the app is still to be told or could not be. The job that tells it says whose sign-in it was and when that began, and leaves behind what came of it (`last_told`, and `departure_apps` for each departure after that sign-in began). So whoever comes back and leaves again has two reports that do not mix. Whoever ends a membership and whoever has told an app share a lock, so that nothing told in that moment is missed. What came of telling before 0022 is read after the start from the work that is kept for 30 days, and whose sign-in it was from that or from the log (`told_to_read`). Until then `unread` has `sign_ins` for the apps that it concerns.
- **Fault, on main since 3c04fc6:** an app that missed one end and heard of a later one is said to be `none`, though somebody may still be signed in to it on the device whose end it missed. `leaving-none` (migration 0030) mends it, before anybody uses Hallkeep.
- **`none` is said only of an app that has nothing of them:** they were in no session of it, or it has heard of every end since they opened it last. Every other app that they were in before is `ended`, also when its access was taken long ago: Hallkeep ended its own part, and what the app keeps goes on. `unknown` comes with `sign_ins` in `unread`, and never without it.
- **Which files name somebody** goes by the plan of each file that was applied last (`named_in_files`). Whoever may read can plan, so a text that was only planned takes nobody out. What it names beyond that is kept apart with the day (`named_in_plans`), for a file that sets something here or was applied before, until the next plan of that file is applied; the report says which of the two it is (`in_effect`). A plan with nothing to change is offered to be applied when it names others than the last one, or when nobody knows yet whom the file names (`file_names_not_kept`). It is looked up when the report is read. A file that sets something and was not applied since 0022 stands in `files_unknown`.
- **The end does not wait for the report.** Each part has 300 ms and all together 800, writing it has 300 more, and what takes longer is named in `unread`. What could not be read is not told as if it were known. A report that could not be written has no `kept_until`, and reading it later says `departure_not_written`, as for somebody who left before there were any.
- **A new version takes all tables before it changes one,** for this migration and every later one. Migrations that took them one after the other met those who sign in at the old copy, who take them in other orders: 3 of 16 starts came through. Now all are taken within 100 ms or none, and the one that it was given up for comes first the next time, since Postgres takes them one by one and all at once alone came through in 1 of 2. Before that it asks for a lock that nobody who signs in waits for, so that Postgres stops tidying a large table: without it a start beside an autovacuum of the log was refused after a minute, and with it that start took 2 s.
- *Measured* with 230 apps, 50 groups, 5,000 people and 300,000 entries, while Postgres still took the tables for empty: 205 ms for what would end, 290 ms for the end with its report, 34 ms to read it later, on a machine with fifty things to do. The update beside eight browsers that sign in without a pause, and an end every 30 ms: 16 of 16 started, after 1 to 27 s (in an earlier 16, up to 42 s of the minute that it tries), and at 100 sign-ins a second after 0.1 to 1.6 s. No sign-in was cut off, and nobody got in for at most 0.23 s. With 0025 and 0026, which came with main and run in the same step, ten more starts all came through, and that was at most 0.49 s. What is left of the waiting is `people` and `sessions`, which sign-ins take in both orders. With 1,000,000 entries and 500,000 finished tellings it started after 1.2 s, all was read 18 s later, and of 1,593 sign-ins meanwhile the slowest took 90 ms.
- *Known and borne:* an app that was told, or given up, more than 30 days before 0022 is `ended`, since nothing is left of that work. 1,000,000 entries that Postgres never counted take 52 s to read after the start; 1,000,000 on an old count reach the limit of 15 s once and go on when Postgres has counted them.
- *Later:* a newer text of a file that was refused is not kept, so the report does not say that it names somebody.
- *Left for this ticket:* `account` says `by_hand` for every app, and gets more words with 33. Lines that somebody can tick, leaving on a date, and several people at once. Agents have no person of their own yet, so only keys are listed.
