import { useState } from "react";
import type { Answer } from "../api/client.ts";
import { useOrganization } from "../api/organization.ts";
import { type Read, useList, useRead } from "../api/read.ts";
import { Section, Thing } from "../app/Page.tsx";
import { CopyAs } from "../kit/CopyAs.tsx";
import { Loaded } from "../kit/Loaded.tsx";
import type { AuditEntry } from "../log/Sentence.tsx";
import { words } from "./App.words.ts";
import { placeOf } from "./address.ts";
import { commandOf, fileOf } from "./as-text.ts";
import { Connect } from "./Connect.tsx";
import { words as connectWords } from "./Connect.words.ts";
import { Connection } from "./Connection.tsx";
import { Ends } from "./Ends.tsx";
import { FrontCheck } from "./FrontCheck.tsx";
import { words as frontWords } from "./FrontCheck.words.ts";
import { Lately } from "./Lately.tsx";
import { kept } from "./made.ts";
import { Settings } from "./Settings.tsx";
import { type Again, stageOf } from "./stage.ts";
import { fromLog, lastIn, signInsOf } from "./standing.ts";
import { Top } from "./Top.tsx";
import { Try } from "./Try.tsx";
import { words as tryWords } from "./Try.words.ts";
import { useWatch } from "./use-watch.ts";
import { Who } from "./Who.tsx";
import "./apps.css";

type AppInFull = Answer<"get", "/apps/{app}">;
type Check = Answer<"get", "/apps/{app}/front-check">;

/** Where somebody opens it, as far as the API knows. */
const addressOf = (app: AppInFull): string | undefined => {
  if (app.launch_address !== null) return app.launch_address;
  const back = app.oidc.front_check_address;
  const [first] = back === null ? app.oidc.redirect_addresses : [back];
  const place = first === undefined ? undefined : placeOf(first);
  return place === undefined ? undefined : `${place}/`;
};

const Address = ({ app }: { app: AppInFull }) => {
  const address = addressOf(app);
  return address === undefined ? (
    app.name
  ) : (
    <a href={address} target="_blank" rel="noopener">
      {address.replace(/^https?:\/\//, "").replace(/\/$/, "")}
    </a>
  );
};

export default function App({ id }: { id: string }) {
  const read = useRead("/apps/{app}", { app: id });
  return (
    <Thing
      of={read.load}
      kind={words.kind}
      title={(app) => app.title}
      under={(app) => <Address app={app} />}
    >
      {(app) => <Page read={read} app={app} />}
    </Thing>
  );
}

/** With its front check, when it has one, and with the log, for who may read it. */
const Page = ({ read, app }: { read: Read<AppInFull>; app: AppInFull }) => {
  const organization = useOrganization();
  return app.oidc.front_check_address === null ? (
    organization.may("read_audit_log") ? (
      <Logged read={read} app={app} front={undefined} />
    ) : (
      <All read={read} app={app} front={undefined} log={undefined} />
    )
  ) : (
    <Fronted read={read} app={app} />
  );
};

const Fronted = ({ read, app }: { read: Read<AppInFull>; app: AppInFull }) => {
  const organization = useOrganization();
  const front = useRead("/apps/{app}/front-check", { app: app.id });
  return organization.may("read_audit_log") ? (
    <Logged read={read} app={app} front={front} />
  ) : (
    <All read={read} app={app} front={front} log={undefined} />
  );
};

interface Parts {
  read: Read<AppInFull>;
  app: AppInFull;
  front: Read<Check> | undefined;
}

const Logged = (parts: Parts) => {
  const log = useList("/audit-log", {}, { about: parts.app.id }, 50);
  const { load } = log;
  // Waited for, since it decides how the page stands. When it does not come, the rest still does,
  // and "What happened lately" says what is wrong.
  if (load.state === "loading") {
    return (
      <Loaded of={load} what={words.lately}>
        {() => null}
      </Loaded>
    );
  }
  return <All {...parts} log={load.state === "ready" ? load.value : undefined} />;
};

const All = ({ read, app, front, log }: Parts & { log: readonly AuditEntry[] | undefined }) => {
  const organization = useOrganization();
  const opens = useList("/apps/{app}/people", { app: app.id }, { opens: true });
  const access = useList("/access", {}, { app: app.id });
  const users =
    opens.load.state === "ready"
      ? { n: opens.load.value.length, more: opens.more !== undefined }
      : undefined;
  const [added] = useState(
    () => kept(app.id, "secret") !== undefined || kept(app.id, "key") !== undefined,
  );
  /** Whether a secret is on the screen that is still to be saved. */
  const [unsaved, setUnsaved] = useState(added);
  /** Kept as it was on arriving, so that the steps do not change places under somebody's hand. */
  const [nobody] = useState(app.grants === 0);
  const [again, setAgain] = useState<Again>();
  const watch = useWatch(app.id);

  const signIns = signInsOf(app) ?? (log === undefined ? undefined : fromLog(log));
  const last = log === undefined ? undefined : lastIn(log);
  const worked = last !== undefined || signIns?.state === "works";
  const stage = stageOf({
    enabled: app.enabled,
    nowhere: app.notes.some((note) => note.code === "no_redirect_address"),
    seen: watch.seen,
    again,
    signIns,
    worked,
    added,
  });
  const address = addressOf(app);
  const may = organization.may("manage_apps");
  const isNew = stage.is === "new";
  const onAgain = (after: Again) => {
    setAgain(after);
    watch.start();
  };
  /** To Advanced, open, with a new line for an address and the cursor in it. */
  const onType = () => {
    const advanced = document.querySelector<HTMLDetailsElement>("details.advanced");
    if (advanced === null) return;
    advanced.open = true;
    advanced.querySelector<HTMLElement>('[data-add="oidc.redirect_addresses"]')?.click();
  };

  const given = access.load.state === "ready" ? access.load.value : [];
  const text = {
    ...app,
    ...app.oidc,
    host: front?.load.state === "ready" ? front.load.value.host : undefined,
    groups: given.flatMap((one) => (one.group === null ? [] : [one.group.name])),
    people: given.some((one) => one.person !== null),
  };

  /**
   * On a new app, the steps in their order: who may first when nobody may, since trying it would
   * stop there. Otherwise what stops it comes before who it is for, and who it is for before how.
   */
  const stuck = ["stuck", "again", "unfinished"].includes(stage.is);
  const newOrder = nobody ? ["who", "connect", "try"] : ["connect", "try", "who"];
  const order = isNew ? newOrder : stuck ? ["connect", "who"] : ["who", "connect"];
  const stepOf = (part: string) => (isNew && may ? order.indexOf(part) + 1 : undefined);
  const numbered = (part: string, title: string) => {
    const step = stepOf(part);
    return step === undefined ? title : `${step}. ${title}`;
  };

  const tried = (
    <Try
      app={{
        id: app.id,
        title: app.title,
        address,
        client: front === undefined ? app.settings.client_id : undefined,
      }}
      watch={watch}
      waits={isNew && app.grants > 0 && !unsaved}
    />
  );
  const step = stepOf("connect");
  const connection = (
    <Connection
      key="connect"
      title={
        front === undefined
          ? step === undefined
            ? connectWords.title(app.title)
            : connectWords.step(step, app.title)
          : step === undefined
            ? frontWords.title
            : frontWords.step(step)
      }
      since={app.created_at}
      folded={!isNew}
      waits={unsaved}
    >
      {front === undefined ? (
        <Connect read={read} app={app} step={step} users={users} onSecret={setUnsaved} />
      ) : (
        <FrontCheck read={front} title={app.title} onSecret={setUnsaved} />
      )}
      {/* Where the top of the page waits for a try, it is not watched here as well. */}
      {(stage.is === "works" || stage.is === "unknown") && tried}
    </Connection>
  );
  const parts: Record<string, React.ReactNode> = {
    who: <Who key="who" app={app.id} title={app.title} step={stepOf("who")} calm={unsaved} />,
    connect: connection,
    try: (
      <Section key="try" title={numbered("try", tryWords.title)}>
        {tried}
      </Section>
    ),
  };

  return (
    <>
      {app.set_by_file !== null && <p>{words.file(app.set_by_file)}</p>}
      {/* Of an app whose log is not the reader's to read, nothing is said that is not known. */}
      {(signIns !== undefined || stage.is !== "unknown") && (
        <Top
          read={read}
          app={app}
          stage={stage}
          added={added}
          last={last}
          address={address}
          first={!worked}
          watching={watch.watching}
          onAgain={onAgain}
          onType={onType}
        />
      )}
      {order.map((part) => parts[part])}
      {organization.may("read_audit_log") && (
        <Section title={words.lately}>
          <Lately app={app.id} />
        </Section>
      )}
      <Settings
        read={read}
        app={app}
        front={front}
        end={may && <Ends read={read} app={app} users={users} />}
      />
      <div>
        <CopyAs command={commandOf(text)} file={fileOf(text)} />
      </div>
    </>
  );
};
