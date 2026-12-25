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
