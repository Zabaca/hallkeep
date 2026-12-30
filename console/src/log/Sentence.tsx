import { Fragment, type ReactNode } from "react";
import { useOrganization } from "../api/organization.ts";
import type { components } from "../api/schema.ts";
import { fromAreas } from "../app/areas.ts";
import { Handle } from "../app/Page.tsx";
import { fill } from "./fill.ts";
import { words } from "./sentence.words.ts";

const sentences: Record<string, string> = { ...words.told, ...fromAreas("told") };
const settings = fromAreas("settings");

type Schemas = components["schemas"];
export type AuditEntry = Schemas["AuditEntry"];
type Details = AuditEntry["details"];

const Person = ({ of }: { of: Schemas["Who"] }) => {
  const { caller } = useOrganization();
  // They know who they are; the name is for everyone else.
  const name = of.id === caller.id ? words.you.toLowerCase() : of.name;
  return of.id === caller.id ? name : <Handle kind="person" id={of.id} name={name} />;
};

const Group = ({ of }: { of: Schemas["Short"] }) => (
  <Handle kind="group" id={of.id} name={of.title} />
);

const Holder = ({ of }: { of: Schemas["Holding"] }) => {
  if ("person" in of) return <Person of={of.person} />;
  return "group" in of ? <Group of={of.group} /> : <Person of={of} />;
};

const Who = ({ actor }: { actor: Schemas["Actor"] }) => {
  const { caller } = useOrganization();
  const { id, kind, name } = actor;
  if (kind === "operator") return words.operator;
  if (kind === "system") return words.system;
  if (id === caller.id) return words.you;
  if (id === null || name === null) return name ?? words.someone;
  // An agent is called what it is: one called "owner" would read like a person.
  return kind === "agent" ? (
    <>
      {/* The mark says it where it is read aloud, so it is not said twice. */}
      <span aria-hidden="true">{words.theAgent} </span>
      <Handle kind={kind} id={id} name={name} />
    </>
  ) : (
    <Handle kind={kind} id={id} name={name} />
  );
};

const Own = ({ id }: { id: string }) =>
  useOrganization().caller.id === id ? words.yourself : words.themselves;

const joined = (all: string[]): string =>
  all.length < 2 ? all.join("") : `${all.slice(0, -1).join(", ")}${words.and}${all.at(-1)}`;

/** Each thing that a sentence can name, when the entry has it. */
const namedIn = (details: Details, by: string | null): Record<string, ReactNode> => {
  const { app, for_app, group, organization, member, owner, agent, to, from, role } = details;
  const { changes, reason, domain } = details;
  const why = reason === undefined ? undefined : words.reasons[reason];
  const changed = changes?.map(({ field }) => settings[field] ?? field);
  return {
    app: app && <Handle kind="app" id={app.id} name={app.title} />,
    group: group && <Group of={group} />,
    organization: organization?.title,
    domain,
    for_app: for_app ? (
      <>
        {words.forApp}
        <Handle kind="app" id={for_app.id} name={for_app.title} />
      </>
    ) : (
      ""
    ),
    member: member && <Person of={member} />,
    owner: owner && <Person of={owner} />,
    agent: agent && <Handle kind="agent" id={agent.id} name={agent.name} />,
    // Who gave something to themselves reads "yourself", and not "you gave you".
    to: to && ("person" in to && to.person.id === by ? <Own id={by} /> : <Holder of={to} />),
    from: from && <Holder of={from} />,
    role,
    changes: changed && joined(changed),
    // Said as a clause of its own; without a reason that is known, nothing is.
    reason: why === undefined ? "" : `: ${why}`,
  };
};

/** Who said yes to it, when it waited for that, so that the line names both. */
const Allowed = ({ entry }: { entry: AuditEntry }) => {
  const { caller } = useOrganization();
  const by = entry.approved_by;
  // The yes itself is an entry of its own, which already names whoever gave it.
  if (by === null || entry.kind === "approval_answered") return null;
  return (
    <>
      {words.allowedBy}
      <Handle kind="person" id={by.id} name={by.name} />
      {by.id === caller.id && words.markedYou}
    </>
  );
};

/** What happened, with everything it names as something to press. */
export const Sentence = ({ entry }: { entry: AuditEntry }) => {
  const mine = useOrganization().caller.id === entry.actor.id;
  const { from } = entry.details;
  // Nobody takes something from themselves: they give it up.
  const gaveUp =
    entry.kind === "access_taken" &&
    from !== undefined &&
    "person" in from &&
    from.person.id === entry.actor.id;
  const up = mine ? "access_given_up_by_you" : "access_given_up";
  const told = sentences[gaveUp ? up : entry.kind];
  const parts = told === undefined ? undefined : fill(told, namedIn(entry.details, entry.actor.id));
  // The API has a sentence for each kind, also for those of a later version.
  if (parts === undefined) {
    const said = entry.sentence.replace(/\.$/, "");
    const { kind, name } = entry.actor;
    const bare = kind === "agent" && name !== null && said.startsWith(name);
    return bare ? `${words.theAgent} ${said}` : said;
  }
  return (
    <>
      <Who actor={entry.actor} />{" "}
      {parts.map((part, at) => (
        // biome-ignore lint/suspicious/noArrayIndexKey: the parts of a sentence never move
        <Fragment key={at}>{part}</Fragment>
      ))}
      {entry.details.by_app !== undefined && words.byKey(entry.details.by_app.title)}
      <Allowed entry={entry} />
    </>
  );
};
