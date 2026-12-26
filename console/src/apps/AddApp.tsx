import { useApi, useOrganization } from "../api/organization.ts";
import { useList } from "../api/read.ts";
import { thingId } from "../app/areas.ts";
import { Thing } from "../app/Page.tsx";
import { useOpen } from "../frame/use-open.ts";
import { shortName } from "../groups/short-name.ts";
import { Advanced } from "../kit/Advanced.tsx";
import { Checks, Field } from "../kit/Form.tsx";
import { ready } from "../lib/load.ts";
import { ProblemError, toProblem } from "../lib/problem.ts";
import { SavingForm } from "../save/SavingForm.tsx";
import { useAdding } from "../save/use-saving.ts";
import { words } from "./AddApp.words.ts";
import { hostOf, launchOf, withScheme } from "./address.ts";
import { Choice } from "./Choice.tsx";
import { keep } from "./made.ts";
import "./apps.css";

const OFFERED = 6;

const missing = (field: string, title: string) =>
  new ProblemError({ code: "value_missing", title, detail: "", field });

export default function AddApp() {
  const api = useApi();
  const organization = useOrganization();
  const { caller } = organization;
  const { show } = useOpen();
  const groups = useList("/groups", {});
  const mayGive = organization.may("manage_access");
  const adding = useAdding({
    name: "new-app",
    empty: {
      title: "",
      address: "",
      sso: "yes" as "yes" | "no" | "unsure",
      who: [caller.id] as readonly string[],
      name: "",
      public: false as boolean,
    },
    send: async (values, once) => {
      const title = values.title.trim();
      if (title === "") throw missing("title", words.noName);
      const front = values.sso === "no";
      const at = front ? "host" : "oidc.redirect_addresses";
      if (values.address.trim() === "") throw missing(at, words.noAddress);
      if (values.sso === "unsure") throw missing("sso", words.notSure);
      const address = withScheme(values.address);
      const name = values.name || shortName(title) || "app";
      const oidc = front
        ? { public: true }
        : { redirect_addresses: [address], public: values.public };
      const launch_address = front ? address : launchOf(address);
      const made = await api.post("/apps", {}, { name, title, launch_address, oidc }, { once });
      const app = made.value;
      keep(app.id, "secret", app.settings.client_secret);
      if (front) {
        try {
          const check = await api.post(
            "/apps/{app}/front-check",
            { app: app.id },
            { host: hostOf(values.address) },
            { once: `${once}-front`, version: made.version },
          );
          keep(app.id, "key", check.value.proxy_key);
        } catch (thrown) {
          // Without its front check nobody can sign in to it, and the name would be taken.
          const problem = toProblem(thrown);
          if (problem.code === "host_taken" || problem.field === "host") {
            await api.remove("/apps/{app}", { app: app.id });
          }
          throw thrown;
        }
      }
      if (mayGive) {
        for (const who of values.who) {
          const to = who === caller.id ? { person: who } : { group: who };
          await api.post("/access", {}, { app: app.id, ...to }, { once: `${once}-${who}` });
        }
      }
      return made;
    },
    onMade: (app) => show(thingId("app", app.id)),
  });

  const title = adding.field("title");
  const address = adding.field("address");
  const sso = adding.field("sso");
  const who = adding.field("who");
  const name = adding.field("name");
  const isPublic = adding.field("public");
  const front = sso.value === "no";
  const all = groups.load.state === "ready" ? groups.load.value : [];
  // Not every group of a large organization: the rest are let in on the app's page.
  const offered = all.filter((group, at) => at < OFFERED || who.value.includes(group.id));
  const unusual = [name.value !== "", isPublic.value].filter(Boolean).length;

  return (
    <Thing of={ready(null)} kind={words.kind} title={() => words.title}>
      {() => (
        <SavingForm
          saving={adding}
          label={words.form}
          submit={words.submit}
          busy={words.busy}
          labels={words.labels}
        >
          <Field {...title} label={words.name} />
          <Field
            {...address}
            // By the name that the API has for it, so that what is wrong with it is said here.
            name={front ? "host" : "oidc.redirect_addresses"}
            label={words.address}
            help={front ? words.hostHelp : words.addressHelp}
            mono
          />
          <Choice
            name="sso"
            legend={words.sso.legend}
            options={[
              { id: "yes", label: words.sso.yes },
              { id: "no", label: words.sso.no },
              { id: "unsure", label: words.sso.unsure },
            ]}
            value={sso.value}
            onChange={sso.onChange}
            note={
              sso.value === "unsure" ? words.sso.unsureNote : front ? words.sso.noNote : undefined
            }
          />
          {mayGive && (
            <Checks
              name={who.name}
              legend={words.who}
              help={words.whoHelp}
              options={[
                { id: caller.id, label: words.me(caller.name) },
                ...offered.map((group) => ({ id: group.id, label: group.title })),
              ]}
              value={who.value}
              onChange={who.onChange}
            />
          )}
          <Advanced count={front ? 1 : 2} unusual={unusual}>
            <Field
              {...name}
              value={name.value === "" ? shortName(title.value) : name.value}
              label={words.short}
              help={words.shortHelp}
              mono
            />
            {!front && (
              <label className="check">
                <input
                  type="checkbox"
                  checked={isPublic.value}
                  onChange={(event) => isPublic.onChange(event.target.checked)}
                />
                <b>{words.public}</b>
                <span className="soft">{words.publicNote}</span>
              </label>
            )}
          </Advanced>
        </SavingForm>
      )}
    </Thing>
  );
}
