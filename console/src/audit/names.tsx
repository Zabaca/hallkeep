import { useList, useRead } from "../api/read.ts";
import type { Load } from "../lib/load.ts";
import { ready } from "../lib/load.ts";
import { words } from "./Audit.words.ts";

/** As much of a name as a title holds; counted in letters as they are written, not in bytes. */
const cut = (name: string, most: number | undefined): string => {
  const letters = [...name];
  if (most === undefined || letters.length <= most) return name;
  return `${letters.slice(0, most).join("").trimEnd()}…`;
};

interface Of {
  id: string;
  most?: number | undefined;
}

const Named = ({ load, most }: { load: Load<string>; most?: number | undefined }) => (
  <bdi data-coming={load.state === "loading" || undefined}>
    {load.state === "ready"
      ? cut(load.value, most)
      : load.state === "failed"
        ? words.filters.gone
        : "…"}
  </bdi>
);

const PersonName = ({ id, most }: Of) => {
  const { load } = useRead("/people/{person}", { person: id });
  return <Named most={most} load={load.state === "ready" ? ready(load.value.name) : load} />;
};

const GroupName = ({ id, most }: Of) => {
  const { load } = useRead("/groups/{group}", { group: id });
  return <Named most={most} load={load.state === "ready" ? ready(load.value.title) : load} />;
};

const AppName = ({ id, most }: Of) => {
  const { load } = useRead("/apps/{app}", { app: id });
  return <Named most={most} load={load.state === "ready" ? ready(load.value.title) : load} />;
};

const AgentName = ({ id, most }: Of) => {
  const { load } = useList("/keys", {});
  const name =
    load.state === "ready" ? load.value.find((key) => key.agent.id === id)?.agent.name : undefined;
  return (
    <Named most={most} load={load.state === "ready" ? ready(name ?? words.filters.gone) : load} />
  );
};

/**
 * The name of what is looked for, `person.<id>`, also when the page was opened by its address.
 * With `most`, no more letters of it than that.
 */
export const NameOf = ({ chosen, most }: { chosen: string; most?: number }) => {
  const [sort, id = ""] = chosen.split(".");
  if (sort === "group") return <GroupName id={id} most={most} />;
  if (sort === "app") return <AppName id={id} most={most} />;
  if (sort === "agent") return <AgentName id={id} most={most} />;
  return <PersonName id={id} most={most} />;
};
