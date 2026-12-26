import type { Answer } from "../api/client.ts";
import { useApi, useOrganization } from "../api/organization.ts";
import { type Read, readAgain, useRead } from "../api/read.ts";
import { thingId } from "../app/areas.ts";
import { Lines } from "../app/Lines.tsx";
import { Section, Thing } from "../app/Page.tsx";
import { useOpen } from "../frame/use-open.ts";
import { ActionButton, Button } from "../kit/Button.tsx";
import { Loaded } from "../kit/Loaded.tsx";
import "../kit/Waiting.css";
import { byName } from "../lib/by-name.ts";
import { agentsOf, type Departure, useDeparture } from "./departure.ts";
import { words } from "./Leaving.words.ts";
import { words as left } from "./Left.words.ts";
import { moment } from "./moment.ts";
import { inReach } from "./roles.ts";
import { words as shared } from "./shared.words.ts";
import "./people.css";

type Person = Answer<"get", "/people/{person}">;

/** What will end, listed before the button. */
export default function Leaving({ id }: { id: string }) {
  const person = useRead("/people/{person}", { person: id });
  // Whoever is leaving themselves is spoken to.
  const voice = useOrganization().caller.id === id ? words.you : words.them;
  return (
    <Thing
      of={person.load}
      kind={words.kind}
      title={(it) => voice.title(it.name)}
      under={(it) => it.address}
    >
      {(it) => <What it={it} read={person} />}
    </Thing>
  );
}

const What = ({ it, read }: { it: Person; read: Read<Person> }) => {
  const organization = useOrganization();
  const { show } = useOpen();

  if (it.ended_at !== null) {
    return (
      <>
        <p>{words.gone(moment(it.ended_at))}</p>
        <div className="buttons">
          <Button onClick={() => show(thingId("person", it.id))}>{words.report}</Button>
        </div>
      </>
    );
  }
  // The server refuses it, so nothing is asked.
  if (!inReach(organization.role, it.roles)) return <p>{words.above}</p>;
  return <Before it={it} read={read} />;
};

/** As Hallkeep says it would go. What it would refuse, it refuses here, and no question is asked. */
const Before = ({ it, read }: { it: Person; read: Read<Person> }) => {
  const preview = useDeparture(it.id, true);
  return (
    <Loaded of={preview.load} what={words.kind}>
      {(report) => <Question it={it} read={read} report={report} />}
    </Loaded>
  );
};

const Question = ({ it, read, report }: { it: Person; read: Read<Person>; report: Departure }) => {
  const api = useApi();
  const organization = useOrganization();
  const { show, close } = useOpen();
  const self = organization.caller.id === it.id;
  const voice = self ? words.you : words.them;
  const text = voice.once;

  const apps = byName(
    report.apps.filter((app) => app.access.length > 0),
    (app) => app.title,
  ).map((app) => app.title);
  const groups = report.groups.map((group) => group.title);
  const roles = report.roles.filter((role) => role !== "member").map((role) => shared.roles[role]);
  const agents = agentsOf(report);
  const sent = report.invitations.length;
  const lines = [
    text.membership(organization.title),
    ...(groups.length === 0 ? [] : [text.groups(groups.length, shared.list(groups))]),
    report.unread.includes("access")
      ? text.appsUnread
      : apps.length === 0
        ? text.noApps
        : text.apps(apps.length, shared.list(apps)),
    text.signIns,
    ...(roles.length === 0 ? [] : [text.roles(shared.list(roles))]),
    ...(agents.length === 0 ? [] : [text.keys(shared.list(agents))]),
    ...(sent === 0 ? [] : [text.invitations(sent)]),
  ];

  const end = async () => {
    await api.remove("/people/{person}", { person: it.id });
    // Whoever ends their own membership has no console here any more.
    if (self) {
      window.location.assign("/apps");
      return;
    }
    await read.fresh();
    show(thingId("person", it.id));
    readAgain();
  };

  return (
    <>
      {self && <p>{words.self}</p>}
      <div className="stack-tight">
        <details className="more">
          <summary>
            {words.summary(voice.first, {
              apps: apps.length,
              groups: groups.length,
              roles: roles.length,
              keys: report.keys.length,
              invitations: sent,
            })}
          </summary>
          <Lines label={text.title}>
            {lines.map((line) => (
              <li key={line} className="outcome">
                <p>{line}</p>
              </li>
            ))}
          </Lines>
          <p className="soft">{text.stays}</p>
        </details>
        {report.unread.length > 0 && (
          <p>
            <b>
              {left.unread(shared.list(report.unread.map((part) => left.parts[part] ?? left.part)))}
            </b>
          </p>
        )}
      </div>
      <Section title={voice.hand.title}>
        <p>{voice.hand.accounts}</p>
        {agents.length > 0 && <p>{voice.hand.keys(shared.list(agents))}</p>}
        {report.files.length > 0 && <p>{voice.hand.files(shared.list(report.files))}</p>}
      </Section>
      <div className="waiting ask">
        <h2>{voice.ask(it.name)}</h2>
        <ActionButton tone="main" label={voice.yes(it.name)} busyLabel={words.busy} action={end}>
          <Button onClick={close}>{words.no}</Button>
        </ActionButton>
      </div>
    </>
  );
};
