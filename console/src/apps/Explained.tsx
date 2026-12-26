import { useApi, useOrganization } from "../api/organization.ts";
import { readAgain, useRead } from "../api/read.ts";
import type { components } from "../api/schema.ts";
import { Addresses } from "../kit/Addresses.tsx";
import { ActionButton, Button } from "../kit/Button.tsx";
import { type Step, Steps } from "../kit/Steps.tsx";
import { ready } from "../lib/load.ts";
import { addedAtSamePlace } from "./address.ts";
import { type About, words } from "./Explained.words.ts";
import { forPeople, type Safe, safeOf } from "./explaining.ts";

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

/** Notes about what a program can ask next. */
const LEFT_UNSAID = ["last_sign_in", "not_seen_from_here", "app_turned_away"];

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
  first = false,
}: {
  of: Explanation;
  /** Whether nobody has got in yet, as far as this page knows. */
  first?: boolean;
  /** After a button of it was pressed, with the address that it added. */
  onMended?: ((address?: string) => void) | undefined;
  /** Where the reader can type an address that is not offered as a button. */
  onType?: (() => void) | undefined;
}) => {
  const { caller, may } = useOrganization();
  const app = of.app?.title ?? "";
  const self = of.person?.id === caller.id;
  const { compared, fix } = of;
  const safe = fix?.yours === true ? safeOf(fix.requests) : undefined;
  if (first && safe !== undefined && compared !== null && of.app !== null && asks(of)) {
    // Nobody could have known it beforehand: it is the next question, and not a failure.
    return (
      <div className="waiting fix stack-tight">
        <p className="works">
          {words.question(app)} <code>{pathOf(compared.sent)}</code>
        </p>
        <p>{words.usual}</p>
        <Fix safe={safe} app={of.app} person={of.person} self={self} onMended={onMended} first />
      </div>
    );
  }
  const said = self ? toThem(of, app) : of;
  // Not all of what was sent is written down, so it cannot be added as it stands.
  const partly = !of.mended && safe === undefined && compared?.sent.includes("...") === true;
  return (
    <div className="stack-tight">
      <p className="explained-title">{said.title}</p>
      {said.why !== "" && <p>{said.why}</p>}
      {compared !== null && (
        <Addresses
          sent={{ label: words.sent(app), address: compared.sent }}
          allowed={{ label: words.may, address: compared.registered }}
        />
      )}
      {of.mended ? (
        <p className="works">{words.mended(app)}</p>
      ) : fix !== null && safe !== undefined && of.app !== null ? (
        <Fix safe={safe} app={of.app} person={of.person} self={self} onMended={onMended} />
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
          <p>{forPeople(fix.detail, compared === null ? undefined : words.underAdvanced)}</p>
        )
      )}
      {/* How far it got, of something that happened: of what would, the reason says it. */}
      {of.at !== null && <Steps of={ready(stepsOf(of, { app, self }))} />}
      {of.notes
        .filter((note) => !LEFT_UNSAID.includes(note.code))
        // Of their own try, whoever reads it knows who sent it.
        .filter((note) => !(self && note.code === "sender_not_known"))
        .map((note) => (
          <p key={note.code} className="soft small">
            {forPeople(note.detail)}
          </p>
        ))}
    </div>
  );
};

type Short = NonNullable<Explanation["app"]>;

const Fix = ({
  safe,
  app,
  person,
  self,
  onMended,
  first = false,
}: {
  safe: Safe;
  /** Whether the button answers the question of a new app. */
  first?: boolean;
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
  const has = oidc[safe.field];
  // The API offers it only so. Said here as well: another place is never added with one press.
  const front = oidc.front_check_address === null ? [] : [oidc.front_check_address];
  const added = addedAtSamePlace([...has, ...front], safe.wanted);
  if (added === undefined) return null;
  const button = (
    <ActionButton
      tone="main"
      label={first ? words.yes : words.allow}
      busyLabel={words.allowing}
      action={async () => {
        // To what is there now, so that nothing that was added meanwhile is lost.
        const now = await there.fresh();
        const all = now.value.oidc[safe.field];
        // What was typed when it was added was where the app is, and stood in for this one.
        const typed = first && all.length === 1 && all[0] === now.value.launch_address;
        const kept = typed ? [] : all;
        const oidc = { [safe.field]: [...kept, ...added.filter((one) => !kept.includes(one))] };
        await api.patch("/apps/{app}", { app: app.id }, { oidc }, { version: now.version });
        done(added.join(" "));
      }}
    />
  );
  return first ? (
    button
  ) : (
    <div className="waiting fix stack-tight">
      <p>{words.allowOnly(app.title)}</p>
      {button}
    </div>
  );
};
