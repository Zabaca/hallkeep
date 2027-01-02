import type { Answer } from "../api/client.ts";
import { useApi, useOrganization } from "../api/organization.ts";
import { readAgain, useAll, useInLists, useList } from "../api/read.ts";
import { Thing } from "../app/Page.tsx";
import { useOpen } from "../frame/use-open.ts";
import { Confirm } from "../kit/Confirm.tsx";
import { CopyAs } from "../kit/CopyAs.tsx";
import { byName } from "../lib/by-name.ts";
import { type Load, ready } from "../lib/load.ts";
import type { Problem } from "../lib/problem.ts";
import { words } from "./FromOther.words.ts";
import { useIsHere } from "./use-is-here.ts";
import { Who } from "./Who.tsx";
import { theDate } from "./when.ts";
import "./apps.css";

type Opened = Answer<"get", "/apps-from-others">["items"][number];

/** By name, before the rest is only counted. */
const NAMED = 5;

/** The first of them by name, and how many are left. Nothing when there is nobody. */
const some = (all: string[]): [string[], number] | null => {
  if (all.length === 0) return null;
  const sorted = byName(all, (one) => one);
  const named = sorted.length <= NAMED + 1 ? sorted : sorted.slice(0, NAMED);
  return [named, sorted.length - named.length];
};

/** An app of another organization that is open to this one. Who of theirs has it is all there is to set. */
export default function FromOther({ id, missing }: { id: string; missing?: Problem }) {
  const { load } = useAll("/apps-from-others", {});
  const found = load.state === "ready" ? load.value.find((app) => app.id === id) : undefined;
  const of: Load<Opened> =
    load.state !== "ready"
      ? load
      : found !== undefined
        ? ready(found)
        : { state: "failed", problem: missing ?? words.gone };
  return (
    <Thing
      of={of}
      kind={words.kind}
      title={(app) => app.title}
      under={(app) => words.from(app.from, theDate(app.since))}
    >
      {(app) => <Page app={app} />}
    </Thing>
  );
}

const Page = ({ app }: { app: Opened }) => {
  const organization = useOrganization();
  const [isWhoHere, whoIsHere] = useIsHere();
  return (
    <>
      <div className="stack-tight">
        {!app.enabled && (
          <p className="status-says">
            <b>{words.off(app.from ?? words.theOwner, app.title)}</b>
          </p>
        )}
        <p>{app.enabled ? words.whose(app.from, app.title) : words.offKept}</p>
      </div>
      <Who
        app={app.id}
        title={app.title}
        lacking={null}
        notLookedUp={false}
        calm={!app.enabled}
        onHere={whoIsHere}
      />
      {/* As on the page of an app of one's own: nothing moves under a finger. */}
      {isWhoHere && (
        <>
          {organization.may("manage_apps") && <GiveUp app={app} />}
          <div>
            <CopyAs command={`hallkeep access list --app ${app.id}`} />
          </div>
        </>
      )}
    </>
  );
};

const GiveUp = ({ app }: { app: Opened }) => {
  const api = useApi();
  const inLists = useInLists();
  const { close } = useOpen();
  const { title } = app;
  const text = words.giveUp;
  const opens = useList("/apps/{app}/people", { app: app.id }, { opens: true });

  const access = useList("/access", {}, { app: app.id });

  /** Nobody gets into one that is turned off, so then whoever was let in is named. */
  const who = (): string[] => {
    if (opens.load.state === "loading" || access.load.state === "loading") {
      return [text.reading(title)];
    }
    if (opens.load.state === "failed") return [text.unread(title), text.access];
    const people = some(opens.load.value.map((one) => one.person.name));
    if (people !== null) {
      return [text.who(...people, opens.more !== undefined, title), text.access];
    }
    if (access.load.state === "failed") return [text.access];
    // One of them can have it several times, as different things.
    const each = new Map(
      access.load.value.map(({ group, person }) => {
        return group === null ? [person?.id, person?.name ?? ""] : [group.id, group.title];
      }),
    );
    const given = some([...each.values()]);
    return given === null ? [] : [text.accessOf(...given, access.more !== undefined)];
  };

  return (
    <div className="buttons">
      <Confirm
        trigger={text.trigger(title)}
        title={text.title(title)}
        lost={[...who(), text.signedOut(title), text.back(app.from ?? words.theOwner, title)]}
        waits={opens.load.state === "loading" || access.load.state === "loading"}
        yes={{
          label: text.yes(title),
          busyLabel: text.busy,
          action: async () => {
            await api.remove("/apps-from-others/{opened}", { opened: app.id });
            inLists("/apps-from-others", (all) => all.filter((one) => one.id !== app.id));
            close();
            readAgain();
          },
        }}
        no={text.no(title)}
      />
    </div>
  );
};
