import { type ReactNode, useEffect, useRef } from "react";
import type { Answer } from "../api/client.ts";
import { useApi, useOrganization } from "../api/organization.ts";
import { type Read, useList } from "../api/read.ts";
import { Advanced } from "../kit/Advanced.tsx";
import { Button } from "../kit/Button.tsx";
import { Field } from "../kit/Form.tsx";
import { Values } from "../kit/Values.tsx";
import { moveFocus } from "../lib/focus.ts";
import { ready } from "../lib/load.ts";
import { nested } from "../save/draft.ts";
import { NotShown, SavingForm } from "../save/SavingForm.tsx";
import { useWasKept } from "../save/use-kept.ts";
import { type FieldOf, useSaving } from "../save/use-saving.ts";
import { words } from "./Settings.words.ts";

type AppInFull = Answer<"get", "/apps/{app}">;
type Check = Answer<"get", "/apps/{app}/front-check">;

/** What this page has a place for. What the API says beside these is named. */
const KNOWN = [
  ...["id", "name", "title", "enabled", "version", "grants", "created_at", "settings", "notes"],
  ...["client_id", "public", "pkce_required", "redirect_addresses", "logout_addresses"].map(
    (name) => `oidc.${name}`,
  ),
  ...["front_check_address", "groups_in_id_token", "profile_in_id_token"].map(
    (name) => `oidc.${name}`,
  ),
  ...["offline_access", "outlasts_sign_out", "tell_sign_out_address"].map((name) => `oidc.${name}`),
  "launch_address",
  "set_by_file",
  "sign_ins",
  "needs_full_name",
  // Shown with who can use it.
  "lacking_names",
  "lacking_names_not_looked_up",
];

const CHECK_KNOWN = [
  ...["app", "host", "proxy_key", "proxy_networks", "refuse_sent_headers", "asks_at"],
  ...["own_path", "version", "created_at", "notes"],
];

const fieldsOf = ({ title, name, launch_address, needs_full_name, oidc }: AppInFull) => ({
  title,
  name,
  launch_address: launch_address ?? "",
  "oidc.redirect_addresses": oidc.redirect_addresses as readonly string[],
  "oidc.logout_addresses": oidc.logout_addresses as readonly string[],
  "oidc.tell_sign_out_address": oidc.tell_sign_out_address ?? "",
  "oidc.pkce_required": oidc.pkce_required,
  "oidc.groups_in_id_token": oidc.groups_in_id_token,
  "oidc.profile_in_id_token": oidc.profile_in_id_token,
  "oidc.offline_access": oidc.offline_access,
  "oidc.outlasts_sign_out": oidc.outlasts_sign_out,
  needs_full_name,
});

const checkFieldsOf = ({ host, proxy_networks, refuse_sent_headers }: Check) => ({
  host,
  proxy_networks: proxy_networks as readonly string[],
  refuse_sent_headers,
});

const unusualOf = (app: AppInFull, check: Check | undefined): number =>
  [
    !app.oidc.pkce_required,
    app.oidc.groups_in_id_token,
    app.oidc.profile_in_id_token,
    app.oidc.offline_access,
    app.oidc.outlasts_sign_out,
    app.needs_full_name,
    app.oidc.logout_addresses.length > 0,
    app.oidc.tell_sign_out_address !== null,
    app.oidc.public && app.oidc.front_check_address === null,
    check?.refuse_sent_headers === false,
    (check?.proxy_networks.length ?? 0) > 0,
  ].filter(Boolean).length;

/** Every setting of an app, closed until somebody wants it. */
export const Settings = ({
  read,
  app,
  front,
  end,
}: {
  /** What ends it, at the end of all that. */
  end?: ReactNode;
  read: Read<AppInFull>;
  app: AppInFull;
  /** Its front check, when it has one and it was read. */
  front: Read<Check> | undefined;
}) => {
  const organization = useOrganization();
  const may = organization.may("manage_apps");
  const check = front?.load.state === "ready" ? front.load.value : undefined;
  const count =
    Object.keys(fieldsOf(app)).length + (check ? Object.keys(words.frontLabels).length : 0);
  const open = useWasKept(`app.${app.id}`, `front.${app.id}`);
  return (
    <Advanced count={count} unusual={unusualOf(app, check)} open={open}>
      {may ? (
        <AppSettings read={read} app={app} />
      ) : (
        <Shown labels={words.labels} values={fieldsOf(app)} />
      )}
      {app.oidc.public && app.oidc.front_check_address === null && <p>{words.public}</p>}
      {front !== undefined &&
        check !== undefined &&
        (may ? (
          <CheckSettings read={front} check={check} />
        ) : (
          <Shown labels={words.frontLabels} values={checkFieldsOf(check)} />
        ))}
      <Elsewhere app={app.id} />
      {end}
    </Advanced>
  );
};

/** For whoever may look and not change. */
function Shown<K extends string>({
  labels,
  values,
}: {
  labels: Record<K, string>;
  values: Record<K, string | boolean | readonly string[]>;
}) {
  const said = (value: string | boolean | readonly string[]) => {
    if (typeof value === "boolean") return value ? words.on : words.off;
    const text = typeof value === "string" ? value : value.join(" ");
    return text === "" ? words.none : text;
  };
  const names = Object.keys(labels) as K[];
  return (
    <Values
      label={words.form}
      of={ready(names.map((name) => ({ label: labels[name], value: said(values[name]) })))}
    />
  );
}

const trimmed = (all: readonly string[]) =>
  all.map((one) => one.trim()).filter((one) => one !== "");

const AppSettings = ({ read, app }: { read: Read<AppInFull>; app: AppInFull }) => {
  const api = useApi();
  const saving = useSaving({
    name: `app.${app.id}`,
    read,
    value: app,
    fields: fieldsOf,
    send: (changes, version) => {
      // As the API takes them: an empty address ends it, and an empty line is none.
      const sent: Record<string, unknown> = { ...changes };
      for (const name of ["launch_address", "oidc.tell_sign_out_address"]) {
        if (sent[name] === "") sent[name] = null;
      }
      for (const name of ["oidc.redirect_addresses", "oidc.logout_addresses"] as const) {
        const list = changes[name];
        if (list !== undefined) sent[name] = trimmed(list);
      }
      const body = nested(sent as Parameters<typeof nested>[0]);
      return api.patch("/apps/{app}", { app: app.id }, body, { version });
    },
  });
  const text = (name: "title" | "name" | "launch_address" | "oidc.tell_sign_out_address") => (
    <Field
      {...saving.field(name)}
      label={words.labels[name]}
      help={name === "title" ? undefined : words.help[name]}
      mono={name !== "title"}
    />
  );
  const tick = (
    name:
      | "oidc.pkce_required"
      | "oidc.groups_in_id_token"
      | "oidc.profile_in_id_token"
      | "oidc.offline_access"
      | "oidc.outlasts_sign_out"
      | "needs_full_name",
  ) => <Tick {...saving.field(name)} label={words.labels[name]} note={words.help[name]} />;
  return (
    <>
      <SavingForm
        saving={saving}
        label={words.form}
        submit={words.save}
        busy={words.busy}
        labels={words.labels}
      >
        {text("title")}
        {text("name")}
        <AddressList
          {...saving.field("oidc.redirect_addresses")}
          label={words.labels["oidc.redirect_addresses"]}
          help={words.help["oidc.redirect_addresses"]}
        />
        {app.oidc.front_check_address !== null && (
          <p className="help">{words.front(app.oidc.front_check_address)}</p>
        )}
        {text("launch_address")}
        {tick("oidc.pkce_required")}
        {tick("oidc.groups_in_id_token")}
        {tick("oidc.profile_in_id_token")}
        {tick("oidc.offline_access")}
        {tick("oidc.outlasts_sign_out")}
        {tick("needs_full_name")}
        <AddressList
          {...saving.field("oidc.logout_addresses")}
          label={words.labels["oidc.logout_addresses"]}
        />
        {text("oidc.tell_sign_out_address")}
      </SavingForm>
      <NotShown of={app} known={KNOWN} />
    </>
  );
};

const CheckSettings = ({ read, check }: { read: Read<Check>; check: Check }) => {
  const api = useApi();
  const app = check.app.id;
  const saving = useSaving({
    name: `front.${app}`,
    read,
    value: check,
    fields: checkFieldsOf,
    send: (changes, version) => {
      const { proxy_networks, ...rest } = changes;
      const body = {
        ...rest,
        ...(proxy_networks === undefined ? {} : { proxy_networks: trimmed(proxy_networks) }),
      };
      return api.patch("/apps/{app}/front-check", { app }, body, { version });
    },
  });
  return (
    <>
      <h3>{words.frontForm}</h3>
      <SavingForm
        saving={saving}
        label={words.frontForm}
        submit={words.save}
        busy={words.busy}
        labels={words.frontLabels}
      >
        <Field
          {...saving.field("host")}
          label={words.frontLabels.host}
          help={words.help.host}
          mono
        />
        <AddressList
          {...saving.field("proxy_networks")}
          label={words.frontLabels.proxy_networks}
          help={words.help.proxy_networks}
        />
        <Tick
          {...saving.field("refuse_sent_headers")}
          label={words.frontLabels.refuse_sent_headers}
          note={words.help.refuse_sent_headers}
        />
      </SavingForm>
      <NotShown of={check} known={CHECK_KNOWN} />
    </>
  );
};

const Tick = ({
  name,
  label,
  note,
  value,
  onChange,
}: FieldOf<boolean> & { label: string; note: string }) => (
  <label className="check">
    <input
      type="checkbox"
      name={name}
      checked={value}
      onChange={(event) => onChange(event.target.checked)}
    />
    <b>{label}</b>
    <span className="soft">{note}</span>
  </label>
);

/** A list that is sent whole: one field for each, so that what is wrong is said at its own. */
const AddressList = ({
  name,
  label,
  help,
  value,
  onChange,
}: FieldOf<readonly string[]> & { label: string; help?: string | undefined }) => {
  const box = useRef<HTMLFieldSetElement>(null);
  const added = useRef(false);
  useEffect(() => {
    if (!added.current) return;
    added.current = false;
    const all = box.current?.querySelectorAll("input");
    moveFocus(all?.[value.length - 1]);
  }, [value.length]);
  return (
    <fieldset className="field" ref={box}>
      <legend>{label}</legend>
      {help !== undefined && <p className="help">{help}</p>}
      {value.map((one, at) => (
        // biome-ignore lint/suspicious/noArrayIndexKey: the API names what is wrong by its place
        <div key={at} className="listed">
          <Field
            name={`${name}[${at}]`}
            label={words.nth(label, at + 1)}
            value={one}
            onChange={(next) => onChange(value.map((old, i) => (i === at ? next : old)))}
            mono
          />
          <button
            type="button"
            className="link-button"
            aria-label={words.removeOf(label, at + 1)}
            onClick={() => onChange(value.filter((_, i) => i !== at))}
          >
            {words.remove}
          </button>
        </div>
      ))}
      <div>
        <Button
          data-add={name}
          onClick={() => {
            added.current = true;
            onChange([...value, ""]);
          }}
        >
          {words.another}
        </Button>
      </div>
    </fieldset>
  );
};

/** What of an app is not changed here, and where it is. */
const Elsewhere = ({ app }: { app: string }) => {
  const roles = useList("/apps/{app}/roles", { app });
  const organizations = useList("/apps/{app}/organizations", { app });
  const own = roles.load.state === "ready" ? roles.load.value.map((role) => role.title) : [];
  const others = organizations.load.state === "ready" ? organizations.load.value.length - 1 : 0;
  return (
    <>
      {own.length > 0 && <p className="soft">{words.roles(own.join(", "))}</p>}
      {others > 0 && <p className="soft">{words.elsewhere(others)}</p>}
    </>
  );
};
