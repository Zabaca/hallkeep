import { useState } from "react";
import type { Answer } from "../api/client.ts";
import { useOrganization } from "../api/organization.ts";
import { type Read, useList, useRead } from "../api/read.ts";
import { Section, Thing } from "../app/Page.tsx";
import { CopyAs } from "../kit/CopyAs.tsx";
import { Loaded } from "../kit/Loaded.tsx";
import { words } from "./App.words.ts";
import { placeOf } from "./address.ts";
import { commandOf, fileOf } from "./as-text.ts";
import { Connect } from "./Connect.tsx";
import { Ends } from "./Ends.tsx";
import { FrontCheck } from "./FrontCheck.tsx";
import { Lately } from "./Lately.tsx";
import { kept } from "./made.ts";
import { Settings } from "./Settings.tsx";
import { Status } from "./Status.tsx";
import { type Standing, standingOf } from "./standing.ts";
import { Try } from "./Try.tsx";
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
      <All read={read} app={app} front={undefined} standing={undefined} />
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
    <All read={read} app={app} front={front} standing={undefined} />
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
  return <All {...parts} standing={load.state === "ready" ? standingOf(load.value) : undefined} />;
};

const All = ({ read, app, front, standing }: Parts & { standing: Standing | undefined }) => {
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
  // Decided when the page is opened, and kept: nothing moves while somebody is going through it.
  const [plan] = useState(() => ({
    isNew: added || (standing?.state === "untried" && !standing.openedBefore),
    works: standing?.state === "opened",
    nobody: app.grants === 0,
  }));
  const watch = useWatch(app.id);
  const may = organization.may("manage_apps");
  const isNew = plan.isNew && may;

  const given = access.load.state === "ready" ? access.load.value : [];
  const text = {
    ...app,
    ...app.oidc,
    host: front?.load.state === "ready" ? front.load.value.host : undefined,
    groups: given.flatMap((one) => (one.group === null ? [] : [one.group.name])),
    people: given.some((one) => one.person !== null),
  };

  /** Their numbers, on a new app: who may first when nobody may, since trying it would stop there. */
  const order = plan.nobody ? ["who", "connect", "try"] : ["connect", "try", "who"];
  const stepOf = (part: string) => (isNew ? order.indexOf(part) + 1 : undefined);

  const parts: Record<string, React.ReactNode> = {
    who: <Who key="who" app={app.id} title={app.title} step={stepOf("who")} />,
    connect:
      front === undefined ? (
        <Connect
          key="connect"
          read={read}
          app={app}
          step={stepOf("connect")}
          users={users}
          closed={plan.works}
        />
      ) : (
        <FrontCheck
          key="connect"
          read={front}
          title={app.title}
          step={stepOf("connect")}
          closed={plan.works}
        />
      ),
    try: (
      <Try
        key="try"
        app={{
          id: app.id,
          title: app.title,
          address: addressOf(app),
          client: front === undefined ? app.settings.client_id : undefined,
        }}
        watch={watch}
        step={stepOf("try")}
        waits={isNew && !plan.nobody && standing?.state !== "opened"}
      />
    ),
  };
  const shown = isNew ? order : ["who", "connect", "try"];

  return (
    <>
      {app.set_by_file !== null && <p>{words.file(app.set_by_file)}</p>}
      <Status
        read={read}
        app={app}
        standing={standing}
        added={added}
        isNew={isNew}
        tried={watch.seen !== undefined}
        onMended={watch.start}
      />
      {shown.map((part) => parts[part])}
      {organization.may("read_audit_log") && (
        <Section title={words.lately}>
          <Lately app={app.id} />
        </Section>
      )}
      <Settings read={read} app={app} front={front} />
      <div className="stack-tight">
        {may && <Ends read={read} app={app} users={users} />}
        <div>
          <CopyAs command={commandOf(text)} file={fileOf(text)} />
        </div>
      </div>
    </>
  );
};
