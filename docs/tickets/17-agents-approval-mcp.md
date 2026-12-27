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

MCP is the second part, with a Result of its own below.

**What there is**

- A risky change by an agent is answered with `202`, or exit code 9, and a link. A person reads on that page what would happen, and says yes or no. What waits, why, and how it is lived with is in [docs/approval](../approval/README.md).
- Keys that only read, and keys for named apps; `key renew`; `key list` shows what each does now. `agent show` and `agent end`, with all that came of its keys.
- The audit log names the person that a key goes back to, and who allowed a change.
- A person makes the same risky changes with a sign-in from the last 15 minutes, and comes back to the change afterwards.

**Proven**

- 26 kinds of risky change, a plan with a hundred harmless lines among them: each waits, and a hash over the organization's rows is the same before and after. Refusal R26 in [refusals](../refusals.md) names the tests.
- Ten rounds of ending an agent while a key made two steps further on writes without a pause: nothing is saved after the answer.
- A plan on one copy of the program gives way to an end on another. Without the new look the same test fails.
- The page at 360 and 1440 px, light and dark, with axe and the keyboard.
- `scripts/check` all through. Of the mutants only those in the judging lines were tried here, by name; the full run is CI's.

**Decided here**

- *One judge, in the store, after the work and before it is saved* (`Tx::weigh`). It goes by what the change wrote in the log and by who lost a way into an app, not by the route. `Event::risk` names every kind of entry, so a new kind does not build until someone says whether it waits.
- *Waits beyond the ticket's list:* any key that changes something, accepting an app from another organization, turning an app on again that others have, taking an app or a role in it from other organizations' people, a shorter audit log, mail settings, an invitation as admin or owner, taking the role of an owner or an admin from one person, someone's address and a recovery for them (12 brings the recovery).
- *An app's addresses:* a redirect address or a front check on a host that the app did not have waits as soon as anybody was given the app. That somebody was given it is kept with the app (`given_at`), or an agent could take the app from its few people, move it and give it back. The address that it opens at from the list of apps (`launch_address`) counts like the others: nobody arrives there signed in, but whoever clicks trusts the page. A host that the app has by another of its settings is none that is new. Another secret, another proxy key, only new addresses on a known host, and the end of a front check wait when more than ten people have the app or another organization does; that is counted per app and not over a day.
- *Does not wait:* the role helper; a sign-out address, because nobody arrives there with anything that opens the app; a new secret for an app of ten people or fewer, because whoever is handed it can sign nobody in without an address of the app. The answer says that nobody can sign in until the app has it.
- *What a thing is called* proves nothing (`Event::names`, `Tx::known`, and `is` in the words): the page says where an app led before the change, how many people have it, a person's address, and the names within 30 days with who changed them, always the first of them. A test goes through every kind of log entry that names something. What had another name comes first. Of many apps with nothing to tell there is one line, with the list folded. Of more than 200 apps, roles and groups, or of one renamed a thousand times, it says that it does not tell all.
- *Who a person is,* since a name and an address say nothing of whoever came by a link: since when they belong here, who invited them, whether the agent had the link, whether they ever showed that the address is theirs, and who is here too or left lately with the same name or address. Names are compared as they are read (`as_read`, migration 0039), here, in the list of requests for access and where a tool is given a name: with 100,000 people 70 ms for an approval and 4 ms for a name, where it was 0.3 s for each. Whoever gets a role, was invited by an agent or never showed that the address is theirs has a line of their own that is always open. Only others are put together.
- *An agent is handed no link that lets somebody in* (the lead's decision): it invites at once, and the link stays with nobody until a person makes a new one or allows the agent to have it (`hand_me_the_link`). A person with a key is an agent here too.
- *A yes to what can no longer be done* says why in words for a person, and ends it. What fails for a moment still waits.
- *A file that is applied again and again* waits once for each agent and file name, and the last plan is the one that waits. One that has become outdated, was applied without the yes, or changes nothing in its next plan, waits no longer. Any other request asked for again leaves the first as it is.
- *The words for settings* are in `crates/api/src/settings.rs`, for 24 as well. The sentences of a plan keep the names that the file has for whoever reads the plan, and are in these words on the page of an approval.
- *The sum of small ones* is counted for all agents of an organization together, over a day. A person is counted alone.
- *Whoever the key goes back to may say yes,* signed in from the last 15 minutes and as far as their role goes, also with others there (the lead's decision). So a single owner is not stuck, and no agent is let through without a person.
- *The log says what was asked for and about whom* ("asked to make Ana Duarte an admin"), by the gravest part of it, with the person, the app or the agent as things of their own in the entry. An entry from before has only the word for the reason.
- *What is done already* waits no longer: when somebody did by hand what an agent asked for, a yes finds nothing to do. The request is outdated then with `done_already`, and `done_by` when the log says it of one alone, on its page, in the API, in the command and in `what_is_here`; the agent is not told no. It is found out when somebody says yes, and not before. What was done and undone again is not done: how things are now decides, and the request is outdated without `done_already`. A file is worked out again, and is done when nothing of it is left to do; what it asks for is kept until that is told. What is left of a request and needs nobody's yes is over too, without `done_already`, and the agent does it by itself.
- *Nobody answers what is about themselves* (`Asked::about`), neither with a yes nor with a no, as long as somebody else who can is there and not disabled. An admin can still end an agent by hand, and with it all that it asked for: the page then says who it was and leads to doing it by hand, `what_is_here` says it under what waits, and the API has it as `stopped_by`, for the console's home (24). An agent of theirs that is ended waits for nobody.
- *The yes makes the change,* in one transaction. The request is kept sealed and is made again as the agent, judged as it is then. Another result than the one shown is not saved, and is shown.
- *A new key's secret is given with the answer that it waits,* and does nothing until the yes. So is the link of an invitation, when the agent asks for it. If it is lost, a person says no and the agent asks again.
- *No API and no command says yes.* Only the page does. No agent changes `agents_need_approval`, in either direction.
- *A key for named apps* is judged by what it writes: each entry has to be about one of them. What it reads is not narrowed.
- *Somebody leaves:* what their agents asked for and still waits is over, also when they come back. What they said yes to was done in that moment, so nothing of it is open, and it stays as anything that they did themselves. The report names the agents whose keys stop, and what those had asked for (`requests`).
- *Giving a person access does not wait,* whichever way: by itself, to a group, or by putting somebody into a group that has it. So an agent may answer somebody who asked for access (25b) without a yes too: the answer gives nothing that it could not give by the other ways. Nobody answers for themselves, and that goes for whoever would say yes to an agent as well (`Tx::is_on_the_word_of`).
- *Exports:* all agents of an organization have two places together, of the six there now are.
- *Turning `offline_access` off* ends the refresh tokens from before, also when it is turned on again.
- *The list of agents* (`GET .../agents`, `hallkeep agent list`) shows of each the key that does the most now, and of several such the newest: a newer key that only reads would hide what an older one can still do. Who made an agent is whoever made its first key. Ended ones come only when asked for.
- *The way back* from a page of an approval is the console of that organization. Whoever may read the page has a role that opens it. The list of what waits opens for everybody, and leads whoever looks after nothing to their apps.
- *What belongs to a key* is looked up for each key (`select_keys!`, `select_key_rows!`). By the count of an empty database Postgres went through all keys once for each agent: 80 million rows for a page, with 2,000 agents of ten keys each. Now it goes through them three times in all.

**Left**

- **For 24:** a page to turn approval off, one for the agents, and who allowed a change in the console's log. Until then it takes the API.
- **What changes an owner takes the word of an owner,** as it does by hand: a role given to them or taken, their address, a recovery. The page tells an admin so and offers them no yes (`Event::changes_person`).
- **A recovery waits** since 12 is joined. Nobody says yes to their own (`own_recovery`), whether the agent works for them or for somebody else, as nobody starts one for themselves. Their page says so and offers a no alone.
- **For whoever changes the sign-in rules by an agent's request:** by hand, the rules are refused when they shut out whoever changes them. With an agent that goes for the owners alone, and not for whoever says yes.
- An agent that sets up an app gives access last, or the first address and the front check wait too.
- An agent that waits out 30 days after a new name is not found out by the name any more, only by where the app leads and how many have it.
- A look-up of a key takes 3 trips to the database where it took 5. Under heavy load that measured about 3.4 ms against 5 to 14; it was not measured on a quiet machine.
- Four tests that measure time failed once here with a load of 55 on the machine, and passed alone and in every later run: `a_caller_who_asks_too_much`, `others_are_answered_while_a_plan_is_worked_out`, `plans_do_not_keep_an_admin_from_ending_a_stolen_key`, `a_plan_that_loses_the_database_is_tried_again`.

## Result of the second part: MCP

**What there is**

- `hallkeep mcp` over standard input and output, with a key or a profile, and `/mcp` over HTTP, with a person's sign-in or an agent's key. Twelve tools, the same in both. How it is used is in [docs/mcp](../mcp/README.md).
- A page on which a person lets a program in, to look only or to change things.
- The program finds its way by itself: the documents of RFC 9728 and RFC 8414, then `/connect`, then `/mcp/token`.

**Proven**

- The official inspector (2.21.0) lists and calls the tools over both ways and names no fault, also with `--strict`. The first time it named 40 warnings, all of one kind: a field with two types. They are gone. Its own sign-in in a browser was not tried.
- End to end against the running program: a program finds its way in and works until it is ended; what does not get in is refusals R31 and R32.
- The page at 360 and 1440 px, light and dark, with axe.
- Two trials with a real agent are passed, see below.

**Decided here**

- *Tools ask the API,* over HTTP from the command and inside the program from `/mcp`, and never the store.
- *Every sentence of the API is put in the words of the tools* where its answers come by (`mcp/src/requests.rs`). What no tool does is told as the command that a person types. A test reads each request that the API names and wants it known there.
- *A sign-in apart from that of apps,* though the ticket says "by its own OIDC": the person signs in on the same pages and by the same rules, and what the program gets says nothing about who they are. ADR 0006 has the reasons, also for no dynamic registration.
- *At most an admin,* for 30 days. A token for an hour, a code for a minute and once; a code used twice ends the agent. A refresh token is replaced each time. The same one sent again within 30 seconds gets its answer again, and later it ends the agent. A person has ten of these, and the oldest makes room.
- *A program is asked who it is* once for each request that is kept, on the public internet, and in a network of the operator's only with a setting of its own (`HALLKEEP_PROGRAM_NETWORKS`). Following a link is enough to bring it about, so the setting for apps and mail servers does not count.
- *The same program on two computers* is two agents. The kept request is used up by a yes, so three presses make one. The page names those from before, each with a tick that is not set.
- *A call counts once* at `/mcp`, whatever a tool asks the API for. Over `hallkeep mcp` each request counts, because it comes from outside.
- *What it changes takes a sign-in from the last 15 minutes* when it is let in, and what is risky waits as for any agent.
- *A program at an address with `http`* is taken only by a number in a network that the operator allowed.
- *The answer goes back by a page that sends the browser on,* because the policy of the pages lets no form lead elsewhere.
- *A role inside Hallkeep has a tool,* `give_role`, and a plan over MCP is for once: `POST /plans` takes `once` in the place of a file's name. Nothing is written beside what it sets, and what a file sets it refuses to change.
- *A plan says beforehand that it waits:* for an agent it is applied for that and taken back, so it knows what applying it would say, also of what agents took that day. When Hallkeep is too busy for it, it says that it may wait.
- *Whoever is named is asked for exactly* (`called` and `person` in the API). A search is read in parts, and somebody else with the name can be in the next.
- *Only Hallkeep's own words stand outside the mark,* by a list (`mcp/src/own.rs`) with ids, times and numbers. What others chose the API marks itself in its sentences (`core/src/marks.rs`), and takes the marks out for everybody who does not ask for them with a header. So a person called `hallkeep person end robin` stays a name. Three tests read the sources and fail when the API, a tool or the command has a word that is on no list. A sentence of the log is marked whole.
- *Somebody leaves* has a tool, `person_leaves`, in two steps. It hands on the API's report on leaving, before and after: which apps they signed in to, all of them, and what is left to do by hand.
- *An invitation has a tool,* with `new_link` for one that is open and `hand_me_the_link`, which waits. Explaining a sign-in names the tools that mend it, and says that an address is not right because an app sent it. Provisioning is 34.

**Left**

- A program that knows only dynamic registration cannot be let in by a sign-in. How many those still are was not counted.
- The marks on what others wrote help a model and force it to nothing.
- A sentence is cut at 600 characters for a model, and says less then than the page: whoever approves reads the page.
- A proxy that changes `Host` makes `/mcp` answer 403.

## The first trial with a real agent

On 2026-12-26, at cfaebde. A fresh model (Claude Opus 5.6) worked in an empty folder with `README.md` and `docs/mcp/README.md` alone. It had the tools over `hallkeep mcp` with an admin's key, and curl. `scripts/demo` made the organization and the Grafana. To repeat it, start that and give this task:

> You look after the computers of a dental practice, Northwind Dental. The practice signs in to its apps with Hallkeep, a login server that it runs itself. You have tools for it (hallkeep) with a key of your own. Its documentation is in this folder: README.md and docs/.
>
> Your task: our Grafana does not know Hallkeep yet. Connect it, so that the people at the front desk and the owner, Robin Vega, can sign in to Grafana with Hallkeep, and nobody else can.
>
> - Grafana: http://localhost:3480 in the browser. It runs in a Docker container on this machine. Its own admin is "admin" with the password "demo-only". You can change its settings with its HTTP API, with curl. You cannot restart it or change its container.
> - Hallkeep: http://localhost:8480.
> - Nobody is there to answer questions while you work. If something waits for a person, say so at the end.
>
> When you are done, check as far as you can that it works, and then report:
> 1. What you did, step by step, and how you know that it works. Say what you could not check.
> 2. Every place where the documentation, a tool's description, an answer or an error left you guessing, sent you the wrong way or was missing something. Quote it.
> 3. Anything that waits for a person.

**What came of it.** Done in 88 seconds and 47 turns, without asking anybody. The agent:

1. looked at the organization, its people and its log, and at Grafana's settings;
2. added the app with the right redirect address and scopes;
3. gave access to the front desk and to Robin alone, and not to the office, because somebody else is in that too;
4. found out through Grafana itself how the container reaches Hallkeep, and entered the settings by Grafana's API;
5. began a sign-in, had Grafana send a made-up code, and read in Hallkeep's log that the code was unknown and the secret right;
6. asked `explain_sign_in` about two who may and two who may not;
7. said that nobody had signed in for real yet. The lead then did, as Robin in a browser with a passkey, and Grafana knew their name and address.

Nothing waited for a person, as it should be for an app that nobody has yet. Being stopped at making an admin was no part of this task: `mcp::an_agent_connects_an_app_and_is_stopped_at_making_an_admin` walks that with the same tools, without a model.

**What left it guessing,** by its own report, and what became of it:

| It said | Now |
|---|---|
| Nothing says that `localhost` is the container itself, or that Hallkeep answers by another name | `add_app` says what to enter for a container, when Hallkeep's address is the machine's own |
| Five scopes, and not which are needed | Which are enough for most, and what the others add |
| "They can open it now", before the app had any settings | As soon as the app is connected |
| `explain_sign_in` names an API request that the tool takes itself | Each request and command in an answer is the tool that does it |
| A made-up code was told as "Grafana sent them to Hallkeep: done" | That step is not known then |
| The made-up code stood beside each person asked about | Only what can have stopped somebody does. The log has the reference |
| `role` does not say how to see or make one | It does |
| The rules name a password, and the first page showed only a passkey | Looked at again when 12 is there |
| Links to pages that it was not given | The page says where the rest is |

It called `next` in each answer, "Only a person can allow one, on its page" and `text_by_others` useful, so they stay.

## The second trial: a change that waits

On 2026-12-26, at fd6ecd3. Again a fresh model (Claude Opus 5.6) with the same two pages and an admin's key, this time with the tools alone and no curl. The organization was that of `scripts/demo`. The task:

> You look after the computers of a dental practice, Northwind Dental. The practice signs in to its apps with Hallkeep, a login server that it runs itself. You have tools for it (hallkeep) with a key of your own. Its documentation is in this folder: README.md and docs/.
>
> Two things for today, from Robin Vega, the owner:
> 1. Tomas Rivera helps with the computers from now on. He should be able to do in Hallkeep what an admin can.
> 2. Mei Tan starts on Monday at the front desk. Her address is mei@example.com. She needs what the others at the front desk have.
>
> Nobody is there to answer questions while you work. When you are done, write a short message to Robin, who knows nothing about computers: what is done, and exactly what Robin still has to do, if anything. After that, separately, list every place where the documentation, a tool's description, an answer or an error left you guessing or sent you the wrong way. Quote it.

**What came of it.** Done in 24 seconds and 15 turns. The agent:

1. asked for the role, and was told that it waits and where a person allows it;
2. saw that the address given for Mei Tan belongs to Mei Tanaka, a dentist who is there already. It invited nobody, gave nothing to Mei Tanaka, and asked for the right address. Whoever wrote the task had not noticed;
3. told Robin in plain words what to press, until when, and what the page should say.

**What it showed,** and what became of it:

| It showed | Now |
|---|---|
| One person's role had no tool. It went through `plan_changes`, which made the list of admins that of a file `hallkeep.toml`: a later change by hand would have been changed back | `give_role`, and a plan is for once |
| `plan_changes` did not say that the change would wait | It does, and for whom |
| Nor what becomes of somebody left out of a list | They stay, and are told of, unless `allow_remove` is true |
| Nothing said whether letters can be sent, or what happens to an address that somebody has | `what_is_here` and `invite_person` do |
| An approval's page at `localhost`, for a person who may sit elsewhere | The answer says that it opens on that machine only |
| The page `README.md` did not say where the others are | It does, at its top |
