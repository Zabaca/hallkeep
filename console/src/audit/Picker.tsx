import { useEffect, useId, useState } from "react";
import { useList, useRead } from "../api/read.ts";
import { Lines } from "../app/Lines.tsx";
import { Field } from "../kit/Form.tsx";
import { Loaded } from "../kit/Loaded.tsx";
import type { Load } from "../lib/load.ts";
import { ready } from "../lib/load.ts";
import { words } from "./Audit.words.ts";

const text = words.filters;
const MOST = 5;

export type Sort = "person" | "agent" | "group" | "app";

interface Found {
  /** `person.<id>` */
  id: string;
  sort: Sort;
  name: string;
  more?: string | undefined;
}

/** One thing to look for, chosen by typing a part of its name. */
export const Picker = ({
  label,
  of,
  chosen,
  onChoose,
}: {
  label: string;
  /** What can be chosen here. */
  of: readonly Sort[];
  chosen: string | undefined;
  onChoose: (chosen: string | undefined) => void;
}) => {
  const [typed, setTyped] = useState("");
  const [asked, setAsked] = useState("");
  const id = useId();
  useEffect(() => {
    const timer = setTimeout(() => setAsked(typed.trim()), 200);
    return () => clearTimeout(timer);
  }, [typed]);

  if (chosen !== undefined) {
    return (
      <fieldset className="field">
        <legend>{label}</legend>
        <div className="filter-chosen">
          <Chosen chosen={chosen} />
          <button
            type="button"
            className="link-button"
            aria-label={text.clearSaid(label.toLowerCase())}
            onClick={() => onChoose(undefined)}
          >
            {text.clear}
          </button>
        </div>
      </fieldset>
    );
  }
  return (
    <div className="stack-tight">
      <Field name={id} label={label} help={text.find} value={typed} onChange={setTyped} />
      {asked !== "" && typed.trim() !== "" && (
        <Candidates
          search={asked}
          of={of}
          choose={(one) => {
            setTyped("");
            onChoose(one);
          }}
        />
      )}
    </div>
  );
};

/** What is called that, of the sorts asked for. */
const Candidates = ({
  search,
  of,
  choose,
}: {
  search: string;
  of: readonly Sort[];
  choose: (chosen: string) => void;
}) => {
  const people = useRead("/people", {}, { search, limit: MOST });
  const groups = useRead("/groups", {}, { search, limit: MOST });
  const apps = useRead("/apps", {}, { search, limit: MOST });
  // Agents are not searched by the server: the keys name each of them.
  const keys = useList("/keys", {});
  const wanted: Load<unknown>[] = [
    ...(of.includes("person") ? [people.load] : []),
    ...(of.includes("agent") ? [keys.load] : []),
    ...(of.includes("group") ? [groups.load] : []),
    ...(of.includes("app") ? [apps.load] : []),
  ];
  const failed = wanted.find((one) => one.state === "failed");
  const all: Found[] = [
    ...(of.includes("person") && people.load.state === "ready"
      ? people.load.value.items.map((one) => ({
          id: `person.${one.id}`,
          sort: "person" as const,
          name: one.name,
          more: one.address,
        }))
      : []),
    ...(of.includes("agent") && keys.load.state === "ready"
      ? [...new Map(keys.load.value.map((key) => [key.agent.id, key.agent])).values()]
          .filter((agent) => agent.name.toLowerCase().includes(search.toLowerCase()))
          .slice(0, MOST)
          .map((agent) => ({ id: `agent.${agent.id}`, sort: "agent" as const, name: agent.name }))
      : []),
    ...(of.includes("group") && groups.load.state === "ready"
      ? groups.load.value.items.map((one) => ({
          id: `group.${one.id}`,
          sort: "group" as const,
          name: one.title,
        }))
      : []),
    ...(of.includes("app") && apps.load.state === "ready"
      ? apps.load.value.items.map((one) => ({
          id: `app.${one.id}`,
          sort: "app" as const,
          name: one.title,
        }))
      : []),
  ];
  const load: Load<Found[]> =
    failed?.state === "failed"
      ? failed
      : wanted.some((one) => one.state === "loading")
        ? { state: "loading" }
        : ready(all);
  return (
    <Loaded of={load} what={text.found} rows={1}>
      {(found) => (
        <div role="status">
          {found.length === 0 ? (
            <p>{text.none}</p>
          ) : (
            <Lines label={text.found}>
              {found.map((one) => (
                <li key={one.id}>
                  <button
                    type="button"
                    className="link-button theirs"
                    onClick={() => choose(one.id)}
                  >
                    <bdi>{one.name}</bdi>
                  </button>
                  <span className="soft theirs">
                    {text[one.sort]}
                    {one.more !== undefined && <bdi> {one.more}</bdi>}
                  </span>
                </li>
              ))}
            </Lines>
          )}
        </div>
      )}
    </Loaded>
  );
};

/** The name of what was chosen, also when the page was opened by its address. */
const Chosen = ({ chosen }: { chosen: string }) => {
  const [sort, id = ""] = chosen.split(".");
  if (sort === "group") return <GroupName id={id} />;
  if (sort === "app") return <AppName id={id} />;
  if (sort === "agent") return <AgentName id={id} />;
  return <PersonName id={id} />;
};

const Named = ({ load }: { load: Load<string> }) => (
  <bdi>{load.state === "ready" ? load.value : load.state === "failed" ? text.gone : "…"}</bdi>
);

const PersonName = ({ id }: { id: string }) => {
  const { load } = useRead("/people/{person}", { person: id });
  return <Named load={load.state === "ready" ? ready(load.value.name) : load} />;
};

const GroupName = ({ id }: { id: string }) => {
  const { load } = useRead("/groups/{group}", { group: id });
  return <Named load={load.state === "ready" ? ready(load.value.title) : load} />;
};

const AppName = ({ id }: { id: string }) => {
  const { load } = useRead("/apps/{app}", { app: id });
  return <Named load={load.state === "ready" ? ready(load.value.title) : load} />;
};

const AgentName = ({ id }: { id: string }) => {
  const { load } = useList("/keys", {});
  const name =
    load.state === "ready" ? load.value.find((key) => key.agent.id === id)?.agent.name : undefined;
  return <Named load={load.state === "ready" ? ready(name ?? text.gone) : load} />;
};
