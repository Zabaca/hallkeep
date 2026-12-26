import { useEffect, useRef, useState } from "react";
import type { Answer } from "../api/client.ts";
import { useOrganization } from "../api/organization.ts";
import { useList } from "../api/read.ts";
import { thingId } from "../app/areas.ts";
import { Lines } from "../app/Lines.tsx";
import { Handle, Section } from "../app/Page.tsx";
import { useOpen } from "../frame/use-open.ts";
import { Button } from "../kit/Button.tsx";
import { Loaded } from "../kit/Loaded.tsx";
import { Name } from "../kit/Name.tsx";
import "../kit/Waiting.css";
import { byName } from "../lib/by-name.ts";
import { clockTime, dayName } from "../lib/time.ts";
import { agentsOf, type Departure, type LeftApp, useDeparture } from "./departure.ts";
import { words } from "./Left.words.ts";
import { moment } from "./moment.ts";
import { words as shared } from "./shared.words.ts";
import "./people.css";

type Person = Answer<"get", "/people/{person}">;

/** How often a report is read again while an app is still being told, and how many times. */
const AGAIN_AFTER = 5_000;
const AGAIN_AT_MOST = 60;

/** Now, and again once that moment is past, so that what was said until then goes. */
const useNowAndAt = (moment: number): number => {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    if (Number.isNaN(moment) || now >= moment) return;
    const timer = setTimeout(() => setNow(Date.now()), moment - now + 500);
    return () => clearTimeout(timer);
  }, [now, moment]);
  return now;
};

/**
 * Someone who left, as someone on a bad day reads it: that they are out, then one row for each app
 * with all that is known of it. All of it is Hallkeep's own report; the page adds nothing.
 */
export const Left = ({ person }: { person: Person }) => {
  const organization = useOrganization();
  const departure = useDeparture(person.id, false);
  const telling =
    departure.load.state === "ready" &&
    departure.load.value.apps.some((app) => app.sign_ins.state === "telling");

  // The report says later how it went.
  const asked = useRef(0);
  const { fresh } = departure;
  useEffect(() => {
    if (!telling || asked.current >= AGAIN_AT_MOST) return;
    const timer = setInterval(() => {
      asked.current += 1;
      if (asked.current >= AGAIN_AT_MOST) clearInterval(timer);
      // What was read stays when it cannot be read again.
      fresh().catch(() => {});
    }, AGAIN_AFTER);
    return () => clearInterval(timer);
  }, [telling, fresh]);

  return (
    <>
      <p className="told-large">{words.noMore(organization.title)}</p>
      <Loaded of={departure.load} what={words.hand.title}>
        {(report) => <Report report={report} />}
      </Loaded>
      <Back person={person} />
    </>
  );
};

const Report = ({ report }: { report: Departure }) => {
  const organization = useOrganization();
  const { show } = useOpen();
  const until = Date.parse(report.tokens_until ?? "");
  const now = useNowAndAt(until);
  const apps = byName(report.apps, (app) => app.title);
  // Without that part nobody can say who did not sign in.
  const blind = report.unread.includes("apps_opened");
  // Nor, without it or what they could open, that there is no app at all.
  const partly = blind || report.unread.includes("access");
  const isUsed = (app: LeftApp) =>
    blind ||
    app.last_opened_at !== null ||
    app.sign_ins.state !== "none" ||
    app.account !== "by_hand";
  const used = apps.filter(isUsed);
  const unused = apps.filter((app) => !isUsed(app));
  const agents = agentsOf(report);
  const since = dayName(new Date(report.log_since), new Date());
  const { by, at } = report;
  const who =
    by === null
      ? undefined
      : by.id === organization.caller.id
        ? words.you
        : by.kind === "operator"
          ? words.operator
          : (by.name ?? undefined);

  return (
    <>
      <div className="stack-tight">
        {at !== null && <p className="soft">{words.ended(moment(at), who)}</p>}
        {report.unread.length > 0 && (
          <p>
            <b>
              {words.unread(
                shared.list(report.unread.map((part) => words.parts[part] ?? words.part)),
              )}
            </b>
          </p>
        )}
      </div>

      <Section title={words.hand.title}>
        {used.length > 0 ? (
          <div className="waiting ask">
            <Lines label={words.hand.title}>
              {used.map((app) => (
                <li key={app.id} className="outcome">
                  <p>
                    <Titled app={app} />
                  </p>
                  {app.last_opened_at !== null ? (
                    <p>{words.hand.signed(moment(app.last_opened_at))}</p>
                  ) : (
                    blind && <p>{words.hand.signedUnread}</p>
                  )}
                  <p>
                    <b>{todoFor(app)}</b> {noticeOf(app)}
                  </p>
                  <OpenApp app={app} />
                </li>
              ))}
            </Lines>
            {/* Why the account is to be removed. */}
            <p>{words.ownPassword}</p>
          </div>
        ) : (
          <p>{partly ? words.hand.noneUnread : words.hand.none}</p>
        )}
        {unused.length > 0 && (
          <details className="more">
            <summary>{words.hand.unused(unused.length, used.length > 0, since)}</summary>
            <Lines label={words.hand.title}>
              {unused.map((app) => (
                <li key={app.id} className="outcome">
                  <p>
                    <Titled app={app} /> {words.hand.removeIf}
                  </p>
                  <OpenApp app={app} />
                </li>
              ))}
            </Lines>
          </details>
        )}
        {(agents.length > 0 || report.invitations.length > 0 || report.files.length > 0) && (
          <Lines label={words.hand.title}>
            {agents.length > 0 && (
              <li className="outcome">
                <p>{words.hand.keys(shared.list(agents))}</p>
              </li>
            )}
            {report.invitations.map((one) => (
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
            {report.files.map((file) => (
              <li key={file} className="outcome">
                <p>{words.hand.file(file)}</p>
              </li>
            ))}
          </Lines>
        )}
        {now < until && <p>{words.until(clockTime(new Date(until)))}</p>}
        <p className="soft small">
          {words.unseen} {used.length === 0 && words.ownPassword}{" "}
          {report.kept_until !== null &&
            words.kept(dayName(new Date(report.kept_until), new Date()))}
        </p>
      </Section>

      <details className="more">
        <summary>{words.what.title}</summary>
        <Lines label={words.what.title}>
          {endedOf(report, organization.title).map((line) => (
            <li key={line} className="outcome">
              <p>{line}</p>
            </li>
          ))}
        </Lines>
      </details>
    </>
  );
};

/** Coming back is by invitation. */
const Back = ({ person }: { person: Person }) => {
  const organization = useOrganization();
  const { show } = useOpen();
  const back = useList("/invitations", {}, { state: "open", address: person.address });
  const open = back.load.state === "ready" ? back.load.value[0] : undefined;
  if (open !== undefined) {
    return (
      <div className="stack-tight">
        <p>{words.open}</p>
        <div className="buttons">
          <Button onClick={() => show(thingId("invitation", open.id))}>{words.hand.see}</Button>
        </div>
      </div>
    );
  }
  if (!organization.may("manage_people") || back.load.state !== "ready") return null;
  return (
    <div className="buttons">
      <Button onClick={() => show(`new-person.${person.id}`)}>{words.again}</Button>
    </div>
  );
};

/** An app by its name, which opens it when it is still here. */
const Titled = ({ app }: { app: LeftApp }) =>
  app.is_here === true ? (
    <Handle kind="app" id={app.id} name={app.title} />
  ) : (
    <Name kind="app" name={app.title} />
  );

/** Where to go to remove them, when the app has a page to go to. */
const OpenApp = ({ app }: { app: LeftApp }) =>
  app.launch_address === null ? null : (
    <p>
      <a href={app.launch_address} target="_blank" rel="noreferrer">
        {words.hand.open(app.title)}
      </a>
    </p>
  );

const todoFor = (app: LeftApp): string => {
  if (app.account !== "by_hand") return words.hand.look;
  return app.last_opened_at === null ? words.hand.removeIf : words.hand.remove;
};

/** How this app learns that they are out. */
const noticeOf = (app: LeftApp): string => {
  const gone =
    app.is_here === true
      ? ""
      : ` ${app.is_here === false ? words.notice.gone : words.notice.hereUnread}`;
  const { state, at, why } = app.sign_ins;
  const said = (() => {
    if (app.front_check) return words.notice.front;
    switch (state) {
      case "none":
        return "";
      case "unknown":
        return words.notice.unread;
      case "ended":
        return words.notice.ended;
      case "telling":
        return why === null
          ? words.notice.telling
          : `${words.notice.telling} ${words.notice.last(why)}`;
      case "told":
        return at === null ? words.notice.unknown : words.notice.told(moment(at));
      case "not_told":
        return words.notice.notTold(why);
      default:
        return words.notice.unknown;
    }
  })();
  return `${said}${gone}`;
};

const endedOf = (report: Departure, organization: string): string[] => {
  const groups = report.groups.map((group) => group.title);
  const apps = byName(
    report.apps.filter((app) => app.access.length > 0),
    (app) => app.title,
  );
  const roles = report.roles.filter((role) => role !== "member").map((role) => shared.roles[role]);
  const agents = agentsOf(report);
  return [
    words.what.membership(organization),
    ...(groups.length === 0 ? [] : [words.what.groups(shared.list(groups))]),
    ...(apps.length === 0
      ? []
      : [words.what.apps(apps.length, shared.list(apps.map((app) => app.title)))]),
    words.what.signIns,
    ...(roles.length === 0 ? [] : [words.what.roles(shared.list(roles))]),
    ...(agents.length === 0 ? [] : [words.what.keys(shared.list(agents))]),
  ];
};
