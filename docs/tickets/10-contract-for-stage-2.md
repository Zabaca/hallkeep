# 10. What the tickets of stage 2 share

**Outcome:** tickets 10b to 17 can be built side by side without two of them changing the same line. The first wave is 10b, 11, 14 and 15; the second 12, 13, 16 and 17; then 18.

**Read:** the specs of 10b to 18, the results of 02 to 07 and 21, ADRs 0002, 0006, 0007.

**Owns:** everything, for as long as it takes. Nobody else builds meanwhile.

## Build

- **One migration for the stage,** with every table and column that 10b to 18 name: tries (R25), jobs, codes sent by email, recovery links, second steps not yet proven, mail settings, front checks, approvals, plans, which file manages an object, `version` on everything that a `PATCH` can change (the console saves by it, so a route without one does not pass the walking test), an app's launch address and its logout addresses. Each with its walls, its policies, and a row in the tests that walk them.
- **Types and traits in `core`** for each: the ids, the audit events, the permissions, and the trait through which a face asks the store. Signatures only where the ticket itself will write the body.
- **The dependencies,** added once and passed by `cargo deny`: `argon2`, `totp-rs`, `lettre`, and what files, MCP and the front check need. The crates `front-check`, `config` and `mcp`, empty, wired, and in the test of who may depend on whom.
- **One module for each ticket** in `store` and `api`, empty and already listed, so that nobody edits a shared list. Where a list has to be shared (`NEEDS`, `every_change`, the API's description), split it into a part for each ticket.
- **The limits on tries** (R25) are 10b's work. Here: their table, their trait in `core`, and a call at each place that needs one, which lets everything through until 10b writes the body.
- **The jobs' runner** is 11's work, and 13 sends mail with it. Here: its table and its trait.
- **The console's client** (`schema.ts`) is made from the API's description, so every ticket with a new route changes it. Say in `CLAUDE.md` that whoever merges second makes it again and does not merge it by hand.
- Look at the whole of stage 1 with fresh eyes, and put right what two tickets did in two ways.
- Left by the review of 03:
  - Rules of one organization that cannot be read or met (`methods: []`, `idle_minutes: 0`) stop a shared person from changing how they sign in anywhere, so they could not even remove a stolen passkey. Ask the usual rules in that organization's place, and refuse such rules when they are saved.
  - The source scan for `Acting::operator` stops reading a file at its first test module. Make it read all of each file, or better, let the types say it.
  - Beginning a session with the outside login of an organization the person has left answers `database_refused`. It needs a refusal of its own.

- **What takes something away goes first** (05b): ending a membership, taking a role or access, disabling someone and ending an agent (13, 14, 17, 34) go through `Store::take_away`, never through an ordinary change, and what signs someone in holds a session with `hold`. Make a test that walks the store's changes and fails for one that takes something away the ordinary way.

## Done when

`scripts/check` passes with the empty modules in place, every table is in the tests that walk the walls, and each of 10b to 18 can name the files that are its own: write that list into this ticket's Result, and into each spec's **Owns** where it differs.

## Result

**Built**

- *Migration 0007,* a part for each ticket: `tries`, `email_codes`, `first_steps`, `invitation_groups`, `mail_settings`, `app_offers`, `front_checks`, `front_sessions`, `plans`, `managed`, `approvals`, `key_apps`, `sign_in_steps`, and columns on what was there. Each table has its walls, its rights and its rows in the tests that walk them. `jobs`, `second_steps`, `invitations` and `refresh_tokens` were there since 02. A ticket that misses something adds a migration with its own number.
- *A module for each ticket* in `core`, `store`, `api` and `cli`, already listed: its trait, its failures, its routes, its commands, its share of the walk through the changes, and its part of the tests that walk the API (`hallkeep/tests/parts`). A command stands beside the others by itself.
- *The crates* `front-check`, `config` and `mcp`, empty and mounted. The jobs, the pages and the API get the key ring, and the jobs also the signing keys, the mailer and what may be asked of apps.
- *The audit log's kinds* for all of the stage, each with its sentence, and on an entry the key, the plan and the approval it was made with.
- *One call where several tickets would have met:* `may_try` wherever a stranger tries something, `keep_request` with where they come from and who is signed in, `tell_apps_of_ends` at the end of every change that takes something away and `tell_before_removal` before sign-ins themselves are removed, `waits` and `warning` before every change through the API.
- *An event for each end.* Whatever a ticket of the stage can end has a kind that counts as taking away, so no ticket has to change `core/src/audit.rs` for it: a front check ended, a new key or other networks for its proxy, mail settings removed, sign-in rules changed, an approval or an offer refused, a stolen refresh token, a new password and new recovery codes. A test in `audit.rs` lists them all.
- *The address of the connection* (`ConnectedFrom`) goes with each request beside where it comes from (`CameFrom`), as a type of its own. So 15 knows which proxy asks also when 10b believes that proxy about the visitor.
- *A job to tell an app holds all that it takes,* since a removed app has no rows left to look it up in. `delete_app` calls `tell_before_removal` before it removes anything.
- *The types of signed tokens* for 11 and 15, `logout+jwt` and `front-check+jwt`. None is taken for another.
- *The walk through the store's changes* (`store/src/changes.rs`): it makes each one, and fails when one that writes a taking away did not go through `take_away`, when the apps were not told of it or only after its sign-ins were removed, or when a change in the source is not among them, `change_in` included. Each ticket's share has organizations of its own. Broken by hand once for each of these: it failed.
- *From the review of 03:* rules that nobody can meet are refused by the database. Where they are there already, Hallkeep starts all the same, and they close their own organization only. For everything else the usual rule stands in for the broken one, and the others stay. The scan for `Acting::operator` reads all of each file but the bodies of test modules. A session begun with the outside login of an organization that the person left is refused as `NotAMember`.
- *The time limit for a broken line in CI* is ten minutes. The tests had grown to the four that it was, so lines that no test looks at counted as noticed. A line that runs into the limit now fails `scripts/mutants`; an endless loop is named in `.cargo/mutants.toml`. The last run before that had none.

**Lets everything through, or does nothing, until its ticket.** Each is marked in capitals where it is.

| Where | Until then | Ticket |
|---|---|---|
| `store/src/tries.rs` | every try is looked at | 10b |
| `store/src/waiting.rs` | one network can take all the places for waiting requests, and `network` stays empty | 10b |
| `hallkeep/src/proxies.rs` | no proxy is believed, so behind one everybody has one address | 10b |
| `store/src/jobs.rs`, `hallkeep/src/jobs.rs` | no job is taken | 11 |
| `store/src/tokens.rs` (`tell_apps_of_ends`, `tell_before_removal`), `hallkeep/src/jobs/sign_out.rs`, `outgoing.rs` | no app is told that someone signed out | 11 |
| `offline_access`, `outlasts_sign_out`, `tell_sign_out_address` of an app | saved and shown, and nothing comes of them | 11 |
| `hallkeep/src/jobs/recovery.rs` | no recovery is sent. The role `helper` can be given and only reads | 12 |
| `hallkeep/src/mail.rs`, `jobs/letters.rs` | no letter is sent | 13 |
| `launch_address` of an app | saved and shown, and the page of apps does not link to it | 14 |
| `api/src/plans.rs` (`warning`) | nobody is told that a file sets what they change | 16 |
| `api/src/approvals.rs` (`waits`) | an agent does at once whatever its role may | 17 |

**Whose files.** The list of each ticket is its **Owns**. Within a wave no file is in two of them. What more than one has to touch all the same:

- `docs/api/openapi.json` and `console/src/api/schema.ts` are made again (`CLAUDE.md`).
- `core/src/tries.rs`, `api/src/problem.rs` (`codes!`), `signin/src/steps.rs` and `remove_expired` in `store/src/signin.rs` have a section for each ticket that adds to them.
- `docs/refusals.md`: a row has one owner in each wave.

**Decided here**

- *Mail about how a person signs in goes only through the operator's server.* An organization's own server carries its invitations. Otherwise an admin could name a server of theirs and read the recovery links of someone who belongs to other organizations too.
- *An app behind a front check has an OpenID Connect connection like any other,* and the front check is what signs in to it. So there is one way to an app and one decision.
- *An app is told of a sign-out at `tell_sign_out_address`,* so that it is not taken for the address at which people sign out of Hallkeep.
- *Hashing passwords and checking six digits live in `keys`,* with `argon2`, `bcrypt` and `totp-rs`. `bcrypt` is only for hashes that 36 brings.
- *Six digits sent by email are sealed, not hashed:* whoever reads the table could try the million there are.
- The traits of 11 to 18 are empty. Each ticket gives its own the methods it needs.
- `deny.toml` allows the license `0BSD`, which asks for nothing (`quoted_printable`, by `lettre`).

- *Rules of which something cannot be read* shut their organization. For how its people change the way they sign in, what can be read counts, and the usual stands in for the rest. Where it cannot be known which sign-in was wanted (the methods cannot be read, or there is a rule that nobody knows), only a passkey is enough. Here the two aims pull against each other, and this is the safe side: someone who has no passkey cannot take a stolen one away until the rules can be read again or whoever runs the machine lets them in anew.
- *Rules that name no method* are rules that can be read, so the usual methods stand in, always with their second step.
- *Only `Store::take_away` can take a role or end a membership.* `take_role` and `end_membership` ask for the `TakingAway` that it alone hands out. `give_role` takes nothing away, and the walk refuses such a change in the fast line, so it asks for a `Judged`, which `Store::change` hands out too.

**Made one:** which page may send a form (`api`, `signin`), the cookie that a waiting request is found by (`oidc`, `console`), who holds the signing keys (`hallkeep`, `oidc`).

**Left**

- `oidc`, `console`, `signin` and `api` each have a few lines of their own that read and set cookies.
- What else takes something away on a `Tx`, such as `remove_group` or `delete_grant`, does not ask for a `TakingAway`. The walk sees it in `change`, `take_away` and `change_in`, and not where someone opens a transaction by `in_organization`, which waits in no line.
- An organization that has rules nobody can meet from before can have nothing else about it changed until its rules are mended: the database looks at the whole row. 14 has this in its spec.
- What only makes an app's settings narrower, such as one address less to send people back to, waits in line with the other changes. Turning the app off does not.
- `tell_before_removal` does not see the sign-ins of other organizations that an app is open to. 11 and 14 have this in their specs.
- What is only asked for, such as a passkey or a sign-in, never counts as a good try. 10b sets the limits so that an office with one address is not held up.
