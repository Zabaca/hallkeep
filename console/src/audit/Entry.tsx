import { useList } from "../api/read.ts";
import { fromAreas } from "../app/areas.ts";
import { Lines } from "../app/Lines.tsx";
import { Section, Thing } from "../app/Page.tsx";
import { useOpen } from "../frame/use-open.ts";
import { Button } from "../kit/Button.tsx";
import { CopyAs } from "../kit/CopyAs.tsx";
import { Becomes, Was } from "../kit/Plan.tsx";
import type { Load } from "../lib/load.ts";
import { ready } from "../lib/load.ts";
import { exactTime } from "../lib/time.ts";
import { type AuditEntry, Sentence } from "../log/Sentence.tsx";
import { words } from "./Entry.words.ts";
import { kinds } from "./kinds.words.ts";
import "../kit/Plan.css";
import "../kit/Values.css";
import "./Audit.css";

const settings = fromAreas("settings");

/** A setting that the log keeps as a number, said as a time. */
const said = (field: string, value: string): string => {
  if (value === "") return words.nothing;
  const number = Number(value);
  if (field === "longest_hours" && Number.isInteger(number)) return words.hours(number);
  if (field === "idle_minutes" && Number.isInteger(number)) return words.minutes(number);
  return value;
};

/** Where the log stopped somebody, which Hallkeep can explain by the number that they were shown. */
const STOPPED = /^(app_refused|app_request_refused|sign_in_refused)$/;

/**
 * One entry of the log, beside it. The API gives none by its id, so it is found among those of
 * its moment, which the address names.
 */
export default function Entry({ id }: { id: string }) {
  const [entry = "", at = ""] = id.split("@");
  const moment = Date.parse(at);
  const until = Number.isNaN(moment) ? at : new Date(moment + 1000).toISOString();
  const log = useList("/audit-log", {}, { from: at, until });
  const found: Load<AuditEntry | undefined> =
    log.load.state === "ready" ? ready(log.load.value.find((one) => one.id === entry)) : log.load;
  return (
    <Thing
      of={found}
      kind={words.kind}
      title={(it) => (it === undefined ? words.title : (kinds[it.kind]?.title ?? words.title))}
    >
      {(it) => (it === undefined ? <p>{words.gone}</p> : <Inside entry={it} />)}
    </Thing>
  );
}

const Inside = ({ entry }: { entry: AuditEntry }) => {
  const { show } = useOpen();
  const { details, actor, reference } = entry;
  const more = Object.entries(words.labels).flatMap(([name, label]) => {
    const value = (details as Record<string, unknown>)[name];
    return typeof value === "string" || typeof value === "number"
      ? [{ label, value: String(value) }]
      : [];
  });
  const changes = details.changes ?? [];
  // The address that it came from is given with an entry by its own route, later.
  const cameFrom: string | undefined = undefined;
  return (
    <>
      <p className="theirs">
        <Sentence entry={entry} />
      </p>
      <dl className="values">
        <Row label={words.who}>
          {actor.name === null ? (
            words.whoKind[actor.kind]
          ) : (
            <>
              <bdi>{actor.name}</bdi>, {words.whoKind[actor.kind]}
            </>
          )}
        </Row>
        <Row label={words.when}>{exactTime(new Date(entry.at))}</Row>
        {entry.key !== null && <Key id={entry.key} />}
        {cameFrom !== undefined && <Row label={words.from}>{cameFrom}</Row>}
      </dl>
      {changes.length > 0 && (
        <Section title={words.changes}>
          <div className="changes-made">
            <Lines label={words.changes}>
              {changes.map((change) => (
                <li key={change.field} className="theirs">
                  <p>
                    <b>{settings[change.field] ?? change.field}</b>
                  </p>
                  <p>
                    <Was>
                      <bdi>{said(change.field, change.from)}</bdi>
                    </Was>{" "}
                    <Becomes>
                      <bdi>{said(change.field, change.to)}</bdi>
                    </Becomes>
                  </p>
                </li>
              ))}
            </Lines>
          </div>
        </Section>
      )}
      {(entry.plan !== null || reference !== null || more.length > 0) && (
        <dl className="values">
          {entry.plan !== null && <Row label={words.plan}>{words.planOf(details.file)}</Row>}
          {reference !== null && <Row label={words.reference}>{reference}</Row>}
          {more.map((one) => (
            <Row key={one.label} label={one.label}>
              <bdi>{one.value}</bdi>
            </Row>
          ))}
        </dl>
      )}
      {entry.approval !== null && <p>{words.approval}</p>}
      {reference !== null && STOPPED.test(entry.kind) && (
        <div className="buttons">
          <Button onClick={() => show(`reference.${reference}`)}>{words.why}</Button>
        </div>
      )}
      {reference !== null && <CopyAs command={`hallkeep audit --reference ${reference}`} />}
    </>
  );
};

const Row = ({ label, children }: { label: string; children: React.ReactNode }) => (
  <div className="value">
    <dt>{label}</dt>
    <dd className="theirs">
      <span>{children}</span>
    </dd>
  </div>
);

/** Whose key it was, and who made it, as the list of keys says. */
const Key = ({ id }: { id: string }) => {
  const keys = useList("/keys", {});
  if (keys.load.state !== "ready") return null;
  const key = keys.load.value.find((one) => one.id === id);
  return (
    <Row label={words.key}>
      <bdi>
        {key === undefined
          ? words.keyUnknown
          : words.keyOf(key.agent.name, key.made_by.name ?? undefined)}
      </bdi>
    </Row>
  );
};
