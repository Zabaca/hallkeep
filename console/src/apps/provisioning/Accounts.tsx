import { type ReactNode, useEffect, useRef, useState } from "react";
import { useApi, useOrganization } from "../../api/organization.ts";
import { type Read, readAgain, useRead } from "../../api/read.ts";
import { Section } from "../../app/Page.tsx";
import { ActionButton, Button } from "../../kit/Button.tsx";
import { Loaded } from "../../kit/Loaded.tsx";
import { moveFocus } from "../../lib/focus.ts";
import { moment } from "../../people/moment.ts";
import { useKept, useWasKept } from "../../save/use-kept.ts";
import { words } from "./Accounts.words.ts";
import { ConnectionForm, draftOf } from "./ConnectionForm.tsx";
import { Deletions } from "./Deletions.tsx";
import { More, Night, waysDraft } from "./Differs.tsx";
import { words as differs } from "./Differs.words.ts";
import { isAsked, type Look, type Provisioning } from "./looked.ts";
import { Preview } from "./Preview.tsx";
import { Questions } from "./Questions.tsx";
import { Standing } from "./Standing.tsx";
import { LATER, SOON, useNowAndThen } from "./use-now-and-then.ts";
import { Workspace } from "./Workspace.tsx";
import "./Accounts.css";

/** For how long after a yes the number of those that are known is looked at again. */
const DOING = 10 * 60_000;

/** What the page of an app says of the accounts that people have in it, for whoever manages apps. */
export const Accounts = ({ app }: { app: { id: string; title: string } }) => {
  const read = useRead("/apps/{app}/provisioning", { app: app.id });
  return (
    <Section title={words.title(app.title)}>
      <Loaded of={read.load} what={words.title(app.title)} rows={2}>
        {(is) => <Inside key={app.id} is={is} read={read} />}
      </Loaded>
    </Section>
  );
};

const Inside = ({ is, read }: { is: Provisioning; read: Read<Provisioning> }) => {
  const api = useApi();
  const params = { app: is.app.id };
  const wasKept = useWasKept(draftOf(is.app.id));
  const waysWereKept = useWasKept(waysDraft(is.app.id));
  /** What was begun when the page was left. What is typed since then opens nothing by itself. */
  const [begun] = useState(is.connection !== null && (wasKept || waysWereKept));
  const [settingUp, setSettingUp] = useState(wasKept);
  /** What the API says once, in the answer that forgets accounts. It stays until somebody has read it. */
  const [stays, setStays] = useKept(`accounts-stay.${is.app.id}`);
  const form = useRef<HTMLDivElement>(null);
  const top = useRef<HTMLDivElement>(null);
  const pressed = useRef(false);
  useEffect(() => {
    if (settingUp && pressed.current) moveFocus(form.current?.querySelector("input"));
  }, [settingUp]);
  // The form goes when it has done its work, and the focus with it.
  const { state } = is;
  const { title } = is.app;
  const was = useRef(state);
  useEffect(() => {
    const isEnded = was.current !== state && state === "not_connected";
    if (isEnded) {
      // Whoever ended it, and also when the answer to that was lost.
      setSettingUp(false);
      setStays(differs.stop.gone(title));
    }
    if (isEnded || (was.current !== state && pressed.current)) moveFocus(top.current);
    was.current = state;
  }, [state, title, setStays]);

  const own = useOrganization().title;
  const onKept = async (kept: Provisioning) => {
    pressed.current = true;
    const stay = kept.notes.find((note) => note.code === "accounts_stay");
    if (stay !== undefined) setStays(`${stay.detail} ${stay.fix}`);
    // What was read of the accounts was read with what was there before.
    readAgain();
    if (kept.state !== "setting_up") return;
    // It is kept whatever comes of this, and the page has a button for it too.
    await api.post("/apps/{app}/provisioning/preview", params, undefined).catch(() => undefined);
  };
  const connecting = (
    <div ref={form}>
      <ConnectionForm is={is} read={read} onKept={onKept} />
    </div>
  );
  const left = stays !== "" && (
    <>
      <p>{stays}</p>
      <div className="buttons">
        <Button
          onClick={() => {
            setStays("");
            moveFocus(top.current);
          }}
        >
          {words.haveRead}
        </Button>
      </div>
    </>
  );
  if (state === "not_connected") {
    return (
      <div ref={top} tabIndex={-1} className="stack-tight">
        {left}
        <p>{words.before(is.app.title)}</p>
        <p>{words.closesNone(is.app.title, own)}</p>
        {settingUp ? (
          connecting
        ) : (
          <div className="buttons">
            <Button
              onClick={() => {
                pressed.current = true;
                setSettingUp(true);
              }}
            >
              {words.setUp}
            </Button>
          </div>
        )}
      </div>
    );
  }
  const isStopped = state === "stopped";
  return (
    <div ref={top} tabIndex={-1} className="stack-tight">
      {left}
      {isStopped ? (
        <>
          <Said is={is} code="app_provisioning_stopped" />
          <p>{words.stopped(is.app.title)}</p>
          {connecting}
        </>
      ) : (
        <Connected is={is} read={read} onYes={() => moveFocus(top.current)} />
      )}
      <More is={is} read={read} open={begun} connecting={!isStopped && connecting} />
    </div>
  );
};

/** What the API says is still to be done, in its words. */
const Said = ({ is, code }: { is: Provisioning; code: string }) => {
  const note = is.notes.find((one) => one.code === code);
  return note === undefined ? null : (
    <p>
      {note.detail} {note.fix}
    </p>
  );
};

const Connected = ({
  is,
  read,
  onYes,
}: {
  is: Provisioning;
  read: Read<Provisioning>;
  onYes: () => void;
}) => {
  const api = useApi();
  const params = { app: is.app.id };
  const look = useRead("/apps/{app}/provisioning/preview", params);
  const [gone, setGone] = useState<string>();
  const ask = async () => {
    look.put(await api.post("/apps/{app}/provisioning/preview", params, undefined));
    setGone(undefined);
  };
  const now = look.load.state === "ready" ? look.load.value : undefined;
  const isReading = now !== undefined && now.under_way !== null;
  const agreed = now?.last?.agreed_at ?? null;
  const isDoing =
    is.state === "new_token" ||
    is.being_done > 0 ||
    (agreed !== null && Date.now() - Date.parse(agreed) < DOING);
  // Both, since an app that stops while it is read says so in the first.
  useNowAndThen(isReading ? SOON : isDoing ? LATER : undefined, () =>
    Promise.all([read.fresh(), look.fresh()]),
  );
  const goneLine = useRef<HTMLParagraphElement>(null);
  useEffect(() => {
    if (gone !== undefined) moveFocus(goneLine.current);
  }, [gone]);
  return (
    <>
      <Standing is={is} isDoing={isDoing} />
      <Said is={is} code="provisioning_new_token" />
      {is.being_done > 0 && <p>{words.beingDone(is.being_done)}</p>}
      {is.state === "on" && <Asked is={is} ask={ask} />}
      {gone !== undefined && (
        <p ref={goneLine} tabIndex={-1} role="status">
          {gone}
        </p>
      )}
      <Loaded of={look.load} what={words.preview} rows={2}>
        {(now_) => (
          <Looked
            is={is}
            now={now_}
            ask={ask}
            onYes={onYes}
            look={look}
            deletions={
              now_.last !== null && (
                <Deletions is={is} last={now_.last} look={look} setGone={setGone} />
              )
            }
          />
        )}
      </Loaded>
      <Workspace is={is} read={read} />
    </>
  );
};

/** The questions stay while the last of them is answered, or what came of it would be said nowhere. */
const Asked = (given: Parameters<typeof Questions>[0]) => {
  const { is } = given;
  const [some, setSome] = useState(is.waiting > 0);
  if (!some && is.waiting > 0) setSome(true);
  return some || is.waiting > 0 ? <Questions {...given} /> : null;
};

/** How far the last look has come. */
const Looked = ({
  is,
  now,
  look,
  ask,
  onYes,
  deletions,
}: {
  is: Provisioning;
  now: Look;
  deletions: ReactNode;
  look: Read<Look>;
  ask: () => Promise<unknown>;
  onYes: () => void;
}) => {
  const { title } = is.app;
  const { under_way: reading, last, ended } = now;
  if (reading !== null) {
    return (
      <div role="status" className="stack-tight">
        <p>{words.reading(title, moment(reading.since))}</p>
        {reading.trouble !== null && (
          <>
            <p>
              {words.trouble(title)} <span className="soft">{reading.trouble}</span>
            </p>
            <ActionButton label={words.tryNow} busyLabel={words.asking} action={ask} />
            <p className="help">{words.tryNowHelp}</p>
          </>
        )}
      </div>
    );
  }
  // Nothing is agreed to before one of the accounts that are known was found with another token.
  if (is.state === "new_token") return null;
  const over = ended !== null && (
    <p role="status">
      {words.ended(title, moment(ended.at))} <span className="soft">{ended.why}</span>
    </p>
  );
  if (last !== null && isAsked(last, is.state)) {
    return (
      <>
        {over}
        <Preview is={is} last={last} look={look} ask={ask} onYes={onYes} deletions={deletions} />
      </>
    );
  }
  const isNew = is.state === "setting_up";
  return (
    <>
      {over}
      {last?.agreed_at != null && (
        <>
          <p>{words.saidYes(moment(last.agreed_at))}</p>
          {deletions}
        </>
      )}
      {isNew && <p>{words.nothingRead(title)}</p>}
      {last !== null && last.agreed_at === null && <Night is={is} last={last} />}
      <ActionButton
        tone={isNew ? "main" : "plain"}
        label={isNew ? words.read(title) : words.differs}
        busyLabel={words.asking}
        action={ask}
      />
    </>
  );
};
