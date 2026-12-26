import type { Answer } from "../api/client.ts";
import { useApi, useOrganization } from "../api/organization.ts";
import { type Read, readAgain, useRead } from "../api/read.ts";
import { ActionButton } from "../kit/Button.tsx";
import { Icon } from "../kit/Icon.tsx";
import { Loaded } from "../kit/Loaded.tsx";
import { asks, Explained } from "./Explained.tsx";
import { heldTo } from "./held-to.ts";
import { words } from "./Status.words.ts";
import type { Standing } from "./standing.ts";
import { isIn } from "./use-watch.ts";
import { inASentence } from "./when.ts";

type AppInFull = Answer<"get", "/apps/{app}">;

const Says = ({ mark, children }: { mark?: "ok" | "bad" | undefined; children: string }) => (
  <p className={mark === "bad" ? "status-says bad" : "status-says"}>
    {mark !== undefined && <Icon name={mark} />}
    <b>{children}</b>
  </p>
);

/** How the app stands, before everything else about it. */
export const Status = ({
  read,
  app,
  standing,
  added,
  isNew,
  tried,
  onMended,
}: {
  read: Read<AppInFull>;
  app: AppInFull;
  /** Undefined while it is not known, or for whoever may not read the log. */
  standing: Standing | undefined;
  /** Whether it was added here just now. */
  added: boolean;
  /** Whether the page leads through setting it up. */
  isNew: boolean;
  /** Whether what came of a try is on the page already, where it was tried. */
  tried: boolean;
  onMended: () => void;
}) => {
  const api = useApi();
  const organization = useOrganization();
  if (!app.enabled) {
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
                const made = await api.patch("/apps/{app}", params, { enabled: true }, { version });
                read.put(made);
                readAgain();
              })
            }
          />
        )}
      </div>
    );
  }
  if (app.notes.some((note) => note.code === "no_redirect_address")) {
    return <Says mark="bad">{words.nowhere(app.title)}</Says>;
  }
  if (standing === undefined) return null;
  // On a new app what went wrong is said where it is tried, and once.
  if (isNew && standing.state !== "opened") {
    return <Says>{added ? words.added(app.title) : words.untried(app.title)}</Says>;
  }
  if (standing.state === "untried") {
    const { changed, openedBefore } = standing;
    if (openedBefore && changed !== undefined) {
      return <Says>{words.changed(app.title, inASentence(changed))}</Says>;
    }
    return <Says>{words.untried(app.title)}</Says>;
  }
  if (standing.state === "opened") return <Opened app={app} at={standing.at} by={standing.by} />;
  // Said where it was tried, and once.
  if (tried || standing.reference === null) return null;
  return (
    <Stuck
      key={standing.reference}
      of={standing.reference}
      since={standing.since}
      openedBefore={standing.openedBefore}
      onMended={onMended}
    />
  );
};

/** The last that it asked for was wrong: why, and what mends it. */
const Stuck = ({
  of,
  since,
  openedBefore,
  onMended,
}: {
  of: string;
  since: string;
  openedBefore: boolean;
  onMended: () => void;
}) => {
  const explanation = useRead("/explanation", {}, { reference: of });
  return (
    <Loaded of={explanation.load} what={words.title}>
      {(one) => {
        const explained = <Explained of={one} onMended={onMended} first={!openedBefore} />;
        // A first try that stopped at a page of the app's own is a question, and no failure.
        if (!openedBefore && asks(one)) return explained;
        const when = inASentence(since);
        return (
          <div className="stack-tight">
            <Says mark="bad">{openedBefore ? words.stopped(when) : words.never(when)}</Says>
            {explained}
          </div>
        );
      }}
    </Loaded>
  );
};

/** Somebody was sent on to it. Whether the app then came for who they are is asked. */
const Opened = ({
  app,
  at,
  by,
}: {
  app: AppInFull;
  at: string;
  by: { id: string; name: string } | undefined;
}) => {
  const { caller } = useOrganization();
  const last = useRead("/explanation", {}, { person: by?.id ?? caller.id, app: app.id });
  const self = by?.id === caller.id;
  const who = self ? words.You : (by?.name ?? words.somebody);
  const when = inASentence(at);
  if (last.load.state !== "ready" || by === undefined) return null;
  const one = last.load.value;
  if (isIn(one)) {
    return (
      <div>
        <Says mark="ok">{words.works}</Says>
        <p>{words.got(who, app.title, when)}</p>
      </div>
    );
  }
  // Their last can be a later one that was refused for another reason, which says nothing of
  // the app.
  if (one.code === "code_not_fetched") {
    return (
      <div className="stack-tight">
        <Says mark="bad">{words.unfinished(app.title, self ? words.you : by.name)}</Says>
        <Explained of={one} />
      </div>
    );
  }
  const isWaiting = one.steps.some((s) => s.step === "fetched" && s.state === "not_reached");
  return <p>{isWaiting ? words.waiting(who, app.title) : words.sent(app.title, when)}</p>;
};
