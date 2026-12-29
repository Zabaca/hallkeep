import { useRef, useState } from "react";
import type { Body } from "../api/client.ts";
import { useApi, useOrganization } from "../api/organization.ts";
import type { Read } from "../api/read.ts";
import { Choice } from "../apps/Choice.tsx";
import { Advanced } from "../kit/Advanced.tsx";
import { Checks, Field } from "../kit/Form.tsx";
import { ProblemError } from "../lib/problem.ts";
import { SavingForm } from "../save/SavingForm.tsx";
import { useSaving } from "../save/use-saving.ts";
import { words } from "./Outside.words.ts";
import type { Login } from "./outside.ts";

/** The secret is not among them: only that one was typed is kept, so that the form can say so. */
const fieldsOf = (login: Login) => ({
  client_id: login.client_id ?? "",
  secret_typed: "",
  only_domain: login.only_domain ?? "",
  any: (login.kind === "google" && login.only_domain === null ? ["any"] : []) as readonly string[],
  lets_in: login.lets_in as string,
  title: login.title,
  claim: login.only_with?.claim ?? "",
  claim_is: login.only_with?.is ?? "",
});

const wrong = (field: string, title: string) =>
  new ProblemError({ code: "value_wrong", title, detail: "", field });

/**
 * What is set of one. Only what somebody changes here is sent, so that what was set over the API stays as it is,
 * also where this form has no other word for it.
 */
export const Settings = ({ login, read }: { login: Login; read: Read<Login> }) => {
  const api = useApi();
  const owner = useOrganization().role === "owner";
  const [secret, setSecret] = useState("");
  const [keep, setKeep] = useState<readonly string[]>([]);
  const saves = useRef(0);
  const saving = useSaving({
    name: `outside.${login.id}`,
    read,
    value: login,
    fields: fieldsOf,
    send: async (changes, version) => {
      saves.current += 1;
      const all = { ...fieldsOf(login), ...changes };
      const body: Record<string, unknown> = {};
      if (changes.title !== undefined) body["title"] = changes.title.trim();
      if (changes.client_id !== undefined) body["client_id"] = changes.client_id.trim();
      if (changes.secret_typed !== undefined && changes.secret_typed !== "") {
        if (secret === "") throw wrong("client_secret", words.one.secretAgain);
        body["client_secret"] = secret;
      }
      if (
        login.kind === "google" &&
        (changes.any !== undefined || changes.only_domain !== undefined)
      ) {
        const domain = all.only_domain.trim();
        const any = all.any.length > 0;
        if (any && changes.only_domain !== undefined) throw wrong("only_domain", words.add.both);
        if (!any && domain === "") throw wrong("only_domain", words.add.noDomain);
        body["only_domain"] = any ? null : domain;
      }
      if (changes.lets_in !== undefined) body["lets_in"] = changes.lets_in;
      else if (changes.client_id !== undefined && keep.length > 0) body["lets_in"] = "everybody";
      if (changes.claim !== undefined || changes.claim_is !== undefined) {
        const [claim, is] = [all.claim.trim(), all.claim_is.trim()];
        if ((claim === "") !== (is === "")) {
          throw wrong(claim === "" ? "only_with.claim" : "only_with.is", words.one.claimBoth);
        }
        body["only_with"] = claim === "" ? null : { claim, is };
      }
      const at = { outside_login: login.id };
      const sent = body as Body<"patch", "/outside-logins/{outside_login}">;
      const got = await api.patch("/outside-logins/{outside_login}", at, sent, { version });
      setSecret("");
      setKeep([]);
      return got;
    },
  });
  const on = login.enabled;
  const typed = saving.field("secret_typed");
  const any = saving.field("any");
  const letsIn = saving.field("lets_in");
  const clientId = saving.field("client_id");
  const google = login.kind === "google";
  const openId = login.kind === "open_id";
  // Everybody has an account at GitHub, and at Google unless one domain's alone come.
  const narrowed = openId || (google && any.value.length === 0);
  const otherClient =
    openId &&
    login.lets_in === "everybody" &&
    login.client_id !== null &&
    clientId.value !== login.client_id;
  // While it is on, the claim is not in the form: the page says it with the rest of what is set.
  const claimed = openId && !on && login.only_with !== null;
  const unusual = [login.title !== words.names[login.kind], claimed].filter(Boolean).length;
  // An owner's word, as turning it on is.
  const mayHaveSecret = !on || owner;
  return (
    <SavingForm
      saving={{
        ...saving,
        undo: () => {
          saving.undo();
          setSecret("");
          setKeep([]);
        },
      }}
      label={words.one.form(login.title)}
      submit={words.one.save}
      busy={words.one.busy}
      labels={{
        client_id: words.one.clientId,
        secret_typed: words.one.secret,
        only_domain: words.one.domain,
        any: words.add.anybody,
        lets_in: words.one.letsIn,
        title: words.one.title,
        claim: words.one.claim,
        claim_is: words.one.claimIs,
      }}
      advanced={
        <Advanced count={openId && !on ? 3 : 1} unusual={unusual} open={claimed}>
          <Field {...saving.field("title")} label={words.one.title} help={words.one.titleHelp} />
          {openId && !on && (
            <>
              <Field
                {...saving.field("claim")}
                name="only_with.claim"
                label={words.one.claim}
                help={words.one.claimHelp}
                mono
              />
              <Field
                {...saving.field("claim_is")}
                name="only_with.is"
                label={words.one.claimIs}
                mono
              />
            </>
          )}
        </Advanced>
      }
    >
      {on && <p className="soft">{words.one.whileOn}</p>}
      {!on && <Field {...clientId} label={words.one.clientId} mono />}
      {mayHaveSecret ? (
        <Field
          name="client_secret"
          type="password"
          label={words.one.secret}
          help={login.has_secret ? words.one.secretKept : words.one.secretNone}
          value={secret}
          onChange={(value) => {
            setSecret(value);
            typed.onChange(value === "" ? "" : `typed ${saves.current}`);
          }}
        />
      ) : (
        <p className="soft">{words.one.ownerSecret}</p>
      )}
      {google && !on && (
        <>
          <Field
            {...saving.field("only_domain")}
            label={words.one.domain}
            help={words.add.domainHelp}
          />
          <Checks
            {...any}
            legend={words.add.anybody}
            under
            options={[{ id: "any", label: words.one.everybody, note: words.add.everybodyNote }]}
          />
        </>
      )}
      {!on && (narrowed || login.lets_in === "everybody") && (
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
      {!on && otherClient && (
        <Checks
          name="keep"
          legend={words.one.keepAnyone}
          help={words.one.keepAnyoneHelp}
          value={keep}
          onChange={setKeep}
          options={[{ id: "everybody", label: words.one.keepAnyoneLabel }]}
        />
      )}
    </SavingForm>
  );
};
