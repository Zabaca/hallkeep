# 40. What the tickets of stage 5 share

**Outcome:** 41 to 46 can be built side by side. From here Hallkeep also signs in the customers of an app, who are strangers, many, and not to be trusted.

**Owns:** everything, for as long as it takes. Nobody else builds meanwhile.

## Build

- **One migration:** sign-up settings of an app, tries and scores against fake sign-ups, look of an organization and of an app, outside logins with their sealed settings, outside identities (unique on login and their subject), the state of a sign-in that is away at another server, domains an organization has proven. Walls, policies, rows in the walking tests.
- **Types, events, permissions, traits, one module for each ticket.** Dependencies through `cargo deny`.
- **Numbers first:** 100,000 people, 5,000 organizations, 1,000,000 sessions made by a script that stays in the repository; the ten most used queries measured on it with their plans, indexes put where they are missing, numbers in the Result.
- Look at every place that lists, counts or searches people and say what it does with a hundred thousand.
- What stages 3 and 4 did in two ways is made one.

## Done when

`scripts/check` passes, and `decide_access` on the large database takes no longer than twice what it takes on an empty one.

## 40a. The large database, ahead of the rest (2026-12-27)

Alone, since it needs nothing of stage 4. **Owns:** `scripts/large` (or a better name), `docs/numbers.md` or its place in what is there, one migration for indexes (0040), and in `store` only the queries that it shows to be slow.

- A script that makes 100,000 people, 5,000 organizations and 1,000,000 sessions, with a log to match, in a few minutes and always the same. Uneven, as life is: one organization with 40,000 people, one person in 300 organizations, one app open to 2,000 organizations, a log of which one organization has a third.
- The ten most used queries (a sign-in in each way, `decide_access`, the front check, a refresh, the first page, the lists of people, apps and log, a search by name, the sweeps), each with its plan and its time on the large and on an empty database, with cold and with old statistics. `decide_access` no more than twice the empty one.
- Every place that lists, counts or searches people: what it does with 100,000. A whole list read into memory is a finding.
- Where a number is bad, mend it when it is an index or a query of a few lines. A larger change is a finding for the lead.
- In a container of its own with a limit on memory; never the shared test database.
- One night a week in CI it is made again and the ten times are compared, if that can be done without red from machines of different speed: compare rows read and plans, not milliseconds.

## 40b and 40c: what 40a found (2026-12-27, table in PR 119)

Measured with 40,000 people in one organization, 5,000 organizations and 17,000 openings of apps to others. Deciding who gets in stays under twice the time of a small database; signing in, too.

**40b, the wall on apps** (hk-b17, branch `40b-wall`, migration 0043, two reviewers who do not see each other). The `person` policy on `apps` reads every row of `app_organizations` at each look at an app; giving a code does so about ten times (120 ms and 175,000 rows). It is most of what code, refresh, front check, home and own sessions take. No index helps: the policy has to be written differently and let through exactly the same rows. Shown by comparing both on databases made by chance, for reading and writing, for every person.

**40c, the rest.** In this order, since the first ones fail and do not only take long.

To measure the same: `scripts/large make` (about four minutes, 5 GB on disk, a container of its own with 4 GB of memory), then `scripts/large measure counted`, or `never`, `old` and `small`, each with a part of a call's name behind it for only those. A line has the call, the first and the middle time in ms, the rows read, the statements, the answer, and the two statements that read most. All numbers: [numbers.md](../numbers.md). A mend lowers its line in `scripts/large.rows`.

| What | How it is with 40,000 people | Why, as far as it is known |
|---|---|---|
| ~~Whom a second step for all touches~~ | **Mended** (PR 121): 0.4 to 0.9 s, in one statement. It was stopped at 5 s, and nobody could turn it on | `what_members_have` went through the members in a loop, each in their own scope |
| ~~The log's first page when Postgres has no statistics yet~~ | **Mended**: 3 ms and 57 rows. It was stopped at 1 s | it expects 62 entries of the organization, so it collects all 670,000 and sorts them, and does not go along `audit_log_pages` |
| ~~The whole organization for a file, without statistics~~ | **Mended**: 0.4 to 0.6 s. It was stopped at 1 s | it expects one person, so it puts the roles of all together again for each of them (`PEOPLE` in `plans/setup.rs`, the join with `GROUP BY`) |
| ~~The sweep of the log~~ | **Mended**: 0.2 to 1.3 s with nothing to do. It took 12 to 60 s, and once it gave up with old statistics | 13 statements in a transaction of its own for each of 5,000 organizations, whether it has something to remove or not |
| Who cannot open an app | about 1 s, 5.6 million rows | when nobody is left out it goes through all people in batches, and in each batch reads what was given to the groups of each person, and that is the same group for all |
| How sign-ins to 50 apps went | 0.7 to 1.2 s, 325,000 rows | all open sign-ins of each app are read along `app_sessions_open_of_app` to find a few, twice |
| Lists of people | 65 to 110 ms for each page | each page counts everybody (`count(*)`), and a search by name looks at every name |
| The whole organization in the program's memory | 38,000 people at once, 0.25 s | `Setup` is one value with everybody in it, for a file and for each plan |
| Somebody in 300 organizations | 13 to 24 ms for each decision, against 3 | The statement of `decide_access` collects the roles inside Hallkeep, the groups and the access for all 300 (14,000 rows). Opening an app never reads the roles inside, and groups only for the app's owner. Its running time is 14.2 ms as it is, 7.5 without the roles inside, 9.4 with all three asked for the app's own organization alone, 0.5 with none of them (PR 119's review). Trying a connection does need the roles, so it takes a flag |

The first page of keys (0.9 s) was the same fault as each request with a key, and is mended in 40a.

Not measured: a cold disk, making a plan from a file.

**Result, first row (2026-12-27):** whom a rule touches is one statement for all members. It goes into the scope of each person itself, so no wall was opened and no migration was needed. With 40,000 people, of whom 38,352 are members now, it takes 0.4 s in place of being refused after 5 s, and 4 statements in place of over 50,000; about ten rows are read for each. The old way stays in the database as the function `what_members_have`, which only tests call: `touches::one_statement_says_of_all_what_one_for_each_said` compares both on people made by chance. The next migration may drop it, and that test's comparison with it. `touches::more_people_take_no_more_statements` goes red when the statements grow with the people, or what is read for each does.

**Result, second and third row (2026-12-27):** both hold now whatever Postgres has counted, without a migration. The log is asked with sorting turned off, since an index has the order for whatever is asked; "of a kind" and "200 days ago" had the same fault and read 66,728 and 203,734 rows, now about 50. For a file, the people and who has which role are two plain reads that the program puts together. A look-up for each person was tried first and left: on a small database Postgres reads all roles for each, and a connection keeps that way while the organization grows. With counts from when it was empty, an organization of 1,000 people was already refused. `audit::a_page_is_read_alone_whatever_postgres_counted` and `plans::a_file_reads_each_person_once` hold it. All calls of the log and of the file were measured again in all four states, and a plan made from a file was not.

**Result, fourth row (2026-12-28):** the sweep asks first which organizations have anything old, a hundred in one statement that goes into the scope of each, and only those are gone through as before. No wall was opened and no migration was needed. What it still reads is `last_opened`, whole, once: it has no index by age, and 434,000 rows take a fraction of a second. When Postgres had counted the log while it was empty, the removal itself went through the whole log for each entry and never ended; now it goes through it once at most for each 5,000 that it removes. `audit::only_who_has_something_old_is_gone_through` holds both. What is left is in the function `purge_audit_log`, which asks for an organization's and nobody's with one `OR`: the next migration may ask for them apart, and then it always follows the index.

**With it, the log about a busy app by somebody who is seldom in it:** it read all that names the app. With 670,000 such entries it was refused after 1 s; now it takes 10 ms and 24 rows. Whatever is asked together, of app, person, kind and reference, is found by going around from one to the next, as two things that an entry names were already, so what is rarest says how much is read. A single thing asked was also at risk: until Postgres has counted, going through the whole log is as good to it as the index for that thing, so the statement now asks for an order that only that index has. A page looks up each entry by its id, which reads two rows for each and not one. `audit::what_is_asked_together_is_what_fits_all_of_it` compares every combination with a plain statement, and `audit::the_seldom_is_found_among_the_busy` counts the rows.
