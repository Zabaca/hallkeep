import { type ReactNode, useEffect, useRef, useState } from "react";
import type { Answer } from "../api/client.ts";
import { useOrganization } from "../api/organization.ts";
import { useList } from "../api/read.ts";
import { thingId } from "../app/areas.ts";
import { Lines } from "../app/Lines.tsx";
import { Handle, Section } from "../app/Page.tsx";
import { useOpen } from "../frame/use-open.ts";
import { Button } from "../kit/Button.tsx";
import { CopyButton } from "../kit/CopyButton.tsx";
import { Loaded } from "../kit/Loaded.tsx";
import { Name } from "../kit/Name.tsx";
import { moveFocus } from "../lib/focus.ts";
import "../kit/Waiting.css";
import { byName } from "../lib/by-name.ts";
import { clockTime, dayName, fullDay } from "../lib/time.ts";
import {
  agentsOf,
  askersOf,
  type Departure,
  type LeftApp,
  onlyOf,
  useDeparture,
} from "./departure.ts";
import { unreadOf, words } from "./Left.words.ts";
import { until as afterUntil } from "./moment.ts";
import { NameOut } from "./NameOut.tsx";
import { words as shared } from "./shared.words.ts";
import "./people.css";
import "./print.css";
import { Done } from "./Done.tsx";
import { makerOf } from "./maker.ts";
import { useOpenedToPrint, useSaid } from "./use-opened-to-print.ts";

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
  const only = onlyOf(organization, person.id, person.ended_at);
  const headline = <Headline>{words.noMore(organization.title)}</Headline>;
  return (
    <>
      {only !== undefined ? (
        <OnlyReport report={only} />
      ) : organization.may("read_audit_log") ? (
        <Written person={person} />
      ) : (
        <>
          {headline}
          <p>{words.ownStays}</p>
          <p>{words.closed}</p>
        </>
      )}
      {/* With the address taken out there is nobody to write to. */}
      {person.name_removed_at === null && <Back person={person} />}
      <NameOut person={person} />
    </>
  );
};

/**
 * How it stands, in one sentence. It takes the focus from what was opened around it, so that whoever
 * cannot see is told that the end that they asked for happened, and not only that a person is there.
 */
const Headline = ({ children }: { children: ReactNode }) => {
  const line = useRef<HTMLParagraphElement>(null);
  useEffect(() => {
    const at = document.activeElement;
    if (at === document.body || at?.classList.contains("leaf-thing")) {
      moveFocus(line.current, { preventScroll: true });
    }
  }, []);
  return (
    <p className="told-large" ref={line} tabIndex={-1}>
      {children}
    </p>
  );
};

/** What the end answered, which was written nowhere. */
export const OnlyReport = ({ report, self = false }: { report: Departure; self?: boolean }) => {
  const organization = useOrganization();
  const top = useRef<HTMLDivElement>(null);
  // It takes the place of the question, and of the button that had the focus.
  useEffect(() => {
    if (self) moveFocus(top.current);
  }, [self]);
  return (
    <div className="stack" ref={top} tabIndex={-1}>
      <p className="told-large">
        {self ? words.youOut(organization.title) : words.noMore(organization.title)}
      </p>
      {!self && <p>{words.ownStays}</p>}
      <div className="waiting ask">
        <p>
          <b>{words.only}</b>
        </p>
        <div>
          <CopyButton text={JSON.stringify(report, null, 2)} what={words.copy} />
        </div>
      </div>
      <Report report={report} />
    </div>
  );
};

/** The report as it can be read for as long as the log is kept. */
const Written = ({ person }: { person: Person }) => {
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

  const back = departure.load.state === "ready" ? departure.load.value.person : undefined;
  const { when } = useSaid();

  return (
    <>
      <Headline>
        {back?.is_here === true
          ? words.back(back.back_since === null ? undefined : when(back.back_since))
          : words.noMore(organization.title)}
      </Headline>
      {back?.is_here === false && <p>{words.ownStays}</p>}
      <Loaded of={departure.load} what={words.hand.title}>
        {(report) => <Report report={report} removed={person.name_removed_at !== null} />}
      </Loaded>
    </>
  );
};

const Report = ({
  report,
  removed = false,
}: {
  report: Departure;
  /** Whether their name and address were taken out since. */
  removed?: boolean;
}) => {
  const organization = useOrganization();
  const { show } = useOpen();
  const until = Date.parse(report.tokens_until ?? "");
  const now = useNowAndAt(until);
  const apps = byName(report.apps, (app) => app.title);
  // Without that part nobody can say who did not sign in.
  const blind = report.unread.includes("apps_opened") || report.log_since === null;
  // Nor, without it or what they could open, that there is no app at all.
  const partly = blind || report.unread.includes("access");
  const isUsed = (app: LeftApp) =>
    blind ||
    app.last_opened_at !== null ||
    app.sign_ins.state !== "none" ||
    app.account !== "by_hand" ||
    app.account_notes.length > 0;
  // Those that wait come first.
  const used = apps.filter(isUsed).sort((one, other) => rankOf(one) - rankOf(other));
  const unused = apps.filter((app) => !isUsed(app));
  // Why an account is to be removed, where one is: not where Hallkeep sees to it, or they keep it.
  const isBack = report.at !== null && report.person.is_here;
  const unsure = report.unread.some((part) => part === "accounts" || part === "customers");
  const byHand = isBack ? words.hand.ask : unsure ? words.hand.unsure : undefined;
  const removes = byHand === undefined && used.some((app) => app.account === "by_hand");
  const isLookedAfter = apps.some((app) => app.account !== "by_hand" && app.account !== "stays");
  const agents = agentsOf(report);
  // The colour goes once each account that waits has been seen to.
  const waits = used.some(
    (app) => app.ticked === null && (app.line !== null || !seenTo.includes(app.account)),
  );
  // Who can have the old account: whoever is invited at their address next, and they themselves.
  const theirs = apps.filter((app) => app.account !== "stays");
  const hand = isLookedAfter ? words.hand.titleAccounts : words.hand.title;
  const open = theirs.filter((app) => app.anybody_may_sign_up).map((app) => app.title);
  const page = useRef<HTMLDivElement>(null);
  useOpenedToPrint(page);
  const { onPaper, when } = useSaid();
  // Null only when the log could not be read at all, and then no app is said to be unused.
  const since = report.log_since === null ? "" : afterUntil(report.log_since, when);
  const unread = unreadOf(report);
  const files = report.files.length + report.files_unknown.length;
  const { by, at } = report;
  const who = by === null ? undefined : makerOf(organization, by, onPaper);

  return (
    <div className="stack report" ref={page}>
      <div className="stack-tight">
        {at !== null && <p className="soft">{words.ended(when(at), who)}</p>}
        {report.due !== null && <p className="soft">{words.onDate(when(report.due))}</p>}
        {unread !== undefined && (
          <p>
            <b>{unread}</b>
          </p>
        )}
      </div>

      <Section title={hand}>
        {used.length > 0 ? (
          <div className={waits ? "waiting ask" : "stack"}>
            {removes && <p>{words.hand.same}</p>}
            <Lines label={hand}>
              {used.map((app) => (
                <li key={app.id} className="outcome">
                  <p>
                    <Titled app={app} />
                  </p>
                  {app.last_opened_at !== null ? (
                    <p>{words.hand.signed(when(app.last_opened_at))}</p>
                  ) : (
                    blind && <p>{words.hand.signedUnread}</p>
                  )}
                  <p>
                    <b>{(app.account === "by_hand" ? byHand : undefined) ?? todoFor(app, when)}</b>{" "}
                    {noticeOf(app, when)}
                  </p>
                  <Account app={app} />
                  <OpenApp app={app} />
                  <Done report={report} of={app} what={words.done.app(app.title)} />
                </li>
              ))}
            </Lines>
            {removes && <p>{words.ownPassword}</p>}
          </div>
        ) : (
          <p>{partly ? words.hand.noneUnread : words.hand.none}</p>
        )}
        {unused.length > 0 && (
          <details className="more">
            <summary>{words.hand.unused(unused.length, used.length > 0, since)}</summary>
            {byHand === undefined && <p>{words.hand.same}</p>}
            <Lines label={words.hand.title}>
              {unused.map((app) => (
                <li key={app.id} className="outcome">
                  <p>
                    <Titled app={app} /> {byHand ?? words.hand.removeIf}
                  </p>
                  <OpenApp app={app} />
                </li>
              ))}
            </Lines>
          </details>
        )}
        {(agents.length > 0 ||
          report.invitations.length > 0 ||
          report.logins.length > 0 ||
          files > 0) && (
          <Lines label={words.hand.title}>
            {report.keys.map((key) => {
              const same = report.keys.filter((one) => one.agent.id === key.agent.id);
              const at = same.indexOf(key) + 1;
              return (
                <li key={key.id} className="outcome">
                  <p>{words.hand.key(key.agent.name, at, same.length)}</p>
                  <Done
                    report={report}
                    of={key}
                    what={words.done.key(key.agent.name, at, same.length)}
                  />
                </li>
              );
            })}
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
                <Done report={report} of={one} what={words.done.invitation(one.address)} />
              </li>
            ))}
            {report.logins.map((one) => (
              <li key={one.id} className="outcome">
                <p>
                  {one.server === null
                    ? words.hand.login(
                        one.title,
                        one.certificates.length,
                        one.sign_in_address !== null,
                      )
                    : words.hand.server(
                        one.title,
                        one.server.issuer,
                        one.server.set_up,
                        one.server.client_set,
                      )}
                </p>
                <button
                  type="button"
                  className="link-button"
                  onClick={() => show(thingId("outside", one.id))}
                >
                  {words.hand.seeLogin}
                </button>
                <Done report={report} of={one} what={words.done.login(one.title)} />
              </li>
            ))}
            {report.files.map((named) => (
              <li key={named.file} className="outcome">
                <p>
                  {named.in_effect || named.planned_at === null
                    ? words.hand.file(named.file)
                    : words.hand.planned(named.file, when(named.planned_at))}
                </p>
                <Done report={report} of={named} what={words.done.file(named.file)} />
              </li>
            ))}
            {report.files_unknown.map((file) => (
              <li key={`unknown ${file}`} className="outcome">
                <p>{words.hand.unknownFile(file)}</p>
              </li>
            ))}
          </Lines>
        )}
        {theirs.length > 0 && !removed && !isBack && (
          <p>{words.hand.next(report.person.address, unsure)}</p>
        )}
        {open.length > 0 && !isBack && <p>{words.hand.openToAll(shared.list(open))}</p>}
        {now < until && <p>{words.until(clockUntil(until, onPaper))}</p>}
        {onPaper && (
          <p className="soft small">
            {words.zone(Intl.DateTimeFormat().resolvedOptions().timeZone)}
          </p>
        )}
        <p className="soft small">
          {!isLookedAfter && words.unseen}{" "}
          {!removes && !isBack && (used.length === 0 || unused.length > 0) && words.ownPassword}{" "}
          {report.kept_until !== null &&
            words.kept(
              onPaper
                ? fullDay(new Date(report.kept_until))
                : dayName(new Date(report.kept_until), new Date()),
            )}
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
      <div className="buttons">
        <Button onClick={() => window.print()}>{words.print}</Button>
      </div>
    </div>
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

const todoFor = (app: LeftApp, when: (at: string) => string): string => {
  switch (app.account) {
    case "by_hand":
      return app.last_opened_at === null ? words.hand.removeIf : words.hand.remove;
    case "closed":
      return words.hand.closed(app.account_closed_at === null ? null : when(app.account_closed_at));
    case "being_closed":
      return words.hand.beingClosed;
    case "waits_for_person":
      return words.hand.waitsForPerson;
    case "not_sure":
      return words.hand.notSure;
    case "none_known":
      return words.hand.noneKnown;
    case "stays":
      return words.hand.stays;
    default:
      return words.hand.look;
  }
};

/** Of these there is nothing to do, but where the report has a line for them. */
const seenTo: readonly LeftApp["account"][] = ["closed", "being_closed", "none_known", "stays"];

const ranks: Partial<Record<LeftApp["account"], number>> = {
  waits_for_person: 0,
  not_sure: 1,
  being_closed: 2,
  by_hand: 3,
  closed: 4,
  none_known: 5,
  stays: 6,
};

/** A word that this page does not know may be open. */
const rankOf = (app: LeftApp): number => ranks[app.account] ?? 1;

/** What there is to know beside what became of the account, and where to answer. */
const Account = ({ app }: { app: LeftApp }) => {
  const { show } = useOpen();
  const inApp = app.account_in_app;
  // What is said above says these already.
  const notes = app.account_notes.filter((note) => note.code !== "still_have_app");
  return (
    <>
      {notes.map((note) => (
        <p key={note.code}>
          {note.detail}
          {/* A request of the API is not for this page. */}
          {!note.fix.includes('"') && ` ${note.fix}`}
        </p>
      ))}
      {inApp !== null && <p>{words.hand.inApp(inApp.user_name || inApp.name || inApp.id)}</p>}
      {app.account === "waits_for_person" && app.is_here === true && (
        <button type="button" className="link-button" onClick={() => show(thingId("app", app.id))}>
          {words.hand.answer}
        </button>
      )}
    </>
  );
};

/** The time until which, with the day where it is read on another one. */
const clockUntil = (until: number, onPaper: boolean): string => {
  const at = new Date(until);
  return onPaper ? `${clockTime(at)} on ${fullDay(at)}` : clockTime(at);
};

/** How this app learns that they are out. */
const noticeOf = (app: LeftApp, when: (at: string) => string): string => {
  // Their sign-ins as a member end as all do, and as a customer they sign in again.
  if (app.account === "stays") return "";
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
        return at === null ? words.notice.unknown : words.notice.told(when(at));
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
  const asked = report.requests;
  return [
    words.what.membership(organization),
    ...(groups.length === 0 ? [] : [words.what.groups(shared.list(groups))]),
    ...(apps.length === 0
      ? []
      : [words.what.apps(apps.length, shared.list(apps.map((app) => app.title)))]),
    words.what.signIns,
    ...(roles.length === 0 ? [] : [words.what.roles(shared.list(roles))]),
    ...(agents.length === 0 ? [] : [words.what.keys(shared.list(agents))]),
    ...(asked.length === 0
      ? []
      : [words.what.requests(asked.length, shared.list(askersOf(report)))]),
  ];
};
