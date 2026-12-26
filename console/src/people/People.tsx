import { type ReactNode, useEffect, useState } from "react";
import type { Answer } from "../api/client.ts";
import { useOrganization } from "../api/organization.ts";
import { useList, useRead } from "../api/read.ts";
import { thingId } from "../app/areas.ts";
import { Page, PageHead } from "../app/Page.tsx";
import { useOpen } from "../frame/use-open.ts";
import { Button } from "../kit/Button.tsx";
import { Field } from "../kit/Form.tsx";
import { type Row, RuledList } from "../kit/RuledList.tsx";
import { byName } from "../lib/by-name.ts";
import { ready } from "../lib/load.ts";
import { dayName } from "../lib/time.ts";
import { words as time } from "../lib/time.words.ts";
import { More } from "../log/Happened.tsx";
import { words } from "./People.words.ts";
import { words as shared } from "./shared.words.ts";
import "./people.css";

type Person = Answer<"get", "/people/{person}">;
type Invitation = Answer<"get", "/invitations/{invitation}">;

/** How many of the invitations stand above the people before someone asks for all. */
const FEW = 5;
const PAGE = 50;

/** What is typed, a moment after it stops changing. */
const useSettled = (value: string, after: number) => {
  const [settled, setSettled] = useState(value);
  useEffect(() => {
    const timer = setTimeout(() => setSettled(value), after);
    return () => clearTimeout(timer);
  }, [value, after]);
  return settled;
};

/** The same words as the server's search: each has to be somewhere in the name or the address. */
const isCalled = (one: Invitation, search: string) =>
  search
    .toLowerCase()
    .split(/\s+/)
    .every((word) => `${one.name ?? ""} ${one.address}`.toLowerCase().includes(word));

const stateOf = (one: Invitation): Row["state"] => {
  if (one.state === "expired") return { tone: "plain", text: words.invited.expired };
  if (one.state === "suspended") return { tone: "bad", text: words.invited.suspended };
  if (one.letter?.state === "not_sent") return { tone: "bad", text: words.invited.notSent };
  return { tone: "plain", text: words.invited.open };
};

const invitedRow = (one: Invitation): Row => ({
  id: thingId("invitation", one.id),
  kind: "person",
  name: one.name ?? one.address,
  meta: [one.name === null ? undefined : one.address, ...one.groups.map((group) => group.title)]
    .filter((part) => part !== undefined)
    .join(" · "),
  state: stateOf(one),
});

/** The person whose page, or whose leaving, is open beside the list. */
const openPerson = (open: string | undefined) => /^(?:person|leaving)\.(.+)$/.exec(open ?? "")?.[1];

export default function People() {
  const organization = useOrganization();
  const { open, show } = useOpen();
  const [typed, setTyped] = useState("");
  const [withLeft, setWithLeft] = useState(false);
  const [all, setAll] = useState(false);
  const search = useSettled(typed.trim(), 200);
  const query = {
    ...(search === "" ? {} : { search }),
    ...(withLeft ? { ended: true } : {}),
  };
  const people = useList("/people", {}, query, PAGE);
  const waiting = useList("/invitations", {}, { state: "open" });
  const ranOut = useList("/invitations", {}, { state: "expired" });

  const stateOfPerson = (person: Person): Row["state"] => {
    if (person.ended_at !== null) {
      const today = dayName(new Date(person.ended_at), new Date()) === time.today;
      return { tone: "plain", text: today ? words.leftToday : words.left };
    }
    return person.id === organization.caller.id ? { tone: "plain", text: words.you } : undefined;
  };

  const rowsOf = (persons: Person[], complete: boolean): Row[] => {
    // Two of the same name are told apart by their address, also where the line shows the name alone.
    const names = persons.map((one) => one.name);
    const twice = new Set(names.filter((name, at) => names.indexOf(name) !== at));
    // Sorted once all of them are here; before that, a name could come after the end of the list.
    return byName(persons, (one) => (complete ? one.name : "")).map((person) => ({
      id: thingId("person", person.id),
      kind: "person",
      name: twice.has(person.name) ? `${person.name}, ${person.address}` : person.name,
      meta: [
        person.address,
        ...person.groups.map((group) => group.title),
        ...person.roles.filter((role) => role !== "member").map((role) => shared.roles[role]),
      ].join(" · "),
      state: stateOfPerson(person),
    }));
  };

  const invitations =
    waiting.load.state === "ready" && ranOut.load.state === "ready"
      ? [...waiting.load.value, ...ranOut.load.value].filter((one) => isCalled(one, search))
      : [];
  const stillOpen = waiting.load.state === "ready" ? waiting.load.value.length : 0;
  const { load, more } = people;
  const counted = load.state === "ready" && more === undefined && search === "" && !withLeft;
  const alone = counted && load.value.length === 1 && invitations.length === 0;
  const shown = all ? invitations : invitations.slice(0, FEW);
  const beside = openPerson(open);
  const missing =
    beside !== undefined && load.state === "ready" && !load.value.some((one) => one.id === beside);

  const list = (extra: Person[]) => (
    <RuledList
      label={words.title}
      of={
        load.state === "ready" ? ready(rowsOf([...load.value, ...extra], more === undefined)) : load
      }
      empty={
        search === "" ? words.empty : { title: words.nobody.title, children: words.nobody.detail }
      }
      selected={beside === undefined ? open : thingId("person", beside)}
      onOpen={show}
    />
  );

  return (
    <Page title={words.title}>
      <div className="stack-tight">
        <PageHead title={counted ? words.count(load.value.length) : words.title}>
          {organization.may("manage_people") && (
            <Button tone="main" onClick={() => show("new-person")}>
              {words.add}
            </Button>
          )}
        </PageHead>
        {alone && organization.may("manage_people") && <p>{words.alone}</p>}
        {stillOpen > 0 && search === "" && (
          <p>{words.waiting(stillOpen, waiting.more !== undefined)}</p>
        )}
        {!alone && <Field name="search" label={words.find} value={typed} onChange={setTyped} />}
        {waiting.load.state === "failed" && (
          <RuledList label={words.invited.title} of={waiting.load} empty={words.empty} />
        )}
        {invitations.length > 0 && (
          <section className="stack-tight invited" aria-label={words.invited.title}>
            <h2>{words.invited.title}</h2>
            <RuledList
              label={words.invited.title}
              of={ready(shown.map(invitedRow))}
              empty={words.empty}
              selected={open}
              onOpen={show}
            />
            {invitations.length > FEW && (
              <button type="button" className="link-button" onClick={() => setAll(!all)}>
                {all ? words.invited.fewer : words.invited.all(invitations.length)}
              </button>
            )}
            {all && <More of={waiting} />}
          </section>
        )}
        {missing ? <WithOpen id={beside}>{list}</WithOpen> : list([])}
        <More of={people} />
        <label className="check">
          <input
            type="checkbox"
            checked={withLeft}
            onChange={(event) => setWithLeft(event.target.checked)}
          />
          <span>{words.withLeft}</span>
        </label>
      </div>
    </Page>
  );
}

/**
 * Whoever is open beside the list stays in it, also when the search or their leaving would drop
 * them.
 */
const WithOpen = ({ id, children }: { id: string; children: (extra: Person[]) => ReactNode }) => {
  const person = useRead("/people/{person}", { person: id });
  return children(person.load.state === "ready" ? [person.load.value] : []);
};
