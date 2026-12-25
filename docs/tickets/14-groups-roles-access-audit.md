# 14. Groups, roles, access and the audit log, complete

**Outcome:** the questions "who can open this app, and why" and "what happened" have one answer each, through the API and the command.

**Read:** ADRs 0002, 0005, 0006; ticket 05's result.

**Owns:** `organization.rs` in `core`, `store`, `api` and `cli`; in `core`: `roles.rs`, `rules.rs`, `access.rs`, `audit.rs`, `record.rs`, `manage.rs`; in `store`: `home.rs`, `roles.rs`, `groups.rs`, `grants.rs`, `apps.rs`, `audit.rs`, `access.rs`, `manage.rs`; in `api`: `apps.rs`, `groups.rs`, `access.rs`, `log.rs`; in `cli`: `commands.rs`, `run.rs`, `shown.rs`; `signin/templates/apps.html`; in `hallkeep/tests`: `api.rs`, `cli.rs`, `parts/organization.rs`; refusals R17, R19, R21 as far as they are changed.

## Build

- **What 05 left:** changing the organization itself and its sign-in rules, an app's own roles and giving them, a group's outside id, an app's launch address (the apps page links to it; then take out "Not yet: it is saved, and nothing comes of it" where `launch_address` is described, in `api/src/apps.rs` and `cli/src/commands.rs`).
- **Who can open this app:** every person who can, and for each the grants that let them in. **What can this person open:** the same from the other side, groups included. Both also say who would be refused and for which reason, by asking the decision itself and never a second copy of it.
- **Roles inside Hallkeep:** owner, admin, helper (starts recoveries, reads), auditor (reads), member. What each may do is one table in the docs, made from the code.
- **Sign-in rules** of an organization: methods, second step, how long a session lasts and may idle. A change that would shut out the one making it, or every owner, is refused with the reason. Rules that nobody can meet are refused by `Rules::fault`; the database refuses them as well, also when something else of an organization that still has such rules is changed (0007), so whoever changes one of those mends its rules first. Changing the rules has an event of its own (`SignInRulesChanged`) that counts as taking something away, whichever way they change, so it goes through `take_away`.
- **Audit log:** filter by person, app, kind, time and reference; export as JSON lines; kept for a set time (a year unless changed), and what is older goes by itself.
- **Opening an app to another organization** is asked of that organization and takes effect when it says yes. Saying no and closing it again go through `take_away`; closing calls `tell_before_removal` before the row in `app_organizations` goes, because the sign-ins go with it. **A group's name means something only where it was made:** the admin of the other organization could name one `admins`. So an app never receives groups of an organization that does not own it, only its own roles, and which organization the person came through (06 leaves the groups out already).

## Done when

A property test holds "who can open this app" against `decide_access` for random organizations and they never differ. The walking tests cover each new route.
