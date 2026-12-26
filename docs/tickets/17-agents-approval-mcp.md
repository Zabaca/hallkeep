# 17. Agents: keys, approval, MCP

**Outcome:** an agent can run an organization's logins, everyone can see what it did, and it cannot be talked into handing over the keys.

**Read:** ADR 0006; the Model Context Protocol's authorization specification, as it stands today.

**Owns:** `crates/mcp`; `approvals.rs` in `core`, `store`, `api` and `cli`; `keys.rs` in `store` and `api`; `roles.rs` in `core`, `manage.rs` in `store`, `route.rs` in `api`, the commands for keys in `cli/src/commands.rs` and `run.rs`; `crates/hallkeep/tests/parts/approvals.rs`; refusal R26. Whether a change waits is asked from `waits` in `api/src/approvals.rs`, which every change passes. That it is made only when it may is held in the store.

## Build

- **Approval:** a risky change by an agent (making an owner or an admin, a key with such a role, changing the sign-in rules, adding an outside login, opening an app to another organization, removing more than ten people's access) waits. The answer is not an error: it says that it waits, for whom, and where to look. A person with the right role says yes or no (a no goes through `take_away`) at a page that shows the change in plain words, after a fresh sign-in. It is judged again when it happens, and what waits ends after a day. No agent says yes, turns this off, or changes what counts as risky.
- **MCP over HTTP,** signed in to through Hallkeep itself by its own OIDC, and **over stdio** with `hallkeep mcp` and a key. Both do no more than the key or the person may.
- **Tools, few and shaped as jobs:** what is here, add an app, who can use this, give or end access, invite someone, explain this sign-in (18), plan, apply, offboard (34), search the audit log. Each says what it will do, takes names as well as ids, and answers with what to do next. What changes something is marked so.
- **Text that others wrote** (names, addresses, an app's messages) comes back marked as data, with its length cut and its control characters taken out. A test puts instructions in each such field.
- **Which agent did it,** and on whose word: the audit log names the agent, the person its key goes back to, and the one who approved.
- A key can be made narrower than its role: read only, or named apps.
- **Ending an agent** ends all its keys and shows what those keys made (other keys above all), to be ended with it in one go. What a key does when its maker leaves or loses their role is done (14, ADR 0006): it never does more than they may, and whoever takes the role is told which keys do less. `Tx::keys_lowered` in `store/src/roles.rs` finds them. What is left here is to show in the list of keys what each does now, beside the role of its agent, and to end or renew them from there. A key that a key made goes back to the person of that one (`goes_back_to`), and does no more than the agent whose key made it, but not than the agents before that one.

- **What 14 left for this one.** Ending an agent goes through `take_away` and holds against a change under way by a key that one of its keys made: today that agent is not held, and in 29 of 30 rounds something was saved after the end (by SQL, since nothing ends an agent yet). It already stops every key made with one of its keys, because 14 asks the agent too and not only the person behind it, and that stays. A look-up of a key asks about its maker in several round trips (1 ms became 3): fewer win most of it back. One admin with one agent can take all four places for exports of the organization.
- **What 16 left for this one.** A plan's gains, those in other organizations too (`other_organizations_gain`), count for approval as single changes do. An end by hand on another copy of the program beside very slow plans (14 s) can fail: 4 of 8 tries, since a plan gives way only on its own copy. Refresh tokens given before `offline_access` was turned off work again when it is turned on again: turning it off should end them. The log of an organization that an app is open to says that the app was turned off, and not that it is on again.
- **What 12 left for this one.** The same risky changes made by a person take a sign-in from the last 15 minutes, as `/ways-in` does: today an admin's browser that was left open for hours can change the rules from two steps to one. Whoever has to sign in again comes back to the change they were making. What stands in for a second person (an approval, a recovery) never comes from the same person, nor from a key that goes back to them: 12 does this for recoveries (`own_recovery`), and approvals ask the same question in the same place. `end_keys` goes by whom a key goes back to (`goes_back_to`) and no longer by the agent: ending a person's keys must not end those that an agent of theirs made with somebody else's.

## Done when

A real agent with only the public docs and a key connects an app and is stopped at making an admin, and the transcript is kept in the result. The official MCP inspector finds no fault.
