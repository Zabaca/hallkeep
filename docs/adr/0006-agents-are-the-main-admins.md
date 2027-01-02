# 6. Agents are the main admins, so configuration is files, a plan and an apply

Status: accepted, 2026-12-23

## Context

The owner expects agents to do most or all configuration, not people clicking. An agent needs to see what is there, say what it would change, change exactly that, and be told what went wrong in a form it can act on. It also reads text other people wrote, so it can be talked into something, and a login server is the worst place for that.

## Decision

One API (ADR 0005) has four faces: configuration files, the `hallkeep` command, MCP, and the console. All pass the same permission checks.

- **Files.** `hallkeep export`, `plan` and `apply`, in TOML, with a published JSON Schema. The server works out the plan and gives it an id. `apply` names that id and is refused if anything the plan read has changed since. Objects are matched by a stable name within their organization. A secret is a reference to where it is kept, never a value. A plan that deletes needs an explicit flag. An object a file sets is marked managed, and the console says so. The mark stays when the file no longer names the object, so that it can be removed later and is listed until then. It goes with the object, or when someone lets go of it with a plan (`--let-go`).
- **MCP.** Over HTTP, signed in to through Hallkeep, and over stdio with `hallkeep mcp`. The tools are few and shaped as jobs (add an app, who can use this, explain this sign-in, plan, apply, offboard, search the audit log), not one per route.
  - *No door of its own.* A tool asks the API as any other program does, with the key of whoever calls, so what that may, what waits and what is written down is decided where it always is.
  - *A program that a person lets in becomes an agent,* with a key that goes back to them and that nobody ever sees. Its tokens stand for that key at `/mcp` and are worth nothing elsewhere, and no token of an app is taken there. So ending an agent, narrowing it, the audit log and approval need nothing new.
  - *Its sign-in is apart from that of apps* (issuer `<address>/mcp`), because an app's sign-in says who a person is, and this one lends a part of what they may do. The person signs in on the same pages.
  - *Nobody registers a program.* It says who it is by a document on its own site (Client ID Metadata Document). Dynamic registration would let anybody write any name into the page that a person reads, and the specification only keeps it for older programs. Those use `hallkeep mcp`, or a key.
  - *What others wrote is marked as data, cut and cleaned.* That helps a model and holds nothing. Approval and the key's role are what holds.
- **Keys.** Each agent has its own key, tied to one organization and one role, with an end date. The audit log names the agent.
- **A key never does more than whoever made it may at that moment.** Each request with it, and each change right before it is saved, is judged by the lowest of the key's role, the role that its maker has now, and that of the agent whose key made it. A key that a key made goes back to the same person, however many lie between. When that person leaves or is disabled, the key is refused (`key_maker_gone`) and someone else makes a new one. Coming back does not wake it. It is asked when the key is used and not done when a role is taken, so there is no list of keys that one could be missing from. Otherwise an owner who was lowered would be an owner again by a key they had made. A key made at the machine by the operator has no maker and stands by itself.
- **Approval.** An organization can require a person's yes before an agent's risky change happens: making an admin or an owner or taking that role from someone, a key that changes something, being handed a link that lets somebody in, changing the sign-in rules, having an app ask less of whoever signs in, adding an outside login, opening an app to another organization or taking one in, sending the people of an app to a host that it did not have, changing someone's address or starting a recovery for them, stopping the sign-in to an app of more than ten people, removing older entries of the audit log, taking something from more than ten people. This is on until an admin turns it off, signed in, and no agent can, whatever its role.
  - *It is judged by what was done, in one place.* The store makes the change, looks at what came of it, and takes it back when it has to wait. So every face, a plan with a hundred lines and a route that comes later are judged alike, and nobody has to remember to ask. What agents took from people within a day counts together, so ten small changes are one large one.
  - *The yes is the change.* The request is kept sealed, and made again in the transaction of the yes, by the agent, judged as it is then. When it would do anything else than what the page showed, nothing happens and the page shows it anew.
  - *One person's word is enough, also that of whoever the agent works for.* They could make the change by hand with nobody's yes, so a second person would only send them there. An agent is kept from doing it alone, which is what this is for. They can always say no.
  - *A name proves nothing.* An agent may rename things, so it could call an app something harmless and ask about that. Whoever is asked is told what each named thing is by what no agent changes alone, and what it was called within 30 days, by whom it was changed. Renaming itself does not wait.
  - *No agent becomes a person.* A person is held by no approval, so an agent that opens an invitation's link itself would be free of all of this. It is handed nothing that lets somebody in unless a person allows that, by one gate in the API (`Secrets::door`) and a look at every answer to an agent.
  - *No rule rests on the audit log,* which is kept for as long as an admin likes. What was given or taken is kept with the app and in a table of its own. What the page tells may come from the log.
  - *A person makes the same risky changes with a sign-in from the last 15 minutes,* and nobody else's yes. The operator at the machine is not asked.
- **Errors.** Every error has a stable code, a sentence for a person and a fix.

## Consequences

- A change arriving from two faces at once has to be told apart from one, which the plan's id does.
- Agents stop when the person who made their keys leaves. Taking a role and ending a membership answer with the keys that do less from then on, so that nobody is surprised. An agent that has to outlast people gets its key at the machine, or from someone who stays.
- What a file cannot express is a gap in the file format, not a reason for a console-only setting.
- The proof is a fresh agent, given only the public docs, that connects a real app end to end.

## Alternatives considered

- **A Terraform provider first.** Useful later, but it is a second program, and its state file is a second truth.
- **The console as the main face**, with an API behind it: what the servers this one is measured against did.
- **YAML.** More familiar, and silently turns `no` into false and a version into a number.
