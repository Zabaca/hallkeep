import type { Answer } from "../api/client.ts";
import { useApi, useOrganization } from "../api/organization.ts";
import { type Read, readAgain } from "../api/read.ts";
import { Section } from "../app/Page.tsx";
import { ActionButton } from "../kit/Button.tsx";
import { Values } from "../kit/Values.tsx";
import { ready } from "../lib/load.ts";
import { words as appWords } from "./App.words.ts";
import { Ends } from "./Ends.tsx";
import { heldTo } from "./held-to.ts";
import { Lately } from "./Lately.tsx";
import { words } from "./Saml.words.ts";
import { GeneralSettings } from "./Settings.tsx";
import { words as top } from "./Top.words.ts";
import { useUsers } from "./use-users.ts";
import { Who } from "./Who.tsx";

type AppInFull = Answer<"get", "/apps/{app}">;
type Saml = NonNullable<AppInFull["saml"]>;

/** The page of an app that uses SAML: who may open it, how it is connected, and what every app has. */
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
  return (
    <>
      {app.set_by_file !== null && <p>{appWords.file(app.set_by_file)}</p>}
      {!app.enabled && <Off read={read} app={app} may={may} />}
      <Who
        app={app.id}
        title={app.title}
        lacking={app.lacking_names}
        notLookedUp={app.lacking_names_not_looked_up}
        step={undefined}
        calm={false}
      />
      <Section title={words.title}>
        <Values label={words.label} of={ready(connectionOf(saml))} />
      </Section>
      {organization.may("read_audit_log") && (
        <Section title={appWords.lately}>
          <Lately app={app.id} />
        </Section>
      )}
      <GeneralSettings
        read={read}
        app={app}
        end={may && <Ends read={read} app={app} users={users} />}
      />
    </>
  );
};

const Off = ({ read, app, may }: { read: Read<AppInFull>; app: AppInFull; may: boolean }) => {
  const api = useApi();
  const turnOn = () =>
    heldTo(read, async (version) => {
      read.put(await api.patch("/apps/{app}", { app: app.id }, { enabled: true }, { version }));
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
