import { useEffect, useRef, useState } from "react";
import type { Answer } from "../../api/client.ts";
import { useApi, useOrganization } from "../../api/organization.ts";
import { type Read, readAgain } from "../../api/read.ts";
import { Section } from "../../app/Page.tsx";
import { ActionButton } from "../../kit/Button.tsx";
import { Values } from "../../kit/Values.tsx";
import { moveFocus } from "../../lib/focus.ts";
import { ready } from "../../lib/load.ts";
import { AppLookLine } from "../../look/AppLook.tsx";
import { words as appWords } from "../App.words.ts";
import { useAfterTurningOn } from "../after-turning-on.ts";
import { Ends } from "../Ends.tsx";
import { heldTo } from "../held-to.ts";
import { Lately } from "../Lately.tsx";
import { fresh } from "../made.ts";
import { PutFirst } from "../PutInto.tsx";
import { Accounts } from "../provisioning/Accounts.tsx";
import { GeneralSettings } from "../Settings.tsx";
import { SignUpLine } from "../SignUp.tsx";
import { words as top } from "../Top.words.ts";
import { keepTold, type Told, toldOf } from "../told.ts";
import { useIsHere } from "../use-is-here.ts";
import { useUsers } from "../use-users.ts";
import { Who } from "../Who.tsx";
import { words } from "./BySaml.words.ts";
import { CalledBefore } from "./CalledBefore.tsx";
import { Change } from "./Change.tsx";
import { unusualIn } from "./changing.ts";
import { EnterThere } from "./EnterThere.tsx";
import { OurKey } from "./OurKey.tsx";
import { OurValues } from "./OurSide.tsx";
import { SameIds } from "./SameIds.tsx";
import { Standing } from "./Standing.tsx";

type AppInFull = Answer<"get", "/apps/{app}">;
type Saml = NonNullable<AppInFull["saml"]>;

/** Of the connection. What an app is told of people is one of them, and so are its certificates. */
const SETTINGS = 8;

/**
 * The page of an app that uses SAML: what to put into it where it was added on this visit, who may open
 * it, and what every app has. How it is connected is under Advanced.
 */
export const BySaml = ({
  read,
  app,
  saml,
}: {
  read: Read<AppInFull>;
  app: AppInFull;
  saml: Saml;
}) => {
  const organization = useOrganization();
  const users = useUsers(app.id);
  const may = organization.may("manage_apps");
  // What the app's template said, when it was added by one on this visit.
  const told = toldOf(app);
  const standing = useRef<HTMLDivElement>(null);
  const turnedOn = useAfterTurningOn(app.enabled, standing);
  const [isWhoHere, whoIsHere] = useIsHere();
  return (
    <>
      {app.set_by_file !== null && <p>{appWords.file(app.set_by_file)}</p>}
      <div ref={standing} tabIndex={-1}>
        {app.enabled ? (
          <Standing app={app} />
        ) : (
          <Off read={read} app={app} may={may} onTurnedOn={turnedOn} />
        )}
      </div>
      {told?.sharedId !== undefined && (
        <SharedId read={read} app={app} told={told} shared={told.sharedId} may={may} />
      )}
      {told !== undefined && (
        <Section title={words.connect(app.title)}>
          <p>{words.added(app.title)}</p>
          <PutFirst told={told} />
          <EnterThere told={told} />
        </Section>
      )}
      {told === undefined && app.saml_settings !== null && (
        <PutThere app={app} settings={app.saml_settings} />
      )}
      {told !== undefined && told.onceAdded !== null && (
        <Section title={words.last(app.title)}>
          <p>{told.onceAdded}</p>
        </Section>
      )}
      <Who
        app={app.id}
        title={app.title}
        lacking={app.lacking_names}
        notLookedUp={app.lacking_names_not_looked_up}
        step={undefined}
        calm={false}
        onHere={whoIsHere}
      />
      {/* As on the page of any app: what stands under it comes once it is all here. */}
      {isWhoHere && (
        <>
          <CalledBefore app={app} />
          <SignUpLine app={app.id} />
          {may && <Accounts app={app} />}
          {may && <AppLookLine app={app.id} />}
          {organization.may("read_audit_log") && (
            <Section title={appWords.lately}>
              <Lately app={app.id} />
            </Section>
          )}
          <GeneralSettings
            read={read}
            app={app}
            more={{ count: SETTINGS, unusual: unusualIn(saml), draft: `saml.${app.id}` }}
            end={may && <Ends read={read} app={app} users={users} />}
          >
            <Section title={words.title}>
              {told?.sharedId === undefined && <SameIds read={read} app={app} may={may} />}
              {may ? (
                <Change key={app.id} read={read} app={app} saml={saml} />
              ) : (
                <Values label={words.label} of={ready(connectionOf(saml))} />
              )}
            </Section>
          </GeneralSettings>
        </>
      )}
    </>
  );
};

/**
 * What goes into an app that no template told of. Open where it was added on this visit, since it can be tried
 * from now on, and else one line until it is wanted.
 */
const PutThere = ({
  app,
  settings,
}: {
  app: AppInFull;
  settings: NonNullable<AppInFull["saml_settings"]>;
}) => {
  const isNew = fresh.has(app.id);
  const values = (
    <div className="stack-tight">
      <OurKey app={app.title} notes={app.notes} />
      <OurValues
        app={app.title}
        ours={{ ...settings, certificate: settings.certificates[0]?.pem ?? null }}
      />
    </div>
  );
  return isNew ? (
    <Section title={words.connect(app.title)}>
      <p>{words.added(app.title)}</p>
      <p>{words.now(app.title)}</p>
      {values}
    </Section>
  ) : (
    <details className="connection">
      <summary>{words.connect(app.title)}</summary>
      {values}
    </details>
  );
};

/** Other apps have the id of this one, and whether it is one with them is said before anybody opens it. */
const SharedId = ({
  read,
  app,
  told,
  shared,
  may,
}: {
  read: Read<AppInFull>;
  app: AppInFull;
  told: Told;
  shared: NonNullable<Told["sharedId"]>;
  may: boolean;
}) => {
  const api = useApi();
  const [said, setSaid] = useState(shared.said);
  const after = useRef<HTMLParagraphElement>(null);
  const pressed = useRef(false);
  // The button is gone once it has done its work, so the focus goes to what it says.
  useEffect(() => {
    if (said && pressed.current) moveFocus(after.current);
  }, [said]);
  const say = () =>
    heldTo(read, async (version) => {
      const body = { saml: { another_account: true } };
      const made = await api.patch("/apps/{app}", { app: app.id }, body, { version });
      pressed.current = true;
      keepTold(made.value, { ...told, sharedId: { ...shared, said: true } });
      read.put(made);
      setSaid(true);
      readAgain();
    });
  return (
    <Section title={words.shared}>
      {said ? (
        <p ref={after} tabIndex={-1} role="status">
          {words.said(app.title)}
        </p>
      ) : (
        <div className="stack-tight">
          <p>{shared.detail}</p>
          {may && (
            <>
              <p>{words.own(app.title)}</p>
              <ActionButton label={words.another} busyLabel={words.saying} action={say} />
            </>
          )}
        </div>
      )}
    </Section>
  );
};

const Off = ({
  read,
  app,
  may,
  onTurnedOn,
}: {
  read: Read<AppInFull>;
  app: AppInFull;
  may: boolean;
  onTurnedOn: () => void;
}) => {
  const api = useApi();
  const turnOn = () =>
    heldTo(read, async (version) => {
      const made = await api.patch("/apps/{app}", { app: app.id }, { enabled: true }, { version });
      onTurnedOn();
      read.put(made);
      readAgain();
    });
  return (
    <div className="stack-tight">
      <p>{top.off(app.title)}</p>
      {may && (
        <ActionButton
          tone="main"
          label={top.turnOn(app.title)}
          busyLabel={top.turning}
          action={turnOn}
        />
      )}
    </div>
  );
};

const connectionOf = ({ id, addresses, naming, attributes, ...saml }: Saml) => {
  const exact = (label: string, value: string) => ({ label, value, exact: true });
  const maybe = (label: string, value: string | null) =>
    value === null ? [] : [exact(label, value)];
  const told = attributes.map((one) => words.told(one.name, one.from)).join(", ");
  return [
    exact(words.id, id),
    ...addresses.map((one) => exact(words.address, one.address)),
    { label: words.name, value: words.names(naming.from, naming.format) },
    ...maybe(words.within, naming.within),
    ...maybe(words.meantFor, naming.meant_for),
    { label: words.attributes, value: told === "" ? words.nothing : told },
    { label: words.signed, value: words.parts(saml.signed) },
    { label: words.checks, value: saml.checks_requests ? words.yes : words.no },
    { label: words.anyway, value: saml.answers_anyway ? words.yes : words.no },
    ...saml.certificates.map((one) => exact(words.certificate, one)),
  ];
};
