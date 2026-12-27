import { useEffect, useRef } from "react";
import type { Answer } from "../api/client.ts";
import { useApi, useOrganization } from "../api/organization.ts";
import { type Read, readAgain, useRead } from "../api/read.ts";
import { ActionButton } from "../kit/Button.tsx";
import { Icon } from "../kit/Icon.tsx";
import { Loaded } from "../kit/Loaded.tsx";
import { Steps } from "../kit/Steps.tsx";
import { ready } from "../lib/load.ts";
import { Explained, type Explanation, MayMiss, offers } from "./Explained.tsx";
import { heldTo } from "./held-to.ts";
import { Open } from "./Open.tsx";
import { Stopped } from "./Stopped.tsx";
import type { Stage } from "./stage.ts";
import { words } from "./Top.words.ts";
import { inASentence, theDate } from "./when.ts";

type AppInFull = Answer<"get", "/apps/{app}">;

interface Parts {
  app: AppInFull;
  /** Where it is opened. */
  address: string | undefined;
  /** Whether the reader is waiting to be sent here by the app. */
  watching: boolean;
  /** Whether the last press went without what there was before being noted. */
  unnoted: boolean;
  /** Whether what the page watched may be put as a question of setting it up. */
  ask: boolean;
  /** As the app is opened from here. */
  onOpen: () => Promise<void>;
  /** After a button that mends was pressed, with the address that it added. */
  onMended: (address?: string) => void;
  /** Goes to where an address is typed. */
  onType: () => void;
}

const Says = ({ mark, children }: { mark?: "ok" | "bad" | undefined; children: string }) => (
  <p className={mark === "bad" ? "status-says bad" : "status-says"}>
    {mark !== undefined && <Icon name={mark} />}
    <b>{children}</b>
  </p>
);

/**
 * How the app stands and what there is to do about it, before everything else. When the reader's
 * own try changes it, the page goes here.
 */
export const Top = ({
  read,
  stage,
  ...parts
}: Parts & {
  read: Read<AppInFull>;
  stage: Stage;
}) => {
  const api = useApi();
  const organization = useOrganization();
  const { app } = parts;
  const box = useRef<HTMLDivElement>(null);
  const was = useRef(stage.is);
  const moves = parts.watching && ["stuck", "again", "works"].includes(stage.is);
  // After a press that mends, the button is gone: the focus goes on to opening the app.
  const mended = stage.is === "again" && stage.after.mended;
  useEffect(() => {
    if (was.current === stage.is) return;
    was.current = stage.is;
    if (!moves && !mended) return;
    box.current?.scrollIntoView({ block: "nearest" });
    const next = mended ? box.current?.querySelector<HTMLElement>("a.button") : undefined;
    (next ?? box.current)?.focus({ preventScroll: true });
  }, [stage.is, moves, mended]);

  const content = () => {
    switch (stage.is) {
      case "off":
        return (
          <div className="stack-tight">
            <Says>{words.off(app.title)}</Says>
            {organization.may("manage_apps") && (
              <ActionButton
                tone="main"
                label={words.turnOn(app.title)}
                busyLabel={words.turning}
                action={() =>
                  heldTo(read, async (version) => {
                    const params = { app: app.id };
                    const on = { enabled: true };
                    read.put(await api.patch("/apps/{app}", params, on, { version }));
                    readAgain();
                  })
                }
              />
            )}
          </div>
        );
      case "nowhere":
        return <Says mark="bad">{words.nowhere(app.title)}</Says>;
      case "new":
        return <Says>{stage.tried ? words.untried(app.title) : words.added(app.title)}</Says>;
      case "stuck":
        return "seen" in stage ? (
          <Stuck of={stage.seen} {...parts} />
        ) : (
          <ByReference
            key={stage.reference}
            reference={stage.reference}
            since={stage.since}
            {...parts}
          />
        );
      case "unfinished":
        return (
          <div className="stack-tight">
            <Says mark="bad">{words.unfinished(app.title)}</Says>
            <Reopen label={words.openAgain(app.title)} {...parts} />
          </div>
        );
      case "again":
        return (
          <div className="stack-tight">
            <Says>{stage.after.mended ? words.mended(app.title) : words.retry(app.title)}</Says>
            {stage.after.mended && stage.after.address !== undefined && (
              <p className="allowed">
                {words.sentBack} <code>{stage.after.address}</code>
              </p>
            )}
            {parts.watching && (
              <Steps
                of={ready([
                  { id: "wait", state: "running" as const, text: words.waiting(app.title) },
                ])}
              />
            )}
            <Reopen label={words.openAgain(app.title)} {...parts} />
          </div>
        );
      case "works":
        return (
          <>
            <Works app={app} just={stage.just} at={stage.at} />
            {stage.seen !== undefined && organization.may("manage_apps") && (
              <MayMiss of={stage.seen} />
            )}
          </>
        );
      case "changed":
        return (
          <div className="stack-tight">
            <Says>{words.changed(organization.title, theDate(stage.since))}</Says>
            <Reopen label={words.open(app.title)} {...parts} quiet />
          </div>
        );
      case "doubtful":
        return (
          <div className="stack-tight">
            <Says>{words.doubtful(stage.times, inASentence(stage.since))}</Says>
            {stage.reference !== null && (
              <Stopped
                key={stage.reference}
                summary={words.asks}
                reference={stage.reference}
                onType={parts.onType}
                onMended={parts.onMended}
              />
            )}
            <Reopen label={words.open(app.title)} {...parts} />
          </div>
        );
      case "unknown":
        return (
          <div className="stack-tight">
            <Says>{words.lately}</Says>
            <Reopen label={words.open(app.title)} {...parts} quiet />
          </div>
        );
    }
  };
  return (
    <div ref={box} tabIndex={-1} className="top" aria-live="polite">
      {content()}
    </div>
  );
};

/** `quiet` where nothing waits for the reader. */
const Reopen = ({
  label,
  quiet = false,
  address,
  unnoted,
  onOpen,
}: Parts & { label: string; quiet?: boolean }) => (
  <Open address={address} label={label} waits={!quiet} unnoted={unnoted} onPress={onOpen} />
);

/** It stopped, on a try that the page watched: why, and what mends it. */
const Stuck = ({ of, ...parts }: Parts & { of: Explanation }) => (
  <div className="stack-tight">
    <Explained of={of} ask={parts.ask} onMended={parts.onMended} onType={parts.onType} />
    {!offers(of) && <Reopen label={words.openAgain(parts.app.title)} {...parts} />}
  </div>
);

/** The same for what was wrong before the page was opened, by its reference. */
const ByReference = ({
  reference,
  since,
  ...parts
}: Parts & { reference: string; since: string | null }) => {
  const explanation = useRead("/explanation", {}, { reference });
  return (
    <Loaded of={explanation.load} what={words.why}>
      {(one) => (
        // Nobody watched this one being sent, so it is told the careful way and asks nothing.
        <div className="stack-tight">
          <Says mark="bad">{words.stopped(since === null ? undefined : inASentence(since))}</Says>
          <Explained of={one} onMended={parts.onMended} onType={parts.onType} />
          {!offers(one) && <Reopen label={words.openAgain(parts.app.title)} {...parts} />}
        </div>
      )}
    </Loaded>
  );
};

const Works = ({ app, just, at }: { app: AppInFull; just: boolean; at: string | null }) => {
  const when = at === null ? undefined : inASentence(at);
  return (
    <div>
      <Says mark="ok">{words.works}</Says>
      {just ? (
        <p>{words.justNow(app.title)}</p>
      ) : (
        when !== undefined && <Last app={app.id} when={when} />
      )}
    </div>
  );
};

/** When somebody last got in, and who, which the log says. */
const Last = ({ app, when }: { app: string; when: string }) => {
  const { caller } = useOrganization();
  const asked = { about: [app], kind: "app_opened" as const, limit: 1 };
  const { load } = useRead("/audit-log", {}, asked);
  if (load.state === "loading") return null;
  const actor = load.state === "ready" ? load.value.items[0]?.actor : undefined;
  const who = actor?.id === caller.id ? words.you : (actor?.name ?? undefined);
  return <p>{who === undefined ? words.lastAt(when) : words.last(who, when)}</p>;
};
