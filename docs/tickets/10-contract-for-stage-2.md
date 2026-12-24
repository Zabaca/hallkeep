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
