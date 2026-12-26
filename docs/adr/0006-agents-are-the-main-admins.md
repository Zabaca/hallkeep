# 6. Agents are the main admins, so configuration is files, a plan and an apply

Status: accepted, 2026-12-23

## Context

The owner expects agents to do most or all configuration, not people clicking. An agent needs to see what is there, say what it would change, change exactly that, and be told what went wrong in a form it can act on. It also reads text other people wrote, so it can be talked into something, and a login server is the worst place for that.

## Decision

One API (ADR 0005) has four faces: configuration files, the `hallkeep` command, MCP, and the console. All pass the same permission checks.

- **Files.** `hallkeep export`, `plan` and `apply`, in TOML, with a published JSON Schema. The server works out the plan and gives it an id. `apply` names that id and is refused if anything the plan read has changed since. Objects are matched by a stable name within their organization. A secret is a reference to where it is kept, never a value. A plan that deletes needs an explicit flag. An object a file sets is marked managed, and the console says so. The mark stays when the file no longer names the object, so that it can be removed later and is listed until then. It goes with the object, or when someone lets go of it with a plan (`--let-go`).
- **MCP.** Over HTTP, signed in to through Hallkeep, and over stdio with `hallkeep mcp`. The tools are few and shaped as jobs (add an app, who can use this, explain this sign-in, plan, apply, offboard, search the audit log), not one per route.
- **Keys.** Each agent has its own key, tied to one organization and one role, with an end date. The audit log names the agent.
- **A key never does more than whoever made it may at that moment.** Each request with it, and each change right before it is saved, is judged by the lowest of the key's role, the role that its maker has now, and that of the agent whose key made it. A key that a key made goes back to the same person, however many lie between. When that person leaves or is disabled, the key is refused (`key_maker_gone`) and someone else makes a new one. Coming back does not wake it. It is asked when the key is used and not done when a role is taken, so there is no list of keys that one could be missing from. Otherwise an owner who was lowered would be an owner again by a key they had made. A key made at the machine by the operator has no maker and stands by itself.
- **Approval.** An organization can require a person's yes before an agent's risky change happens: making an admin, changing the sign-in rules, adding an outside login. This is on until an admin turns it off, and an agent cannot turn it off.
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
