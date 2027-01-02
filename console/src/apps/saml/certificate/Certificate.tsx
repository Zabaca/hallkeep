import { useEffect, useRef, useState } from "react";
import type { Got } from "../../../api/client.ts";
import { useApi, useOrganization } from "../../../api/organization.ts";
import { readAgain, useAll, useRead } from "../../../api/read.ts";
import { Handle, Thing } from "../../../app/Page.tsx";
import { ActionButton, buttonClass } from "../../../kit/Button.tsx";
import { Confirm } from "../../../kit/Confirm.tsx";
import { ProblemView } from "../../../kit/ProblemView.tsx";
import { moveFocus } from "../../../lib/focus.ts";
import { type Load, ready } from "../../../lib/load.ts";
import { type Problem, toProblem } from "../../../lib/problem.ts";
import { words as settings } from "../../../settings/words.ts";
import { theDate } from "../../when.ts";
import { words } from "./Certificate.words.ts";
import { type Done, EachApp } from "./EachApp.tsx";
import { Ended } from "./Ended.tsx";
import {
  type App,
  activeOf,
  begin,
  isBelow,
  isOver,
  isTurnedBack,
  type Key,
  type Login,
  leaveAtOnce,
  type Now,
  newOf,
  oldOf,
  opens,
  stageOf,
  takeAway,
  usersOf,
} from "./keys.ts";
import { OneCertificate } from "./OneCertificate.tsx";
import { Shut } from "./Shut.tsx";
import { Theft } from "./Theft.tsx";
import "../../apps.css";
import "../../../kit/RuledList.css";
import "./Certificate.css";

/** What came of the last press on this visit. */
interface Said {
  /** It is chosen from how it is, and again at each look, so that it is never said over what says otherwise. */
  says: (now: Now) => string;
  app?: App | undefined;
  /** It stays when the button is gone, since some of what was pressed for can have been done. */
  problem?: Problem;
  /** The key that somebody may have, which was to be ended. */
  old?: Key | undefined;
}

/** The certificate that every app with SAML trusts: until when it is good, who has it, and going over to a new one. */
export const Certificate = () => {
  const login = useRead("/saml", {});
  // Each of them: the first page can be without one that uses SAML.
  const apps = useAll("/apps", {});
  const organization = useOrganization();
  const opening = useAll(
    "/people/{person}/apps",
    { person: organization.caller.id },
    { opens: true },
  );
  const both: Load<{ login: Login; apps: App[] }> =
    login.load.state !== "ready"
      ? login.load
      : apps.load.state !== "ready"
        ? apps.load
        : ready({ login: login.load.value, apps: apps.load.value });
  return (
    <Thing of={both} kind={settings.title} title={() => words.title}>
      {(it) => (
        <Whole
          {...it}
          mine={
            opening.load.state === "ready"
              ? new Set(opening.load.value.map((one) => one.app.id))
              : undefined
          }
          put={login.put}
        />
      )}
    </Thing>
  );
};

const Whole = ({
  login,
  apps,
  mine,
  put,
}: {
  login: Login;
  apps: App[];
  mine: ReadonlySet<string> | undefined;
  put: (got: Got<Login>) => void;
}) => {
  const organization = useOrganization();
  const may = organization.may("manage_apps");
  const api = useApi();
  const [said, setSaid] = useState<Said>();
  const after = useRef<HTMLDivElement>(null);
  const stolen = useRef(new Map<string, string>());
  // What was pressed is gone once it has done its work, so the focus goes to what it says.
  useEffect(() => {
    if (said !== undefined) moveFocus(after.current);
  }, [said]);
  const done: Done = async (made, says, of) => {
    try {
      // The answer has what is to be said, so that waits for no other reading. Once those come, it is chosen again.
      put(await made);
      readAgain().catch(() => {});
      setSaid({ says, app: of?.app });
    } catch (thrown) {
      const problem = toProblem(thrown);
      await readAgain().catch(() => {});
      setSaid({ problem, says, old: of?.old });
    }
  };

  // Only the answer was lost: the key is gone, so what was pressed for is done, and is said like that.
  const isDone =
    said?.problem === undefined ||
    (said.old !== undefined && !login.keys.some((key) => key.id === said.old?.id));

  const stage = stageOf(login);
  const [active, next, old] = [activeOf(login), newOf(login), oldOf(login)];
  const back = isTurnedBack(login);
  if (active === undefined) {
    return (
      <>
        <p>{words.none}</p>
        {organization.may("read_audit_log") && <Ended />}
      </>
    );
  }
  const users = usersOf(apps, login);
  const all = users.map((one) => one.app);
  const onOld = users.filter((one) => one.isOld).map((one) => one.app);
  const now: Now = { login, stage, users };
  const shut = login.keys.find((key) => !opens(key));
  // What changes certificates is offered while each opens. The way out of one that does not stands at the top.
  const isWhole = shut === undefined;
  const ends = login.notes.find((note) => note.code === "saml_certificate_ends");
  const isTwo = stage === "changing" || stage === "changed";
  return (
    <>
      <div ref={after} tabIndex={-1} className="certificate-said stack-tight">
        <div role="status" className="certificate-said stack-tight">
          {isDone && said !== undefined && <p>{said.says(now)}</p>}
          {said?.app !== undefined && mine?.has(said.app.id) && (
            <Open login={login} app={said.app} />
          )}
        </div>
        {!isDone && said?.problem !== undefined && <ProblemView problem={said.problem} />}
        {said?.problem?.code === "saml_key_not_found" && isBelow(now) && <p>{words.onlyOne}</p>}
        {!isDone && said?.old !== undefined && (
          <p>
            <b>{isWhole ? words.halfway : words.halfwayShut}</b>
          </p>
        )}
      </div>
      <Shut login={login} apps={all} may={may} done={done} />
      <p>
        {words.purpose} {all.length > 0 && words.pages}
      </p>
      {isTwo && old !== undefined ? (
        <>
          <h2>
            {stage === "changed"
              ? words.all(users.length)
              : words.how(all.length - onOld.length, all.length)}
          </h2>
          <EachApp login={login} users={users} mine={mine} done={done} />
          <p>
            {back ? words.addedOld : words.added}{" "}
            {old.certificate !== null && words.oldEnds(theDate(old.certificate.ends_at))}
          </p>
          {may && back && isWhole && (
            <ActionButton
              label={words.giveAdded}
              busyLabel={words.changing}
              action={() =>
                done(begin(api), ({ login: is }) =>
                  isTurnedBack(is) ? words.since(words.isGiven) : words.givenAdded,
                )
              }
            />
          )}
          {may && !back && isWhole && onOld.length === all.length && next && !isOver(old) && (
            <Away next={next} done={done} />
          )}
          {active.certificate !== null && ends !== undefined && <b>{ends.detail}</b>}
          {/* Nobody knows which apps have it, also while the old one does not open. */}
          {!isWhole && stage === "changed" && active.certificate !== null && (
            <OneCertificate of={active.certificate} />
          )}
          {may && stage === "changed" && isWhole && (
            <div className="stack-tight">
              {active.certificate !== null && <OneCertificate of={active.certificate} />}
              <p>{words.finish(users.length)}</p>
              <EndIt old={old} apps={all} done={done} />
            </div>
          )}
        </>
      ) : (
        <>
          {active.certificate !== null && (
            <p className="status-says">
              <b>{ends?.detail ?? words.good(theDate(active.certificate.ends_at))}</b>
            </p>
          )}
          <Trusting apps={all} opens={active.certificate !== null} />
          {active.certificate !== null && <OneCertificate of={active.certificate} />}
          {may && stage === "made" && next !== undefined && isWhole && (
            <div className="stack-tight">
              <p>{words.made}</p>
              <ActionButton
                tone="main"
                label={words.use}
                busyLabel={words.using}
                action={() => done(begin(api), begun)}
              />
              <p className="help">{words.notices}</p>
              <Away next={next} done={done} />
            </div>
          )}
          {may && stage === "one" && isWhole && (
            <div className="stack-tight">
              <p>{words.when}</p>
              <ActionButton
                tone="main"
                label={words.make}
                busyLabel={words.making}
                action={() => done(begin(api), begun)}
              />
              <p className="help">{words.notices}</p>
              <p className="help">{words.canGo}</p>
            </div>
          )}
        </>
      )}
      {may && (
        <Stolen
          old={isTwo ? old : active}
          shut={shut === undefined ? undefined : shut.id === next?.id ? "new" : "old"}
          trust={all}
          out={isTwo ? onOld : all}
          stolen={stolen.current}
          isOther={isTwo}
          done={done}
        />
      )}
      {organization.may("read_audit_log") && <Ended />}
    </>
  );
};

const begun = ({ stage, users }: Now): string => {
  if (users.length === 0 && stage === "changed") return words.begunAlone;
  return stage === "changing" && users.every((one) => one.isOld)
    ? words.begun
    : words.since(words.isMade);
};

/** The way back to one, as long as no app is on the new one. */
const Away = ({ next, done }: { next: Key; done: Done }) => {
  const api = useApi();
  return (
    <div className="stack-tight">
      <p className="help">{words.dropNote}</p>
      <ActionButton
        label={words.drop}
        busyLabel={words.dropping}
        action={() =>
          done(takeAway(api, next), ({ stage }) =>
            stage === "one" ? words.dropped : words.since(words.isDropped),
          )
        }
      />
    </div>
  );
};

/** Nobody can use a key that does not open, but whoever took it: then the way above is the one to go. */
const Stolen = ({
  old,
  trust,
  out,
  stolen,
  isOther,
  shut,
  done,
}: {
  old: Key | undefined;
  trust: App[];
  out: readonly App[];
  stolen: Map<string, string>;
  isOther: boolean;
  shut: "new" | "old" | undefined;
  done: Done;
}) =>
  old === undefined || old.certificate === null ? null : (
    <Theft
      // One that was ticked for another key is not ticked for this one.
      key={old.id}
      old={old}
      trust={trust}
      out={out}
      shut={shut}
      stolen={stolen}
      isOther={isOther}
      done={done}
    />
  );

const Trusting = ({ apps, opens }: { apps: readonly App[]; opens: boolean }) => (
  <div className="stack-tight">
    <p>{words.trust(apps.length, opens)}</p>
    {apps.length > 0 && (
      <ul aria-label={words.list}>
        {apps.map((app) => (
          <li key={app.id}>
            <Handle kind="app" id={app.id} name={app.title} />
          </li>
        ))}
      </ul>
    )}
  </div>
);

/** The way into an app that has just gone over, by its own page or by ours. */
const Open = ({ login, app }: { login: Login; app: App }) =>
  app.grants === 0 ? null : (
    <div className="buttons">
      <a
        className={buttonClass()}
        href={app.launch_address ?? `${login.id}/open/${app.id}`}
        target="_blank"
        rel="noopener"
      >
        {words.open(app.title)}
      </a>
    </div>
  );

const EndIt = ({ old, apps, done }: { old: Key; apps: readonly App[]; done: Done }) => {
  const api = useApi();
  return (
    <Confirm
      trigger={words.end}
      title={words.endTitle}
      lost={[words.endLost]}
      yes={{
        label: words.endYes,
        busyLabel: words.ending,
        action: () =>
          done(leaveAtOnce(api, old, { all: apps, stop: [] }), ({ stage }) =>
            stage === "one" ? words.ended : words.since(words.isEnded),
          ),
      }}
      no={words.keep}
    />
  );
};
