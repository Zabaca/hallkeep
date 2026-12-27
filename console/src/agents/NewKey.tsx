import type { Answer } from "../api/client.ts";
import { useApi, useOrganization } from "../api/organization.ts";
import { useRead } from "../api/read.ts";
import { thingId } from "../app/areas.ts";
import { Thing } from "../app/Page.tsx";
import { Choice } from "../apps/Choice.tsx";
import { useOpen } from "../frame/use-open.ts";
import { say } from "../lib/say.ts";
import { inReach } from "../people/roles.ts";
import { SavingForm } from "../save/SavingForm.tsx";
import { useAdding } from "../save/use-saving.ts";
import { mostOf } from "./does.ts";
import { Given } from "./Given.tsx";
import { words } from "./Key.words.ts";
import { anotherKey, type KeyToAdd, type Made, makeKey } from "./keys.ts";
import { Narrow, USUAL_DAYS } from "./Narrow.tsx";

type Agent = Answer<"get", "/agents/{agent}">;

/** Another key for an agent that is there: in place of one that ran out, or for one that was lost. */
export default function NewKey({ id }: { id: string }) {
  const agent = useRead("/agents/{agent}", { agent: id });
  return (
    <Thing of={agent.load} kind={words.newForm} title={(it) => it.name}>
      {(it) => <Ready agent={it} />}
    </Thing>
  );
}

const Ready = ({ agent }: { agent: Agent }) => {
  const organization = useOrganization();
  if (agent.ended_at !== null) return <p>{words.over}</p>;
  if (!inReach(organization.role, [agent.role])) return <p>{words.above}</p>;
  return <Form agent={agent} />;
};

const Form = ({ agent }: { agent: Agent }) => {
  const api = useApi();
  const { show } = useOpen();
  const own = agent.keys.filter((key) => key.agent.id === agent.id);
  const like = mostOf(own);
  const reads = agent.role === "auditor";
  const adding = useAdding({
    name: `new-key.${agent.id}`,
    empty: {
      may: (reads || like?.read_only === true ? "reads" : "agent") as "reads" | "agent",
      apps: (like?.apps?.map((app) => app.id) ?? []) as readonly string[],
      days: USUAL_DAYS,
    },
    send: async (values, once) => {
      const only = !reads && values.may === "reads";
      const asked: KeyToAdd = {
        agent: agent.name,
        ...(only ? { read_only: true } : {}),
        ...(reads || only || values.apps.length === 0 ? {} : { apps: [...values.apps] }),
        expires_in_days: Number(values.days),
      };
      return { value: await makeKey(api, asked, once) };
    },
    onMade: ({ key }: Made) => {
      show(thingId("agent", key.agent.id));
      say(words.made(key.agent.name));
    },
    secret: {
      label: words.label,
      of: ({ key }) => key.secret,
      another: (lost) => anotherKey(api, lost),
      beside: ({ key }) => <Given of={key} />,
    },
  });
  const may = adding.field("may");

  return (
    <SavingForm
      saving={adding}
      label={words.newForm}
      submit={words.newSubmit}
      busy={words.newBusy}
      labels={words.labels}
      cancel={() => {
        adding.undo();
        show(thingId("agent", agent.id));
      }}
      advanced={
        <Narrow
          apps={adding.field("apps")}
          days={adding.field("days")}
          changes={!reads && may.value === "agent"}
        />
      }
    >
      {reads ? (
        <p>{words.note.auditor}</p>
      ) : (
        <Choice
          name="may"
          legend={words.may}
          options={[
            { id: "agent", label: words.asAgent },
            { id: "reads", label: words.role.auditor },
          ]}
          value={may.value}
          onChange={may.onChange}
        />
      )}
      {own.length > 0 && <p>{words.old}</p>}
    </SavingForm>
  );
};
