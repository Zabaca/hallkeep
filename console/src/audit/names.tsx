import { useList, useRead } from "../api/read.ts";
import type { Load } from "../lib/load.ts";
import { ready } from "../lib/load.ts";
import { words } from "./Audit.words.ts";

const Named = ({ load }: { load: Load<string> }) => (
  <bdi>
    {load.state === "ready" ? load.value : load.state === "failed" ? words.filters.gone : "…"}
  </bdi>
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
  return <Named load={load.state === "ready" ? ready(name ?? words.filters.gone) : load} />;
};

/** The name of what is looked for, `person.<id>`, also when the page was opened by its address. */
export const NameOf = ({ chosen }: { chosen: string }) => {
  const [sort, id = ""] = chosen.split(".");
  if (sort === "group") return <GroupName id={id} />;
  if (sort === "app") return <AppName id={id} />;
  if (sort === "agent") return <AgentName id={id} />;
  return <PersonName id={id} />;
};
