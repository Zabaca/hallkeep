import { useEffect, useRef, useState } from "react";
import { useApi, useOrganization } from "../../../api/organization.ts";
import { type ReadList, readAgain, useList, useRead } from "../../../api/read.ts";
import { Thing } from "../../../app/Page.tsx";
import { ActionButton, buttonClass } from "../../../kit/Button.tsx";
import { Confirm } from "../../../kit/Confirm.tsx";
import { ProblemView } from "../../../kit/ProblemView.tsx";
import { moveFocus } from "../../../lib/focus.ts";
import { type Load, ready } from "../../../lib/load.ts";
import { type Problem, toProblem } from "../../../lib/problem.ts";
import { More } from "../../../log/Happened.tsx";
import { words as settings } from "../../../settings/words.ts";
import { theDate } from "../../when.ts";
import { words } from "./Certificate.words.ts";
import { type Done, EachApp } from "./EachApp.tsx";
import {
  type App,
  activeOf,
  begin,
  end,
  isTurnedBack,
  type Key,
  type Login,
  leaveAtOnce,
  newOf,
  oldOf,
  stageOf,
  usersOf,
} from "./keys.ts";
import { OneCertificate } from "./OneCertificate.tsx";
import { Theft } from "./Theft.tsx";
import "../../apps.css";
import "../../../kit/RuledList.css";
import "./Certificate.css";

/** What came of the last press on this visit. */
interface Said {
  text?: string;
  app?: App | undefined;
  /** It stays when the button is gone, since some of what was pressed for can have been done. */
  problem?: Problem;
  /** The key that somebody may have, which was to be ended. */
  old?: Key | undefined;
}

/** The certificate that every app with SAML trusts: until when it is good, who has it, and going over to a new one. */
export const Certificate = () => {
  const login = useRead("/saml", {});
  const apps = useList("/apps", {}, {});
  const both: Load<{ login: Login; apps: App[] }> =
    login.load.state !== "ready"
      ? login.load
      : apps.load.state !== "ready"
        ? apps.load
        : ready({ login: login.load.value, apps: apps.load.value });
  return (
    <Thing of={both} kind={settings.title} title={() => words.title}>
      {(it) => <Whole {...it} list={apps} />}
    </Thing>
  );
};

const Whole = ({ login, apps, list }: { login: Login; apps: App[]; list: ReadList<App> }) => {
  const may = useOrganization().may("manage_apps");
  const api = useApi();
  const [said, setSaid] = useState<Said>();
  const after = useRef<HTMLDivElement>(null);
  // What was pressed is gone once it has done its work, so the focus goes to what it says.
  useEffect(() => {
    if (said !== undefined) moveFocus(after.current);
  }, [said]);
  const done: Done = async (made, text, of) => {
    try {
      await made;
      await readAgain();
      setSaid({ text, app: of?.app });
    } catch (thrown) {
      const problem = toProblem(thrown);
      await readAgain().catch(() => {});
      setSaid({ problem, old: of?.old });
    }
  };

  const stage = stageOf(login);
  const [active, next, old] = [activeOf(login), newOf(login), oldOf(login)];
  const back = isTurnedBack(login);
  if (active === undefined) return <p>{words.none}</p>;
  const more = list.more !== undefined;
  const users = usersOf(apps, login);
  const all = users.map((one) => one.app);
  const onOld = users.filter((one) => one.isOld).map((one) => one.app);
  const closed = login.notes.filter((note) => note.code === "saml_key_closed");
  const ends = login.notes.find((note) => note.code === "saml_certificate_ends");
  const isTwo = stage === "changing" || stage === "changed";
  return (
    <>
      <div ref={after} tabIndex={-1} className="certificate-said stack-tight">
        <div role="status" className="certificate-said stack-tight">
          {said?.text !== undefined && <p>{said.text}</p>}
          {said?.app !== undefined && <Open login={login} app={said.app} />}
        </div>
        {said?.problem !== undefined && <ProblemView problem={said.problem} />}
        {said?.old !== undefined && login.keys.some((key) => key.id === said.old?.id) && (
          <p>
            <b>{words.halfway}</b>
          </p>
        )}
      </div>
      {closed.map((note) => (
        <p key={note.detail}>
          <b>{note.detail}</b> {note.fix}
        </p>
      ))}
      {isTwo && old !== undefined ? (
        <>
          <h2>
            {stage === "changed"
              ? words.all(users.length, more)
              : words.how(all.length - onOld.length, all.length, more)}
          </h2>
          <EachApp login={login} users={users} done={done} />
          <More of={list} />
          <p>
            {back ? words.addedOld : words.added}{" "}
            {old.certificate !== null && words.oldEnds(theDate(old.certificate.ends_at))}
          </p>
          {may && back && (
            <ActionButton
              label={words.giveAdded}
              busyLabel={words.changing}
              action={() => done(begin(api), words.givenAdded)}
            />
          )}
          {active.certificate !== null && ends !== undefined && <b>{ends.detail}</b>}
          {may && stage === "changed" && (
            <div className="stack-tight">
              {active.certificate !== null && <OneCertificate of={active.certificate} />}
              <p>{words.finish(users.length)}</p>
              <EndIt old={old} done={done} />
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
          <Trusting apps={all} more={more} />
          <More of={list} />
          {active.certificate !== null && <OneCertificate of={active.certificate} />}
          {may && stage === "made" && next !== undefined && active.certificate !== null && (
            <div className="stack-tight">
              <p>{words.made}</p>
              <ActionButton
                tone="main"
                label={words.use}
                busyLabel={words.using}
                action={() => done(begin(api), begun(all))}
              />
              <p className="help">{words.notices}</p>
              <ActionButton
                label={words.drop}
                busyLabel={words.dropping}
                action={() => done(end(api, next), words.dropped)}
              />
            </div>
          )}
          {may && stage === "one" && active.certificate !== null && (
            <div className="stack-tight">
              <p>{words.when}</p>
              <ActionButton
                tone="main"
                label={words.make}
                busyLabel={words.making}
                action={() => done(begin(api), begun(all))}
              />
              <p className="help">{words.notices}</p>
            </div>
          )}
          {may && active.certificate === null && (
            <div className="stack-tight">
              <p>{words.closedThen(all.length)}</p>
              <ActionButton
                tone="main"
                label={words.closedAll(all.length, more)}
                busyLabel={words.changing}
                action={() =>
                  done(
                    leaveAtOnce(api, active),
                    words.outNow(
                      all.length,
                      all.map((app) => app.title),
                      more,
                    ),
                  )
                }
              />
            </div>
          )}
        </>
      )}
      {may && (
        <Stolen
          old={isTwo ? old : active}
          trust={all}
          // Which stay is known of all, however many apps were read.
          out={isTwo ? (back ? onOld : login.apps_staying) : all}
          more={more}
          isOther={isTwo}
          done={done}
        />
      )}
    </>
  );
};

const begun = (apps: readonly App[]) => (apps.length === 0 ? words.begunAlone : words.begun);

/** Nobody can use a key that does not open, but whoever took it: then the way above is the one to go. */
const Stolen = ({
  old,
  trust,
  out,
  more,
  isOther,
  done,
}: {
  old: Key | undefined;
  trust: App[];
  out: readonly { title: string }[];
  more: boolean;
  isOther: boolean;
  done: Done;
}) =>
  old === undefined || old.certificate === null ? null : (
    <Theft
      // One that was ticked for another key is not ticked for this one.
      key={old.id}
      old={old}
      trust={trust}
      out={out.map((app) => app.title)}
      more={more}
      isOther={isOther}
      done={done}
    />
  );

const Trusting = ({ apps, more }: { apps: readonly App[]; more: boolean }) => (
  <div className="stack-tight">
    <p>{words.trust(apps.length, more)}</p>
    {apps.length > 0 && (
      <ul aria-label={words.list}>
        {apps.map((app) => (
          <li key={app.id}>{app.title}</li>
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

const EndIt = ({ old, done }: { old: Key; done: Done }) => {
  const api = useApi();
  return (
    <Confirm
      trigger={words.end}
      title={words.endTitle}
      lost={[words.endLost]}
      yes={{
        label: words.endYes,
        busyLabel: words.ending,
        action: () => done(end(api, old), words.ended),
      }}
      no={words.keep}
    />
  );
};
