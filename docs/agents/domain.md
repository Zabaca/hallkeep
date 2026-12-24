# Domain docs

How to use and keep Hallkeep's glossary and decisions.

## Before exploring, read these

- **[`CONTEXT.md`](../../CONTEXT.md)**: the glossary. This is a single-context repo, so there is no `CONTEXT-MAP.md`. The `domain-modeling` skill calls these files `GLOSSARY.md` and `GLOSSARY-MAP.md`; read its names as ours and write ours.
- **[`docs/adr/`](../adr/README.md)**: the ADRs that touch the area you are about to work in.

## Use the glossary's vocabulary

Use a term as `CONTEXT.md` defines it, and none of the words under its _Avoid_. The exception is a protocol's own words at the protocol's edge: code that parses an OAuth request says `client_id`, because the standard does, and turns it into an app on the way in. A screen may name the standard's word beside ours when an admin has to match it with what another product calls it.

A concept the glossary lacks is a signal: either you are inventing language (reconsider), or there is a real gap (add the term in the same change). The glossary says what a term means, never how the code does it.

## Record decisions as ADRs

Write one when all three hold: it is hard to reverse, a reader would be surprised without the reason, and there were real alternatives. Load the `domain-modeling` skill to judge that and to write it.

Here an ADR is numbered after the last one, titled with the decision, and has a `Status:` line with its date, then Context, Decision and `## Consequences`, with `## Alternatives considered` when a rejected option is worth remembering. Add it to the table in [`docs/adr/README.md`](../adr/README.md). A measured decision records its numbers and how they were taken.

A change to a recorded decision amends that ADR with a dated paragraph. One that replaces it gets a new ADR, and the old one's status says what superseded it.

## Flag ADR conflicts

If your work contradicts an ADR, say so rather than silently overriding it:

> _Contradicts ADR 0005 (the console has no private door), but worth reopening because..._
