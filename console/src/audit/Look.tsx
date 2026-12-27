import { type ReactNode, useEffect, useId, useState } from "react";
import { useRead } from "../api/read.ts";
import { fromAreas } from "../app/areas.ts";
import { Lines } from "../app/Lines.tsx";
import { matches } from "../find/match.ts";
import { Button } from "../kit/Button.tsx";
import { Field } from "../kit/Form.tsx";
import { Loaded } from "../kit/Loaded.tsx";
import type { Load } from "../lib/load.ts";
import { ready } from "../lib/load.ts";
import { words as sentence } from "../log/sentence.words.ts";
import { dayOf, words } from "./Audit.words.ts";
import { andAbout, type Filters } from "./filters.ts";
import { kinds } from "./kinds.words.ts";
import { NameOf } from "./names.tsx";

const MOST = 4;
/** As many apps as are looked through for one that two words name. */
const APPS = 200;
const text = words.filters;

type Set = <K extends keyof Filters>(key: K, value: Filters[K]) => void;

interface Found {
  key: string;
  /** A second thing that is to be named, with it. */
  also?: { value: string; name: string };
  filter: "who" | "about" | "kind";
  value: string;
  /** "by", "about" or nothing before the name. */
  before: string;
  name: string;
  sort: string;
}

const told = fromAreas("told");
const changed = fromAreas("settings");

/** What a kind's lines say that the settings and the reasons put into them. */
const filled: Record<string, readonly string[]> = {
  app_refused: Object.values(sentence.reasons),
  app_changed: Object.values(changed),
  sign_in_rules_changed: Object.values(changed),
  organization_changed: Object.values(changed),
};

/** The words of a kind's sentence, without what it names and without the little ones. */
const saidOf = (kind: string): string =>
  [told[kind] ?? "", ...(filled[kind] ?? [])]
    .join(" ")
    .replace(/\{\w+\}/g, " ")
    .split(/\s+/)
    .filter((word) => word.length > 3)
    .join(" ");

/** The name of a kind, as it is looked for. */
const calledOf = (kind: string): string => kinds[kind]?.look?.word ?? kinds[kind]?.title ?? kind;

/** The kinds that a word names, such as "rules", or that have it in their lines. */
const kindsCalled = (typed: string): Found[] =>
  Object.entries(kinds).flatMap(([kind, { title, look, also }]) =>
    matches(typed, `${title} ${look?.word ?? ""} ${look?.many ?? ""} ${also ?? ""} ${saidOf(kind)}`)
      ? [
          {
            key: kind,
            filter: "kind",
            value: kind,
            before: "",
            name: calledOf(kind),
            sort: text.kind,
          },
        ]
      : [],
  );

/**
 * One field that takes a name, an app or a word for what happened, the rest behind "Filter", and
 * what is looked for as words that can be taken away.
 */
export const Look = ({
  filters,
  set,
  children,
}: {
  filters: Filters;
  set: Set;
  /** The log, which is put away while what is typed names nothing in it. */
  children: ReactNode;
}) => {
  const [typed, setTyped] = useState("");
  const [nothing, setNothing] = useState(false);
  const [asked, setAsked] = useState("");
  const [open, setOpen] = useState(false);
  /** The one thing that is on offer, when there is one and no more. */
  const [only, setOnly] = useState<Found>();
  const rest = useId();
  useEffect(() => {
    const timer = setTimeout(() => setAsked(typed.trim()), 200);
    return () => clearTimeout(timer);
  }, [typed]);

  const choose = (one: Found) => {
    if (one.also !== undefined) {
      // Both at once, in the place of what was looked for before.
      if (one.filter === "about") set("about", [one.value, one.also.value]);
      else {
        set("who", one.value);
        set("about", [one.also.value]);
      }
    } else if (one.filter === "about") {
      set("about", andAbout(filters.about, one.value));
    } else set(one.filter, one.value);
    setTyped("");
    setOnly(undefined);
  };
  /** What "Filter" and Enter take: what is offered for what stands in the field now. */
  const taken = typed.trim() !== "" && asked === typed.trim() ? only : undefined;

  return (
    <search className="stack-tight">
      {/* biome-ignore lint/a11y/noStaticElementInteractions: the keys of the field inside */}
      <div
        className="look"
        onKeyDown={(event) => {
          if (event.key !== "Enter" || taken === undefined) return;
          if (!(event.target instanceof HTMLInputElement)) return;
          event.preventDefault();
          choose(taken);
        }}
      >
        <Field
          name="look"
          label={words.find}
          help={words.findHelp}
          value={typed}
          onChange={setTyped}
        />
        <Button
          aria-expanded={open}
          aria-controls={rest}
          onClick={() => (taken === undefined ? setOpen(!open) : choose(taken))}
        >
          {words.filter}
        </Button>
      </div>
      {asked !== "" && typed.trim() !== "" && (
        <Candidates search={asked} onNothing={setNothing} onOnly={setOnly} choose={choose} />
      )}
      {open && <Rest id={rest} filters={filters} set={set} />}
      <Chosen filters={filters} set={set} />
      {!(nothing && asked !== "" && typed.trim() !== "") && children}
    </search>
  );
};

/** What is called that: who did it, what it is about, and what happened. */
const Candidates = ({
  search,
  choose,
  onNothing,
  onOnly,
}: {
  search: string;
  choose: (one: Found) => void;
  onNothing: (nothing: boolean) => void;
  /** Told the one thing that is on offer, when there is no other. */
  onOnly: (one: Found | undefined) => void;
}) => {
  const people = useRead("/people", {}, { search, limit: MOST });
  const groups = useRead("/groups", {}, { search, limit: MOST });
  const apps = useRead("/apps", {}, { search, limit: MOST });
  // With those that have ended: what they did stands in the log.
  const agents = useRead("/agents", {}, { search, ended: true, limit: MOST });
  const all = [people.load, groups.load, apps.load, agents.load];
  const failed = all.find((one) => one.state === "failed");

  const found: Found[] = [];
  if (people.load.state === "ready") {
    for (const one of people.load.value.items) {
      const value = `person.${one.id}`;
      const name = `${one.name}, ${one.address}`;
      found.push({
        key: `by ${value}`,
        filter: "who",
        value,
        before: words.by,
        name,
        sort: text.person,
      });
      found.push({
        key: `about ${value}`,
        filter: "about",
        value,
        before: words.about,
        name,
        sort: text.person,
      });
    }
  }
  if (agents.load.state === "ready") {
    for (const { id, name } of agents.load.value.items) {
      found.push({
        key: id,
        filter: "who",
        value: `agent.${id}`,
        before: words.by,
        name,
        sort: text.agent,
      });
    }
  }
  if (groups.load.state === "ready") {
    for (const one of groups.load.value.items) {
      const value = `group.${one.id}`;
      found.push({
        key: value,
        filter: "about",
        value,
        before: words.about,
        name: one.title,
        sort: text.group,
      });
    }
  }
  if (apps.load.state === "ready") {
    for (const one of apps.load.value.items) {
      const value = `app.${one.id}`;
      found.push({
        key: value,
        filter: "about",
        value,
        before: words.about,
        name: one.title,
        sort: text.app,
      });
    }
  }
  found.push(...kindsCalled(search));

  // Words that name an app, and words that are left over, which may name who.
  const typedWords = search.split(/\s+/);
  const every = useRead("/apps", {}, { limit: APPS });
  const both =
    typedWords.length > 1 && every.load.state === "ready"
      ? every.load.value.items.find((app) => typedWords.some((one) => matches(one, app.title)))
      : undefined;
  const rest =
    both === undefined ? "" : typedWords.filter((one) => !matches(one, both.title)).join(" ");
  const who = useRead("/people", {}, { search: rest, limit: MOST });
  if (both !== undefined && rest !== "" && who.load.state === "ready") {
    const also = { value: `app.${both.id}`, name: both.title };
    // What names both stands first: it is what two words mean most often.
    const two = who.load.value.items.flatMap((one): Found[] => {
      const value = `person.${one.id}`;
      const shared = { value, also, name: `${one.name}, ${one.address}`, sort: text.person };
      return [
        { ...shared, key: `both ${value}`, filter: "about", before: words.about },
        { ...shared, key: `both by ${value}`, filter: "who", before: words.by },
      ];
    });
    found.unshift(...two);
  }
  const load: Load<Found[]> =
    failed?.state === "failed"
      ? failed
      : [...all, every.load, who.load].some((one) => one.state === "loading")
        ? { state: "loading" }
        : ready(found);
  const nothing = load.state === "ready" && found.length === 0;
  useEffect(() => {
    onNothing(nothing);
  }, [nothing, onNothing]);
  const single = load.state === "ready" && found.length === 1 ? found[0] : undefined;
  const key = single?.key;
  // biome-ignore lint/correctness/useExhaustiveDependencies: by its key, not by what made it
  useEffect(() => {
    onOnly(single);
  }, [key, onOnly]);
  return (
    <Loaded of={load} what={words.found} rows={1}>
      {(items) => (
        <div role="status">
          {items.length === 0 ? (
            <p>{words.nobody}</p>
          ) : (
            <Lines label={words.found}>
              {items.map((one) => (
                <li key={one.key}>
                  <button type="button" className="link-button theirs" onClick={() => choose(one)}>
                    {one.before !== "" && `${one.before} `}
                    <bdi>{one.name}</bdi>
                    {one.also !== undefined && (
                      <bdi>
                        {(one.filter === "about" ? words.andToo : words.aboutToo)(one.also.name)}
                      </bdi>
                    )}
                  </button>
                  <span className="soft">{one.sort}</span>
                </li>
              ))}
            </Lines>
          )}
        </div>
      )}
    </Loaded>
  );
};

/** What is seldom needed: the kind by its name, and the days. */
const Rest = ({ id, filters, set }: { id: string; filters: Filters; set: Set }) => {
  const what = useId();
  const from = useId();
  const to = useId();
  return (
    <div id={id} className="look-rest">
      <div className="field">
        <label htmlFor={what}>{text.what}</label>
        <select
          id={what}
          className="input"
          value={filters.kind ?? ""}
          onChange={(event) => set("kind", event.target.value)}
        >
          <option value="">{text.anything}</option>
          {Object.entries(kinds).map(([kind, { title }]) => (
            <option key={kind} value={kind}>
              {title}
            </option>
          ))}
        </select>
      </div>
      <div className="field">
        <label htmlFor={from}>{text.from}</label>
        <input
          id={from}
          type="date"
          className="input"
          value={filters.from ?? ""}
          onChange={(event) => set("from", event.target.value)}
        />
      </div>
      <div className="field">
        <label htmlFor={to}>{text.to}</label>
        <input
          id={to}
          type="date"
          className="input"
          value={filters.to ?? ""}
          onChange={(event) => set("to", event.target.value)}
        />
      </div>
    </div>
  );
};

/** Each thing that is looked for, as words that can be taken away. */
const Chosen = ({ filters, set }: { filters: Filters; set: Set }) => {
  const { who, about = [], kind, from, to } = filters;
  const id = useId();
  const without = (key: "who" | "kind" | "from" | "to") => () => set(key, undefined);
  const all = [
    who && {
      key: "who",
      take: without("who"),
      what: (
        <>
          {words.by} <NameOf chosen={who} />
        </>
      ),
    },
    ...about.map((chosen, at) => ({
      key: `about-${at}`,
      take: () =>
        set(
          "about",
          about.filter((other) => other !== chosen),
        ),
      what: (
        <>
          {words.about} <NameOf chosen={chosen} />
        </>
      ),
    })),
    kind && { key: "kind", take: without("kind"), what: calledOf(kind) },
    from && { key: "from", take: without("from"), what: words.since(dayOf(from)) },
    to && { key: "to", take: without("to"), what: words.until(dayOf(to)) },
  ].filter((one) => !!one);
  if (all.length === 0) return null;
  return (
    <ul className="chosen" aria-label={words.chosen}>
      {all.map((one) => (
        <li key={one.key}>
          <span className="theirs" id={`${id}-${one.key}`}>
            {one.what}
          </span>{" "}
          {/* Named by its own words and those of what it takes away. */}
          <button
            type="button"
            className="link-button"
            id={`${id}-${one.key}-remove`}
            aria-label={words.remove}
            aria-labelledby={`${id}-${one.key}-remove ${id}-${one.key}`}
            onClick={one.take}
          >
            ×
          </button>
        </li>
      ))}
    </ul>
  );
};
