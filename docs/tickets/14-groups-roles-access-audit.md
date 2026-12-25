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

## Result

**Built**

- *The organization and its rules:* `GET` and `PATCH` on the organization and on `rules`. They share one version. Rules that nobody can meet, that the session of whoever makes them does not meet, or that no owner has the means for are refused with the reason and what to do first.
- *Roles inside Hallkeep* are given and taken with `people/{person}/roles`. What each may do is `docs/roles.md`, made from `core/src/roles.rs`; a test fails when it is not what the code allows.
- *A key never does more than whoever made it may now* (ADR 0006). It is judged at each request, and again in the transaction of each change and right before that is saved. Taking a role answers with the keys that do less, and `person take-role` lists them.
- *An app's own roles:* list, add, change and remove, and access is given with one. Removing a role removes the access given with it, in every organization the app is open to, and those that lost some are told in their log.
- *Who can open this app* (`apps/{app}/people`) and *what can this person open* (`people/{person}/apps`), each with the access it comes through or the reason why not. Both call `judge_opening`, which is `decide_access` asked with a session in which everything was just proven. The query only fetches rows; it leaves nobody out for a reason of its own.
- *Opening an app to another organization:* offer, accept, refuse, close, and give up from the other side. Both logs tell it. The other side is named there only as "The other organization", without who it was. After a no the one that offered knows only the id it had. Turning the app off is in the log of each organization where someone was given access; what else was changed with it is not. That, removing a role and removing the app take as many trips to the database for thousands of organizations as for two.
- *The audit log* filters by reference too, and `audit-log/export` streams it as JSON lines, 1000 entries read at a time. Before each thousand is sent it is asked again whether the caller may read the log. When not, or when it goes wrong in the middle, the connection is cut, and the command then removes its file. A person or an agent can have 2 at once, an organization 4, and one copy of the program 16 (`too_many_exports`). Old entries go by themselves within the hour.
- *Groups* can be changed, with an outside id. The apps page links to an app's launch address.
- *The command* has all of it: `organization`, `rules`, `app-role`, `offer`, `app opened-to|close|from-others|give-up`, `access who|what`, `access grant --role`, `group change`, `person give-role|take-role`, `audit --reference|--export`.
- *Migration 0010:* an id for an offer, what the two sides of an opened app are called, the right to give one up, the log's time, whom a key goes back to (`keys.goes_back_to`), and when a membership last ended. Keys that agents made before it are ended, since whom they go back to was not written down. Its two updates have `NO FORCE` around them, or they would do nothing for a login that is no superuser. A test looks through each migration's text for a change that lacks it.

**Measured** with 5000 people, 200 groups and 300 apps, in a debug build on a busy machine, each once: a page of who can open an app 44 ms, only those who can 39 ms, the three who cannot, at the very end, 133 ms, one person by name 15 ms; the apps of one person 13 ms. At a load of 44 the first of these took 1.7 s, so the test does not look at the clock: Postgres gives up on a list whose query takes a second, and with the query made slow by hand the test failed.

An app that 3000 organizations gave access to, with a role of it, in a debug build:

| For each trip to Postgres, more by | Turning it off | Removing the role | Removing it |
|---|---|---|---|
| 0 ms | 0.50 s | 0.48 s | 0.44 s |
| 2 ms | 0.59 s | 0.51 s | 0.57 s |
| 10 ms | 1.01 s | 0.81 s | 0.76 s |

Before, with several trips for each organization, all three were given up at 2 ms, and the app stayed on. The test counts the trips, for 2 and for 1000 organizations.

**Tested**

- `core`: for random rows, what `judge_opening` says is what the decision says. `store`: the same through the database, from both sides, for four random installations, with every reason but `disabled` among the answers.
- Every pair of roles, for giving, taking, ending a membership and making a key, about others and oneself. Twelve rounds of twelve changes at once from two stores: one owner was always left.
- An offer taken back while it is accepted, 25 times: it always ended closed.
- `nothing_is_saved_by_someone_after_the_answer_that_they_ended` failed now and then on a busy machine, by the test's own doing. Its nine cases share a thread, and the first to finish froze the others while its database was dropped. And what let the change go on waited for half a second, which could be over before the case that was to end something had looked. Now the databases are dropped when all are done, and the change goes on only when the end waits for it or was answered. On a Postgres of its own with 3 CPUs, six at once, with other databases made and dropped beside them, it failed in none of 260 runs, and in 5 of 100 as it was with the nine together.
- `.cargo/mutants.toml` skips one broken line, with which removing old entries of the log would never end.
- Every route as organization B on the ids of A, and every change in the walk through the changes, which also asks for its entry in the log of its organization.
- An export of 60,000 entries is cut when its key ends, the role is taken, the rules ask for more or the membership ends, also with a key that the person made.
- 360 exports of 60,000 entries that nobody reads, with six keys: 4 begin, and the program grows from 20 to 33 MB (before, 31 to 428 with all of them).

**Decided here**

- *An organization is offered an app by its id,* which someone there has to pass on. An id that does not exist is told as such. Its name is told only once it has said yes, and stays the one from then.
- *Offers have bounds.* 10 of one organization and 100 in all can wait at another (`too_many_offers`). A no is for the organization that offered, not for the one app: its other offers there are refused with it, and it can offer nothing there for a day (`offer_refused_lately`, which says from when). Otherwise ten organizations could fill another's list and fill it again after each no. So whoever wants one app of several accepts it first. The day is looked up in the log of the one that offered, which it cannot change; taking an offer back clears nothing, and nobody can shorten it, also not whoever refused.
- *An organization's short name is public,* so one that is in use is answered with `name_taken`; its title is not told (ADR 0002).
- *What the lists do not tell:* that a person is disabled in the whole installation, or how they sign in. That is the operator's or their own (ADR 0002), so a disabled person is listed as if they were not.
- *A change of the rules asks two things.* The session it is made with has to meet them, and unless an owner makes it that way, one owner who is not disabled needs the means: a passkey, or a password or a proven address, with a second step where one is asked for. An outside login counts for nobody until 44. A key has no session, so for a key only the second is asked. Without any owner there is none to shut out.
- *The last owner is one who can get in.* An owner who stays counts when they have the means as above, or when it is they who take the role. While the rules are broken every owner who is not disabled counts.
- *Who can open what is read at one moment,* so it never says what was true at none.
- *Whoever comes back does not find their old keys.* They were made with what the person had before, and nothing of that comes back.
- *Ending a key does not end those made with it,* because an agent changes its own key that way. They go back to the same person, and end with them. Of the agents between only the last is asked.
- *Rules of which something cannot be read* are replaced whole or not at all. They do not stop other settings from being changed; rules that nobody can meet do (`rules_first`).
- *The log is kept from 30 to 3660 days.* New organizations begin with 365, and those that are there keep what they had. An admin may lengthen it; only an owner shortens it (`log_shortened_by_owner`), since that removes what is older for good.
- *The own organization is one of those an app is open to.* Closing the app to it is allowed, and giving access then says `not_open_here`.
- *A short name that several opened apps share* is refused with `several_apps`; an app of one's own goes first.

**Left**

- Which organization someone came through is told to the app by 11, in the claim `organization`. `offer_app` says so already.
- Changing an app's redirect addresses with a list that leaves out the one of its front check drops that one, and nothing says so (15 asks for it). Nobody gets in by it: the app lets nobody sign in until the address is back. It fits 15b, whose files it needs.
- That the apps are told of sign-ins in *other* organizations rests on 11, and no test here sees it. Closing, giving up and removing an app call `tell_before_removal`, before anything is gone. Turning an app off does not, and 11 has a trigger on `apps` for it. That leaves removing a role: `tell_apps_of_ends` is called at the end of `take_away` in the owner's organization alone. **For 11:** the others are gone through in `record_in_others` (migration 0010), which runs in the scope of each after the access there is gone, so `PERFORM hallkeep.end_admissions_without_access();` after its `INSERT`, with `confirm_before_ends` before the call in `record_there`, looks like all that is missing (read in 11's branch, not tried). Not from Rust for each, or an app that thousands use cannot be turned off. That function takes a lock for each organization, though, and Postgres has room for some thousands of locks in all: here, one lock for the app would do.
- Turning an app on again is not in the log of the other organizations. `apps-from-others` shows whether it is on.
- How many people a change of the rules would shut out is not told (24 shows it).
- An export that nobody reads gives its place to another after two minutes. What was sent of it stays in memory until its connection closes, which is 10b's: a connection whose answer nobody takes ends after a minute.
- The list of keys shows the role of the agent, and not that a key does less because of its maker. 17 shows it.
- Ending a membership gives the keys that do nothing any more, and no route ends one yet (13).
- A step-up in the middle of an export replaces the session, so the export is cut.
- `last_owner` and `rules_shut_out_owners` let an admin learn a little about the owners: whether another one can act, and whether one has what the rules ask for. In the same way `key_maker_gone` for a key of someone who still belongs here shows whoever holds the key that they are disabled.
- The command that makes a second organization is 13's, so the test of the command makes one in the database.
