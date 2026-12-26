import { useEffect, useRef } from "react";
import type { Answer } from "../api/client.ts";
import { useApi, useOrganization } from "../api/organization.ts";
import { type Read, readAgain, useRead } from "../api/read.ts";
import { ActionButton } from "../kit/Button.tsx";
import { Icon } from "../kit/Icon.tsx";
import { Loaded } from "../kit/Loaded.tsx";
import { Steps } from "../kit/Steps.tsx";
import { ready } from "../lib/load.ts";
import { Explained, type Explanation, offers } from "./Explained.tsx";
import { heldTo } from "./held-to.ts";
import { Open } from "./Open.tsx";
import type { Stage } from "./stage.ts";
import type { Happening } from "./standing.ts";
import { words } from "./Top.words.ts";
import { inASentence } from "./when.ts";

type AppInFull = Answer<"get", "/apps/{app}">;

interface Parts {
  app: AppInFull;
  /** Where it is opened. */
  address: string | undefined;
  /** Whether nobody has ever got in, as far as is known. */
  first: boolean;
  /** Whether the reader is waiting to be sent here by the app. */
  watching: boolean;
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
  added,
  last,
  spare,
  onSpareGone,
  ...parts
}: Parts & {
  read: Read<AppInFull>;
  stage: Stage;
  /** An address that was typed, which another has been allowed beside. */
  spare: string | undefined;
  onSpareGone: () => void;
  /** Whether it was added here just now. */
  added: boolean;
  /** Who it last let in. */
  last: Happening | undefined;
}) => {
  const api = useApi();
  const organization = useOrganization();
  const { app } = parts;
  const box = useRef<HTMLDivElement>(null);
  const was = useRef(stage.is);
  const moves = parts.watching && ["stuck", "again", "works"].includes(stage.is);
  useEffect(() => {
    if (was.current === stage.is) return;
    was.current = stage.is;
    if (!moves) return;
    box.current?.scrollIntoView({ block: "nearest" });
    box.current?.focus({ preventScroll: true });
  }, [stage.is, moves]);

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
        return <Says>{added ? words.added(app.title) : words.untried(app.title)}</Says>;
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
          <div className="stack-tight">
            <Works app={app} just={stage.just} at={stage.at} last={last} />
            {stage.just && spare !== undefined && (
              <Spare read={read} app={app} spare={spare} onGone={onSpareGone} />
            )}
          </div>
        );
      case "unknown":
        return (
          <div className="stack-tight">
            <Says>{words.unknown(app.title)}</Says>
            <Reopen label={words.open(app.title)} {...parts} />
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

const Reopen = ({ label, address, onOpen }: Parts & { label: string }) => (
  <Open address={address} label={label} waits onPress={onOpen} />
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
          <Says mark="bad">
            {parts.first || since === null ? words.never : words.stopped(inASentence(since))}
          </Says>
          <Explained of={one} onMended={parts.onMended} onType={parts.onType} />
          {!offers(one) && <Reopen label={words.openAgain(parts.app.title)} {...parts} />}
        </div>
      )}
    </Loaded>
  );
};

/** The address that was typed, which the app never asked for. */
const Spare = ({
  read,
  app,
  spare,
  onGone,
}: {
  read: Read<AppInFull>;
  app: AppInFull;
  spare: string;
  onGone: () => void;
}) => {
  const api = useApi();
  const organization = useOrganization();
  const has = app.oidc.redirect_addresses;
  if (!organization.may("manage_apps") || !has.includes(spare) || has.length < 2) return null;
  return (
    <div className="stack-tight">
      <p className="allowed">
        {words.spare} <code>{spare}</code>.
      </p>
      <ActionButton
        label={words.removeSpare}
        busyLabel={words.removing}
        action={async () => {
          const now = await read.fresh();
          const rest = now.value.oidc.redirect_addresses.filter((one) => one !== spare);
          const oidc = { redirect_addresses: rest };
          await api.patch("/apps/{app}", { app: app.id }, { oidc }, { version: now.version });
          onGone();
          readAgain();
        }}
      />
    </div>
  );
};

const Works = ({
  app,
  just,
  at,
  last,
}: {
  app: AppInFull;
  just: boolean;
  at: string | null;
  last: Happening | undefined;
}) => {
  const { caller } = useOrganization();
  const who = last?.actor.id === caller.id ? words.you : (last?.actor.name ?? undefined);
  const when = at === null ? undefined : inASentence(at);
  return (
    <div>
      <Says mark="ok">{words.works}</Says>
      {just ? (
        <p>{words.justNow(app.title)}</p>
      ) : (
        when !== undefined && (
          <p>{who === undefined ? words.lastAt(when) : words.last(who, when)}</p>
        )
      )}
    </div>
  );
};
