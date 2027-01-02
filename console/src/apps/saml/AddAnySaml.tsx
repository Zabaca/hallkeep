import { useEffect, useRef, useState } from "react";
import { useApi, useOrganization } from "../../api/organization.ts";
import { useRead } from "../../api/read.ts";
import { thingId } from "../../app/areas.ts";
import { Section, Thing } from "../../app/Page.tsx";
import { useOpen } from "../../frame/use-open.ts";
import { shortName } from "../../groups/short-name.ts";
import { Advanced } from "../../kit/Advanced.tsx";
import { Field } from "../../kit/Form.tsx";
import { ready } from "../../lib/load.ts";
import { ProblemError, toProblem } from "../../lib/problem.ts";
import { say } from "../../lib/say.ts";
import { SavingForm } from "../../save/SavingForm.tsx";
import { useAdding } from "../../save/use-saving.ts";
import { words as top } from "../AddApp.words.ts";
import { ChooseAnother, letIn, missing, WhoCan } from "../adding.tsx";
import { withScheme } from "../address.ts";
import { fresh } from "../made.ts";
import { words } from "./AddAnySaml.words.ts";
import { words as steps } from "./AddBySaml.words.ts";
import { Basics, Rarer } from "./Fields.tsx";
import { Found } from "./Found.tsx";
import { words as found } from "./Found.words.ts";
import { OurSide } from "./OurSide.tsx";
import { type Account, type Same, SameId } from "./SameId.tsx";
import { words as sameId } from "./SameId.words.ts";
import { type FromFile, isOurs, readAfter, toSend, unusualOf, usual } from "./to-send.ts";

/** What is under Advanced: four of the connection, where people open it, and its short name. */
const RARER = 6;

/**
 * Adding an app that no template knows and that trusts a certificate. What goes into it stands first, since
 * many show their own values only once they have ours. The second part can be filled before that.
 */
export const AddAnySaml = ({ called }: { called: string }) => (
  <Thing of={ready(null)} kind={top.kind} title={() => words.title}>
    {() => (
      <div className="stack">
        <ChooseAnother />
        <Section title={steps.there(words.app)}>
          <p>{steps.until(words.app)}</p>
          <OurSide app={words.app} />
        </Section>
        <Section title={words.here}>
          <Here called={called} />
        </Section>
      </div>
    )}
  </Thing>
);

const Here = ({ called }: { called: string }) => {
  const api = useApi();
  const organization = useOrganization();
  const { caller } = organization;
  const { show, close } = useOpen();
  const mayGive = organization.may("manage_access");
  const login = useRead("/saml", {});
  const ours = login.load.state === "ready" ? login.load.value : undefined;
  const [same, setSame] = useState<Same>({ id: "", apps: [] });

  /** Which apps call themselves this. The API is asked, since any of them may be new. */
  const look = async (id: string): Promise<Same> => {
    const asked = id.trim();
    const apps = asked === "" ? [] : (await api.get("/apps", {}, { saml_id: asked })).value.items;
    const now = { id: asked, apps };
    setSame(now);
    return now;
  };

  const adding = useAdding({
    name: "new-app.any-saml",
    empty: {
      ...usual,
      title: called,
      account: "" as Account,
      launch: "",
      name: "",
      who: [caller.id] as readonly string[],
      // What the last file filled in, so that the next one takes it out again. Kept with the fields.
      fromFile: "{}",
    },
    send: async (values, once) => {
      const title = values.title.trim();
      if (title === "") throw missing("title", top.noName);
      const saml = toSend(values);
      const notOurs = [
        ["saml.id", saml.id],
        ...saml.addresses.map((one, at) => [`saml.addresses[${at}]`, one.address]),
      ] as const;
      for (const [field, value] of notOurs) {
        if (isOurs(value ?? "", ours)) {
          throw new ProblemError({ code: "value_wrong", title: found.ours, detail: "", field });
        }
      }
      const others = await look(saml.id);
      if (others.apps.length > 0 && values.account === "") {
        throw missing("saml.another_account", sameId.say);
      }
      const launch = withScheme(values.launch);
      const asked = {
        name: values.name.trim() || shortName(title) || "app",
        title,
        ...(launch === "" ? {} : { launch_address: launch }),
        saml: {
          ...saml,
          ...(others.apps.length > 0 && values.account === "another"
            ? { another_account: true }
            : {}),
        },
      };
      const made = await api.post("/apps", {}, asked, { once }).catch(async (thrown) => {
        const { code } = toProblem(thrown);
        if (code === "name_taken") {
          const field = values.name.trim() === "" ? "title" : "name";
          throw new ProblemError({ code, title: top.taken, detail: "", field });
        }
        // Another one with the same id has it, and those are linked above, unless it stands here twice.
        const once = new Set(saml.addresses.map((one) => one.address)).size;
        if (code === "saml_address_taken" && once === saml.addresses.length) {
          throw new ProblemError({
            code,
            title: words.isHere,
            detail: "",
            field: saml.addresses.length === 1 ? "saml.addresses[0]" : "saml.addresses",
          });
        }
        throw thrown;
      });
      if (mayGive) await letIn(api, made.value.id, values.who, caller.id, once);
      return made;
    },
    onMade: (app) => {
      fresh.add(app.id);
      show(thingId("app", app.id));
      say(words.added(app.title));
    },
  });

  const title = adding.field("title");
  const launch = adding.field("launch");
  const name = adding.field("name");
  const account = adding.field("account");
  const id = adding.values.id.trim();
  const of = {
    id: {
      ...adding.field("id"),
      onChange: (to: string) => {
        adding.field("id").onChange(to);
        // What was said of one id is not said of another.
        if (account.value !== "") account.onChange("");
      },
    },
    addresses: adding.field("addresses"),
    numbers: adding.field("numbers"),
    naming: adding.field("naming"),
    attributes: adding.field("attributes"),
    signed: adding.field("signed"),
    checks: adding.field("checks"),
    certificates: adding.field("certificates"),
    anyway: adding.field("anyway"),
  };

  // A link takes a while to be read, and what they set meanwhile is theirs.
  const latest = useRef(adding.values);
  latest.current = adding.values;

  // What was typed before they went into the app may be another's id by now.
  const first = useRef(look);
  const typed = useRef(id);
  useEffect(() => {
    // It is asked again before anything is sent, and says then what went wrong.
    first.current(typed.current).catch(() => {});
  }, []);

  const unusual =
    unusualOf(adding.values) + (launch.value === "" ? 0 : 1) + (name.value === "" ? 0 : 1);

  return (
    <div className="stack-tight">
      <p className="soft">{steps.kept(words.app)}</p>
      <SavingForm
        saving={adding}
        label={top.form}
        submit={top.submit}
        busy={top.busy}
        labels={words.labels}
        cancel={() => {
          adding.undo();
          close();
        }}
        advanced={
          <Advanced count={RARER} unusual={unusual}>
            <Rarer of={of} />
            <Field
              {...launch}
              // By the name that the API has for it, so that what is wrong with it is said here.
              name="launch_address"
              label={steps.launch}
              help={words.launchHelp}
              mono
            />
            <Field {...name} label={words.name} help={words.nameHelp} mono />
          </Advanced>
        }
      >
        <Field {...title} label={top.name} />
        <Found
          ours={ours}
          fill={(said) => {
            const now = latest.current;
            const { put, from } = readAfter(now, JSON.parse(now.fromFile) as FromFile, said);
            for (const [one, value] of Object.entries(put)) {
              adding.field(one as "id").onChange(value as string);
            }
            adding.field("fromFile").onChange(JSON.stringify(from));
            account.onChange("");
            setSame({ id: said.id, apps: said.same_id });
          }}
        />
        <Basics of={of} onId={() => void look(id).catch(() => {})} />
        {same.apps.length > 0 && same.id === id && <SameId {...account} same={same} />}
        {mayGive && (
          <>
            <p>{steps.access(words.app)}</p>
            <WhoCan {...adding.field("who")} />
          </>
        )}
      </SavingForm>
    </div>
  );
};
