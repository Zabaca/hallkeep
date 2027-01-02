import { useApi, useOrganization } from "../api/organization.ts";
import { useRead } from "../api/read.ts";
import { thingId } from "../app/areas.ts";
import { Thing } from "../app/Page.tsx";
import { Choice } from "../apps/Choice.tsx";
import { useOpen } from "../frame/use-open.ts";
import { shortName } from "../groups/short-name.ts";
import { Field } from "../kit/Form.tsx";
import { ready } from "../lib/load.ts";
import { ProblemError } from "../lib/problem.ts";
import { say } from "../lib/say.ts";
import { knownFree, markFree } from "../save/kept.ts";
import { SavingForm } from "../save/SavingForm.tsx";
import { useForMaker } from "../save/unseen.ts";
import { useAdding } from "../save/use-saving.ts";
import { firstOf, Given } from "./Given.tsx";
import { words } from "./Key.words.ts";
import { anotherKey, type KeyToAdd, type Made, makeKey } from "./keys.ts";
import { Narrow, USUAL_DAYS } from "./Narrow.tsx";
import { Until } from "./Until.tsx";
import { Waits } from "./Waits.tsx";

type May = "auditor" | "admin" | "owner";

export default function Add() {
  return (
    <Thing of={ready(null)} kind={words.kind} title={() => words.form}>
      {() => <Form />}
    </Thing>
  );
}

const Form = () => {
  const api = useApi();
  const organization = useOrganization();
  const forMaker = useForMaker();
  const { show, close } = useOpen();
  const settings = useRead("", {});
  const adding = useAdding({
    name: "new-agent",
    empty: {
      name: "",
      may: "auditor" as May,
      apps: [] as readonly string[],
      days: USUAL_DAYS,
    },
    send: async (values, once) => {
      const name = shortName(values.name);
      if (name === "") {
        const title = words.noName;
        throw new ProblemError({ code: "value_missing", title, detail: "", field: "name" });
      }
      // The API gives an agent of this name another key, which is not what "Add" says. Not asked
      // again for what was sent before: then the agent of this name is the one that it made.
      if (!knownFree(organization, "new-agent", once)) {
        const { value } = await api.get("/agents", {}, { search: name, limit: 200 });
        if (value.items.some((one) => one.name === name)) {
          throw new ProblemError({ code: "name_taken", ...words.taken, field: "name" });
        }
        markFree(organization, "new-agent", once);
      }
      const asked: KeyToAdd = {
        agent: name,
        role: values.may,
        ...(values.may === "auditor" || values.apps.length === 0 ? {} : { apps: [...values.apps] }),
        expires_in_days: Number(values.days),
      };
      return { value: await makeKey(api, forMaker, asked, once) };
    },
    onMade: ({ key }: Made) => {
      show(thingId("agent", key.agent.id));
      say(words.added(key.agent.name));
    },
    secret: {
      label: words.label,
      of: ({ key }) => key.secret,
      another: (lost) => anotherKey(api, forMaker, lost),
      first: ({ key }) => firstOf(key),
      beside: ({ key }) => <Given of={key} />,
    },
  });

  const name = adding.field("name");
  const may = adding.field("may");
  const short = shortName(name.value);
  const waits = settings.load.state === "ready" && settings.load.value.agents_need_approval;
  const owner = organization.role === "owner";
  const roles: May[] = owner ? ["auditor", "admin", "owner"] : ["auditor", "admin"];
  const note = () => {
    if (may.value === "auditor") return words.note.auditor;
    if (settings.load.state !== "ready") return undefined;
    return words.note[waits ? may.value : (`${may.value}NoWait` as const)];
  };

  return (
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
      <Field
        {...name}
        label={words.name}
        help={short !== "" && short !== name.value ? words.called(short) : words.nameHelp}
        mono
      />
      <Choice
        name="may"
        legend={words.may}
        options={roles.map((id) => ({ id, label: words.role[id] }))}
        value={may.value}
        onChange={may.onChange}
        note={note()}
      />
      {may.value !== "auditor" && settings.load.state === "ready" && <Waits off={!waits} />}
      <Until
        days={adding.field("days")}
        apps={adding.field("apps").value}
        changes={may.value !== "auditor"}
      />
      <Narrow apps={adding.field("apps")} changes={may.value !== "auditor"} />
    </SavingForm>
  );
};
