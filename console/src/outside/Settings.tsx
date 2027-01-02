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
import { claimOf, domainIn, domainOf, type Login } from "./outside.ts";

/** The secret is not among them: only that one was typed is kept, so that the form can say so. */
const fieldsOf = (login: Login) => ({
  client_id: login.client_id ?? "",
  secret_typed: "",
  only_domain: domainOf(login.only_domain ?? "", login.only_domain === null),
  lets_in: login.lets_in as string,
  title: login.title,
  only_with: claimOf(login.only_with?.claim ?? "", login.only_with?.is ?? ""),
});

const wrong = (field: string, title: string) =>
  new ProblemError({ code: "value_wrong", title, detail: "", field });

/**
 * What is set of one. Only what somebody changes here is sent, so that what was set over the API stays as it is,
 * also where this form has no other word for it, and so does what somebody else saved meanwhile.
 */
export const Settings = ({ login, read }: { login: Login; read: Read<Login> }) => {
  const api = useApi();
  const organization = useOrganization();
  const [secret, setSecret] = useState("");
  const [keep, setKeep] = useState<readonly string[]>([]);
  const saves = useRef(0);
  const stood = useRef(login.only_domain ?? "");
  const saving = useSaving({
    name: `outside.${login.id}`,
    read,
    value: login,
    fields: fieldsOf,
    send: async (changes, version, there) => {
      saves.current += 1;
      const body: Record<string, unknown> = {};
      if (changes.title !== undefined) body["title"] = changes.title.trim();
      if (changes.client_id !== undefined) body["client_id"] = changes.client_id.trim();
      if (changes.secret_typed !== undefined && changes.secret_typed !== "") {
        if (secret === "") throw wrong("client_secret", words.one.secretAgain);
        body["client_secret"] = secret;
      }
      if (login.kind === "google" && changes.only_domain !== undefined) {
        const domain = domainIn(changes.only_domain).trim();
        const any = changes.only_domain.includes(words.one.everybody);
        if (any && domain !== "") throw wrong("only_domain", words.add.both);
        if (!any && domain === "") throw wrong("only_domain", words.add.noDomain);
        body["only_domain"] = any ? null : domain;
      }
      if (changes.lets_in !== undefined) body["lets_in"] = changes.lets_in;
      else if (login.kind === "open_id" && changes.client_id !== undefined) {
        // Somebody else may have said otherwise since: what they saved stands.
        if (there.lets_in === "everybody") {
          // Let in by somebody else since this page was read: another client ID would take it back unseen.
          if (login.lets_in !== "everybody") throw wrong("lets_in", words.one.letInMeanwhile);
          if (keep.length > 0) body["lets_in"] = "everybody";
        }
      }
      if (changes.only_with !== undefined) {
        const [claim = "", is = ""] = changes.only_with.map((one) => one.trim());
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
  // A secret for one that is on says whom the other server is believed by, as turning it on does.
  const mayHaveSecret = !on || organization.role === "owner";
  const typed = saving.field("secret_typed");
  const only = saving.field("only_domain");
  const claimed = saving.field("only_with");
  const [claim = "", says = ""] = claimed.value;
  const everybody = only.value.includes(words.one.everybody);
  const letsIn = saving.field("lets_in");
  const clientId = saving.field("client_id");
  const google = login.kind === "google";
  const openId = login.kind === "open_id";
  // Everybody has an account at GitHub, and at Google unless one domain's alone come.
  const narrowed = openId || (google && !everybody);
  const otherClient =
    openId &&
    login.lets_in === "everybody" &&
    login.client_id !== null &&
    clientId.value !== login.client_id;
  // While it is on, the claim is not in the form: the page says it with the rest of what is set.
  const asked = openId && !on && login.only_with !== null;
  const unusual = [login.title !== words.names[login.kind], asked].filter(Boolean).length;
  // While it is on, this and the secret are all that there is, so nothing is put away.
  const titled = (
    <Field {...saving.field("title")} label={words.one.title} help={words.one.titleHelp} />
  );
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
        lets_in: words.one.letsIn,
        title: words.one.title,
        only_with: words.one.claim,
      }}
      advanced={
        on ? undefined : (
          <Advanced count={openId ? 3 : 1} unusual={unusual} open={asked}>
            {titled}
            {openId && (
              <>
                <Field
                  name="only_with.claim"
                  value={claim}
                  onChange={(value) => claimed.onChange(claimOf(value, says))}
                  label={words.one.claim}
                  help={words.one.claimHelp}
                  mono
                />
                <Field
                  name="only_with.is"
                  value={says}
                  onChange={(value) => claimed.onChange(claimOf(claim, value))}
                  label={words.one.claimIs}
                  mono
                />
              </>
            )}
          </Advanced>
        )
      }
    >
      {on && <p className="soft">{words.one.whileOn}</p>}
      {on && titled}
      {!mayHaveSecret && <p className="soft">{words.one.ownerSecret}</p>}
      {!on && <Field {...clientId} label={words.one.clientId} mono />}
      {mayHaveSecret && (
        <Field
          name="client_secret"
          type="password"
          autoComplete="new-password"
          label={words.one.secret}
          help={login.has_secret ? words.one.secretKept : words.one.secretNone}
          // Gone with what was put back.
          value={typed.value === "" ? "" : secret}
          onChange={(value) => {
            setSecret(value);
            typed.onChange(value === "" ? "" : `typed ${saves.current}`);
          }}
        />
      )}
      {google && !on && (
        <>
          <Field
            name="only_domain"
            value={domainIn(only.value)}
            onChange={(value) => only.onChange(domainOf(value, everybody))}
            label={words.one.domain}
            help={words.add.domainHelp}
          />
          <Checks
            name="only_domain"
            value={everybody ? ["any"] : []}
            // The domain that stands there goes with the tick, so that the two are not sent together unseen. It
            // comes back when the tick goes again.
            onChange={(ticked) => {
              const any = ticked.length > 0;
              if (any) stood.current = domainIn(only.value);
              only.onChange(domainOf(any ? "" : stood.current, any));
            }}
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
