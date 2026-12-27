import { useEffect, useState } from "react";
import type { Api } from "../api/client.ts";
import { type Organization, useApi, useOrganization } from "../api/organization.ts";
import { MOST_FOUND } from "../app/area.ts";
import { addressIn, areas } from "../app/areas.ts";
import type { Found, FoundGroup } from "../frame/FindLine.tsx";
import { type Load, loading, ready } from "../lib/load.ts";
import { toProblem } from "../lib/problem.ts";
import { matches } from "./match.ts";
import { named } from "./named.ts";
import { words } from "./use-find.words.ts";

/** How long somebody has stopped typing before the server is asked. */
const PAUSE = 180;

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
  const all = areas
    .flatMap((area) => area.finds ?? [])
    .filter((one) => organization.may(one.needs) && one.when?.(search) !== false)
    .sort((a, b) => a.order - b.order);
  const answers = await Promise.allSettled(
    all.map((one) => one.look(api, search, signal, organization)),
  );
  const failed = answers.find((one) => one.status === "rejected");
  if (failed !== undefined && answers.every((one) => one.status === "rejected")) {
    throw failed.reason;
  }
  const found = all.flatMap(({ title }, at) => {
    const answer = answers[at];
    if (answer?.status !== "fulfilled") return [{ title, items: [], missed: true }];
    const { items, more } = answer.value;
    // Whose name begins with it stands before whose address or middle has it.
    const first = items.toSorted((a, b) => +matches(typed, b.title) - +matches(typed, a.title));
    return [{ title: more ? words.more(title, MOST_FOUND) : title, items: first }];
  });
  if (found.some((group) => group.items.length > 0) || !organization.may("read_audit_log")) {
    return found;
  }
  // Nothing is called all of that. A part of it may be.
  const offered = await logOf(api, organization, search, signal).catch(() => []);
  return offered.length === 0 ? found : [...found, { title: words.log, items: offered }];
};

/** The log with whoever and whatever the words name, as far as it can be asked at once. */
const logOf = async (
  api: Api,
  organization: Organization,
  typed: string,
  signal: AbortSignal,
): Promise<Found[]> => {
  // A single word that names nothing whole names nothing in part either.
  if (typed.split(" ").length < 2) return [];
  const { people, app } = await named(api, typed, signal);
  const item = (title: string, filters: string[][]): Found => ({
    id: addressIn(organization.name, `audit-log?${new URLSearchParams(filters)}`),
    kind: "job",
    title,
  });
  const person = (id: string) => `person.${id}`;
  const one = app === undefined ? [] : [item(words.about(app.title), [["about", `app.${app.id}`]])];
  const each = people.map((who) => item(words.about(who.name), [["about", person(who.id)]]));
  if (app === undefined) return each;
  const about = ["about", `app.${app.id}`];
  return [
    ...people.map((who) =>
      item(words.aboutBoth(who.name, app.title), [["about", person(who.id)], about]),
    ),
    ...people.map((who) =>
      item(words.byAbout(who.name, app.title), [["who", person(who.id)], about]),
    ),
    ...each,
    ...one,
  ];
};

/** What the line finds for what was typed: names by the server, and what can be done by its words. */
export const useFind = (typed: string): Load<FoundGroup[]> => {
  const organization = useOrganization();
  const api = useApi();
  const [found, setFound] = useState<Load<FoundGroup[]>>(loading);
  /** What the found things were looked for. */
  const [of, setOf] = useState("");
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
        const got = await look(api, organization, typed, stop.signal);
        if (stop.signal.aborted) return;
        setFound(ready(got));
        setOf(typed);
      } catch (thrown) {
        if (stop.signal.aborted) return;
        const retry = () => setTries((before) => before + 1);
        setFound({ state: "failed", problem: toProblem(thrown), retry });
        setOf(typed);
      }
    }, PAUSE);
    return () => {
      stop.abort();
      clearTimeout(timer);
    };
  }, [api, organization, typed, nothing, tries]);

  const jobs = { title: nothing ? words.can : words.jobs, items: jobsFor(organization, typed) };
  if (nothing) return ready([jobs]);
  // Until what was typed has been looked for, it is being looked for.
  if (of !== typed) return loading;
  return found.state === "ready" ? ready([...found.value, jobs]) : found;
};
