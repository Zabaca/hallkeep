import { useApi, useOrganization } from "../api/organization.ts";
import { useList } from "../api/read.ts";
import { thingId } from "../app/areas.ts";
import { Thing } from "../app/Page.tsx";
import { useOpen } from "../frame/use-open.ts";
import { shortName } from "../groups/short-name.ts";
import { Checks, Field } from "../kit/Form.tsx";
import { ready } from "../lib/load.ts";
import { ProblemError, toProblem } from "../lib/problem.ts";
import { say } from "../lib/say.ts";
import { SavingForm } from "../save/SavingForm.tsx";
import { useAdding } from "../save/use-saving.ts";
import { words } from "./AddApp.words.ts";
import { hostOf, launchOf, withScheme } from "./address.ts";
import { Choice } from "./Choice.tsx";
import { fresh, keep, unseen } from "./made.ts";
import { words as top } from "./Top.words.ts";
import "./apps.css";

const OFFERED = 6;

const missing = (field: string, title: string) =>
  new ProblemError({ code: "value_missing", title, detail: "", field });

export default function AddApp() {
  const api = useApi();
  const organization = useOrganization();
  const { caller } = organization;
  const { show, close } = useOpen();
  const groups = useList("/groups", {});
  const mayGive = organization.may("manage_access");
  const adding = useAdding({
    name: "new-app",
    empty: {
      title: "",
      address: "",
      sso: "" as "" | "yes" | "no" | "unsure",
      who: [caller.id] as readonly string[],
    },
    send: async (values, once) => {
      const title = values.title.trim();
      if (title === "") throw missing("title", words.noName);
      const front = values.sso === "no";
      const at = front ? "host" : "oidc.redirect_addresses";
      if (values.address.trim() === "") throw missing(at, words.noAddress);
      if (values.sso === "") throw missing("sso", words.notChosen);
      // Added with no connection yet. Its page says how to find out which one it takes.
      const unsure = values.sso === "unsure";
      const address = withScheme(values.address);
      // For commands and files. It can be changed on the app's page.
      const name = shortName(title) || "app";
      const oidc = front ? { public: true } : unsure ? {} : { redirect_addresses: [address] };
      const launch_address = front ? address : launchOf(address);
      const asked = { name, title, launch_address, oidc };
      const made = await api.post("/apps", {}, asked, { once }).catch((thrown) => {
        const problem = toProblem(thrown);
        const { code } = problem;
        // The short name is made of what they typed, so that is where it is said.
        if (code === "name_taken") {
          throw new ProblemError({ code, title: words.taken, detail: "", field: "title" });
        }
        // Alone, where it opens is all of the address that was sent, and it is said at its field.
        if (unsure && problem.field === "launch_address") {
          throw new ProblemError({ ...problem, field: at, faults: undefined });
        }
        throw thrown;
      });
      const app = made.value;
      // Nothing uses a secret yet where nothing is connected: one is made when it is.
      if (!unsure) {
        // Without it in the answer, one was made all the same, and nobody saw it.
        const secret = app.settings?.client_secret ?? null;
        if (secret === null && app.oidc?.public === false) unseen(app.id, "secret");
        keep(app.id, "secret", secret);
      }
      if (front) {
        try {
          const check = await api.post(
            "/apps/{app}/front-check",
            { app: app.id },
            { host: hostOf(values.address) },
            { once: `${once}-front`, version: made.version },
          );
          if (check.value.proxy_key === null) unseen(app.id, "key");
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
    onMade: (app) => {
      // Behind a front check it keeps no secret; one that signs people in itself has its address.
      const connected =
        app.oidc === null || app.oidc.public || app.oidc.redirect_addresses.length > 0;
      if (connected) fresh.add(app.id);
      show(thingId("app", app.id));
      // It arrives with the page, already worded, so it is said.
      say(connected ? top.added(app.title) : top.kept(app.title));
    },
  });

  const title = adding.field("title");
  const address = adding.field("address");
  const sso = adding.field("sso");
  const who = adding.field("who");
  const front = sso.value === "no";
  const all = groups.load.state === "ready" ? groups.load.value : [];
  // Not every group of a large organization: the rest are let in on the app's page.
  const offered = all.filter((group, at) => at < OFFERED || who.value.includes(group.id));

  return (
    <Thing of={ready(null)} kind={words.kind} title={() => words.title}>
      {() => (
        <SavingForm
          saving={adding}
          label={words.form}
          submit={words.submit}
          busy={words.busy}
          labels={words.labels}
          cancel={() => {
            adding.undo();
            close();
          }}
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
          {mayGive && groups.load.state === "loading" && <span data-coming hidden />}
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
        </SavingForm>
      )}
    </Thing>
  );
}
