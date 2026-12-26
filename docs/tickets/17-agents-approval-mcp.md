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

## Result of the first part: approval, narrower keys, ending an agent

MCP, and the transcript of a real agent, come with the second part (`17b-mcp`).

**What there is**

- A risky change by an agent is answered with `202`, or exit code 9, and a link. A person reads on that page what would happen, and says yes or no. What waits, why, and how it is lived with is in [docs/approval](../approval/README.md).
- Keys that only read, and keys for named apps; `key renew`; `key list` shows what each does now. `agent show` and `agent end`, with all that came of its keys.
- The audit log names the person that a key goes back to, and who allowed a change.
- A person makes the same risky changes with a sign-in from the last 15 minutes, and comes back to the change afterwards.

**Proven**

- 16 kinds of risky change, a plan with a hundred harmless lines among them: each waits, and a hash over the organization's rows is the same before and after. Refusal R26 in [refusals](../refusals.md) names the tests.
- Ten rounds of ending an agent while a key made two steps further on writes without a pause: nothing is saved after the answer.
- A plan on one copy of the program gives way to an end on another. Without the new look the same test fails.
- The page at 360 and 1440 px, light and dark, with axe and the keyboard.
- `scripts/check` all through. Of the mutants only those in the judging lines were tried here, by name; the full run is CI's.

**Decided here**

- *One judge, in the store, after the work and before it is saved* (`Tx::weigh`). It goes by what the change wrote in the log and by who lost a way into an app, not by the route. `Event::risk` names every kind of entry, so a new kind does not build until someone says whether it waits.
- *Waits beyond the ticket's list:* any key that changes something, accepting an app from another organization, turning an app on again that others have, taking an app or a role in it from other organizations' people, a shorter audit log, mail settings, an invitation as admin or owner. *Does not wait:* the role helper, redirect addresses, starting a recovery, ending a front check.
- *The sum of small ones* is counted for all agents of an organization together, over a day. A person is counted alone.
- *A single owner* is neither stuck nor wide open: whoever the key goes back to may say yes only when nobody else could, signed in from the last 15 minutes. With a second admin or owner who could, they cannot. They can always say no.
- *The yes makes the change,* in one transaction. The request is kept sealed and is made again as the agent, judged as it is then. Another result than the one shown is not saved, and is shown.
- *A new key's secret is given with the answer that it waits,* and does nothing until the yes. If it is lost, a person says no and the agent asks again.
- *No API and no command says yes.* Only the page does. No agent changes `agents_need_approval`, in either direction.
- *A key for named apps* is judged by what it writes: each entry has to be about one of them. What it reads is not narrowed.
- *Exports:* all agents of an organization have two places together, of the six there now are.
- *Turning `offline_access` off* ends the refresh tokens from before, also when it is turned on again.

**Left**

- **For 24:** a page to turn approval off, a list of agents, and who allowed a change in the console's log. Until then it takes the API.
- **For 12 and 13:** an agent that changes someone's address and then starts a recovery for them. Neither waits. Whether a recovery goes to an address that the person never showed to be theirs has to be looked at again when both are on main. 13 says for its new kinds of entry whether they wait: `Event::risk` does not build until then.
- Redirect addresses do not wait. An agent that may change an app can send its sign-ins to another address of its choice, and gets into that app as whoever signs in there.
- A look-up of a key takes 3 trips to the database where it took 5. Under heavy load that measured about 3.4 ms against 5 to 14; it was not measured on a quiet machine.
- Four tests that measure time failed once here with a load of 55 on the machine, and passed alone and in every later run: `a_caller_who_asks_too_much`, `others_are_answered_while_a_plan_is_worked_out`, `plans_do_not_keep_an_admin_from_ending_a_stolen_key`, `a_plan_that_loses_the_database_is_tried_again`.
