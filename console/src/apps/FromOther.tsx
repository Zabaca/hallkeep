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
import { Who } from "./Who.tsx";
import { theDate } from "./when.ts";
import "./apps.css";

type Opened = Answer<"get", "/apps-from-others">["items"][number];

/** By name, before the rest is only counted. */
const NAMED = 5;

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
      <Who app={app.id} title={app.title} lacking={null} notLookedUp={false} calm={!app.enabled} />
      {organization.may("manage_apps") && <GiveUp app={app} />}
      <div>
        <CopyAs command={`hallkeep access list --app ${app.id}`} />
      </div>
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

  /** Nobody gets into one that is turned off, so then only the access that was given is left to say. */
  const who = (): string[] => {
    if (opens.load.state === "loading") return [text.reading(title)];
    if (opens.load.state === "failed") return [text.unread(title)];
    const all = byName(opens.load.value, (one) => one.person.name).map((one) => one.person.name);
    if (all.length === 0) return [];
    const some = all.length <= NAMED + 1 ? all : all.slice(0, NAMED);
    return [text.who(some, all.length - some.length, opens.more !== undefined, title)];
  };

  return (
    <div className="buttons">
      <Confirm
        trigger={text.trigger(title)}
        title={text.title(title)}
        lost={[
          ...who(),
          text.access,
          text.signedOut(title),
          text.back(app.from ?? words.theOwner, title),
        ]}
        waits={opens.load.state === "loading"}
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
