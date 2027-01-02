import { useState } from "react";
import { useApi, useOrganization } from "../api/organization.ts";
import type { Read } from "../api/read.ts";
import { Choice } from "../apps/Choice.tsx";
import { Field } from "../kit/Form.tsx";
import { ProblemError } from "../lib/problem.ts";
import { SavingForm } from "../save/SavingForm.tsx";
import { useSaving } from "../save/use-saving.ts";
import { words } from "./Outside.words.ts";
import type { Login } from "./outside.ts";
import { mayBeKey } from "./pasted.ts";
import { words as saml } from "./Saml.words.ts";
import type { Change } from "./saml.ts";

const fieldsOf = (login: Login) => ({
  title: login.title,
  sign_in: login.saml?.sign_in_address ?? "",
  address: login.saml?.address_attribute ?? "",
  name: login.saml?.name_attribute ?? "",
  lets_in: login.lets_in as string,
});

/** What is set of a login by SAML, beside its certificates. Only what somebody changes here is sent. */
export const SamlSettings = ({
  login,
  read,
  isInUse,
}: {
  login: Login;
  read: Read<Login>;
  /** People sign in by it, or somebody is connected to it. */
  isInUse: boolean;
}) => {
  const api = useApi();
  const organization = useOrganization();
  const saving = useSaving({
    name: `outside.${login.id}`,
    read,
    value: login,
    fields: fieldsOf,
    send: async (changes, version) => {
      const server: NonNullable<Change["saml"]> = {};
      if (changes.sign_in !== undefined) {
        if (changes.sign_in.trim() === "") {
          throw new ProblemError({
            code: "value_missing",
            title: saml.theirs.all,
            detail: "",
            field: "saml.sign_in_address",
          });
        }
        server.sign_in_address = changes.sign_in.trim();
      }
      if (changes.address !== undefined) server.address_attribute = changes.address.trim() || null;
      if (changes.name !== undefined) server.name_attribute = changes.name.trim() || null;
      const body: Change = {
        ...(changes.title === undefined ? {} : { title: changes.title.trim() }),
        ...(changes.lets_in === undefined
          ? {}
          : { lets_in: changes.lets_in as NonNullable<Change["lets_in"]> }),
        ...(Object.keys(server).length === 0 ? {} : { saml: server }),
      };
      const at = { outside_login: login.id };
      return await api.patch("/outside-logins/{outside_login}", at, body, { version });
    },
  });
  // Whoever changes it sends people somewhere else to type their password.
  const maySignIn = !isInUse || organization.role === "owner";
  const letsIn = saving.field("lets_in");
  const [wasKey, setWasKey] = useState(false);
  // What is typed here is kept in the browser until it is saved, and a private key is kept nowhere.
  const noKey = (name: "title" | "sign_in" | "address" | "name") => {
    const field = saving.field(name);
    const onChange = (value: string) => {
      const isKey = mayBeKey(value);
      setWasKey(isKey);
      if (!isKey) field.onChange(value);
    };
    return { ...field, onChange };
  };
  const signIn = noKey("sign_in");
  const moves = login.enabled && signIn.value.trim() !== (login.saml?.sign_in_address ?? "");
  return (
    <SavingForm
      saving={saving}
      label={words.one.form(login.title)}
      submit={words.one.save}
      busy={words.one.busy}
      labels={{
        title: words.one.title,
        sign_in: saml.settings.signIn,
        address: saml.settings.address,
        name: saml.settings.name,
        lets_in: words.one.letsIn,
      }}
    >
      <Field {...noKey("title")} label={words.one.title} help={words.one.titleHelp} />
      {login.saml?.sign_in_address === null ? null : maySignIn ? (
        <div className="stack-tight">
          <Field
            {...signIn}
            name="saml.sign_in_address"
            label={saml.settings.signIn}
            help={saml.theirs.signInHelp}
            type="url"
          />
          <div role="status">
            {moves && (
              <p>
                <b>{saml.settings.moves}</b>
              </p>
            )}
          </div>
        </div>
      ) : (
        <p className="soft">{saml.settings.ownerSignIn}</p>
      )}
      <Field
        {...noKey("address")}
        name="saml.address_attribute"
        label={saml.settings.address}
        help={saml.settings.addressHelp}
        mono
      />
      <Field
        {...noKey("name")}
        name="saml.name_attribute"
        label={saml.settings.name}
        help={saml.settings.addressHelp}
        mono
      />
      {wasKey && <p role="alert">{saml.pasted.key}</p>}
      {!login.enabled && (
        <Choice
          {...letsIn}
          legend={words.one.letsIn}
          options={[
            { id: "here_or_invited", label: words.one.hereOrInvited },
            { id: "everybody", label: words.one.anyone },
          ]}
          note={letsIn.value === "everybody" ? words.one.anyoneNote : undefined}
        />
      )}
    </SavingForm>
  );
};
