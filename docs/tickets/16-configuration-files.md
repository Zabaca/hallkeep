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
- *Whoever changes what a file sets* gets the header `Hallkeep-Warning`, which the command prints on standard error.

**Measured** in a release build with a Postgres of its own on the same machine, each once: 200 apps with two roles and three or four accesses each, and 51 groups with 5000 people in some 12,000 places, a file of 325 KB.

| | |
|---|---|
| `check` | 0.07 s |
| `export` | 0.1 s |
| `plan`, all of it new | 0.4 s |
| `apply`, all of it new, 13,000 entries in the log | 4.4 to 4.9 s |
| `plan` when nothing or one title differs | 0.2 s |
| `apply` of one title | 0.2 s |
| `apply` that removes everything | 0.9 s |

Before it was measured, a first plan of that size was refused after 8 s. Postgres had chosen how to check new rows of the log when it was empty, and read all of it for each. A plan of more than 20 steps now has it choose again.

**Tested**

- For random organizations and files, against a model: export and plan is empty, a plan applied leaves nothing to plan, and the words fit what happened.
- 50 at once apply one plan, and 50 plans made from the same state: one is applied. Single changes beside a plan: none is lost.
- 60 stolen keys apply long plans without a pause, and an admin who works by key ends one of them, waiting for the plan under way and no other.
- Exported, emptied and applied again, the export is the same, over the API. The whole way with the command alone, with one front check, secrets from a variable and a file, and none of them in what is said, logged or kept.
- By hand as an agent with the help and the guide alone: four apps, three groups, rules. What stopped me is mended: a fault for each usual wrong guess (`redirect_uris`, `group =`, `env =`, one address without a list), and notes for a new app that nobody can open or whose secret nobody knows.

**Decided here**

- *Who may:* planning takes the right to read, applying `change_organization` and what each step needs. A plan is for whoever applies it in the same organization, not only for its maker.
- *A plan makes room.* Among those that take something away it comes after every single change that does. After half a second it is given up for a waiting one (`database_busy`, nothing done), and after 8 s in any case (`plan_too_long`).
- *Each caller has 20 plans at most;* another takes the place of the oldest. What the file asked for is removed from the plan once it is applied.
- *Without `allow_remove`* a list in a file adds and never takes away, and the plan says what stays. What the file does not name any more is no longer set by it.
- *The secrets are sent when planning,* and only their hashes kept. One that is the same as before is no change.
- *An organization's short name* is not changed by a file. It says which one the file is for.
- *That something is marked cannot be asked for* without an answer about the change, so a failing question about files stops no change; it is logged.

**Left**

- **For 12, 13 and 17:** the walk fails for each setting you add, and says what to do. A route that changes what a file sets also goes into `pointed` in `api/src/plans.rs`; `whoever_changes_what_a_file_sets_is_told` fails until it does. Mail is not in a file yet, since there is nothing to set.
- **For 17:** a key for named apps only, or one that only reads, has to be judged in `Work::step` as well, where the steps' permissions are. A change that waits for approval should be the plan as a whole.
- **For 11:** `Work::taking` in `store/src/plans.rs` calls what your branch gives an `Ended`; collect them there and end once, after the last step.
- What only the database knows, such as a host that another organization has, or whether an owner has the means that new rules ask for, is said when the plan is applied and not before.
- An apply of 200 new apps is some 2400 trips to Postgres. With 1 ms for each more that is 7 s, close to the 8. The log's entries, 900 of these trips, could be written at the end in one.
- Plans that nobody applied stay after their hour, 20 for each caller, until that caller makes more. Nothing removes them with the other old rows yet.
