import { useRef, useState } from "react";
import type { Answer } from "../api/client.ts";
import { useApi, useOrganization } from "../api/organization.ts";
import { useRead } from "../api/read.ts";
import { thingId } from "../app/areas.ts";
import { Thing } from "../app/Page.tsx";
import { Choice } from "../apps/Choice.tsx";
import { theDate } from "../apps/when.ts";
import { useOpen } from "../frame/use-open.ts";
import { moveFocus } from "../lib/focus.ts";
import { say } from "../lib/say.ts";
import { inReach } from "../people/roles.ts";
import { SavingForm } from "../save/SavingForm.tsx";
import { useForMaker } from "../save/unseen.ts";
import { useAdding } from "../save/use-saving.ts";
import { AppList } from "./AppList.tsx";
import type { Key } from "./does.ts";
import { firstOf, Given } from "./Given.tsx";
import { words } from "./Key.words.ts";
import { anotherKey, endAll, type Made, madeInPlace, makeKey } from "./keys.ts";
import { appsGone, askedFor, type Start, startsAs } from "./like.ts";
import { Narrow } from "./Narrow.tsx";
import { Until } from "./Until.tsx";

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
  const forMaker = useForMaker();
  const { show } = useOpen();
  const own = agent.keys.filter((key) => key.agent.id === agent.id);
  const working = own.filter((key) => key.does !== null).length;
  // Also those that do nothing at the moment: they could again.
  const old = own.filter((key) => key.state !== "ended" && key.state !== "expired");
  const reads = agent.role === "auditor";
  // The key that the new one starts as: the one that does the most now, else the newest, also when it
  // no longer works. It stays that one for as long as the form is there.
  const [from] = useState<Key>(agent.key);
  const [start] = useState<Start>(() => startsAs(from));
  const adding = useAdding({
    name: `new-key.${agent.id}`,
    empty: { may: start.may, apps: start.apps, days: start.days, end: false as boolean },
    send: async (values, once) => {
      const made = await makeKey(api, forMaker, askedFor(agent, from, values), once);
      madeInPlace.add(made.key.id);
      if (!values.end) return { value: made };
      // Not the one that was just made, should the agent have been read again meanwhile.
      const ids = old.map((key) => key.id).filter((id) => id !== made.key.id);
      return { value: { ...made, old: await endAll(api, ids) } };
    },
    onMade: ({ key }: Made) => {
      show(thingId("agent", key.agent.id));
      say(words.made(key.agent.name));
    },
    secret: {
      label: words.label,
      of: ({ key }) => key.secret,
      another: async (lost) => {
        const made = await anotherKey(api, forMaker, lost);
        madeInPlace.add(made.key.id);
        return { ...made, old: lost.old };
      },
      first: ({ key }) => firstOf(key),
      beside: ({ key, old: ended }) => <Given of={key} old={ended} count={old.length} />,
    },
  });
  const may = adding.field("may");
  const apps = adding.field("apps");
  const days = adding.field("days");
  const end = adding.field("end");
  const ends = end.value && old.length > 0;
  const changes = !reads && may.value === "agent";

  const [asked, setAsked] = useState(false);
  const below = useRef<HTMLDivElement>(null);
  const change = () => {
    setAsked(true);
    requestAnimationFrame(() => moveFocus(below.current?.querySelector("input")));
  };
  // Open once it was asked for, or when something in it was chosen and not saved.
  const touched = apps.value.join() !== start.apps.join();

  return (
    <SavingForm
      saving={adding}
      label={words.newForm}
      submit={ends ? words.submitAndEnd(old.length) : words.newSubmit}
      busy={words.newBusy}
      labels={words.labels}
      cancel={() => {
        adding.undo();
        show(thingId("agent", agent.id));
      }}
    >
      <From of={from} change={change} />
      {reads ? (
        <p>{words.note.auditor}</p>
      ) : (
        <Choice
          name="may"
          legend={words.may}
          options={[
            {
              id: "agent",
              label: appsGone(from) ? words.inEveryApp : words.asAgent,
            },
            { id: "reads", label: words.role.auditor },
          ]}
          value={may.value}
          onChange={may.onChange}
        />
      )}
      <Until days={days} apps={apps.value} changes={changes} />
      <div ref={below}>
        <Narrow apps={apps} changes={changes} open={asked || touched} />
      </div>
      {old.length > 0 && (
        <div className="stack-tight">
          <label className="check">
            <input
              type="checkbox"
              checked={end.value}
              onChange={(e) => end.onChange(e.target.checked)}
            />
            <span>{words.end(old.length)}</span>
          </label>
          {ends ? (
            <>
              <p>{words.stops(agent.name)}</p>
              {agent.keys.length > own.length && <p>{words.others}</p>}
            </>
          ) : (
            <p>{working > 0 ? words.old(working) : words.idle(old.length)}</p>
          )}
        </div>
      )}
    </SavingForm>
  );
};

/** What the form was filled in from, and the way to change what of it is behind Advanced. */
const From = ({ of, change }: { of: Key; change: () => void }) => {
  const date = theDate(of.created_at);
  const reads = of.role === "auditor" || of.read_only;
  const named = !reads && of.apps !== null && of.apps.length > 0;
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
      {named && (
        <p>
          <button type="button" className="link-button" onClick={change}>
            {words.from.change}
          </button>
        </p>
      )}
    </div>
  );
};
