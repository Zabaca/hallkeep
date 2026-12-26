import type { Answer } from "../api/client.ts";
import { useOrganization } from "../api/organization.ts";
import { useList, useRead } from "../api/read.ts";
import type { components } from "../api/schema.ts";
import { thingId } from "../app/areas.ts";
import { Lines } from "../app/Lines.tsx";
import { Handle, Section } from "../app/Page.tsx";
import { useOpen } from "../frame/use-open.ts";
import { Button } from "../kit/Button.tsx";
import { byName } from "../lib/by-name.ts";
import type { Load } from "../lib/load.ts";
import { clockTime } from "../lib/time.ts";
import { HappenedTo } from "../log/Happened.tsx";
import { words } from "./Left.words.ts";
import { moment } from "./moment.ts";
import { type Report, reportOf } from "./report.ts";
import { words as shared } from "./shared.words.ts";
import "./people.css";

type Person = Answer<"get", "/people/{person}">;
type App = Answer<"get", "/apps">["items"][number];

const FIVE_MINUTES = 5 * 60 * 1000;
const MOST = 200;

/** One app that may still know them. */
interface Known {
  id: string;
  title: string;
  /** As the app is now; not there when it is not among the apps here. */
  app: App | undefined;
  /** When they last signed in there, as far as the log goes. */
  last: string | undefined;
  /** Why it could not be told that sign-ins had ended. */
  untold: string | undefined;
}

/**
 * Someone who left: what is still to do by hand and where, what the apps notice, and what ended.
 * Nothing is said to be done that Hallkeep could not see.
 */
export const Left = ({ person }: { person: Person }) => {
  const organization = useOrganization();
  const { show } = useOpen();
  const id = person.id;
  const ended = person.ended_at ?? "";
  const report = reportOf(organization, id, ended);
  const apps = useList("/apps", {});
  const signed = useList("/audit-log", {}, { actor: id, kind: "app_opened" }, MOST);
  const untold = useList("/audit-log", {}, { kind: "sign_out_not_told", from: ended }, MOST);
  const invitations = useList("/invitations", {}, { state: "open" });
  const back = useList("/invitations", {}, { state: "open", address: person.address });
  const keys = useList("/keys", {});
  const settings = useRead("", {});

  const openAgain = back.load.state === "ready" ? back.load.value[0] : undefined;
  const known = knownOf(report, apps.load, signed.load, untold.load);
  const waiting =
    invitations.load.state === "ready"
      ? invitations.load.value.filter((one) => one.made_by.id === id)
      : [];
  // What the answer to the ending listed, and what the list of keys shows as theirs now.
  const agents = [
    ...new Set([
      ...(report?.agents ?? []),
      ...(keys.load.state === "ready"
        ? keys.load.value
            .filter((key) => key.made_by.id === id && key.state === "works")
            .map((key) => key.agent.name)
        : []),
    ]),
  ];
  const count = known.length + (agents.length > 0 ? 1 : 0) + waiting.length;
  const read = signed.load.state !== "loading" && apps.load.state !== "loading";
  const days = settings.load.state === "ready" ? settings.load.value.audit_kept_days : undefined;
  const until = new Date(Date.parse(ended) + FIVE_MINUTES);
  // The accent only right after it was done, when this waits for whoever did it.
  const fresh = report !== undefined && count > 0;

  return (
    <>
      <p>{words.left(moment(ended))}</p>

      <Section title={words.hand.title(count)}>
        <div className={fresh ? "waiting ask" : "stack-tight"}>
          {signed.load.state === "failed" && <p>{words.hand.noLog}</p>}
          {!read && <p role="status">…</p>}
          {count > 0 && (
            <Lines label={words.hand.title(0)}>
              {known.map((one) => (
                <li key={one.id} className="outcome">
                  <p>
                    <Handle kind="app" id={one.id} name={one.title} /> {words.hand.account}
                  </p>
                  <p className="soft">
                    {one.last === undefined
                      ? words.hand.notSigned
                      : words.hand.signed(moment(one.last))}
                  </p>
                  {one.app?.launch_address != null && (
                    <p>
                      <a href={one.app.launch_address} target="_blank" rel="noreferrer">
                        {words.hand.open(one.title)}
                      </a>
                    </p>
                  )}
                </li>
              ))}
              {agents.length > 0 && (
                <li className="outcome">
                  <p>{words.hand.keys(shared.list(agents))}</p>
                </li>
              )}
              {waiting.map((one) => (
                <li key={one.id} className="outcome">
                  <p>{words.hand.invitation(one.address)}</p>
                  <button
                    type="button"
                    className="link-button"
                    onClick={() => show(thingId("invitation", one.id))}
                  >
                    {words.back.see}
                  </button>
                </li>
              ))}
            </Lines>
          )}
          {read && known.length === 0 && signed.load.state === "ready" && (
            <p>{words.hand.nothing}</p>
          )}
          {report !== undefined ? (
            <p className="soft">{words.hand.fromNow}</p>
          ) : (
            days !== undefined && <p className="soft">{words.hand.from(days)}</p>
          )}
        </div>
      </Section>

      <Section title={words.notice.title}>
        <p>
          {Date.now() < until.getTime() ? words.notice.soon(clockTime(until)) : words.notice.past}
        </p>
        {known.length > 0 && (
          <Lines label={words.notice.title}>
            {known.map((one) => (
              <li key={one.id} className="outcome">
                <p>
                  <Handle kind="app" id={one.id} name={one.title} />
                </p>
                <p>{noticeOf(one, apps.load.state)}</p>
              </li>
            ))}
          </Lines>
        )}
      </Section>

      <Section title={words.ended.title}>
        <Lines label={words.ended.title}>
          {endedOf(report, organization.title).map((line) => (
            <li key={line} className="outcome">
              <p>{line}</p>
            </li>
          ))}
        </Lines>
      </Section>

      <Section title={words.back.title}>
        <p>{words.back.how}</p>
        <div className="buttons">
          {openAgain !== undefined ? (
            <Button onClick={() => show(thingId("invitation", openAgain.id))}>
              {words.back.see}
            </Button>
          ) : (
            organization.may("manage_people") &&
            back.load.state === "ready" && (
              <Button onClick={() => show(`new-person.${id}`)}>{words.back.again}</Button>
            )
          )}
        </div>
      </Section>

      {organization.may("read_audit_log") && (
        <Section title={words.lately}>
          <HappenedTo id={id} />
        </Section>
      )}
    </>
  );
};

type Entry = components["schemas"]["AuditEntry"];

/** The apps that may still know them: those the log shows, and those they could open until now. */
const knownOf = (
  report: Report | undefined,
  apps: Load<App[]>,
  signed: Load<Entry[]>,
  untold: Load<Entry[]>,
): Known[] => {
  const now = new Map(apps.state === "ready" ? apps.value.map((app) => [app.id, app]) : []);
  const titles = new Map<string, string>();
  const last = new Map<string, string>();
  for (const one of report?.apps ?? []) titles.set(one.id, one.title);
  // The newest first.
  for (const entry of signed.state === "ready" ? signed.value : []) {
    const { app } = entry.details;
    if (app === undefined) continue;
    if (!last.has(app.id)) last.set(app.id, entry.at);
    if (!titles.has(app.id)) titles.set(app.id, app.title);
  }
  const why = new Map<string, string>();
  for (const entry of untold.state === "ready" ? untold.value : []) {
    const { app, why: said } = entry.details;
    if (app !== undefined && said !== undefined && !why.has(app.id)) why.set(app.id, said);
  }
  const known = [...titles].map(([id, title]) => ({
    id,
    title: now.get(id)?.title ?? title,
    app: now.get(id),
    last: last.get(id),
    untold: why.get(id),
  }));
  return byName(known, (one) => one.title);
};

/** How an app learns that they are out, as it is set up. */
const noticeOf = (one: Known, apps: Load<unknown>["state"]): string => {
  if (one.untold !== undefined) return words.notice.untold(one.untold);
  if (one.app === undefined) return apps === "ready" ? words.notice.gone : words.notice.unread;
  if (one.app.oidc.front_check_address !== null) return words.notice.front;
  return one.app.oidc.tell_sign_out_address === null ? words.notice.notTold : words.notice.told;
};

const endedOf = (report: Report | undefined, organization: string): string[] => {
  const membership = words.ended.membership(organization);
  if (report === undefined) return [membership, words.ended.access, words.ended.signIns];
  const { groups, apps, roles, agents } = report;
  return [
    membership,
    ...(groups.length === 0 ? [] : [words.ended.groups(shared.list(groups))]),
    ...(apps.length === 0
      ? []
      : [words.ended.apps(apps.length, shared.list(apps.map((app) => app.title)))]),
    words.ended.signIns,
    ...(roles.length === 0 ? [] : [words.ended.roles(shared.list(roles))]),
    ...(agents.length === 0 ? [] : [words.ended.keys(shared.list(agents))]),
  ];
};
