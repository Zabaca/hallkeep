import { useRef, useState } from "react";
import type { Answer } from "../api/client.ts";
import { useApi, useOrganization } from "../api/organization.ts";
import { useList, useRead } from "../api/read.ts";
import { thingId } from "../app/areas.ts";
import { Thing } from "../app/Page.tsx";
import { Choice } from "../apps/Choice.tsx";
import { theDate } from "../apps/when.ts";
import { useOpen } from "../frame/use-open.ts";
import { Loaded } from "../kit/Loaded.tsx";
import { ready } from "../lib/load.ts";
import { say } from "../lib/say.ts";
import { inReach } from "../people/roles.ts";
import { SavingForm } from "../save/SavingForm.tsx";
import { useAdding } from "../save/use-saving.ts";
import { AppList } from "./AppList.tsx";
import type { Key } from "./does.ts";
import { Given } from "./Given.tsx";
import { words } from "./Key.words.ts";
import { anotherKey, type Made, makeKey } from "./keys.ts";
import { appsGone, askedFor, madeFor, type Start, startsAs } from "./like.ts";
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
  return <Found agent={agent} />;
};

/**
 * The key that the new one starts as: the one that does the most now, else the newest, also when it
 * no longer works. The list of agents gives it, and the agent by itself does not.
 */
const Found = ({ agent }: { agent: Agent }) => {
  const found = useList("/agents", {}, { search: agent.name });
  const load =
    found.load.state === "ready"
      ? ready({ like: found.load.value.find((one) => one.id === agent.id)?.key })
      : found.load;
  return (
    <Loaded of={load} what={words.label}>
      {({ like }) => <Form agent={agent} like={like} />}
    </Loaded>
  );
};

const Form = ({ agent, like }: { agent: Agent; like: Key | undefined }) => {
  const api = useApi();
  const { show } = useOpen();
  const own = agent.keys.filter((key) => key.agent.id === agent.id);
  const working = own.filter((key) => key.does !== null).length;
  const reads = agent.role === "auditor";
  // What it started as, for as long as the form is there: a key that is made meanwhile is another.
  const [start] = useState<Start>(() => startsAs(like, USUAL_DAYS));
  const [from] = useState(like);
  const adding = useAdding({
    name: `new-key.${agent.id}`,
    empty: { may: start.may, apps: start.apps, days: start.days },
    send: async (values, once) => ({
      value: await makeKey(api, askedFor(agent, from, values), once),
    }),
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
  const apps = adding.field("apps");
  const days = adding.field("days");
  const changes = !reads && may.value === "agent";

  const [asked, setAsked] = useState(false);
  const below = useRef<HTMLDivElement>(null);
  const change = () => {
    setAsked(true);
    requestAnimationFrame(() => below.current?.querySelector("input")?.focus());
  };
  // Open once it was asked for, or when something in it was chosen and not saved.
  const touched = days.value !== start.days || apps.value.join() !== start.apps.join();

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
        <div ref={below}>
          <Narrow apps={apps} days={days} changes={changes} open={asked || touched} />
        </div>
      }
    >
      {from !== undefined && <From of={from} change={change} />}
      {reads ? (
        <p>{words.note.auditor}</p>
      ) : (
        <Choice
          name="may"
          legend={words.may}
          options={[
            {
              id: "agent",
              label: from !== undefined && appsGone(from) ? words.inEveryApp : words.asAgent,
            },
            { id: "reads", label: words.role.auditor },
          ]}
          value={may.value}
          onChange={may.onChange}
        />
      )}
      {working > 0 && <p>{words.old(working)}</p>}
      {working === 0 && own.length > 0 && <p>{words.idle(own.length)}</p>}
    </SavingForm>
  );
};

/** What the form was filled in from, and the way to change what of it is behind Advanced. */
const From = ({ of, change }: { of: Key; change: () => void }) => {
  const date = theDate(of.created_at);
  const reads = of.role === "auditor" || of.read_only;
  const named = !reads && of.apps !== null && of.apps.length > 0;
  const days = madeFor(of);
  const other = days !== Number(USUAL_DAYS);
  const said = () => {
    if (!reads && appsGone(of)) return words.from.gone(date);
    if (reads) return words.from.reads(date);
    if (named) return words.from.apps(date);
    return words.from[of.role === "owner" ? "owner" : "admin"](date);
  };
  return (
    <div className="stack-tight">
      <p>{said()}</p>
      {named && <AppList of={of.apps ?? []} />}
      {other && <p>{words.from.days(days)}</p>}
      {(named || other) && (
        <p>
          <button type="button" className="link-button" onClick={change}>
            {named ? words.from.change : words.from.changeDays}
          </button>
        </p>
      )}
    </div>
  );
};
