import { useEffect, useState } from "react";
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
type Entry = components["schemas"]["AuditEntry"];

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

/** Now, and again once that moment is past, so that what was said until then goes. */
const useNowAndAt = (moment: number): number => {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    if (now >= moment) return;
    const timer = setTimeout(() => setNow(Date.now()), moment - now + 500);
    return () => clearTimeout(timer);
  }, [now, moment]);
  return now;
};

/**
 * Someone who left, as someone on a bad day reads it: that they are out, then one row for each app
 * with all that is known of it. Nothing is said to be done that Hallkeep could not see.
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
  const until = Date.parse(ended) + FIVE_MINUTES;
  const now = useNowAndAt(until);

  const openAgain = back.load.state === "ready" ? back.load.value[0] : undefined;
  const known = knownOf(report, apps.load, signed.load, untold.load);
  // Without the log nobody can say who did not sign in.
  const unread = signed.load.state === "failed";
  const used = known.filter((one) => unread || one.last !== undefined);
  const unused = known.filter((one) => !unread && one.last === undefined);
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
  const read = signed.load.state !== "loading" && apps.load.state !== "loading";
  const days = settings.load.state === "ready" ? settings.load.value.audit_kept_days : undefined;

  return (
    <>
      <div className="stack-tight">
        <p className="told-large">{words.noMore(organization.title)}</p>
        <Ended id={id} at={ended} />
      </div>

      <Section title={words.hand.title}>
        {!read && <p role="status">…</p>}
        {unread && <p>{words.hand.noLog}</p>}
        {used.length > 0 && (
          <div className="waiting ask">
            <Lines label={words.hand.title}>
              {used.map((one) => (
                <li key={one.id} className="outcome">
                  <p>
                    <Handle kind="app" id={one.id} name={one.title} />
                  </p>
                  {one.last !== undefined && <p>{words.hand.signed(moment(one.last))}</p>}
                  <p>
                    <b>{one.last === undefined ? words.hand.removeIf : words.hand.remove}</b>{" "}
                    {noticeOf(one, apps.load.state)}
                  </p>
                  <OpenApp of={one} />
                </li>
              ))}
            </Lines>
            {/* Why the account is to be removed. */}
            <p>{words.ownPassword}</p>
          </div>
        )}
        {read && !unread && used.length === 0 && <p>{words.hand.none}</p>}
        {unused.length > 0 && (
          <details className="more">
            <summary>{words.hand.unused(unused.length, used.length > 0)}</summary>
            <Lines label={words.hand.title}>
              {unused.map((one) => (
                <li key={one.id} className="outcome">
                  <p>
                    <Handle kind="app" id={one.id} name={one.title} /> {words.hand.removeIf}
                  </p>
                  <OpenApp of={one} />
                </li>
              ))}
            </Lines>
          </details>
        )}
        {(agents.length > 0 || waiting.length > 0) && (
          <Lines label={words.hand.title}>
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
                  {words.hand.see}
                </button>
              </li>
            ))}
          </Lines>
        )}
        {now < until && <p>{words.until(clockTime(new Date(until)))}</p>}
        <p className="soft small">
          {words.unseen} {used.length === 0 && words.ownPassword}{" "}
          {days !== undefined && words.kept(days)}
        </p>
      </Section>

      <details className="more">
        <summary>{words.what.title}</summary>
        <div className="stack-tight">
          <Lines label={words.what.title}>
            {endedOf(report, organization.title).map((line) => (
              <li key={line} className="outcome">
                <p>{line}</p>
              </li>
            ))}
          </Lines>
          {organization.may("read_audit_log") && (
            <Section title={words.what.lately}>
              <HappenedTo id={id} />
            </Section>
          )}
        </div>
      </details>

      {openAgain !== undefined ? (
        <div className="stack-tight">
          <p>{words.open}</p>
          <div className="buttons">
            <Button onClick={() => show(thingId("invitation", openAgain.id))}>
              {words.hand.see}
            </Button>
          </div>
        </div>
      ) : (
        organization.may("manage_people") &&
        back.load.state === "ready" && (
          <div className="buttons">
            <Button onClick={() => show(`new-person.${id}`)}>{words.again}</Button>
          </div>
        )
      )}
    </>
  );
};

/** When, and by whom as far as the log says. */
const Ended = ({ id, at }: { id: string; at: string }) => {
  const organization = useOrganization();
  return organization.may("read_audit_log") ? (
    <EndedBy id={id} at={at} />
  ) : (
    <p className="soft">{words.ended(moment(at), undefined)}</p>
  );
};

const EndedBy = ({ id, at }: { id: string; at: string }) => {
  const { caller } = useOrganization();
  const log = useList("/audit-log", {}, { about: id, kind: "membership_ended" }, 1);
  const actor = log.load.state === "ready" ? log.load.value[0]?.actor : undefined;
  const by =
    actor === undefined
      ? undefined
      : actor.id === caller.id
        ? words.you
        : actor.kind === "operator"
          ? words.operator
          : (actor.name ?? undefined);
  return <p className="soft">{words.ended(moment(at), by)}</p>;
};

/** Where to go to remove them, when the app has a page to go to. */
const OpenApp = ({ of }: { of: Known }) =>
  of.app?.launch_address == null ? null : (
    <p>
      <a href={of.app.launch_address} target="_blank" rel="noreferrer">
        {words.hand.open(of.title)}
      </a>
    </p>
  );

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
  const membership = words.what.membership(organization);
  if (report === undefined) return [membership, words.what.access, words.what.signIns];
  const { groups, apps, roles, agents } = report;
  return [
    membership,
    ...(groups.length === 0 ? [] : [words.what.groups(shared.list(groups))]),
    ...(apps.length === 0
      ? []
      : [words.what.apps(apps.length, shared.list(apps.map((app) => app.title)))]),
    words.what.signIns,
    ...(roles.length === 0 ? [] : [words.what.roles(shared.list(roles))]),
    ...(agents.length === 0 ? [] : [words.what.keys(shared.list(agents))]),
  ];
};
