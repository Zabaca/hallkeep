import { type ReactNode, useEffect, useRef, useState } from "react";
import { useApi, useOrganization } from "../../api/organization.ts";
import { type Read, useRead } from "../../api/read.ts";
import { Section } from "../../app/Page.tsx";
import { ActionButton, Button } from "../../kit/Button.tsx";
import { Loaded } from "../../kit/Loaded.tsx";
import { moveFocus } from "../../lib/focus.ts";
import { moment } from "../../people/moment.ts";
import { useKept, useWasKept } from "../../save/use-kept.ts";
import { words } from "./Accounts.words.ts";
import { ConnectionForm, draftOf } from "./ConnectionForm.tsx";
import { type Deleted, Deletions } from "./Deletions.tsx";
import { isAsked, type Look, type Provisioning } from "./looked.ts";
import { Preview } from "./Preview.tsx";
import { Questions } from "./Questions.tsx";
import { words as asks } from "./Questions.words.ts";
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
  const was = useRef(state);
  useEffect(() => {
    if (was.current !== state && pressed.current) moveFocus(top.current);
    was.current = state;
  }, [state]);

  const own = useOrganization().title;
  const onKept = async (kept: Provisioning) => {
    pressed.current = true;
    const stay = kept.notes.find((note) => note.code === "accounts_stay");
    if (stay !== undefined) setStays(`${stay.detail} ${stay.fix}`);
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
      <>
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
      </>
    );
  }
  return (
    <div ref={top} tabIndex={-1} className="stack-tight">
      {left}
      {state === "stopped" ? (
        <>
          <Said is={is} code="app_provisioning_stopped" />
          <p>{words.stopped(is.app.title)}</p>
          {connecting}
        </>
      ) : (
        <Connected is={is} read={read} onYes={() => moveFocus(top.current)} />
      )}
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
  const [isGone, setGone] = useState(false);
  const ask = async () => {
    look.put(await api.post("/apps/{app}/provisioning/preview", params, undefined));
    setGone(false);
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
  /** By the preview: what came of the yes to its deletions, which the preview itself does not say. */
  const [deleted, setDeleted] = useState<Deleted>();
  const gone = useRef<HTMLParagraphElement>(null);
  useEffect(() => {
    if (isGone) moveFocus(gone.current);
  }, [isGone]);
  return (
    <>
      <Standing is={is} isDoing={isDoing} />
      <Said is={is} code="provisioning_new_token" />
      {is.being_done > 0 && <p>{words.beingDone(is.being_done)}</p>}
      {is.state === "on" && <Asked is={is} ask={ask} />}
      {isGone && (
        <p ref={gone} tabIndex={-1} role="status">
          {asks.deletions.gone}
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
                <Deletions
                  is={is}
                  last={now_.last}
                  look={look}
                  deleted={deleted}
                  onDeleted={(what) => {
                    setGone(false);
                    setDeleted(what);
                  }}
                  onGone={() => setGone(true)}
                />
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
  const { under_way: reading, last } = now;
  if (reading !== null) {
    return (
      <div role="status" className="stack-tight">
        <p>{words.reading(title, moment(reading.since))}</p>
        {reading.trouble !== null && (
          <p>
            {words.trouble(title)} <span className="soft">{reading.trouble}</span>
          </p>
        )}
      </div>
    );
  }
  // Nothing is agreed to before one of the accounts that are known was found with another token.
  if (is.state === "new_token") return null;
  if (last !== null && isAsked(last, is.state)) {
    return (
      <Preview is={is} last={last} look={look} ask={ask} onYes={onYes} deletions={deletions} />
    );
  }
  const isNew = is.state === "setting_up";
  return (
    <>
      {last?.agreed_at != null && (
        <>
          <p>{words.saidYes(moment(last.agreed_at))}</p>
          {deletions}
        </>
      )}
      {isNew && <p>{words.nothingRead(title)}</p>}
      <ActionButton
        tone={isNew ? "main" : "plain"}
        label={isNew ? words.read(title) : words.differs}
        busyLabel={words.asking}
        action={ask}
      />
    </>
  );
};
