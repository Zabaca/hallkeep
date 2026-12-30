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
- **Whether an app was told is known for this person's own sign-ins,** whichever end it was: also one from before they left, of which the app is still to be told or could not be. The job that tells it says whose sign-in it was and when that began, and leaves behind what came of it (`last_told`, and `departure_apps` for each departure after that sign-in began). So whoever comes back and leaves again has two reports that do not mix, but for an end that an app missed (below). Whoever ends a membership and whoever has told an app share a lock, so that nothing told in that moment is missed. What came of telling before 0022 is read after the start from the work that is kept for 30 days, and whose sign-in it was from that or from the log (`told_to_read`). Until then `unread` has `sign_ins` for the apps that it concerns.
- **`none` is said only of an app that they never opened,** as far as the log goes. Every other app that they were in before is `ended`, also when its access was taken long ago: Hallkeep ended its own part, and what the app keeps goes on. `unknown` comes with `sign_ins` in `unread`, and never without it.
- **An app that missed one end is `not_told`, whatever it was told since** (`leaving-none`). It is told of one sign-in at a time, so somebody can still be in it on the laptop when it heard of the phone; before this it was said to be `none`. It counts as long as the log is kept, since Hallkeep does not know how long an app keeps its own sign-ins, and the report that is written while the app is told of the last one has it too. It counts also when they left, came back and leave again, since only the report on the last time can be read. The command says to sign them out there.
- *Known:* two ends are written down nowhere, so an app that is told of a later one is `told`, and they can still be in it by the first: one from a time when the app wanted to be told of nothing, and a sign-in that nobody ended and that upkeep removed after 30 days or more without telling the app.
- **Which files name somebody** goes by the plan of each file that was applied last (`named_in_files`). Whoever may read can plan, so a text that was only planned takes nobody out. What it names beyond that is kept apart with the day (`named_in_plans`), for a file that sets something here or was applied before, until the next plan of that file is applied; the report says which of the two it is (`in_effect`). A plan with nothing to change is offered to be applied when it names others than the last one, or when nobody knows yet whom the file names (`file_names_not_kept`). It is looked up when the report is read. A file that sets something and was not applied since 0022 stands in `files_unknown`.
- **Somebody who is a customer of one of the organization's apps as well keeps it,** by the organization that was made for the app, with the same id there. The report says so at that app and does not say that the account is to be removed. It is looked up each time, in the person's own scope, and of no other organization of theirs is anything said.
- **The end does not wait for the report.** It is asked for in two halves (what ends: keys, groups, access, sign-ins; what is only told: apps opened, requests, invitations, files), each for 1.2 s at most, and whether they are a customer for 300 ms, all within 10 s of the request; writing it has 300 ms more, and what takes longer is named in `unread`. What could not be read is not told as if it were known. A report that could not be written has no `kept_until`, and reading it later says `departure_not_written`, as for somebody who left before there were any.
- **A new version takes all tables before it changes one,** for this migration and every later one. Migrations that took them one after the other met those who sign in at the old copy, who take them in other orders: 3 of 16 starts came through. Now all are taken within 100 ms or none, and the one that it was given up for comes first the next time, since Postgres takes them one by one and all at once alone came through in 1 of 2. Before that it asks for a lock that nobody who signs in waits for, so that Postgres stops tidying a large table: without it a start beside an autovacuum of the log was refused after a minute, and with it that start took 2 s.
- *Measured* with 230 apps, 50 groups, 5,000 people and 300,000 entries, while Postgres still took the tables for empty: 205 ms for what would end, 290 ms for the end with its report, 34 ms to read it later, on a machine with fifty things to do. The update beside eight browsers that sign in without a pause, and an end every 30 ms: 16 of 16 started, after 1 to 27 s (in an earlier 16, up to 42 s of the minute that it tries), and at 100 sign-ins a second after 0.1 to 1.6 s. No sign-in was cut off, and nobody got in for at most 0.23 s. With 0025 and 0026, which came with main and run in the same step, ten more starts all came through, and that was at most 0.49 s. What is left of the waiting is `people` and `sessions`, which sign-ins take in both orders. With 1,000,000 entries and 500,000 finished tellings it started after 1.2 s, all was read 18 s later, and of 1,593 sign-ins meanwhile the slowest took 90 ms.
- *Known and borne:* an app that was told, or given up, more than 30 days before 0022 is `ended`, since nothing is left of that work. 1,000,000 entries that Postgres never counted take 52 s to read after the start; 1,000,000 on an old count reach the limit of 15 s once and go on when Postgres has counted them.
- *Later:* a newer text of a file that was refused is not kept, so the report does not say that it names somebody.
- *Left for this ticket:* `account` says `by_hand` for every app, and gets more words with 33. Lines that somebody can tick, and several people at once. Agents have no person of their own yet, so only keys are listed.

### 34c, leaving on a date (migration 0071)

`PUT` and `DELETE /people/{person}/leaving`, `GET /leaving`, `hallkeep person end --on` and `person stay`, the same as `person_leaves` with `on` and `stays`, and in the console "Now" or "On a date" where somebody is ended, the date on their page and in the list, and on Home who leaves in the next 14 days.

- **One instant, and the database's clock says when it has come.** The program looks each second. At its start it waits for the dates that have come, 30 seconds at most and not for an organization that is stuck, then answers, goes on with the rest, and says in its log how many are still due. The end begins at that instant; many at one moment take longer. The end is the end of today (`Tx::end`), made in the name of whoever set the date, with `due` in the report and `on_date` in the log.
- **Refused when set as the end would be.** At the hour only the last owner is held: nothing is done and the date stays. A higher role that the person got since is ended too. Whoever may read a date in the API reads these two there, and on Home.
- **What somebody else decided about them is not theirs to undo:** not by themselves, and not by saying yes to an agent. A date that they set, or said yes to, they move and take back. After the hour nobody moves a date. An owner who is to leave can take the owner's role from the only other one, is then held as the last owner, and takes the date back: the log names both.
- **In turn:** a round takes a few of each organization. Whoever could not be ended is not asked for again in the same call, and an organization that could not be had for two of its people is left until the next call. One call goes on until 100 are ended or nobody else can be, so a second copy does not answer while some still can be.
- **A change of a date says which one goes and who set it** ("instead of ..., which Robin set"), in the yes page, the list, the command and the log. So a yes on a page that was opened before the date was set or moved counts no more. It counts still when the same person took the date back and set the same instant again: what the page said is true then.
- **An agent's date always waits** (`changes_leaving`); one about an admin or an owner needs a sign-in from the last minutes of whoever allows it.
- **A date ends** when the membership ends, when somebody comes back, and when the organization ends, also one that is brought back. At most two years ahead.
- **The person is told nothing.** Before the date is set the console and the command say so when the person has a role and can therefore read it.
- **What they keep as a customer** (the report on leaving) is a part of the report with its own time, `customers` in `unread`. While it is not read, no app says `stays` for that reason.
- *Measured:* about 10 ends a second on a machine with a load of 40 to 55: 5,000 due at one moment take 8 minutes. Killed midway, every end is whole, and the next start goes on with the rest.

### 34a, ticks and print (migration 0072)

- **A line that needs a person has a name** (`app:`, `key:`, `invitation:` or `file:` and which one) and is ticked by it: `PUT` and `DELETE /people/{person}/departure/ticks`, `hallkeep person tick` and `untick`, the tool `departure_report`, and a box on the person's page. Each tick and each taking back is one entry of the log, which keeps the line by its id alone, so that nothing in it outlasts the taking out of a name. The first tick stays as it is until it is taken back.
- **Which apps need a person:** those that they used, or where nobody can say, and not those that they keep as a customer. 33's words for an account that Hallkeep closes are not among this yet: an account that is closed, with its sign-ins ended, has to be left out of `needs_a_person` when 33 writes that in the report.
- **Keys are one line each,** also several of one agent, since each is made anew by itself.
- **The two sentences** of `later.md` are in the report, the command, the tool and the page. What an invited person reads at the invitation is as it was.
- **Print** is the report alone, every part of it open, black on white also where the screen is dark.
- **On paper** a time has its date, and whoever did something is named: paper is read on another day and by somebody else.
- **A report that could not be written is not ticked:** there is nothing to keep a tick at.

### 34d, several at once (no migration)

- **All or none.** `POST /departures` ends a list and `PUT /leaving` gives it one date, as one change: each is judged after those before it, so the last owner stays. Where one is refused nothing is done and each such is named at its place in the list. At most 50, and each ends with its own entry and report.
- **Whoever sends a list is not among others in it** (decided while building): an end that takes one's own membership asks for no fresh sign-in, and in a list that would let the others go without one. Alone it is leaving, as it was. A date for oneself among others is set, since it asks as any date does.
- **One yes** for an agent, for the whole list, where anybody in it needs one.
- At the command line `hallkeep person end a@ b@` or `--from FILE`, in the tool `person_leaves` with `people`, and in the console "Several are leaving" under People: tick or paste, one page says what ends for each, then all of them or none.
- Fifty are ended in about a second on one machine with its database beside it.
- **Not built:** ticking in the People list itself; the list to tick stands on the page of its own.

### 34e, the names (migration 0073)

`GET` and `DELETE /people/{person}/name`, `hallkeep remove-name` for whoever runs Hallkeep, and in the console a section on the page of somebody who left. No tool and no key: an owner who is there.

- **Who and when:** 30 days after they left, not while an account of theirs waits or is still to be closed, not while an invitation to their address is open. It cannot be taken back, so an owner who is signed in shows a sign-in from the last 15 minutes; whoever runs Hallkeep is at the machine. The command refuses before it asks for `--yes`.
- **What then says "somebody who left",** with `removed@invalid` for an address: their membership, the invitations that they accepted or were asked back with, the audit log and the reports on those who left. Their ids stay.
- **Only what is about them changes.** Their name goes where it stands with one of their ids, and as who did an app's wrong request on their way into it. An address of theirs goes only from what names them as the member, from their own sign-ins, from the invitations that they accepted and the approvals that those came of, and from invitations and approvals written after they left to the address that they left with, while nobody else has it: an owner can give a leaver anybody's address for a while, and the log is not to forget that person with them. An id that is taken from them at an app afterwards is not written down again. Each entry is found by an index, since an organization can have millions.
- **What they changed for others** keeps their name in the log and in the reports where they did it themselves. Where an agent of theirs did it, the name goes too (that is what was asked for) and only their id stays. Lists that show who made or invited something show "somebody who left" for them.
- **What apps call them stays** (`saml_person_ids`, `app_person_ids`, `known_elsewhere`, `app_accounts`, and the prints of `saml_names`). **The reason:** it is what keeps somebody new with the same name or address out of the old account there; taken away, the first new `robin` comes into Robin's account. So **"no name is left" is promised nowhere.** Before the yes the page says it app by app, with the name that stays (`GET /people/{person}/name`); ids that were made at random or are a number are not named one by one. The log's entry says that they stayed, not what they are. Once an account in an app is gone, whoever may change the app takes its SAML id away as today (`hallkeep saml take-id`), and the page says how.
- **Which addresses apps were told of them through this organization goes too** (`told_addresses`, migration 0077): what is kept of each can be guessed, so their address would not be gone beside it. The function of 0073 removes these rows, as the person's own, and no new policy lets anybody read one. **Where they still belong elsewhere it is kept there,** since an account in an app that has the address can be the one that they use, and nothing else would say so: a change or a deletion of it goes on asking a person first. No organization can read it, and it goes with their name there, or with that organization. *Known:* whoever comes to another organization only after their name was taken out here, or whose other organization has ended and is brought back later, has no such row there until the app is told the address again.
- **What can be altered, and by whom.** By the program: the membership's name, address, first and last name and external id; the name and address of the invitations that they accepted or were asked back with; and, only through `forget_in_the_log`, the columns `actor_name` and `details` of entries of the audit log and the column `report` of reports on those who left, in the organization that the transaction is in, for a membership that ended more than 30 days ago and is ended still.
- **What cannot:** any other column of either table (the trigger refuses), an entry or a report of another organization (the function and the policies refuse), anything of somebody who is back, and no entry is added or removed by it. The program has no right to change either table itself. The owner of the tables, who runs the migrations, can turn any trigger off: no wall holds against that.
- **The addresses that they had there before** (`earlier_addresses`, 0092) stand with the membership as the last one does, however short the log is kept, and go with the name.
- **An account of another server that they connected** (ticket 44, 0084) has an address of its own there. It goes from the entries about their accounts and from the account, whatever address it is.
- **Not reached:** invitations from before they left that they never accepted, what the log says of those and of asking for them; an entry about somebody else that holds an address which was theirs; text that somebody typed, such as a reason; the person's sign-in to Hallkeep itself, which belongs to no organization; apps that keep a name by themselves.
- **A row, not now:** a plan, an approval or a move that names them is itself kept up to about 30 days more, and goes by itself. What the audit log says of it stays as long as the log does, changed only as said above. The page, the command and the API say so.
- *Later, not now:* a keyed print of the name in the place of the name, in what apps call somebody, would keep the newcomer out and leave no name.

## From the reading of PR 141 (2026-12-27)

**The end of a membership asks the database about 100 times, one after the other; the report is less than half of it.** With a database 40 ms away an end takes 4.6 s, at 80 ms 7.8 s and the report still lacks invitations and files, and above 100 ms the first try can run into the API's 15 s, after which nothing is ended and the answer says to look. This ticket asks in fewer goes, for the whole end and not for the report alone, and the report stops early enough that the end fits into the limit. hk-r12-1's measurement: `hallkeep-wt/lists/r141-slow.rs`, `r141-run.sh`.

## On paper: what is left (2026-12-28, not yet read by the lead)

Held against the code of main at ca02ea2e.

### Line by line

| Build and Done when | Today |
|---|---|
| Before: what they have, what will end | There: `?before=true`, `person end` without `--yes`, `person_leaves` without `now`, the console's page before the button |
| Which apps can only be closed by hand | Every app says `by_hand`, since nothing can connect one before 33e |
| Whether they are the last owner | There: refused beforehand in the words of the end |
| Agents' keys: each given to somebody or ended | All stop. Nothing hands one over, and I would not build it (question 3) |
| The act in one transaction | There: membership, sign-ins, tokens, codes, groups, access, keys, invitations to their address |
| Then jobs: tell the apps, close accounts | Telling is there. 33's jobs close accounts; no app can be connected yet |
| The report, made as the jobs end | There for sign-ins (`telling`, `told`, `not_told`, `ended`, five minutes of tokens). For accounts: 33f |
| Lines ticked, by whom | **Missing** |
| Never "done" of what it could not see | There: `unread`, `not_told` |
| Leaving on a date | **Missing** |
| Several at once from a list | **Missing** |
| Other organizations untouched and unsaid | There |
| As a page to print and as JSON | JSON is there. **No page to print** |
| Their data to be gone | **Missing** |
| Done when: four apps in one leaving, one not answering | **No such test.** The parts are held each alone; the trial saw a leaver out of its two apps, one a real Grafana, after 287 s |

### The missing parts

**Ticks and the page to print.** A line that needs a person can be ticked: an app that they used and that stands `by_hand`, `not_sure`, `ended` or `not_told`; a file that names them; a key to be made anew; an invitation to be sent again. Kept: which line, who, when. A tick can be taken back, and changes nothing but the report: it never turns "by hand" into "closed". Whoever may end people may tick, an agent too, under its name, with no yes. An auditor reads. Ticks go when the report goes. A question of 33 is answered where it is, not ticked. The same report has two more sentences from `later.md`: an app that goes by the address may give whoever comes next to it the old account, and an app that anybody may sign up to (41) lets them back as somebody new. "Print" prints the page as it stands, every app open, with the ticks and what is unread.

**Leaving on a date.** At the button: "Now" or "On", a date and a time in the viewer's zone, 18:00 to begin with. Kept as one instant; the database's clock says when it has come. The job does the very end of today, and the report is made then. **If the program is off at that hour, nobody signs in to anything through it meanwhile,** and at its start it does what is due, before it answers anybody where that takes under 30 seconds; the report says when it was due and when it was done. Tokens given out before work for up to five minutes, and the sessions of apps go on as after any end. Before the date, whoever reads people sees "Leaves on 31 January at 18:00" at the person and in the list, and admins see on Home who leaves in the next 14 days. The person themselves is told nothing (question 2). Taking it back is one button until the hour. It is refused when set for the reasons that an end is refused now, and looked at again at the hour: the last owner does not end, and Home says so to the owners. A right that whoever set it has lost since changes nothing: it was decided. Ended sooner by hand, the date is gone; who comes back has none.

**Several at once.** Tick people in the list, or paste addresses. One page says what ends for each. **All or none:** if one of them cannot be ended (above your role, the last owner, not here), nothing is done and each such is named. One change, one yes for an agent, one report each. At most 50. Also with a date. `person end a@… b@…` or `--from FILE`; `person_leaves` takes a list. It needs the quick end, or the organization stands still for minutes.

**Accounts in the report (33f, hk-b12's).** Not mine. It changes the word at each app and names who waits. Ticks come after its words, and its lines on Home stand beside the dates'.

### A quick end with a database far away

Measured on main with the probe of PR 141's reading: an end asks **97 times, one after the other**: 35 to prepare a statement that its connection had not run before, 18 to set and release the nine save points of the report, 44 to run something. Of the 97, 51 are the report's reading. It takes 0.3 s here, 4.7 s at 40 ms and 8.3 s at 80 ms, where invitations and files are already missing. Meanwhile every other change in the organization waits, and at 80 ms one was told `busy`.

- The report's reads become **two statements** (what ends: groups, access, keys, sign-ins; what is only told: apps opened, requests, invitations, files), each behind one save point: about 10 exchanges in place of those 51. The organization's lock and the member, each asked for twice today, are asked for once. **The price:** a part that fails or hangs takes its half with it, no longer itself alone; each half says so in `unread`.
- The report's time is what is left of the request's 15 s, less what the writing needs.
- A test counts the exchanges of an end through a slow line and fails above 55. Aimed at: about 2.5 s at 40 ms and 4.5 s at 80 ms. What is left is locks, judging and writing, one after the other; above about 200 ms an end still does not fit into the 15 s.

**Built (34b, no migration).** A test ends a membership through a line that counts each way to the database and back, with the connections open and no statement of an end made ready: 105 before, 52 now, and it fails above 55. With the line made slow: 2.2 s at 40 ms, 4.2 s at 80 ms, 10.2 s at 200 ms, with nothing missing each time.

- The member and the organization's lock are asked for once: the end goes by what was judged when the organization was taken.
- A half is one statement. The lock that the end shares with whoever tells an app goes with the half of what ends, in a statement before it: when that half goes wrong, the lock goes with it, and then nothing is said of the sign-ins and nothing of telling is written with the report.
- **The price, as above:** what fails or hangs takes its half. A table that is held for apps opened or files leaves requests and invitations out too; one that the sign-ins read leaves keys, groups and access out too.
- Whether they are a customer is its own part still, since it is read as the person.

### Their data to be gone

The database refuses to change a log entry, and removes one only when it is older than the organization keeps them (365 days unless said otherwise). Name and address stand in the membership, its invitations, the log (who did it, and what it was about), the reports, and what 33 keeps of their accounts. What apps have of them, Hallkeep cannot reach.

- **Way 1: blank them.** An owner asks for it for somebody who has left. Membership, invitations, reports and the log entries show "somebody who left"; the id stays, so what one person did and got still hangs together. One database function may do this and nothing else to the log, and the log says that it was done and by whom.
- **Way 2: leave the log alone.** Blank everything else now, and tell the person the day on which the last entry goes.

**My word: way 1, narrowed.** Blank what is about them and their own sign-ins. **Where they changed something for others, as an admin or helper, their name stays** until the log lets it go: that is what the log is for. Only an owner, never an agent, not earlier than 30 days after they left, and not while an account of theirs waits or is still to be closed, since closing goes by what was known of them. Not checked: what any law asks for. Their sign-in itself, which belongs to no organization, is not part of this.

### Who may

An admin ends anyone up to admin, and an owner only an owner; nobody ends the last owner; anyone may leave. An agent with a key that may manage people does the same up to its role. Where agents need approval, ending an admin or an owner waits for a yes, and so does whatever takes access from more than 10 people in a day. **Proposed: a date set or taken back by an agent always waits,** since a hundred dates take from nobody on the day they are set. A list waits by what it takes as a whole.

### Parts

Lines without tests. Each migration's number comes from the lead.

| Part | What | Lines | Touches what others hold |
|---|---|---|---|
| **34a** Ticks and print (a migration) | store, API, CLI, MCP, the report page | 1,200 | `departures.rs` and the report's shape, which 33f changes: after 33f. The new table takes 178's two policies for removal |
| **34b** A quick end | `store/departures.rs` | 700 | The same file: after 33f |
| **34c** A date (a migration) | job, API, CLI, MCP, person and list, Home | 1,400 | `home.rs` (33f); 178 has to end a date with its organization |
| **34d** A list | API, CLI, MCP, People | 900 | After 34b |
| **34e** The names (a migration) | the function, API, CLI, the person's page | 800 | The log's triggers and walls, and 178's removal: after 178 |
| **34f** Done when | one test: a Grafana session, a SAML app, a front-checked app and a provisioned account, one app not answering, each looked into | 400 of test | After 33e and 33f |

Order: 34b, 34a, 34c, 34d, 34e, 34f.

### Questions for the lead

1. Way 1 narrowed, or way 2?
2. Does the person see their own date? I say no: a date is often set before they are told.
3. Handing a key to somebody: drop it? Whoever leaves knows the key's secret, so a key handed over is a key that they still have. Whoever takes the work on makes a new one.
4. An agent's date always waits for a yes?

### 34f, done when

`leaving::whoever_leaves_is_out_everywhere_that_the_report_says_so_and_no_further` (`crates/hallkeep/tests/leaving.rs`) runs the program, and somebody leaves who is in five apps: one that keeps a session as Grafana does and is told when it ends, one with SAML, one behind a front check, and two with accounts that Hallkeep looks after, of which the second goes down before they leave. Each app is looked into and held against the report: the first was told of that very sign-in, the SAML app gets nobody any more and the report claims no more than `ended` for it, the proxy's next request is turned away, the account is closed in the app before the report says so, and of the app that is down it says `telling` and `being_closed`, with its account open. The apps are stand-ins in the test; a real Grafana was in the trial of the deployment alone.

*Seen on the way, and mended after:* for somebody whose address was said and not shown, the preview offered to make their account, the yes was taken, and then nothing was asked of the app and it stayed `being done`. The preview now reads the address as the job does, and their line says why (ticket 33, who stands there as `not_told`).

