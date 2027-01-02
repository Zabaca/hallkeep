import { useApi } from "../api/organization.ts";
import { useRead } from "../api/read.ts";
import { thingId } from "../app/areas.ts";
import { Thing } from "../app/Page.tsx";
import { NotFound } from "../frame/States.tsx";
import { useOpen } from "../frame/use-open.ts";
import { Checks, Field } from "../kit/Form.tsx";
import { ProblemError } from "../lib/problem.ts";
import { SavingForm } from "../save/SavingForm.tsx";
import { useAdding } from "../save/use-saving.ts";
import { words } from "./area.words.ts";
import { words as text } from "./Outside.words.ts";
import { type Login, sameServer } from "./outside.ts";
import { words as saml } from "./Saml.words.ts";
import { useNoKey } from "./use-no-key.ts";

type Adds = "google" | "github" | "open_id" | "saml";

const isOne = (kind: string): kind is Adds =>
  ["google", "github", "open_id", "saml"].includes(kind);

/** What is known of a kind before one is added, and the little that adding it takes. */
export default function AddOutside({ id }: { id: string }) {
  const read = useRead("/outside-logins", {});
  if (!isOne(id)) return <NotFound home="." />;
  return (
    <Thing
      of={read.load}
      kind={words.one}
      title={() => (id === "saml" ? saml.add.title : text.add.title(text.names[id]))}
    >
      {({ kinds, logins }) => {
        const told = kinds.find((one) => one.kind === id);
        return (
          <>
            {id === "saml" && <p>{saml.add.for}</p>}
            {told !== undefined && (
              <div className="stack-tight">
                <p>{told.they_learn}</p>
                <p>
                  {id === "google" ? "" : `${told.who_could_come} `}
                  <b>{told.whoever_runs_it}</b>
                </p>
              </div>
            )}
            <p>{text.add.notYet}</p>
            <New kind={id} logins={logins} />
          </>
        );
      }}
    </Thing>
  );
}

const wrong = (field: string, title: string, code = "value_wrong") =>
  new ProblemError({ code, title, detail: "", field });

const New = ({ kind, logins }: { kind: Adds; logins: readonly Login[] }) => {
  const api = useApi();
  const { show } = useOpen();
  const adding = useAdding({
    name: `new-outside.${kind}`,
    empty: { domain: "", any: [] as readonly string[], issuer: "", title: "" },
    send: async ({ domain, any, issuer, title }, once) => {
      const sent = { domain: domain.trim(), issuer: issuer.trim(), any: any.length > 0 };
      if (kind === "google" && sent.domain === "" && !sent.any) {
        throw wrong("only_domain", text.add.noDomain, "value_missing");
      }
      if (kind === "google" && sent.domain !== "" && sent.any) {
        throw wrong("only_domain", text.add.both);
      }
      if (kind === "open_id" && sent.issuer === "")
        throw wrong("issuer", text.add.noAddress, "value_missing");
      if (kind === "saml" && title.trim() === "") {
        throw wrong("title", saml.add.noName, "value_missing");
      }
      const body = {
        kind,
        ...(kind === "saml" ? { title: title.trim() } : {}),
        ...(kind === "google" && !sent.any ? { only_domain: sent.domain } : {}),
        ...(kind === "open_id" ? { issuer: sent.issuer } : {}),
      };
      return api.post("/outside-logins", {}, body, { once });
    },
    onMade: (login) => show(thingId("outside", login.id)),
  });
  const domain = adding.field("domain");
  const any = adding.field("any");
  const { wasKey, noKey } = useNoKey();
  const issuer = noKey(adding.field("issuer"));
  const title = noKey(adding.field("title"));
  const same = sameServer({ kind }, logins, issuer.value);
  return (
    <SavingForm
      saving={adding}
      label={text.add.form(text.names[kind])}
      submit={kind === "saml" ? saml.add.submit : text.add.submit}
      busy={text.add.busy}
      labels={{
        domain: text.add.domain,
        any: text.add.anybody,
        issuer: text.add.address,
        title: saml.add.name,
      }}
    >
      {kind === "google" && (
        <>
          <Field
            {...domain}
            name="only_domain"
            label={text.add.domain}
            help={text.add.domainHelp}
          />
          <Checks
            {...any}
            legend={text.add.anybody}
            under
            options={[{ id: "any", label: text.add.everybody, note: text.add.everybodyNote }]}
          />
        </>
      )}
      {kind === "saml" && <Field {...title} label={saml.add.name} help={saml.add.nameHelp} />}
      {kind === "open_id" && (
        <Field {...issuer} label={text.add.address} help={text.add.addressHelp} type="url" />
      )}
      {wasKey && <p role="alert">{saml.pasted.key}</p>}
      {same !== undefined && <p>{text.add.sameServer(same.title)}</p>}
    </SavingForm>
  );
};
