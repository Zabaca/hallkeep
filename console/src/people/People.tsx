import { type ReactNode, useRef, useState } from "react";
import type { Answer } from "../api/client.ts";
import { useOrganization } from "../api/organization.ts";
import { useList, useRead } from "../api/read.ts";
import { thingId } from "../app/areas.ts";
import { Page, PageHead } from "../app/Page.tsx";
import { useOpen } from "../frame/use-open.ts";
import { Button } from "../kit/Button.tsx";
import { Field } from "../kit/Form.tsx";
import { type Row, RuledList } from "../kit/RuledList.tsx";
import { ready } from "../lib/load.ts";
import { dayName } from "../lib/time.ts";
import { words as time } from "../lib/time.words.ts";
import { useSettled } from "../lib/use-settled.ts";
import { More } from "../log/Happened.tsx";
import { type Customer, CustomerPeople } from "./Customers.tsx";
import { words } from "./People.words.ts";
import { words as shared } from "./shared.words.ts";
import "./people.css";

type Person = Answer<"get", "/people">["items"][number];
type Invitation = Answer<"get", "/invitations/{invitation}">;

/** How many of the invitations stand above the people before someone asks for all. */
const FEW = 5;
const PAGE = 50;

/** Without capitals and marks, as the server searches people: "lukasz" finds Łukasz. */
const plain = (text: string) =>
  text
    .toLowerCase()
    .normalize("NFKD")
    .replace(/[\u0300-\u036f]/g, "")
    .replace(/[øłđıßæœ]/g, (letter) => WRITTEN[letter] ?? letter);
const WRITTEN: Record<string, string> = {
  ø: "o",
  ł: "l",
  đ: "d",
  ı: "i",
  ß: "ss",
  æ: "ae",
  œ: "oe",
};

/** The same as the server's search: each word has to be somewhere in the name or the address. */
const isCalled = (one: Invitation, search: string) => {
  const name = plain(`${one.name ?? ""} ${one.address}`);
  return plain(search)
    .split(/\s+/)
    .every((word) => name.includes(word));
};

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
  const { customerOf } = useOrganization();
  return customerOf ? <CustomerPeople app={customerOf} list={List} /> : <List />;
}

const List = ({ said, invite, alone: theyAdd = words.alone }: Customer) => {
  const organization = useOrganization();
  const { open, show } = useOpen();
  const [typed, setTyped] = useState("");
  // Home leads here with them shown, after a restore.
  const [withLeft, setWithLeft] = useState(
    () => new URLSearchParams(window.location.search).get("ended") === "true",
  );
  const [all, setAll] = useState(false);
  const search = useSettled(typed.trim(), 200);
  const query = {
    ...(search === "" ? {} : { search }),
    ...(withLeft ? { ended: true } : {}),
  };
  const people = useList("/people", {}, query, PAGE);
  const waiting = useList("/invitations", {}, { state: "open" });
  const ranOut = useList("/invitations", {}, { state: "expired" });
  const notCome = useRead("/not-come/counts", {});

  const stateOfPerson = (person: Person): Row["state"] => {
    if (person.ended_at !== null) {
      const today = dayName(new Date(person.ended_at), new Date()) === time.today;
      return { tone: "plain", text: today ? words.leftToday : words.left };
    }
    if (person.leaving !== null) {
      const day = dayName(new Date(person.leaving.at), new Date());
      const when = day === time.today ? "today" : day;
      // One that is held has passed, and they stayed.
      return {
        tone: "plain",
        text: person.leaving.held ? words.wasToLeave(when) : words.leaves(when),
      };
    }
    return person.id === organization.caller.id ? { tone: "plain", text: words.you } : undefined;
  };

  // In the order of the server, which sorts all of them by name.
  const rowsOf = (persons: Person[]): Row[] => {
    // Two of the same name are told apart by their address, also where the line shows the name alone.
    const names = persons.map((one) => one.name);
    const twice = new Set(names.filter((name, at) => names.indexOf(name) !== at));
    // Where their name is taken out, what stands for their address says nothing.
    const address = (one: Person) => (one.name_removed_at === null ? one.address : undefined);
    return persons.map((person) => ({
      id: thingId("person", person.id),
      kind: "person",
      name: [person.name, twice.has(person.name) ? address(person) : undefined]
        .filter((part) => part !== undefined)
        .join(", "),
      meta: [
        address(person),
        said?.(person.id),
        ...person.groups.map((group) => group.title),
        ...person.roles.filter((role) => role !== "member").map((role) => shared.roles[role]),
      ]
        .filter((part) => part !== undefined)
        .join(" · "),
      state: stateOfPerson(person),
      gone: person.ended_at !== null,
    }));
  };

  const invitations =
    waiting.load.state === "ready" && ranOut.load.state === "ready"
      ? [...waiting.load.value, ...ranOut.load.value].filter((one) => isCalled(one, search))
      : [];
  const stillOpen = waiting.load.state === "ready" ? waiting.load.value.length : 0;
  /** Whether all that stands on the page has come once: later it changes as it is asked to. */
  const came = useRef(false);
  if ([people, waiting, ranOut, notCome].every((one) => one.load.state !== "loading"))
    came.current = true;
  const { load, total } = people;
  const brought = notCome.load.state === "ready" ? notCome.load.value.people : 0;
  const alone = search === "" && !withLeft && total === 1 && invitations.length === 0;
  // What the list holds now, in words. While it is being read, and when nobody fits, its name.
  const heading = () => {
    if (total === undefined || total === 0) return words.title;
    if (search !== "") return words.found(total);
    return withLeft ? words.countWithLeft(total) : words.count(total);
  };
  const shown = all ? invitations : invitations.slice(0, FEW);
  const beside = openPerson(open);
  const missing =
    beside !== undefined && load.state === "ready" && !load.value.some((one) => one.id === beside);

  const list = (extra: Person[]) => (
    <RuledList
      label={words.title}
      of={load.state === "ready" ? ready(rowsOf([...load.value, ...extra])) : load}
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
        <PageHead title={heading()}>
          {invite === undefined && organization.may("manage_people") && (
            <Button tone="main" onClick={() => show("new-person")}>
              {words.add}
            </Button>
          )}
        </PageHead>
        {!came.current && <span data-coming hidden />}
        {organization.may("manage_people") && invite}
        {alone && organization.may("manage_people") && <p>{theyAdd}</p>}
        {stillOpen > 0 && search === "" && <p>{words.waiting(waiting.total ?? stillOpen)}</p>}
        {brought > 0 && search === "" && (
          <p>
            {words.notCome(brought)}{" "}
            <button type="button" className="link-button" onClick={() => show("not-come")}>
              {words.seeNotCome}
            </button>
          </p>
        )}
        {!alone && <Field name="search" label={words.find} value={typed} onChange={setTyped} />}
        {!alone && organization.may("manage_people") && (
          <p>
            <button type="button" className="link-button" onClick={() => show("several-leaving")}>
              {words.several}
            </button>
          </p>
        )}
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
};

/**
 * Whoever is open beside the list stays in it, also when the search or their leaving would drop
 * them.
 */
const WithOpen = ({ id, children }: { id: string; children: (extra: Person[]) => ReactNode }) => {
  const person = useRead("/people/{person}", { person: id });
  return children(person.load.state === "ready" ? [person.load.value] : []);
};
