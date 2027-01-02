import { useEffect, useState } from "react";
import type { Answer } from "../api/client.ts";
import { useOrganization } from "../api/organization.ts";
import { type Read, useRead } from "../api/read.ts";
import { Section, Thing } from "../app/Page.tsx";
import { CopyAs } from "../kit/CopyAs.tsx";
import { AppLookLine } from "../look/AppLook.tsx";
import { words } from "./App.words.ts";
import { placeOf } from "./address.ts";
import { Connect } from "./Connect.tsx";
import { words as connectWords } from "./Connect.words.ts";
import { Connection } from "./Connection.tsx";
import { Ends } from "./Ends.tsx";
import FromOther from "./FromOther.tsx";
import { FrontCheck } from "./FrontCheck.tsx";
import { words as frontWords } from "./FrontCheck.words.ts";
import { Lately } from "./Lately.tsx";
import { fresh, lacksIds, useMade } from "./made.ts";
import { type OidcApp, usesOidc } from "./oidc.ts";
import { Accounts } from "./provisioning/Accounts.tsx";
import { Settings } from "./Settings.tsx";
import { SignUpLine } from "./SignUp.tsx";
import { Stopped } from "./Stopped.tsx";
import { BySaml } from "./saml/BySaml.tsx";
import { type Again, isIn, stageOf } from "./stage.ts";
import { Top } from "./Top.tsx";
import { words as topWords } from "./Top.words.ts";
import { Try } from "./Try.tsx";
import { words as tryWords } from "./Try.words.ts";
import { useAsText } from "./use-as-text.ts";
import { useIsHere } from "./use-is-here.ts";
import { useUsers } from "./use-users.ts";
import { useWatch } from "./use-watch.ts";
import { Who } from "./Who.tsx";
import { inASentence } from "./when.ts";
import "./apps.css";

type AppInFull = Answer<"get", "/apps/{app}">;
type Check = Answer<"get", "/apps/{app}/front-check">;

/** Where somebody opens it, as far as the API knows. */
const addressOf = (app: AppInFull): string | undefined => {
  if (app.launch_address !== null) return app.launch_address;
  if (app.oidc === null) return undefined;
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
  // Whoever is let in to one of another organization has it on their page by the same kind of link.
  if (read.load.state === "failed" && read.load.problem.code === "app_not_found") {
    return <FromOther id={id} missing={read.load.problem} />;
  }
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

/** With its front check, when it has one. */
const Page = ({ read, app }: { read: Read<AppInFull>; app: AppInFull }) => {
  if (app.saml !== null) return <BySaml read={read} app={app} saml={app.saml} />;
  if (!usesOidc(app)) return null;
  return app.oidc.front_check_address === null ? (
    <All read={read} app={app} front={undefined} />
  ) : (
    <Fronted read={read} app={app} />
  );
};

const Fronted = ({ read, app }: { read: Read<AppInFull>; app: OidcApp }) => (
  <All read={read} app={app} front={useRead("/apps/{app}/front-check", { app: app.id })} />
);

interface Parts {
  read: Read<AppInFull>;
  app: OidcApp;
  front: Read<Check> | undefined;
}

const All = ({ read, app, front }: Parts) => {
  const organization = useOrganization();
  const users = useUsers(app.id);
  const secret = useMade(app.id, "secret");
  const key = useMade(app.id, "key");
  /** Whether a secret is on the screen that is still to be saved. */
  const unsaved = secret.value !== undefined || key.value !== undefined;
  /**
   * A step with something that is shown once waits for nothing: only while it is on the screen does the page
   * ask before it is left. Once there, it stays.
   */
  const [hadSecret, setHadSecret] = useState(unsaved);
  if (unsaved && !hadSecret) setHadSecret(true);
  /** Kept as it was on arriving, so that the steps do not change places under somebody's hand. */
  const [nobody] = useState(app.grants === 0);
  const [again, setAgain] = useState<Again>();
  const [just, setJust] = useState(() => fresh.has(app.id));
  const [isWhoHere, whoIsHere] = useIsHere();
  // Said on this visit, and not on the next.
  useEffect(() => () => void fresh.delete(app.id), [app.id]);
  const watch = useWatch(app.id);
  const asText = useAsText(app, front);

  const signIns = app.sign_ins ?? undefined;
  const through = watch.gotIn !== undefined || (watch.seen !== undefined && isIn(watch.seen));
  /** Whether a try of the reader's own may be put as the next question of setting it up. */
  const mayAsk =
    signIns?.ever_worked === false &&
    !through &&
    front === undefined &&
    typeof users === "object" &&
    users.others === 0;
  const stage = stageOf({
    enabled: app.enabled,
    nowhere: app.notes.some((note) => note.code === "no_redirect_address"),
    seen: watch.seen,
    gotIn: watch.gotIn,
    again,
    signIns,
  });
  const address = addressOf(app);
  const may = organization.may("manage_apps");
  const isNew = stage.is === "new";

  const onOpen = () => {
    // After a mend the page goes on saying what was done.
    setAgain((was) => (was?.mended === true ? was : { mended: false }));
    return watch.start();
  };
  const onMended = (allowed?: string) => {
    setAgain({ mended: true, address: allowed });
    watch.rest();
  };
  /** To Advanced, open, with a new line for an address and the cursor in it. */
  const onType = () => {
    const add = document.querySelector<HTMLElement>('[data-add="oidc.redirect_addresses"]');
    // The accounts in the app have an Advanced of their own.
    const advanced = add?.closest<HTMLDetailsElement>("details.advanced");
    if (advanced == null) return;
    advanced.open = true;
    add?.click();
  };

  /**
   * On a new app, the steps in their order: who may first when nobody may, since trying it would
   * stop there. Otherwise what stops it comes before who it is for, and who it is for before how.
   */
  const stuck = ["stuck", "again", "unfinished"].includes(stage.is);
  const newOrder = nobody ? ["who", "connect", "try"] : ["connect", "try", "who"];
  const order = isNew ? newOrder : stuck ? ["connect", "who"] : ["who", "connect"];
  // With no connection there is nothing of one to show, and the top says how to get one.
  const shown = stage.is === "nowhere" ? ["who"] : order;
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
        proven: app.sign_ins?.ever_worked !== false,
      }}
      watch={watch}
      onOpen={watch.start}
      waits={isNew && app.grants > 0 && !unsaved && lacksIds(app.notes) === undefined}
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
        <Connect read={read} app={app} step={step} users={users} />
      ) : (
        <FrontCheck read={front} app={app.id} title={app.title} users={users} />
      )}
      {/* Where the top of the page waits for a try, it is not watched here as well. */}
      {["works", "changed", "doubtful", "unknown"].includes(stage.is) && tried}
    </Connection>
  );
  const parts: Record<string, React.ReactNode> = {
    who: (
      <Who
        key="who"
        app={app.id}
        title={app.title}
        lacking={app.lacking_names}
        notLookedUp={app.lacking_names_not_looked_up}
        step={stepOf("who")}
        calm={unsaved}
        onHere={whoIsHere}
      />
    ),
    connect: connection,
    try: (
      <Section key="try" title={numbered("try", tryWords.title)}>
        {tried}
        {/* Not at the top, and nothing to do: anybody can send this to an app nobody got into. */}
        {signIns?.state === "stopped" &&
          (signIns.reference === null ? (
            <p className="soft">{topWords.unfinished(app.title)}</p>
          ) : (
            <Stopped
              key={signIns.reference}
              summary={tryWords.stopped(
                signIns.stopped_since === null ? "" : ` ${inASentence(signIns.stopped_since)}`,
              )}
              reference={signIns.reference}
              onType={onType}
              onMended={onMended}
            />
          ))}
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
          address={address}
          ask={mayAsk}
          watching={watch.watching}
          unnoted={watch.unnoted}
          onOpen={onOpen}
          onMended={onMended}
          onType={onType}
          just={just}
          onConnect={() => setJust(true)}
        />
      )}
      {(isWhoHere || hadSecret ? shown : shown.slice(0, shown.indexOf("who") + 1)).map(
        (part) => parts[part],
      )}
      {/* What stands under who may open it comes once that is all here, so that nothing moves, or after a moment. */}
      {isWhoHere && (
        <>
          <SignUpLine app={app.id} />
          {may && <Accounts app={app} />}
          {may && <AppLookLine app={app.id} />}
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
          {asText !== undefined && (
            <div>
              <CopyAs {...asText} />
            </div>
          )}
        </>
      )}
    </>
  );
};
