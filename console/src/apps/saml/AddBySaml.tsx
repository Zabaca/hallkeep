import type { Answer } from "../../api/client.ts";
import { useApi, useOrganization } from "../../api/organization.ts";
import { useRead } from "../../api/read.ts";
import { thingId } from "../../app/areas.ts";
import { Section, Thing } from "../../app/Page.tsx";
import { useOpen } from "../../frame/use-open.ts";
import { shortName } from "../../groups/short-name.ts";
import { Advanced } from "../../kit/Advanced.tsx";
import { Field } from "../../kit/Form.tsx";
import { ProblemError, toProblem } from "../../lib/problem.ts";
import { say } from "../../lib/say.ts";
import { SavingForm } from "../../save/SavingForm.tsx";
import { useAdding } from "../../save/use-saving.ts";
import { words as top } from "../AddApp.words.ts";
import { ChooseAnother, letIn, missing, WhoCan } from "../adding.tsx";
import { fresh } from "../made.ts";
import { words as said } from "../Top.words.ts";
import { keepTold, toldFrom } from "../told.ts";
import { words } from "./AddBySaml.words.ts";
import { EnterThere } from "./EnterThere.tsx";
import { TheirSide } from "./TheirSide.tsx";
import { hasTheirs } from "./theirs.ts";

type Template = Answer<"get", "/templates/{template}">;

const blankOf = (name: string) => `blank:${name}`;

/**
 * Adding an app of a template that trusts a certificate. What goes into the app stands first: many apps
 * show their own values only once they have ours, so nobody meets a form that they cannot fill yet.
 */
export const AddBySaml = ({ name }: { name: string }) => {
  const read = useRead("/templates/{template}", { template: name });
  return (
    <Thing of={read.load} kind={top.kind} title={(one) => words.title(one.title)}>
      {(template) => <Steps template={template} />}
    </Thing>
  );
};

const Steps = ({ template }: { template: Template }) => {
  const there = template.in_the_app;
  return (
    <div className="stack">
      <ChooseAnother />
      {template.first.length > 0 && (
        <Section title={words.first}>
          <ul className="before">
            {template.first.map((one) => (
              <li key={one}>{one}</li>
            ))}
          </ul>
        </Section>
      )}
      {there !== null && (
        <Section title={words.there(template.title)}>
          <p>{words.until(template.title)}</p>
          <EnterThere told={toldFrom(there, null)} notes={template.notes} />
        </Section>
      )}
      <Section title={words.here(template.title)}>
        <Here template={template} />
      </Section>
      {/* Done days later, maybe: it is read here again by whoever comes back in another tab. */}
      {there !== null && there.once_added !== null && (
        <Section title={words.after(template.title)}>
          <p>{there.once_added}</p>
        </Section>
      )}
    </div>
  );
};

const Here = ({ template }: { template: Template }) => {
  const api = useApi();
  const organization = useOrganization();
  const { caller } = organization;
  const { show, close } = useOpen();
  const mayGive = organization.may("manage_access");
  const names = template.blanks.map((blank) => blank.name);
  const adding = useAdding({
    name: `new-app.${template.name}`,
    empty: {
      title: template.title,
      launch: "",
      who: [caller.id] as readonly string[],
      ...Object.fromEntries(names.map((one) => [blankOf(one), ""])),
    },
    send: async (values, once) => {
      const title = values.title.trim();
      if (title === "") throw missing("title", top.noName);
      const fields: Record<string, unknown> = values;
      // What is not given is left out, and the API says what is missing and where to find it.
      const blanks = Object.fromEntries(
        names
          .map((one) => [one, String(fields[blankOf(one)] ?? "").trim()])
          .filter(([, value]) => value !== ""),
      );
      const launch = values.launch.trim();
      const asked = {
        template: template.name,
        blanks,
        name: shortName(title) || template.name,
        title,
        ...(launch === "" ? {} : { launch_address: launch }),
      };
      const made = await api.post("/apps", {}, asked, { once }).catch((thrown) => {
        const { code } = toProblem(thrown);
        if (code === "name_taken") {
          throw new ProblemError({ code, title: top.taken, detail: "", field: "title" });
        }
        throw thrown;
      });
      const app = made.value;
      if (app.in_the_app !== undefined) {
        const shared = app.notes.find((one) => one.code === "saml_id_shared");
        keepTold(app, {
          ...toldFrom(app.in_the_app, null),
          ...(shared === undefined ? {} : { sharedId: { detail: shared.detail, said: false } }),
        });
      }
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
  const launch = adding.field("launch");
  const who = adding.field("who");
  const given = adding.values as Record<string, unknown>;
  const unusual = (title.value === template.title ? 0 : 1) + (launch.value === "" ? 0 : 1);
  const fill = (values: Record<string, string>) => {
    for (const [blank, value] of Object.entries(values)) {
      adding.field(blankOf(blank) as "title").onChange(value);
    }
  };

  return (
    <div className="stack-tight">
      <p className="soft">{words.kept(template.title)}</p>
      <SavingForm
        saving={adding}
        label={words.form(template.title)}
        submit={words.submit(template.title)}
        busy={top.busy}
        labels={{
          ...Object.fromEntries(template.blanks.map((one) => [blankOf(one.name), one.title])),
          ...words.labels,
        }}
        cancel={() => {
          adding.undo();
          close();
        }}
        advanced={
          <Advanced count={2} unusual={unusual}>
            <Field {...title} label={words.name} />
            <Field
              {...launch}
              // By the name that the API has for it, so that what is wrong with it is said here.
              name="launch_address"
              label={words.launch}
              help={words.launchHelp(template.title)}
              mono
            />
          </Advanced>
        }
      >
        {template.blanks.map((blank) => (
          <Field
            key={blank.name}
            value={String(given[blankOf(blank.name)] ?? "")}
            onChange={adding.field(blankOf(blank.name) as "title").onChange}
            name={`blanks.${blank.name}`}
            label={blank.title}
            help={[
              words.example(blank.find, blank.example),
              ...(blank.usual === null ? [] : [words.usual(blank.usual)]),
            ].join(" ")}
            multiline={blank.several}
            mono
          />
        ))}
        {hasTheirs(names) && <TheirSide app={template.title} blanks={names} fill={fill} />}
        {mayGive && (
          <>
            <p>{words.access(template.title)}</p>
            <WhoCan {...who} />
          </>
        )}
      </SavingForm>
    </div>
  );
};
