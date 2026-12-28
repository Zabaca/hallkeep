import { useState } from "react";
import type { Answer } from "../api/client.ts";
import { useApi, useOrganization } from "../api/organization.ts";
import { readAgain, useList, useRead } from "../api/read.ts";
import { Section } from "../app/Page.tsx";
import { ActionButton } from "../kit/Button.tsx";
import { moveFocus } from "../lib/focus.ts";
import { moment, until } from "./moment.ts";
import { words } from "./Person.words.ts";
import { inReach } from "./roles.ts";
import { words as shared } from "./shared.words.ts";
import "./people.css";

const text = words.signing;

type Person = Answer<"get", "/people/{person}">;

/** What an organization may know of how someone signs in, and the way to help who cannot. */
export const Signing = ({ person }: { person: Person }) => {
  const organization = useOrganization();
  const self = organization.caller.id === person.id;
  return (
    <Section title={text.title}>
      <p>{self ? text.yours : text.theirs}</p>
      <p>{self ? text.shownYours : text.shownTheirs}</p>
      {organization.may("read_audit_log") && <LastOpened id={person.id} />}
      <Recovery person={person} />
    </Section>
  );
};

/** From the log: the last app they opened, and what they signed in with for it. */
const LastOpened = ({ id }: { id: string }) => {
  const log = useList("/audit-log", {}, { actor: id, kind: "app_opened" }, 1);
  if (log.load.state !== "ready") return null;
  const [entry] = log.load.value;
  if (entry === undefined) return <p className="soft">{text.nothingYet}</p>;
  const app = entry.details.app?.title;
  if (app === undefined) return null;
  const means = (entry.details.with ?? []).flatMap((one) => text.means[one] ?? []);
  const when = moment(entry.at);
  return (
    <>
      <p>
        {means.length === 0
          ? text.lastOpened(app, when)
          : text.lastWith(app, when, shared.list(means))}
      </p>
      {entry.details.email === "not_shown" && <p>{text.noAddress(app)}</p>}
      {entry.details.email === "not_said" && <p>{text.notSaid(app)}</p>}
    </>
  );
};

/**
 * A recovery that is under way, with the way to stop it, and the start of one for someone else,
 * closed until it is needed.
 */
const Recovery = ({ person }: { person: Person }) => {
  const api = useApi();
  const organization = useOrganization();
  const mail = useRead("/mail", {});
  const [note, setNote] = useState<{ detail: string }>();
  const [stopped, setStopped] = useState(false);
  const self = person.id === organization.caller.id;
  const may = organization.may("start_recovery") && inReach(organization.role, person.roles);
  const under = person.recovery;
  const noMail = mail.load.state === "ready" && mail.load.value.through === "nothing";
  const by = (actor: { id: string | null; name: string | null }) =>
    actor.id === organization.caller.id
      ? words.recovery.you
      : (actor.name ?? words.recovery.someone);
  return (
    <>
      {under !== null && (
        <div className="stack-tight">
          <p role="status">
            {words.recovery.started(moment(under.started_at), by(under.by))}{" "}
            {words.recovery.until(until(under.until))}
          </p>
          {may && <p>{words.recovery.noLetter}</p>}
          {(may || self) && (
            <div className="buttons">
              <ActionButton
                label={words.recovery.stop}
                busyLabel={words.recovery.stopping}
                action={async () => {
                  await api.remove("/people/{person}/recovery", { person: person.id });
                  setNote(undefined);
                  setStopped(true);
                  readAgain();
                }}
              />
            </div>
          )}
        </div>
      )}
      {stopped && under === null && (
        // The button that was pressed is gone, so the focus goes to what came of it.
        <p role="status" tabIndex={-1} ref={takeFocus}>
          {words.recovery.stopped}
        </p>
      )}
      {self ? (
        <p>
          {words.recovery.self} <a href="/ways-in">{words.recovery.selfLink}</a>
        </p>
      ) : !may ? null : noMail ? (
        <p className="soft">{words.recovery.noMail}</p>
      ) : (
        <details className="more">
          <summary>{words.recovery.title}</summary>
          <div className="stack-tight">
            {note === undefined && <p>{words.recovery.detail}</p>}
            {note === undefined ? (
              <ActionButton
                label={words.recovery.send(person.name)}
                busyLabel={words.recovery.sending}
                action={async () => {
                  const params = { person: person.id };
                  const { value } = await api.post("/people/{person}/recovery", params, undefined);
                  setStopped(false);
                  setNote(value.note);
                  readAgain();
                }}
              />
            ) : (
              <p role="status">{note.detail}</p>
            )}
          </div>
        </details>
      )}
    </>
  );
};

const takeFocus = (element: HTMLElement | null) => moveFocus(element);
