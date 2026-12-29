import { useEffect, useRef, useState } from "react";
import { useApi, useOrganization } from "../api/organization.ts";
import { readAgain, useRead } from "../api/read.ts";
import type { components } from "../api/schema.ts";
import { Addresses } from "../kit/Addresses.tsx";
import { ActionButton, Button } from "../kit/Button.tsx";
import { type Step, Steps } from "../kit/Steps.tsx";
import { moveFocus } from "../lib/focus.ts";
import { ready } from "../lib/load.ts";
import { addedAtSamePlace } from "./address.ts";
import { type About, words } from "./Explained.words.ts";
import "./apps.css";
import { commandOf, forPeople, type Safe, safeOf } from "./explaining.ts";
import { useMade } from "./made.ts";
import { ClientSecret, NewSecret } from "./Secret.tsx";
import { useUsers } from "./use-users.ts";

export type Explanation = components["schemas"]["Explanation"];

/** The part of an address that differs when only the path does. */
const pathOf = (address: string): string => {
  const url = new URL(address);
  return `${url.pathname}${url.search}`;
};

/** The API's sentence speaks of somebody by name; to the reader it speaks of "you". */
const toThem = (of: Explanation, app: string) => {
  const own = words.yours[of.code]?.(app);
  const stopped = !["renewed", "signed_out"].includes(of.stopped_at ?? "");
  const title = of.outcome === "stopped" ? words.youStopped : words.youWouldStop;
  const known = ["stopped", "would_stop"].includes(of.outcome) && stopped;
  return { title: known ? title : of.title, why: own ?? of.why };
};

/** The note on an app that has its tokens and may still not know who came. */
const UNASKED = "userinfo_not_asked";

/** What to try when such an app says that it does not. It can also be content, so nothing is wrong. */
export const MayMiss = ({ of }: { of: Explanation }) =>
  of.notes.some((note) => note.code === UNASKED) ? (
    <p className="soft small">{words.mayMiss(of.app?.title ?? "")}</p>
  ) : null;

/** Notes about what a program can ask next, or that are said in other words. */
const LEFT_UNSAID = ["last_sign_in", "not_seen_from_here", "app_turned_away", UNASKED];

/** The steps that say something to a person. The others only when it stopped there. */
const TOLD = ["request", "signed_in", "access", "answered", "fetched"];

export const stepsOf = (explanation: Explanation, about: About): Step[] => {
  const steps = explanation.steps.filter(
    (one) => one.state === "stopped" || (TOLD.includes(one.step) && one.state !== "unknown"),
  );
  // Of those that were not reached, the one that was being made for says enough.
  const missed = steps.filter((one) => one.state === "not_reached");
  const shown = steps.filter((one) => one.state !== "not_reached" || one === missed.at(-1));
  return shown.map((one) => ({
    id: one.step,
    state: one.state === "done" ? "ok" : one.state === "stopped" ? "stopped" : "not",
    text: (one.state === "stopped" ? words.steps.stopped : words.steps.done)[one.step](about),
  }));
};

/** Whether what mends it is a button here. */
export const offers = (of: Explanation): boolean =>
  !of.mended && of.fix?.yours === true && safeOf(of.fix.requests) !== undefined;

/**
 * Whether all that is wrong is a page of the app's own that Hallkeep did not know: nobody can be
 * expected to know it beforehand, so a new app is asked about it.
 */
export const asks = (of: Explanation): boolean =>
  offers(of) &&
  safeOf(of.fix?.requests ?? [])?.kind === "address" &&
  of.compared?.differences.every((one) => one.what === "path" || one.what === "slash_at_end") ===
    true;

/**
 * What happened when somebody opened an app, or what would: where it stopped, why, and what mends
 * it, as a button when that is safe.
 */
export const Explained = ({
  of,
  onMended,
  onType,
  ask = false,
  secretHere = false,
}: {
  of: Explanation;
  /**
   * Whether this may be put as the next question and not as a failure. Only for a try that the page
   * itself watched, of an app that nobody has got into: anybody can send a request in the name of an
   * app, and it must not be taken for what the reader is doing.
   */
  ask?: boolean;
  /** Whether a new secret is shown here, where the page has no other place for it. */
  secretHere?: boolean;
  /** After a button of it was pressed, with the address that it added. */
  onMended?: ((address?: string) => void) | undefined;
  /** Where the reader can type an address that is not offered as a button. */
  onType?: (() => void) | undefined;
}) => {
  const { caller, may } = useOrganization();
  const app = of.app?.title ?? "";
  // After a press here, what is said of it takes the focus that the button had.
  const [pressed, setPressed] = useState(false);
  const done = useRef<HTMLParagraphElement>(null);
  const next = useNext(of);
  // Once it is all there to be read.
  const told = of.mended && next !== undefined;
  useEffect(() => {
    if (pressed && told) moveFocus(done.current);
  }, [pressed, told]);
  const mend = (address?: string) => {
    setPressed(true);
    onMended?.(address);
  };
  const self = of.person?.id === caller.id;
  const { compared, fix } = of;
  const safeNext = safeOf(next?.fix?.requests ?? []);
  const safe = fix?.yours === true ? safeOf(fix.requests) : undefined;
  if (ask && safe !== undefined && compared !== null && of.app !== null && asks(of)) {
    // Nobody could have known it beforehand: it is the next question.
    return (
      <div className="waiting fix stack-tight">
        <p className="works">
          {words.question(app)} <code>{pathOf(compared.sent)}</code>
        </p>
        <p>{words.usual}</p>
        <Fix safe={safe} app={of.app} person={of.person} self={self} onMended={onMended} ask />
      </div>
    );
  }
  const said = self ? toThem(of, app) : of;
  // That the app sent it is not known, so it is not said.
  const unproven = !of.mended && compared !== null ? words.inName[of.code]?.(app) : undefined;
  // Not all of what was sent is written down, so it cannot be added as it stands.
  const partly = !of.mended && safe === undefined && compared?.sent.includes("...") === true;
  const address = !of.mended && safe?.kind === "address";
  const command = commandOf(fix?.requests ?? []);
  // The fix says to make a new secret, and the button for that stands there.
  const secret = !of.mended && of.code === "app_not_proven" && may("manage_apps");
  return (
    <div className="stack-tight">
      <p className="explained-title">{said.title}</p>
      {said.why !== "" && <p>{unproven ?? said.why}</p>}
      {compared !== null && (
        <Addresses
          sent={{ label: unproven ? words.asked : words.sent(app), address: compared.sent }}
          // Once it is mended, what was asked for is among what it may use.
          allowed={{ label: words.may, address: of.mended ? compared.sent : compared.registered }}
        />
      )}
      {unproven !== undefined && <p>{words.leave}</p>}
      {of.mended ? (
        <>
          <p ref={done} tabIndex={-1} className="works">
            {next === undefined ? words.mended : next === null ? words.again(app) : words.more}
          </p>
          {next != null && next.app !== null && safeNext !== undefined && (
            <div className="stack-tight">
              <p>{self ? toThem(next, app).why : next.why}</p>
              <Fix
                safe={safeNext}
                app={next.app}
                person={next.person}
                self={self}
                onMended={(address) => {
                  mend(address);
                  // Its button goes, and the focus with it where this is not the first press.
                  moveFocus(done.current);
                }}
              />
            </div>
          )}
        </>
      ) : fix !== null && safe !== undefined && of.app !== null ? (
        <Fix safe={safe} app={of.app} person={of.person} self={self} onMended={mend} />
      ) : partly ? (
        <div className="stack-tight">
          <p>{words.partly(app)}</p>
          {onType !== undefined && may("manage_apps") && (
            <div className="buttons">
              <Button tone="main" onClick={onType}>
                {words.type}
              </Button>
            </div>
          )}
        </div>
      ) : (
        fix !== null && (
          <p>
            {forPeople(
              // "As here" points at a button, which is here for a secret alone.
              secret
                ? fix.detail
                : fix.detail.replace(
                    /,? as here/g,
                    command === undefined ? words.there : words.byIt,
                  ),
              compared !== null
                ? words.underAdvanced
                : of.app !== null && fix.detail.includes('"saml.')
                  ? words.inEither(app)
                  : undefined,
            )}
            {command !== undefined && (
              <>
                {" "}
                <code>{command}</code>
              </>
            )}
          </p>
        )
      )}
      {secret && of.app !== null && <Renew app={of.app.id} here={secretHere} />}
      {/* How far it got, of something that happened: of what would, the reason says it. */}
      {of.at !== null && <Steps of={ready(stepsOf(of, { app, self }))} />}
      {of.notes
        .filter((note) => !LEFT_UNSAID.includes(note.code))
        // Said above, with its button.
        .filter((note) => note.code !== next?.code)
        // Said beside the address, and of their own try they know who sent it.
        .filter((note) => !((self || address || unproven) && note.code === "sender_not_known"))
        .map((note) => (
          <p key={note.code} className="soft small">
            {forPeople(note.detail)}
          </p>
        ))}
      <MayMiss of={of} />
    </div>
  );
};

type Short = NonNullable<Explanation["app"]>;

/**
 * Of something mended: what the same person would be stopped by now, where a button here mends that
 * too, so that one mend leads to the next without trying again to find it. Nothing while it is
 * looked for, so that nobody is sent to try again before it is known; null when there is none.
 */
const useNext = (of: Explanation): Explanation | null | undefined => {
  const api = useApi();
  const [found, setFound] = useState<{ of: Explanation; next: Explanation | null }>();
  const person = of.person?.id;
  const app = of.app?.id;
  useEffect(() => {
    if (!of.mended || person === undefined || app === undefined) return;
    const gone = new AbortController();
    api.get("/explanation", {}, { person, app }, { signal: gone.signal }).then(
      ({ value }) => setFound({ of, next: value }),
      // What was mended is said all the same, and the note says what is next.
      () => {
        if (!gone.signal.aborted) setFound({ of, next: null });
      },
    );
    return () => gone.abort();
  }, [api, of, person, app]);
  if (!of.mended || person === undefined || app === undefined) return null;
  if (found?.of.app?.id !== app || found.of.person?.id !== person) return undefined;
  const { next } = found;
  return next !== null && next.code !== of.code && offers(next) ? next : null;
};

/** A new secret for the app that showed a wrong one. */
const Renew = ({ app, here }: { app: string; here: boolean }) => {
  const read = useRead("/apps/{app}", { app });
  const users = useUsers(app);
  const { value } = useMade(app, "secret");
  if (read.load.state !== "ready" || read.load.value.oidc?.public !== false) return null;
  const known = { read, app: read.load.value, users };
  if (here) return <ClientSecret {...known} />;
  return value === undefined ? (
    <div>
      <NewSecret {...known} />
    </div>
  ) : (
    <p role="status">{words.below}</p>
  );
};

const Fix = ({
  safe,
  app,
  person,
  self,
  onMended,
  ask = false,
}: {
  safe: Safe;
  /** Whether the button answers the question of a new app. */
  ask?: boolean;
  app: Short;
  person: Explanation["person"];
  self: boolean;
  onMended?: ((address?: string) => void) | undefined;
}) => {
  const api = useApi();
  const there = useRead("/apps/{app}", { app: app.id });
  const done = (address?: string) => {
    readAgain();
    onMended?.(address);
  };

  if (safe.kind === "access") {
    return (
      <div className="waiting fix">
        <ActionButton
          tone="main"
          label={words.give(person?.name ?? "", self)}
          busyLabel={words.giving}
          action={async () => {
            await api.post("/access", {}, { app: safe.app, person: safe.person });
            done();
          }}
        />
      </div>
    );
  }
  if (there.load.state !== "ready") return null;
  const { oidc } = there.load.value;
  if (safe.kind === "on") {
    return (
      <div className="waiting fix">
        <ActionButton
          tone="main"
          label={words.turnOn(app.title)}
          busyLabel={words.turning}
          action={async () => {
            const { version } = await there.fresh();
            await api.patch("/apps/{app}", { app: app.id }, { enabled: true }, { version });
            done();
          }}
        />
      </div>
    );
  }
  if (oidc === null) return null;
  const has = oidc[safe.field];
  // The API offers it only so. Said here as well: another place is never added with one press.
  const front = oidc.front_check_address === null ? [] : [oidc.front_check_address];
  const added = addedAtSamePlace([...has, ...front], safe.wanted);
  if (added === undefined) return null;
  const button = (
    <ActionButton
      tone="main"
      label={ask ? words.yes : words.allow}
      busyLabel={words.allowing}
      action={async () => {
        // It only ever adds, and to what is there now: nothing that works is taken away.
        const now = await there.fresh();
        const all = now.value.oidc?.[safe.field] ?? [];
        const oidc = { [safe.field]: [...all, ...added.filter((one) => !all.includes(one))] };
        await api.patch("/apps/{app}", { app: app.id }, { oidc }, { version: now.version });
        done(added.join(" "));
      }}
    />
  );
  return ask ? (
    button
  ) : (
    <div className="stack-tight">
      <p>{words.allowOnly(app.title)}</p>
      <div>{button}</div>
    </div>
  );
};
