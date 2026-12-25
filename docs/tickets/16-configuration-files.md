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

**Measured** in a release build with a Postgres of its own on the same machine, each once: 200 apps with roles and accesses, and 5000 people in 200 groups, a file of 258 KB that makes 11,804 entries in the log. The second column is with a database that answers 4 ms later.

| | at once | 4 ms later |
|---|---|---|
| `export` | 0.06 to 0.08 s | 0.2 s |
| `plan`, all of it new | 0.21 to 0.25 s | 0.6 s |
| `apply`, all of it new, about 200 trips to Postgres | 2.2 to 2.6 s | 2.6 to 3.1 s |
| `plan` when nothing or one title differs | 0.12 to 0.16 s | 0.3 s |
| `apply` that changes every app and a role in each | 1.4 s | 5.6 to 6.2 s |
| `apply` that removes everything | 0.9 to 2 s | 6.3 to 6.9 s |

The first build made 3131 trips for the same, and was refused after 8 s with 2 ms more for each. Postgres also had chosen how to check new rows of the log when it was empty, and read all of it for each; a plan of more than 20 steps has it choose again.

*Files made to be slow*, of 1 MiB, from a key that may only read: 21,415 hosts 0.43 s (`plan_too_large`), 114,506 unknown names 0.13 s, one line with 349,518 entries 0.09 s. Before, two of them took 13 and 48 s and the third 9.6 GB. With 12 at once of each, 5 are answered and 7 are told `plans_busy`, and `/sign-in` takes 47 ms at most.

**Tested**

- For random organizations and files, against a model: export and plan is empty, a plan applied leaves nothing to plan, and the words fit what happened.
- 50 at once apply one plan, and 50 plans made from the same state: one is applied. Single changes beside a plan: none is lost.
- 60 stolen keys apply long plans without a pause, and an admin who works by key ends one of them, waiting for the plan under way and no other.
- Exported, emptied and applied again, the export is the same, over the API. The whole way with the command alone, with one front check, secrets from a variable and a file, and none of them in what is said, logged or kept.
- What a plan costs is counted in steps and bytes and not in seconds (`crates/config/tests/plans/size.rs`), and people are let in while as many files as can be are worked on.
- What other organizations lose with an app or a role, for random organizations that it is open to.
- By hand as an agent with the help and the guide alone: four apps, three groups, rules. What stopped me is mended: a fault for each usual wrong guess (`redirect_uris`, `group =`, `env =`, one address without a list), and notes for a new app that nobody can open or whose secret nobody knows.

**Decided here**

- *Who may:* planning takes the right to read, applying `change_organization` and what each step needs. A plan is for whoever applies it in the same organization, not only for its maker.
- *A plan makes room.* Among those that take something away it comes after every single change that does. After half a second it is given up for a waiting one (`database_busy`, nothing done), and after 8 s in any case (`plan_too_long`).
- *Each caller has 20 plans at most;* another takes the place of the oldest. What the file asked for is removed from the plan once it is applied.
- *Without `allow_remove`* a list in a file adds and never takes away, and the plan says what stays. What the file does not name any more stays the file's, so every plan lists it and it can be removed at any later time. `let_go` ends that: the thing stays, and no file sets it. (At first the file lost it with the next apply, and nothing could remove it afterwards.)
- *The secrets are sent when planning,* and only their hashes kept. One that is the same as before is no change.
- *An organization's short name* is not changed by a file. It says which one the file is for, and alone it marks nothing.
- *What a plan warns of beforehand* is one table, `api/src/plans/beforehand.rs`: whatever the help of the same change by itself warns of. Keys that do less because their maker loses a role are named too, and a shorter audit log counts as taking away.
- *Work has a limit.* A plan is worked on away from the threads that answer requests, for 4 s at most: 2 at once are made and 4 applied, one for each caller and each organization. A file is at most 1 MiB, and 100 faults are told.
- *When it cannot be found out which file sets something,* the change is made all the same, without the warning.

**Left**

- **For 12, 13 and 17:** the walk fails for each setting you add, and says what to do. A route that changes what a file sets also goes into `pointed` in `api/src/plans.rs`; `whoever_changes_what_a_file_sets_is_told` fails until it does. Mail is not in a file yet, since there is nothing to set.
- **For 17:** a key for named apps only, or one that only reads, has to be judged in `Work::step` as well, where the steps' permissions are. A change that waits for approval should be the plan as a whole.
- **For 11:** `Work::taking` in `store/src/plans.rs` calls what your branch gives an `Ended`; collect them there and end once, after the last step.
- What only the database knows, such as a host that another organization has, or whether an owner has the means that new rules ask for, is said when the plan is applied and not before.
- Changing or removing hundreds of things in one plan is still a trip or more for each. With a database 4 ms away, 200 apps with everything in them come close to the 8 s. The refusal says to apply a part first.
