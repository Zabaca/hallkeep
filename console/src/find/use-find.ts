import { useEffect, useState } from "react";
import type { Api } from "../api/client.ts";
import { type Organization, useApi, useOrganization } from "../api/organization.ts";
import { addressIn, areas, thingId } from "../app/areas.ts";
import type { Found, FoundGroup } from "../frame/FindLine.tsx";
import { type Load, loading, ready } from "../lib/load.ts";
import { toProblem } from "../lib/problem.ts";
import { shortTime } from "../lib/time.ts";
import { isReference, matches } from "./match.ts";
import { words } from "./use-find.words.ts";

/** How long somebody has stopped typing before the server is asked. */
const PAUSE = 180;
const MOST = 5;

/** What a person may do here, and where they may go. The id is the address. */
const jobsFor = (organization: Organization, typed: string): Found[] => {
  const all = areas.filter((area) => organization.may(area.needs));
  const jobs = all.flatMap((area) =>
    (area.jobs ?? [])
      .filter((job) => organization.may(job.needs))
      .map((job) => ({ ...job, text: `${job.title} ${job.words ?? ""}` })),
  );
  const pages = all
    .filter((area) => area.screen !== undefined)
    .map((area) => ({
      title: words.goTo(area.title),
      to: area.path,
      text: words.goTo(area.title),
    }));
  const asked = typed.trim() === "";
  return [...jobs, ...pages]
    .filter((one) => asked || matches(typed, one.text))
    .map((one) => ({ id: addressIn(organization.name, one.to), kind: "job", title: one.title }));
};

const look = async (
  api: Api,
  organization: Organization,
  typed: string,
  signal: AbortSignal,
): Promise<FoundGroup[]> => {
  const search = typed.trim().split(/\s+/).join(" ").slice(0, 200);
  const asked = { search, limit: MOST };
  const log = organization.may("read_audit_log") && isReference(typed);
  const [people, apps, groups, entries] = await Promise.all([
    api.get("/people", {}, asked, { signal }),
    api.get("/apps", {}, asked, { signal }),
    api.get("/groups", {}, asked, { signal }),
    log ? api.get("/audit-log", {}, { reference: typed.trim(), limit: MOST }, { signal }) : null,
  ]);
  // Whose name begins with it stands before whose address or middle has it.
  const first = (items: Found[]) =>
    items.toSorted((a, b) => +matches(typed, b.title) - +matches(typed, a.title));
  const under = (title: string, next: string | null) =>
    next === null ? title : words.more(title, MOST);
  return [
    {
      title: words.entries,
      items: (entries?.value.items ?? []).map((one) => ({
        id: thingId("reference", one.reference ?? ""),
        kind: "find",
        title: one.sentence.replace(/\.$/, ""),
        note: shortTime(new Date(one.at), new Date()),
      })),
    },
    {
      title: under(words.people, people.value.next),
      items: first(
        people.value.items.map((one) => ({
          id: thingId("person", one.id),
          kind: "person",
          title: one.name,
          note: one.address,
        })),
      ),
    },
    {
      title: under(words.apps, apps.value.next),
      items: first(
        apps.value.items.map((one) => ({
          id: thingId("app", one.id),
          kind: "app",
          title: one.title,
          note: one.name,
        })),
      ),
    },
    {
      title: under(words.groups, groups.value.next),
      items: first(
        groups.value.items.map((one) => ({
          id: thingId("group", one.id),
          kind: "group",
          title: one.title,
          note: one.name,
        })),
      ),
    },
  ];
};

/** What the line finds for what was typed: names by the server, and what can be done by its words. */
export const useFind = (typed: string): Load<FoundGroup[]> => {
  const organization = useOrganization();
  const api = useApi();
  const [found, setFound] = useState<Load<FoundGroup[]>>(loading);
  const [tries, setTries] = useState(0);
  const nothing = typed.trim() === "";

  // biome-ignore lint/correctness/useExhaustiveDependencies: another try asks the same again
  useEffect(() => {
    if (nothing) {
      setFound(loading);
      return;
    }
    const stop = new AbortController();
    const timer = setTimeout(async () => {
      try {
        setFound(ready(await look(api, organization, typed, stop.signal)));
      } catch (thrown) {
        if (stop.signal.aborted) return;
        const retry = () => setTries((before) => before + 1);
        setFound({ state: "failed", problem: toProblem(thrown), retry });
      }
    }, PAUSE);
    return () => {
      stop.abort();
      clearTimeout(timer);
    };
  }, [api, organization, typed, nothing, tries]);

  const jobs = { title: nothing ? words.can : words.jobs, items: jobsFor(organization, typed) };
  if (nothing) return ready([jobs]);
  return found.state === "ready" ? ready([...found.value, jobs]) : found;
};
