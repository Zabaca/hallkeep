/*
 * Which apps each group opens, for where a group is chosen for somebody.
 */

import { useEffect, useState } from "react";
import { useList } from "../api/read.ts";
import { byName } from "../lib/by-name.ts";
import { type Problem, toProblem } from "../lib/problem.ts";

export const useOpens = () => {
  const access = useList("/access", {}, { given_to: "group" });
  const { load, more } = access;
  const [gaveUp, setGaveUp] = useState<Problem>();
  const read = load.state === "ready" ? load.value.length : 0;
  // What a group opens can be spread over pages, so all of them are read.
  // biome-ignore lint/correctness/useExhaustiveDependencies: each page that comes asks for the next
  useEffect(() => {
    more?.().catch((thrown) => setGaveUp(toProblem(thrown)));
  }, [more, read]);

  let apps: Map<string, string[]> | undefined;
  if (load.state === "ready" && more === undefined) {
    // By their ids: two roles give one app twice, and one that is off opens nothing.
    const of = new Map<string, Map<string, string>>();
    for (const { group, app, app_enabled } of load.value) {
      if (group === null || !app_enabled) continue;
      of.set(group.id, (of.get(group.id) ?? new Map()).set(app.id, app.title));
    }
    apps = new Map(
      [...of].map(([group, all]) => [group, byName([...all.values()], (title) => title)]),
    );
  }
  return {
    /** By the group's id; a group that is not in it opens nothing. Nothing until all is read. */
    apps,
    problem: load.state === "failed" ? load.problem : gaveUp,
    coming: load.state === "loading" || (more !== undefined && gaveUp === undefined),
  };
};
