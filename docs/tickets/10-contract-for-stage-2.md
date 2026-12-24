# 10. What the tickets of stage 2 share

**Outcome:** tickets 11 to 17 can be built side by side without two of them changing the same line.

**Read:** the specs of 11 to 18, the results of 02 to 07, ADRs 0002, 0006, 0007.

**Owns:** everything, for as long as it takes. Nobody else builds meanwhile.

## Build

- **One migration for the stage,** with every table and column that 11 to 18 name: tries (R25), codes sent by email, recovery links, second steps not yet proven, mail settings, front checks, approvals, plans, which file manages an object, `version` on everything that a `PATCH` can change (the console saves by it, so a route without one does not pass the walking test), an app's launch address and its logout addresses. Each with its walls, its policies, and a row in the tests that walk them.
- **Types and traits in `core`** for each: the ids, the audit events, the permissions, and the trait through which a face asks the store. Signatures only where the ticket itself will write the body.
- **The dependencies,** added once and passed by `cargo deny`: `argon2`, `totp-rs`, `lettre`, and what files, MCP and the front check need. The crates `front-check`, `config` and `mcp`, empty, wired, and in the test of who may depend on whom.
- **One module for each ticket** in `store` and `api`, empty and already listed, so that nobody edits a shared list. Where a list has to be shared (`NEEDS`, `every_change`, the API's description), split it into a part for each ticket.
- **Limits on tries** (R25), because three tickets need the same one: counted in the database, by what is tried (a person, an address, a key's hash) and by where it comes from, and the same whether the person exists or not. A delay that grows, never a lock that lets a stranger shut someone out. A passkey is not held back by failed passwords. A flood of refusals does not flood the audit log: they are counted into one entry. Also what a stranger can make without signing in: rows for a passkey's first step (4000 in 5 s today), views of the no access page, unknown API keys. And a ceiling on open connections, with a time limit for one that says nothing, so that 120 idle ones do not keep everyone out, and one for an answer that nobody reads. Limits hold over all copies of the program, and a new key's first burst is the size it says.
- Look at the whole of stage 1 with fresh eyes, and put right what two tickets did in two ways.
- Left by the review of 03:
  - Rules of one organization that cannot be read or met (`methods: []`, `idle_minutes: 0`) stop a shared person from changing how they sign in anywhere, so they could not even remove a stolen passkey. Ask the usual rules in that organization's place, and refuse such rules when they are saved.
  - The source scan for `Acting::operator` stops reading a file at its first test module. Make it read all of each file, or better, let the types say it.
  - Beginning a session with the outside login of an organization the person has left answers `database_refused`. It needs a refusal of its own.

- **What takes something away goes first** (05b): ending a membership, taking a role or access, disabling someone and ending an agent (13, 14, 17, 34) go through `Store::take_away`, never through an ordinary change, and what signs someone in holds a session with `hold`. Make a test that walks the store's changes and fails for one that takes something away the ordinary way.

- **From the review of 06:**
  - One machine without cookies filled all 20,000 places for waiting sign-ins in 34 seconds, and then nobody could begin to sign in to any app for up to 70 minutes. The limits on tries (R25) hold here too: a share for each network, only what has not expired counts, and people who are signed in or already waiting are never turned away. Done when one machine, trying for as long as it likes, keeps nobody else out.
  - A request that says something it cannot mean is refused, not passed over: `"essential": "true"` as text, `claims` whose `id_token` is a list or text, an unknown `prompt` (`wanted.rs`).
  - A browser with very many request cookies is told to drop a few at a time, not all in one answer (`authorize.rs`).
  - A public app that is sent a secret gets the same answer as an unknown one (`token.rs`).

- **From the review of 05b:**
  - Made-up keys need no key at all and delay an admin who wants to end a stolen one: 2 s with 2000 requests at once, 20 s with 30,000. Sessions are looked up before keys nobody knows, and unknown keys are limited by where they come from (R25). Done when an admin's end stays under a second with 30,000.
  - Someone with 190 stolen admin keys makes new ones as fast as an owner makes room under the limit of 200. An owner can end every key of a person, or of the organization, in one step that no new key slips past (17 gives it a face).
  - Whoever opens an app in the moment it is removed gets `Error::Reference` from `issue_code`: say what happened, on a page.

## Done when

`scripts/check` passes with the empty modules in place, R25 has its tests (50 tries at once, over two copies of the program), and each of 11 to 18 can name the files that are its own.
