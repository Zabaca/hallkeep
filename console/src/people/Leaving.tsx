import { useState } from "react";
import type { Answer } from "../api/client.ts";
import { useApi, useOrganization } from "../api/organization.ts";
import { type Read, readAgain, useRead } from "../api/read.ts";
import { thingId } from "../app/areas.ts";
import { Lines } from "../app/Lines.tsx";
import { Section, Thing } from "../app/Page.tsx";
import { Choice } from "../apps/Choice.tsx";
import { useOpen } from "../frame/use-open.ts";
import { ActionButton, Button } from "../kit/Button.tsx";
import { Field, Form } from "../kit/Form.tsx";
import { Loaded } from "../kit/Loaded.tsx";
import "../kit/Waiting.css";
import { leaveFor } from "../lib/leaving.ts";
import { ProblemError } from "../lib/problem.ts";
import { type Departure, keepOnly, useDeparture } from "./departure.ts";
import { endingOf, filesOf, leavesByHand, loginsOf, momentOf } from "./ending.ts";
import { IfOtherOwner } from "./IfOtherOwner.tsx";
import { words } from "./Leaving.words.ts";
import { OnlyReport } from "./Left.tsx";
import { unreadOf } from "./Left.words.ts";
import { moment } from "./moment.ts";
import { inReach } from "./roles.ts";
import { words as shared } from "./shared.words.ts";
import "./people.css";

type Person = Answer<"get", "/people/{person}">;

const two = (n: number) => String(n).padStart(2, "0");

/** A moment as the fields take it, in the viewer's zone. */
const dayTyped = (at: string) => {
  const when = new Date(at);
  return `${when.getFullYear()}-${two(when.getMonth() + 1)}-${two(when.getDate())}`;
};
const clockTyped = (at: string) => {
  const when = new Date(at);
  return `${two(when.getHours())}:${two(when.getMinutes())}`;
};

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
  // Of whoever left themselves, when nobody else will ever see it: their console has nothing else.
  const [gone, setGone] = useState<Departure>();

  if (gone !== undefined) {
    return (
      <>
        <OnlyReport report={gone} self />
        <div className="buttons">
          <Button onClick={() => leaveFor("/apps")}>{words.kept}</Button>
        </div>
      </>
    );
  }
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
  return <Before it={it} read={read} gone={setGone} />;
};

/** As Hallkeep says it would go. What it would refuse, it refuses here, and no question is asked. */
const Before = (asked: Asked) => {
  const { id, leaving } = asked.it;
  const self = useOrganization().caller.id === id;
  // Whoever has a date is here to move it, unless it is about themselves and somebody else set it: then they can only
  // leave now. One that was held is theirs to move for as long as nobody else is an owner.
  const byOthers = self && leaving !== null && !leaving.own;
  if (!byOthers || !leaving.held) return <Preview {...asked} decided={byOthers} />;
  return <IfOtherOwner id={id}>{(other) => <Preview {...asked} decided={other} />}</IfOtherOwner>;
};

const Preview = (asked: Asked & { decided: boolean }) => {
  const preview = useDeparture(asked.it.id, true);
  return (
    <Loaded of={preview.load} what={words.kind}>
      {(report) => <Question {...asked} report={report} />}
    </Loaded>
  );
};

interface Asked {
  it: Person;
  read: Read<Person>;
  /** Told what the end answered, when whoever left was the one who asked and nothing kept it. */
  gone: (report: Departure) => void;
}

const Question = ({
  it,
  read,
  gone,
  report,
  decided,
}: Asked & { report: Departure; decided: boolean }) => {
  const api = useApi();
  const organization = useOrganization();
  const { show, close } = useOpen();
  const self = organization.caller.id === it.id;
  const voice = self ? words.you : words.them;
  const text = voice.once;
  const [when, setWhen] = useState<"now" | "on">(it.leaving === null || decided ? "now" : "on");
  const [day, setDay] = useState(() => (it.leaving === null ? "" : dayTyped(it.leaving.at)));
  const [clock, setClock] = useState(() =>
    it.leaving === null ? "18:00" : clockTyped(it.leaving.at),
  );
  const later = when === "on";
  const gravest = (["owner", "admin", "helper", "auditor"] as const).find((role) =>
    it.roles.includes(role),
  );

  const { lines, counts, agents } = endingOf(report, organization.title, text);
  const named = (inEffect: boolean) => filesOf(report, inEffect);
  const unread = unreadOf(report);

  const end = async () => {
    let value: Departure;
    try {
      ({ value } = await api.remove("/people/{person}", { person: it.id }));
    } catch (thrown) {
      // Somebody else ended it meanwhile: the report says so, where "no such person" does not.
      const gone = thrown instanceof ProblemError && thrown.problem.code === "person_not_found";
      if (!gone || (await read.fresh()).value.ended_at === null) throw thrown;
      show(thingId("person", it.id));
      readAgain();
      return;
    }
    // Not written down: this answer is all that there will ever be.
    const only = value.kept_until === null;
    // Whoever ends their own membership has no console here any more.
    if (self) {
      if (only) gone(value);
      else window.location.assign("/apps");
      return;
    }
    if (only) keepOnly(organization, value);
    // That it ended is known. When reading it again fails, the next page reads for itself.
    const now = await read.fresh().catch(() => undefined);
    if (only && now !== undefined) keepOnly(organization, value, now.value.ended_at ?? undefined);
    show(thingId("person", it.id));
    readAgain();
  };

  const setDate = async () => {
    // A field that is not filled in whole is empty.
    const missing = (field: string, title: string) =>
      new ProblemError({ code: "value_missing", title, detail: "", field });
    if (day === "") throw missing("at", words.noDay);
    if (clock === "") throw missing("time", words.noClock);
    const at = momentOf(day, clock);
    await api.put("/people/{person}/leaving", { person: it.id }, { at });
    await read.fresh().catch(() => undefined);
    show(thingId("person", it.id));
    readAgain();
  };

  return (
    <>
      {!decided && (
        <Choice
          name="when"
          legend={words.when}
          options={[
            { id: "now", label: words.now },
            { id: "on", label: words.on },
          ]}
          value={when}
          onChange={setWhen}
          note={later ? voice.until : undefined}
        />
      )}
      {self && !later && <p>{words.self}</p>}
      <div className="stack-tight">
        <details className="more">
          <summary>{words.summary(voice.first, counts, later)}</summary>
          <Lines label={later ? voice.endsThen : text.title}>
            {lines.map((line) => (
              <li key={line} className="outcome">
                <p>{line}</p>
              </li>
            ))}
          </Lines>
          {later && <p className="soft">{voice.today}</p>}
          <p className="soft">{text.stays}</p>
        </details>
        {unread !== undefined && (
          <p>
            <b>{unread}</b>
          </p>
        )}
      </div>
      {(leavesByHand(report) ||
        agents.length > 0 ||
        report.logins.length > 0 ||
        report.files.length > 0 ||
        report.files_unknown.length > 0) && (
        <Section title={voice.hand.title}>
          {leavesByHand(report) && <p>{voice.hand.accounts}</p>}
          {agents.length > 0 && <p>{voice.hand.keys(shared.list(agents))}</p>}
          {loginsOf(report, true).length > 0 && (
            <p>{voice.hand.logins(shared.list(loginsOf(report, true)))}</p>
          )}
          {loginsOf(report, false).length > 0 && (
            <p>{voice.hand.loginsUnknown(shared.list(loginsOf(report, false)))}</p>
          )}
          {named(true).length > 0 && <p>{voice.hand.files(shared.list(named(true)))}</p>}
          {named(false).length > 0 && <p>{voice.hand.planned(shared.list(named(false)))}</p>}
          {report.files_unknown.length > 0 && (
            <p>{voice.hand.unknown(shared.list(report.files_unknown))}</p>
          )}
        </Section>
      )}
      <div className="waiting ask">
        <h2>{later ? voice.askOn(it.name) : voice.ask(it.name)}</h2>
        {later ? (
          <>
            {gravest !== undefined && !self && <p>{voice.sees(it.name, words.roles[gravest])}</p>}
            <Form
              label={voice.askOn(it.name)}
              submit={{ label: words.set, busyLabel: words.setting, action: setDate }}
              aside={<Button onClick={close}>{words.no}</Button>}
            >
              <Field name="at" label={words.day} type="date" value={day} onChange={setDay} />
              <Field
                name="time"
                label={words.clock}
                type="time"
                value={clock}
                onChange={setClock}
                help={words.zone(Intl.DateTimeFormat().resolvedOptions().timeZone)}
              />
            </Form>
          </>
        ) : (
          <ActionButton tone="main" label={voice.yes(it.name)} busyLabel={words.busy} action={end}>
            <Button onClick={close}>{words.no}</Button>
          </ActionButton>
        )}
      </div>
    </>
  );
};
