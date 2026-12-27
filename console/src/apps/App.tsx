import type { Answer } from "../api/client.ts";
import { useApi, useOrganization } from "../api/organization.ts";
import { type Read, useList, useRead } from "../api/read.ts";
import { Line, Lines } from "../app/Lines.tsx";
import { Handle, Section, Thing } from "../app/Page.tsx";
import { Checks, Field } from "../kit/Form.tsx";
import { Loaded } from "../kit/Loaded.tsx";
import { Values } from "../kit/Values.tsx";
import { ready } from "../lib/load.ts";
import { HappenedTo, More } from "../log/Happened.tsx";
import { nested } from "../save/draft.ts";
import { NotShown, SavingForm } from "../save/SavingForm.tsx";
import { useSaving } from "../save/use-saving.ts";
import { words } from "./App.words.ts";

type AppInFull = Answer<"get", "/apps/{app}">;

export default function App({ id }: { id: string }) {
  const organization = useOrganization();
  const read = useRead("/apps/{app}", { app: id });
  const access = useList("/access", {}, { app: id });
  return (
    <Thing of={read.load} kind={words.kind} title={(app) => app.title} under={(app) => app.name}>
      {(app) => (
        <>
          {!app.enabled && <p>{words.off}</p>}
          <Section title={words.access.title}>
            <Loaded of={access.load} what={words.access.title} empty={{ title: words.access.none }}>
              {(all) => (
                <Lines label={words.access.title}>
                  {all.map(({ id: grant, person, group, role }) => (
                    <Line key={grant}>
                      {person !== null && (
                        <Handle kind="person" id={person.id} name={person.name} />
                      )}
                      {group !== null && <Handle kind="group" id={group.id} name={group.title} />}
                      {role !== null && <span className="soft"> {words.as(role)}</span>}
                    </Line>
                  ))}
                </Lines>
              )}
            </Loaded>
            <More of={access} />
          </Section>
          {organization.may("manage_apps") && (
            <Section title={words.settings.title}>
              <Settings read={read} app={app} />
            </Section>
          )}
          <Section title={words.needs.title}>
            <Values
              label={words.needs.title}
              of={ready([
                { label: words.needs.issuer, value: app.settings.issuer, exact: true },
                { label: words.needs.client, value: app.settings.client_id, exact: true },
                ...(app.oidc.public
                  ? []
                  : [{ label: words.needs.secret, value: null, note: words.needs.shown }]),
              ])}
            />
          </Section>
          {organization.may("read_audit_log") && (
            <Section title={words.lately}>
              <HappenedTo id={id} />
            </Section>
          )}
        </>
      )}
    </Thing>
  );
}

/** What this page knows of an app. Ticket 22 gives each of them its place. */
const KNOWN = [
  ...["id", "name", "title", "enabled", "version", "grants", "created_at", "settings", "notes"],
  ...["client_id", "public", "pkce_required", "redirect_addresses", "logout_addresses"].map(
    (name) => `oidc.${name}`,
  ),
  "oidc.front_check_address",
  ...["groups_in_id_token", "offline_access", "outlasts_sign_out", "tell_sign_out_address"].map(
    (name) => `oidc.${name}`,
  ),
  "launch_address",
  "sign_ins",
];

const IN_TOKEN = "oidc.groups_in_id_token";

const Settings = ({ read, app }: { read: Read<AppInFull>; app: AppInFull }) => {
  const api = useApi();
  const text = words.settings;
  const saving = useSaving({
    name: `app.${app.id}`,
    read,
    value: app,
    fields: ({ title, oidc }) => ({ title, [IN_TOKEN]: oidc.groups_in_id_token }),
    send: (changes, version) =>
      api.patch("/apps/{app}", { app: app.id }, nested(changes), { version }),
  });
  const inToken = saving.field(IN_TOKEN);
  return (
    <>
      <SavingForm
        saving={saving}
        label={text.title}
        submit={text.save}
        busy={text.busy}
        labels={{ title: text.name, [IN_TOKEN]: text.groups }}
      >
        <Field {...saving.field("title")} label={text.name} />
        <Checks
          name={inToken.name}
          legend={text.token}
          options={[{ id: "yes", label: text.groups, note: text.groupsNote }]}
          value={inToken.value ? ["yes"] : []}
          onChange={(ticked) => inToken.onChange(ticked.length > 0)}
        />
      </SavingForm>
      <NotShown of={app} known={KNOWN} />
    </>
  );
};
