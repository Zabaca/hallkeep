import type { Answer } from "../api/client.ts";
import { useApi, useOrganization } from "../api/organization.ts";
import { useRead } from "../api/read.ts";
import { thingId } from "../app/areas.ts";
import { Thing } from "../app/Page.tsx";
import { useOpen } from "../frame/use-open.ts";
import { shortName } from "../groups/short-name.ts";
import { Advanced } from "../kit/Advanced.tsx";
import { Checks, Field } from "../kit/Form.tsx";
import { ProblemError, toProblem } from "../lib/problem.ts";
import { say } from "../lib/say.ts";
import { SavingForm } from "../save/SavingForm.tsx";
import { useAdding } from "../save/use-saving.ts";
import { words as top } from "./AddApp.words.ts";
import { words } from "./AddKnown.words.ts";
import { ChooseAnother, letIn, missing, WhoCan } from "./adding.tsx";
import { fresh, keep, unseen } from "./made.ts";
import { usesOidc } from "./oidc.ts";
import { AddBySaml } from "./saml/AddBySaml.tsx";
import { words as said } from "./Top.words.ts";
import { keepTold, toldFrom } from "./told.ts";

type Template = Answer<"get", "/templates">["items"][number];
type Fills = NonNullable<Template["fills"]>;

const FLAGS = [
  "pkce_required",
  "groups_in_id_token",
  "profile_in_id_token",
  "offline_access",
] as const;

const blankOf = (name: string) => `blank:${name}`;

export const AddKnown = ({ name }: { name: string }) => {
  const read = useRead("/templates", {});
  const found =
    read.load.state === "ready"
      ? read.load.value.items.find((one) => one.name === name)
      : undefined;
  if (found?.connects_with === "saml") return <AddBySaml name={name} />;
  return (
    <Thing of={read.load} kind={top.kind} title={() => words.title(found?.title ?? top.kind)}>
      {() =>
        found === undefined || found.fills === null ? (
          <div className="stack">
            <p>{words.unknown}</p>
            <ChooseAnother />
          </div>
        ) : (
          <Known template={found} fills={found.fills} />
        )
      }
    </Thing>
  );
};

const Known = ({ template, fills }: { template: Template; fills: Fills }) => {
  const api = useApi();
  const organization = useOrganization();
  const { caller } = organization;
  const { show, close } = useOpen();
  const mayGive = organization.may("manage_access");
  const usual: readonly string[] = FLAGS.filter((flag) => fills[flag]);
  const adding = useAdding({
    name: `new-app.${template.name}`,
    empty: {
      title: template.title,
      back: "",
      flags: usual,
      who: [caller.id] as readonly string[],
      ...Object.fromEntries(template.blanks.map((blank) => [blankOf(blank.name), ""])),
    },
    send: async (values, once) => {
      const title = values.title.trim();
      if (title === "") throw missing("title", top.noName);
      const fields: Record<string, unknown> = values;
      // What is not given is left out, and the API says what is missing and where to find it.
      const blanks = Object.fromEntries(
        template.blanks
          .map((blank) => [blank.name, String(fields[blankOf(blank.name)] ?? "").trim()])
          .filter(([, value]) => value !== ""),
      );
      // Only what was changed is sent: the template stands for the rest.
      const changed: Record<string, boolean | string[]> = Object.fromEntries(
        FLAGS.filter((flag) => values.flags.includes(flag) !== fills[flag]).map((flag) => [
          flag,
          !fills[flag],
        ]),
      );
      const back = values.back
        .split("\n")
        .map((line) => line.trim())
        .filter((line) => line !== "");
      if (back.length > 0) changed["redirect_addresses"] = back;
      const asked = {
        template: template.name,
        blanks,
        name: shortName(title) || template.name,
        title,
        ...(Object.keys(changed).length > 0 ? { oidc: changed } : {}),
      };
      const made = await api.post("/apps", {}, asked, { once }).catch((thrown) => {
        const { code } = toProblem(thrown);
        if (code === "name_taken") {
          throw new ProblemError({ code, title: top.taken, detail: "", field: "title" });
        }
        throw thrown;
      });
      const app = made.value;
      const secret = app.settings?.client_secret ?? null;
      // Without it in the answer, one was made all the same, and nobody saw it.
      if (secret === null && app.oidc?.public === false) unseen(app.id, "secret");
      keep(app.id, "secret", secret);
      if (usesOidc(app) && app.in_the_app !== undefined)
        keepTold(app, toldFrom(app.in_the_app, secret));
      if (mayGive) await letIn(api, app.id, values.who, caller.id, once);
      return made;
    },
    onMade: (app) => {
      fresh.add(app.id);
      show(thingId("app", app.id));
      say(said.added(app.title));
    },
  });

  const title = adding.field("title");
  const back = adding.field("back");
  const flags = adding.field("flags");
  const who = adding.field("who");
  const given = adding.values as Record<string, unknown>;
  const changedFlags = FLAGS.filter((flag) => flags.value.includes(flag) !== fills[flag]).length;
  const unusual =
    changedFlags + (title.value === template.title ? 0 : 1) + (back.value === "" ? 0 : 1);
  // What follows the app's own address in each way back, and each whole one as a pattern.
  const paths = fills.redirect_addresses
    .map((one) => one.replace(/^\{app_url\}/, ""))
    .filter((one) => one.startsWith("/"));
  const patterns = fills.redirect_addresses.map((one) =>
    one.replace(/\{[a-z0-9_]+\}/g, (blank) => {
      const found = template.blanks.find((each) => blank === `{${each.name}}`);
      const typed = String(given[blankOf(found?.name ?? "")] ?? "").trim();
      return typed === "" ? `(${found?.title ?? words.address})` : typed.replace(/\/$/, "");
    }),
  );

  return (
    <div className="stack">
      <ChooseAnother />
      {template.plan.single_sign_on === "paid" && (
        <p>{words.paid(template.title, template.plan.needs)}</p>
      )}
      <SavingForm
        saving={adding}
        label={words.form(template.title)}
        submit={words.submit(template.title)}
        busy={top.busy}
        labels={{
          ...Object.fromEntries(template.blanks.map((one) => [blankOf(one.name), one.title])),
          ...words.labels,
          flags: words.flags,
        }}
        cancel={() => {
          adding.undo();
          close();
        }}
        advanced={
          <Advanced count={2 + FLAGS.length} unusual={unusual}>
            <Field {...title} label={words.name} />
            <Field
              {...back}
              // By the name that the API has for it, so that what is wrong with it is said here.
              name="oidc.redirect_addresses"
              label={words.back}
              help={words.backHelp(patterns)}
              multiline
              mono
            />
            <Checks
              {...flags}
              legend={words.flags}
              options={FLAGS.map((flag) => ({ id: flag, label: words.flag[flag] }))}
            />
          </Advanced>
        }
      >
        {template.blanks.map((blank) => {
          const field = adding.field(blankOf(blank.name) as "title");
          return (
            <Field
              key={blank.name}
              value={field.value}
              onChange={field.onChange}
              name={`blanks.${blank.name}`}
              label={blank.title}
              help={words.example(blank.find, blank.example)}
              mono
            />
          );
        })}
        {mayGive && <WhoCan {...who} />}
        <p className="soft">{words.fills(template.title, paths, fills)}</p>
      </SavingForm>
    </div>
  );
};
