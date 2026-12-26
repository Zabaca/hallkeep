import { useEffect, useState } from "react";
import type { Answer } from "../api/client.ts";
import { useApi, useOrganization } from "../api/organization.ts";
import { type Read, readAgain, useList, useRead } from "../api/read.ts";
import { thingId } from "../app/areas.ts";
import { Lines } from "../app/Lines.tsx";
import { Section, Thing } from "../app/Page.tsx";
import { useOpen } from "../frame/use-open.ts";
import { ActionButton, Button } from "../kit/Button.tsx";
import { byName } from "../lib/by-name.ts";
import { words } from "./Leaving.words.ts";
import { moment } from "./moment.ts";
import { keepReport } from "./report.ts";
import { inReach } from "./roles.ts";
import { words as shared } from "./shared.words.ts";
import "./people.css";

type Person = Answer<"get", "/people/{person}">;

/** Where reading the apps of one person stops, at the latest. */
const MOST_APPS = 5_000;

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
  const api = useApi();
  const organization = useOrganization();
  const { show, close } = useOpen();
  const opens = useList("/people/{person}/apps", { person: it.id }, { opens: true });
  const keys = useList("/keys", {});
  const invitations = useList("/invitations", {}, { state: "open" });
  const self = organization.caller.id === it.id;
  // All of them, however many pages that takes: the question says how many, and the report lists
  // them.
  const [cut, setCut] = useState(false);
  const loaded = opens.load.state === "ready" ? opens.load.value.length : 0;
  useEffect(() => {
    if (opens.more === undefined || cut || loaded >= MOST_APPS) return;
    opens.more().catch(() => setCut(true));
  }, [opens.more, cut, loaded]);
  const voice = self ? words.you : words.them;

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

  // The server refuses it, so the question is not asked.
  if (!inReach(organization.role, it.roles)) return <p>{words.above}</p>;

  const open = opens.load.state === "ready" ? opens.load.value.map((one) => one.app) : [];
  const apps = byName(open, (app) => app.title);
  const groups = it.groups.map((group) => group.title);
  const roles = it.roles.filter((role) => role !== "member").map((role) => shared.roles[role]);
  const agents = [
    ...new Set(
      keys.load.state === "ready"
        ? keys.load.value
            .filter((key) => key.made_by.id === it.id && key.state === "works")
            .map((key) => key.agent.name)
        : [],
    ),
  ];
  const sent =
    invitations.load.state === "ready"
      ? invitations.load.value.filter((one) => one.made_by.id === it.id).length
      : 0;
  const reading =
    [opens.load, keys.load, invitations.load].some((one) => one.state === "loading") ||
    (opens.more !== undefined && !cut && loaded < MOST_APPS);
  // The preview names the configuration files that still name them, once the API has it.
  const files: string[] = [];
  const text = voice.once;

  const count = opens.load.state === "ready" ? apps.length : undefined;
  const more = opens.more !== undefined;
  const names = shared.list(apps.map((app) => app.title));
  const unread = [
    ...(opens.load.state === "failed" ? [text.theirApps] : []),
    ...(keys.load.state === "failed" ? [text.theKeys] : []),
    ...(invitations.load.state === "failed" ? [text.theInvitations] : []),
  ];
  const lines = [
    text.membership(organization.title),
    ...(groups.length === 0 ? [] : [text.groups(groups.length, shared.list(groups))]),
    ...(count === undefined ? [] : [count === 0 ? text.noApps : text.apps(count, names, more)]),
    text.signIns,
    ...(roles.length === 0 ? [] : [text.roles(shared.list(roles))]),
    ...(agents.length === 0 ? [] : [text.keys(shared.list(agents))]),
    ...(sent === 0 ? [] : [text.invitations(sent)]),
  ];

  const end = async () => {
    const { value } = await api.remove("/people/{person}", { person: it.id });
    const { keys: lowered, ...left } = value;
    keepReport(organization, it.id, {
      at: left.ended_at ?? "",
      groups,
      apps: apps.map((app) => ({ id: app.id, title: app.title })),
      roles,
      agents: [...new Set([...agents, ...lowered.map((key) => key.agent.name)])],
    });
    // Whoever ends their own membership has no console here any more.
    if (self) {
      window.location.assign("/apps");
      return;
    }
    read.put({ value: left });
    show(thingId("person", it.id));
    readAgain();
  };

  return (
    <>
      {self && <p>{words.self}</p>}
      {it.roles.includes("owner") && <p>{voice.owner}</p>}
      {reading ? (
        <p role="status">…</p>
      ) : (
        <div className="stack-tight">
          <details className="more">
            <summary>
              {words.summary(voice.first, {
                apps: count,
                more,
                groups: groups.length,
                roles: roles.length,
                keys: agents.length,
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
          {unread.map((what) => (
            <p key={what} className="bad">
              {words.unread(what)}
            </p>
          ))}
        </div>
      )}
      <Section title={words.hand.title}>
        <p>{voice.accounts}</p>
        {agents.length > 0 && <p>{words.hand.keys(shared.list(agents))}</p>}
        {files.length > 0 && <p>{words.hand.files(shared.list(files))}</p>}
      </Section>
      {!reading && (
        <div className="waiting ask">
          <h2>{voice.ask(it.name)}</h2>
          <ActionButton tone="main" label={voice.yes(it.name)} busyLabel={words.busy} action={end}>
            <Button onClick={close}>{words.no}</Button>
          </ActionButton>
        </div>
      )}
    </>
  );
};
