# 16. Configuration files: export, plan, apply

**Outcome:** an agent, or a pipeline, keeps an organization's setup in a file, sees exactly what will change, and changes exactly that.

**Read:** ADR 0006.

**Owns:** `crates/config` with the JSON Schema; `plans.rs` in `core`, `store` and `api`, `config_files.rs` in `cli`; `crates/hallkeep/tests/parts/plans.rs`; refusal R27. That a file sets what someone changes elsewhere is said from `warning` in `api/src/plans.rs`, which every change passes.

## Build

- **TOML** with everything the API can set in an organization: sign-in rules, groups, apps with their connection and access, roles, mail, front checks. A test walks the API's description and fails when a setting can be reached there and not in a file, or is not listed as left out with its reason. People are not configuration: a file may name them by address in groups and access.
- **`export`** writes what is there; `export` then `plan` is empty, always (a property test).
- **`plan`** is worked out by the server, answers with an id, and says in words and in JSON what is made, changed and removed, with what each change means for people ("3 people lose Grafana"). Removing needs `--allow-remove`. A plan is good for an hour.
- **`apply`** takes the plan's id, does all of it in one transaction or nothing, and is refused if anything the plan read has changed. The audit log has an entry for each change, each naming the plan. A plan goes through `take_away` when any of its entries takes something away (`Event::takes_away`), and through `change` otherwise.
- **Secrets** are references: a variable's name or a file, read by the command and never by the server's machine. A plan says that a secret changes and not what it is.
- **Managed:** what a file sets is marked with the file's name. Changing it elsewhere works, warns, and shows up in the next plan. Taking something out of the file does not remove it by itself unless removal is allowed.
- `hallkeep check FILE` finds faults without a server: line, column, the nearest known name.
- Two files for one organization can each manage their part, and cannot both manage one object.

## Done when

An organization is exported, wiped and applied again, and the export is the same. 50 applies of one plan at once: one happens. A plan of organization A is not found by B. A long plan in the fast line does not keep an admin from ending a stolen key: 60 stolen keys apply plans of 0.3 s without a pause, and an admin who works by key ends one in under a second (in the trial for ticket 10 the answer was `database_busy` after 5 s). For example, a plan goes behind every single end.

## Result

**Built**

- *The file* is TOML, read and written by `crates/config`. Every setting is in one table, `shape.rs`: the reader takes its names from there, the JSON Schema is made of it (`docs/configuration-files/schema.json`, `hallkeep check --schema`), and `check --example` prints a file with each of them. The guide is [docs/configuration-files](../configuration-files/README.md).
- *`every_setting_of_the_api_is_in_a_file_or_left_out`* walks the API's description. For a setting that no file has, its message lists the places to add it in, one after the other.
- *Working out a plan* is one function in `core`, `plans::work_out`, without a database: what is there, and the file, make the steps, the words, who gains and loses which app, and what was looked at.
- *Applying* works it out again in the transaction. It is refused when the hash of anything it looked at differs, or when it would say something else than was agreed to. Each step then goes through the function of the store that the same change by itself goes through, so permission, the last owner and the rules are judged once and in one place. To that end the bodies of the single changes became methods of `Tx`.
- *Commands:* `export`, `plan`, `apply`, `check`, and `new-secret app|proxy`, which prints a good secret without a server, so that an agent can put it in place before the plan.
- *Whoever changes what a file sets* gets the header `Hallkeep-Warning`, which the command prints on standard error, or with `--json` as `warning` in its answer.
- *Whoever loses an app by a plan* is signed out of it, and the app is told, as when it is taken alone (11).
- *A command that fails after the server did the change* says so. With `--json` the error has `done`, each request that was done, and the `warning`. No command sends more than one change today; it is written where every request goes through, so one that does will say it too.

**Measured** in a release build with a Postgres of its own on the same machine, each once: 200 apps with roles and accesses, and 5000 people in 200 groups, a file of 258 KB that makes 11,804 entries in the log. The second column is with a database that answers 4 ms later.

| | at once | 4 ms later |
|---|---|---|
| `export` | 0.06 to 0.1 s | 0.2 to 0.3 s |
| `plan`, all of it new | 0.21 to 0.3 s | 0.6 s, once 1.2 s |
| `apply`, all of it new, about 200 trips to Postgres | 2.2 to 2.6 s | 2.6 to 3.7 s |
| `plan` when nothing or one title differs | 0.12 to 0.16 s | 0.3 s |
| `apply` that changes every app and a role in each | 0.9 to 1.6 s | 5.6 to 6.3 s |
| `apply` that takes 1000 people out of groups, who had opened 4980 apps by them | 2.1 s | 2.7 s |
| `apply` that takes a grant from each app, which ends 9900 admissions | 0.7 s | 0.9 s |
| `apply` that removes everything | 0.6 s | 0.8 s |

The first build made 3131 trips for the same, and was refused after 8 s with 2 ms more for each. Postgres also had chosen how to check new rows of the log when it was empty, and read all of it for each; a plan of more than 20 steps has it choose again.

The last three are with 11, and with 49,800 admissions: everybody had opened all their apps. Removing 200 apps one by one had become too slow with it (1308 trips, refused after 8 s with 4 ms more), so a plan removes them together. Ending 200 front checks in one plan makes some 1300 trips: 1 s at once, and refused as `plan_too_long` with 4 ms more.

*Files made to be slow*, of 1 MiB, from a key that may only read: 21,415 hosts 0.43 s (`plan_too_large`), 114,506 unknown names 0.13 s, one line with 349,518 entries 0.09 s. Before, two of them took 13 and 48 s and the third 9.6 GB. With 12 at once of each, 5 are answered and 7 are told `plans_busy`, and `/sign-in` takes 47 ms at most.

*Memory.* A file of 857 KB from a key that may only read, with 6500 roles of one app for all of 5000 people who are in 13 departments besides, took 3.6 GB: each person had a list of all that they were given, and each combination every role's name. Now a person is kept once for each of their groups, and what they can do is a bit for each role, looked at for one after the other. The same file takes the program to 80 MB (macOS, the whole test process), and is refused by now, since an app has at most 1000 roles. The program in its container with 2 GB, two organizations of 5000 and six keys: 42 files of the worst kinds I found and 360 bodies of 3 MiB, one round after the other, came to 598 MB at most, and it went on answering.

**Tested**

- For random organizations and files, against a model: export and plan is empty, a plan applied leaves nothing to plan, and the words fit what happened.
- 50 at once apply one plan, and 50 plans made from the same state: one is applied. Single changes beside a plan: none is lost.
- 60 stolen keys apply long plans without a pause, and an admin who works by key ends one of them, waiting for the plan under way and no other.
- Exported, emptied and applied again, the export is the same, over the API. The whole way with the command alone, with one front check, secrets from a variable and a file, and none of them in what is said, logged or kept.
- With all places for files taken by some who wait for the database: lists, a change, ending a key and signing in go on, in the same organization too.
- What a plan costs is counted in steps and bytes and not in seconds (`crates/config/tests/plans/size.rs`), and people are let in while as many files as can be are worked on.
- The program itself, with one thread that answers: between the last byte of a file and its answer others are answered. When the file is read on that thread instead, it is 1, in six runs; as it is, 127 and more, and with every processor taken by something else at least 47. The test asks for more than 10.
- The same for working out a plan, when it is made and when it is applied: 600 to 1000 are answered meanwhile, and 26 to 41 when that is done on the answering thread. How many are answered while a plan of the same kind has nothing to work out is the measure (33 to 63), and the test asks for more than twice that.
- What is kept for a file does not grow with the people times the roles (`what_is_kept_does_not_grow_by_people_times_roles`), and there is an end to it.
- Ten plans that take access away in different ways, two ways in of one person at once among them: who is signed out, and what the app is told. A sign-in that is under way while its way in goes. Two apps that go in one plan: each is told, and so is the other organization that had both.
- What other organizations lose and gain with an app or a role, and when their people sign in to it in another way, for random organizations that it is open to.
- By hand as an agent with the help and the guide alone: four apps, three groups, rules. What stopped me is mended: a fault for each usual wrong guess (`redirect_uris`, `group =`, `env =`, one address without a list), and notes for a new app that nobody can open or whose secret nobody knows.

**Decided here**

- *Who may:* planning takes the right to read, applying `change_organization` and what each step needs. A plan is for whoever applies it in the same organization, not only for its maker.
- *A plan makes room.* Among those that take something away it comes after every single change that does. After half a second it is given up for a waiting one (`database_busy`, nothing done), and after 8 s in any case (`plan_too_long`).
- *Each caller has 20 plans at most;* another takes the place of the oldest. What the file asked for is removed from the plan once it is applied.
- *Without `allow_remove`* a list in a file adds and never takes away, and the plan says what stays. What the file does not name any more stays the file's, so every plan lists it and it can be removed at any later time. `let_go` ends that: the thing stays, and no file sets it. (At first the file lost it with the next apply, and nothing could remove it afterwards.)
- *The secrets are sent when planning,* and only their hashes kept. One that is the same as before is no change.
- *An organization's short name* is not changed by a file. It says which one the file is for, and alone it marks nothing.
- *What a plan warns of beforehand* is one table, `api/src/plans/beforehand.rs`: whatever the help of the same change by itself warns of. Keys that do less because their maker loses a role are named too, and a shorter audit log counts as taking away.
- *`takes_away` is also true when an app cannot go on as before,* though nobody loses it: an address goes, refresh tokens or groups in the ID token stop, it is no longer told of sign-outs, PKCE is asked for, or its proxy may not send Hallkeep's headers any more (`stops_something` in `work_out.rs`). Such a plan goes in the line of those that take something away. The same change by itself does not, as before.
- *Notes come in the order of whom they concern:* other organizations first, then the file itself. What was forgotten for new apps (no access, no secret, no proxy key) is one note for all of them.
- *What a step does in other organizations* is said by `means_elsewhere` in `core/src/plans/work_out.rs`, which names every step, so a new one does not build until it is answered there. An app that goes, is turned off or loses a role takes something there; one that is turned on gives (`other_organizations_gain`); a new secret, address or front check changes how they sign in (`other_organizations_sign_in`). Groups, access, roles and rules reach the organization's own people only.
- *A file that asks for a shorter log* and may not have it is not `empty`, though its plan changes nothing.
- *Work has a limit.* A plan is worked on away from the threads that answer requests, for 4 s at most: 2 at once are made and 4 applied, one for each caller and each organization. A file is at most 1 MiB, and 100 faults are told.
- *What is kept has a limit too:* 128 MiB for one file, beside the file and the organization (`Effort::keep`). Whatever can grow by more than those two goes through it, and more is `plan_too_large`.
- *An app has at most 1000 roles* (`too_many_app_roles`), through the API, the command and a file. One that has more keeps them.
- *Whose doing it is:* in the line for files it is the key that counts, and not whose it is, so a stolen one does not hold up the same agent's new one. Someone who is signed in has one line for all their browsers. Whoever has a place there then waits in the lines of the store (10b) as any other caller does: a file and an export with those who read, an apply with the changes, or behind the single ends when it takes something away (`Caller::Applying`). Nobody comes to the places from one of those lines, so the two never wait for each other.
- *A plan that is shown and takes the database too long* is told `database_busy`. It was told to ask for less, and there is nothing less than one plan. One that is applied is told `plan_too_long` since the largest plan was mended (PR 61): another try takes as long, and a part of it does not. It is told to try once all the same, because a database that stood still for a moment looks the same.
- *A file is read only for those who are in their line,* five for each caller, and its JSON only in one of the few places. Another is told `plans_busy` before it is read, so a program that is still sending can see the connection close instead.
- *A front check that is ended by hand is no file's any more,* so one that is made again by hand stays when the file does not name it.
- *Removing an app waits for an organization that accepts it at that moment,* by a plan and by hand, and then tells it. Before, its yes could succeed with the app gone and nothing about that in its log. A yes that comes later finds no offer.
- *One plan takes away at most 1000* grants, places in groups, groups and roles in apps. Each holds a lock until the plan is done, so that nobody comes in by it meanwhile, and Postgres has some 6,400 for everybody unless it is set otherwise. They go one after the other inside the database, because someone with two ways in is out only with the second, and in the order in which a sign-in looks at them, so that the two do not wait for each other.
- *Plans of several organizations that have the same apps* hold the ways into all of them before they take the first, in one order (`hold_ways`). Before, two such plans could each wait for what the other had, until Postgres ended one and it was tried again: 34 times in 60 rounds with six apps, and never now. Whoever finds that the other took the same first looks again, and is told what is different (`plan_outdated`).
- *What a plan costs that takes people out of a group* is the apps those people opened (PR 61). 1000 people with 40 apps each took over 4 s in one statement and were never done. Now they take 1.6 s, and 2.4 s in an organization of 5000; with 100 apps each, 3.3 s, and 4 to 8 s in one of 5000, so that can still be `plan_too_long`.
- *A whole group goes in one statement,* which has 4 s. One of 5000 people who had each opened 40 apps took 3.4 s, so a larger one is `plan_too_long`, and the answer says to take out its people first. To do that inside the plan would not help: by the numbers above, one by one they take some 12 s, which is over the 8 s of a plan, and each holds a lock.
- *A plan that lost against another transaction is tried again,* also while someone waits for it. It answered `database_unavailable` then. For a waiting single end it still makes room (`database_busy`).
- *When it cannot be found out which file sets something,* the change is made all the same, without the warning.

**Left**

- **For 12, 13 and 17:** the walk fails for each setting you add, and says what to do. A route that changes what a file sets also goes into `pointed` in `api/src/plans.rs`; `whoever_changes_what_a_file_sets_is_told` fails until it does. Mail settings came with 13 and are left out.
- **For 17:** a key for named apps only, or one that only reads, has to be judged in `Work::step` as well, where the steps' permissions are. A change that waits for approval should be the plan as a whole. Turning on an app that is open to others gives access in those too: it is no `Effect`, but `There::Gain` in `Tells::elsewhere`. Count it wherever the gains of a plan count, for an approval as for what a key may do.
- What only the database knows, such as a host that another organization has, or whether an owner has the means that new rules ask for, is said when the plan is applied and not before.
- Five auditors' keys of one organization that plan without a pause keep its admin out of most plans, and 25 out of all of them: a place is for one of an organization at a time.
- Making a plan says `plan_too_large` when one question to the database takes over a second, also for a small file when it is the database that is slow. The two cannot be told apart there.
- **For 17:** ending a stolen key on another copy of the program, beside plans that take 14 s, failed in 4 of 8 tries.
- By reading only: a plan that gives access to several apps of another organization, while that one removes the same apps, may still wait for it crosswise. Postgres ends one of the two after a second, and it is tried again.
- Changing or removing hundreds of things in one plan is still a trip or more for each. With a database 4 ms away, a change to each of 200 apps with a role in them comes close to the 8 s. The refusal says to apply a part first.
