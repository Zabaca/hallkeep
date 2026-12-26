import { useState } from "react";
import { useApi, useOrganization } from "../api/organization.ts";
import { readAgain, useList, useRead } from "../api/read.ts";
import { Section } from "../app/Page.tsx";
import { ActionButton } from "../kit/Button.tsx";
import { moment } from "./moment.ts";
import { words } from "./Person.words.ts";
import { inReach, type Role } from "./roles.ts";
import { words as shared } from "./shared.words.ts";
import "./people.css";

const text = words.signing;
const HOUR = 60 * 60 * 1000;

/** What an organization may know of how someone signs in, and the way to help who cannot. */
export const Signing = ({ id, name, roles }: { id: string; name: string; roles: Role[] }) => {
  const organization = useOrganization();
  return (
    <Section title={text.title}>
      <p>{organization.caller.id === id ? text.yours : text.theirs}</p>
      {organization.may("read_audit_log") && <LastOpened id={id} />}
      <Recovery id={id} name={name} roles={roles} />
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
      {entry.details.without?.includes("email") === true && <p>{text.noAddress(app)}</p>}
    </>
  );
};

/**
 * Starting a recovery for someone else, closed until it is needed. What was started lately is
 * told from the log, which is all that says it.
 */
const Recovery = ({ id, name, roles }: { id: string; name: string; roles: Role[] }) => {
  const api = useApi();
  const organization = useOrganization();
  const mail = useRead("/mail", {});
  const [note, setNote] = useState<{ detail: string }>();
  const self = id === organization.caller.id;
  const may = organization.may("start_recovery") && inReach(organization.role, roles);

  if (self) {
    return (
      <p>
        {words.recovery.self} <a href="/ways-in">{words.recovery.selfLink}</a>
      </p>
    );
  }
  if (!may) return null;
  if (mail.load.state === "ready" && mail.load.value.through === "nothing") {
    return <p className="soft">{words.recovery.noMail}</p>;
  }
  return (
    <>
      {organization.may("read_audit_log") && <Lately id={id} />}
      <details className="more">
        <summary>{words.recovery.title}</summary>
        <div className="stack-tight">
          {note === undefined && <p>{words.recovery.detail}</p>}
          {note === undefined ? (
            <ActionButton
              label={words.recovery.send(name)}
              busyLabel={words.recovery.sending}
              action={async () => {
                const params = { person: id };
                const { value } = await api.post("/people/{person}/recovery", params, undefined);
                setNote(value.note);
                readAgain();
              }}
            />
          ) : (
            <p role="status">{note.detail}</p>
          )}
        </div>
      </details>
    </>
  );
};

/** A recovery that may still be under way. */
const Lately = ({ id }: { id: string }) => {
  const log = useList("/audit-log", {}, { about: id, kind: "recovery_started" }, 1);
  const { caller } = useOrganization();
  if (log.load.state !== "ready") return null;
  const [entry] = log.load.value;
  if (entry === undefined || Date.now() - Date.parse(entry.at) > HOUR) return null;
  const by =
    entry.actor.id === caller.id
      ? words.recovery.you
      : (entry.actor.name ?? words.recovery.someone);
  return (
    <p role="status">
      {words.recovery.started(moment(entry.at), by)} {words.recovery.underWay}
    </p>
  );
};
