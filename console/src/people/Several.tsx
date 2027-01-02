import { useEffect, useRef, useState } from "react";
import type { Answer } from "../api/client.ts";
import { useApi, useOrganization } from "../api/organization.ts";
import { readAgain, useList } from "../api/read.ts";
import { thingId } from "../app/areas.ts";
import { Lines } from "../app/Lines.tsx";
import { Section } from "../app/Page.tsx";
import { Choice } from "../apps/Choice.tsx";
import { useOpen } from "../frame/use-open.ts";
import { ActionButton, Button } from "../kit/Button.tsx";
import { Field, Form } from "../kit/Form.tsx";
import { Loaded } from "../kit/Loaded.tsx";
import "../kit/Waiting.css";
import { moveFocus } from "../lib/focus.ts";
import { ProblemError } from "../lib/problem.ts";
import { useSettled } from "../lib/use-settled.ts";
import { More } from "../log/Happened.tsx";
import { type Departure, keepOnly } from "./departure.ts";
import { endingOf, filesOf, leavesByHand, loginsOf, momentOf } from "./ending.ts";
import { words as leaving } from "./Leaving.words.ts";
import { unreadOf } from "./Left.words.ts";
import { moment } from "./moment.ts";
import { inReach } from "./roles.ts";
import { words } from "./Several.words.ts";
import { words as shared } from "./shared.words.ts";
import "./people.css";

type Person = Answer<"get", "/people">["items"][number];

/** As many as Hallkeep takes in one go. */
const MOST = 50;
/** How many are asked about at a time. */
const AT_ONCE = 5;

/** One of those who were named: what would end for them, or why they cannot be ended. */
type Looked = { person: Person } & ({ report: Departure } | { refused: string });

/** What came of it. */
type Done =
  | { kind: "ended"; people: { id: string; name: string }[]; unwritten: number }
  | { kind: "dated"; people: { id: string; name: string }[]; at: string };

const inParts = async <T, R>(all: T[], each: (one: T) => Promise<R>): Promise<R[]> => {
  const done: R[] = [];
  for (let at = 0; at < all.length; at += AT_ONCE)
    done.push(...(await Promise.all(all.slice(at, at + AT_ONCE).map(each))));
  return done;
};

const wrong = (title: string) =>
  new ProblemError({ code: "value_wrong", title, detail: "", field: "paste" });

/** Several leave at once: who, what ends for each, and then all of them or none. */
export default function Several() {
  const [ticked, setTicked] = useState<Person[]>([]);
  const [pasted, setPasted] = useState("");
  const [looked, setLooked] = useState<Looked[]>();
  const [done, setDone] = useState<Done>();

  if (done !== undefined) return <Gone done={done} />;
  if (looked !== undefined) {
    return (
      <What
        looked={looked}
        onBack={() => setLooked(undefined)}
        onKeep={(kept) => {
          // What was pasted is in those who stay ticked now.
          setTicked(kept.map((one) => one.person));
          setPasted("");
          setLooked(kept);
        }}
        onDone={setDone}
      />
    );
  }
  return (
    <Who
      ticked={ticked}
      setTicked={setTicked}
      pasted={pasted}
      setPasted={setPasted}
      onSee={setLooked}
    />
  );
}

const Who = ({
  ticked,
  setTicked,
  pasted,
  setPasted,
  onSee,
}: {
  ticked: Person[];
  setTicked: (all: Person[]) => void;
  pasted: string;
  setPasted: (text: string) => void;
  onSee: (looked: Looked[]) => void;
}) => {
  const api = useApi();
  const organization = useOrganization();
  const [typed, setTyped] = useState("");
  const search = useSettled(typed.trim(), 200);
  const people = useList("/people", {}, search === "" ? {} : { search }, MOST);
  const me = organization.caller.id;

  const see = async () => {
    const addresses = pasted.split(/[\s,;]+/).filter((one) => one !== "");
    const odd = addresses.filter((one) => !one.includes("@"));
    if (odd.length > 0) throw wrong(words.notAddresses(shared.list(odd)));
    const found = await inParts(addresses, async (address) => {
      const { value } = await api.get("/people", {}, { address, limit: 2 });
      return { address, all: value.items };
    });
    const missing = found.filter((one) => one.all.length === 0).map((one) => one.address);
    if (missing.length > 0) throw wrong(words.missing(shared.list(missing)));
    const unclear = found.filter((one) => one.all.length > 1).map((one) => one.address);
    if (unclear.length > 0) throw wrong(words.unclear(shared.list(unclear)));
    const named = [...ticked, ...found.flatMap((one) => one.all)];
    const each = [...new Map(named.map((person) => [person.id, person])).values()];
    if (each.length === 0) throw wrong(words.none);
    if (each.length > MOST) throw wrong(words.tooMany(each.length, MOST));
    const looked = await inParts(each, async (person): Promise<Looked> => {
      if (person.id === me) return { person, refused: words.self };
      if (!inReach(organization.role, person.roles)) return { person, refused: words.above };
      try {
        const { value } = await api.get(
          "/people/{person}/departure",
          { person: person.id },
          { before: true },
        );
        return { person, report: value };
      } catch (thrown) {
        if (!(thrown instanceof ProblemError)) throw thrown;
        return { person, refused: thrown.problem.detail || thrown.problem.title };
      }
    });
    onSee(looked);
  };

  const names = shared.list(ticked.map((person) => person.name));
  return (
    <div className="stack">
      <header>
        <p className="soft">{words.kind}</p>
        <h1>{words.title}</h1>
        <p className="soft">{words.intro(MOST)}</p>
      </header>
      <div className="stack-tight">
        <Field name="find" label={words.find} value={typed} onChange={setTyped} />
        <Loaded of={people.load} what={words.listed}>
          {(all) => {
            const others = all.filter((person) => person.id !== me && person.ended_at === null);
            if (others.length === 0) return <p className="soft">{words.nobody}</p>;
            return (
              <fieldset className="field">
                <legend className="visually-hidden">{words.listed}</legend>
                {others.map((person) => {
                  const reach = inReach(organization.role, person.roles);
                  const is = ticked.some((one) => one.id === person.id);
                  return (
                    <label key={person.id} className="check">
                      <input
                        type="checkbox"
                        checked={is}
                        disabled={!reach}
                        onChange={(event) =>
                          setTicked(
                            event.target.checked
                              ? [...ticked, person]
                              : ticked.filter((one) => one.id !== person.id),
                          )
                        }
                      />
                      <span>
                        {person.name} <span className="soft">{person.address}</span>
                        {!reach && <span className="soft"> {words.above}</span>}
                      </span>
                    </label>
                  );
                })}
              </fieldset>
            );
          }}
        </Loaded>
        <More of={people} />
        {ticked.length > 0 && <p aria-live="polite">{words.ticked(ticked.length, names)}</p>}
      </div>
      <Form label={words.title} submit={{ label: words.see, busyLabel: words.seeing, action: see }}>
        <Field
          name="paste"
          label={words.paste}
          help={words.pasteHelp}
          value={pasted}
          onChange={setPasted}
          multiline
        />
      </Form>
    </div>
  );
};

const What = ({
  looked,
  onBack,
  onKeep,
  onDone,
}: {
  looked: Looked[];
  onBack: () => void;
  onKeep: (looked: Looked[]) => void;
  onDone: (done: Done) => void;
}) => {
  const api = useApi();
  const organization = useOrganization();
  const [when, setWhen] = useState<"now" | "on">("now");
  const [day, setDay] = useState("");
  const [clock, setClock] = useState("18:00");
  const refused = looked.flatMap((one) =>
    "refused" in one ? [{ person: one.person, why: one.refused }] : [],
  );
  const able = looked.flatMap((one) =>
    "report" in one ? [{ person: one.person, report: one.report }] : [],
  );

  if (refused.length > 0) {
    return (
      <div className="stack">
        <header>
          <p className="soft">{words.kind}</p>
          <h1>{words.refused.title(refused.length)}</h1>
          <p>{words.refused.detail}</p>
        </header>
        <Lines label={words.refused.title(refused.length)}>
          {refused.map(({ person, why }) => (
            <li key={person.id} className="outcome">
              <p>
                <b>{person.name}</b> <span className="soft">{person.address}</span>
              </p>
              <p>{why}</p>
            </li>
          ))}
        </Lines>
        <div className="buttons">
          {able.length > 0 && (
            <Button tone="main" onClick={() => onKeep(looked.filter((one) => "report" in one))}>
              {words.refused.leaveOut}
            </Button>
          )}
          <Button onClick={onBack}>{words.back}</Button>
        </div>
      </div>
    );
  }

  const ids = able.map((one) => one.person.id);
  const names = able.map((one) => ({ id: one.person.id, name: one.person.name }));
  const later = when === "on";
  const all = able.map(({ person, report }) => ({
    person,
    report,
    ...endingOf(report, organization.title, leaving.them.once),
  }));
  const agents = [...new Set(all.flatMap((one) => one.agents))];
  const files = (inEffect: boolean) => [
    ...new Set(all.flatMap((one) => filesOf(one.report, inEffect))),
  ];
  const unknown = [...new Set(all.flatMap((one) => one.report.files_unknown))];
  const logins = (byThem: boolean) => [
    ...new Set(all.flatMap((one) => loginsOf(one.report, byThem))),
  ];
  const byHand = all.some((one) => leavesByHand(one.report));
  const title =
    able.length === 1 ? words.endsOne(able[0]?.person.name ?? "") : words.ends(able.length);

  const end = async () => {
    const { value } = await api.post("/departures", {}, { people: ids });
    // Not written down: this answer is all that there will ever be.
    const only = value.departures.filter((one) => one.kept_until === null);
    for (const one of only) keepOnly(organization, one);
    onDone({ kind: "ended", people: names, unwritten: only.length });
    readAgain();
  };

  const setDate = async () => {
    const missing = (field: string, said: string) =>
      new ProblemError({ code: "value_missing", title: said, detail: "", field });
    if (day === "") throw missing("at", leaving.noDay);
    if (clock === "") throw missing("time", leaving.noClock);
    const at = momentOf(day, clock);
    await api.put("/leaving", {}, { people: ids, at });
    onDone({ kind: "dated", people: names, at });
    readAgain();
  };

  return (
    <div className="stack">
      <header>
        <p className="soft">{words.kind}</p>
        <h1>{title}</h1>
      </header>
      <Choice
        name="when"
        legend={leaving.when}
        options={[
          { id: "now", label: leaving.now },
          { id: "on", label: leaving.on },
        ]}
        value={when}
        onChange={setWhen}
        note={later ? leaving.them.until : undefined}
      />
      <Lines label={title}>
        {all.map(({ person, report, lines, counts }) => {
          const unread = unreadOf(report);
          return (
            <li key={person.id} className="outcome">
              <p>
                <b>{person.name}</b> <span className="soft">{person.address}</span>
              </p>
              {later && person.leaving !== null && (
                <p>{words.hasDate(moment(person.leaving.at))}</p>
              )}
              <details className="more">
                <summary>{leaving.summary(leaving.them.first, counts, later)}</summary>
                <Lines label={person.name}>
                  {lines.map((line) => (
                    <li key={line} className="outcome">
                      <p>{line}</p>
                    </li>
                  ))}
                </Lines>
              </details>
              {unread !== undefined && (
                <p>
                  <b>{unread}</b>
                </p>
              )}
            </li>
          );
        })}
      </Lines>
      <p className="soft">{later ? leaving.them.today : leaving.them.once.stays}</p>
      {(byHand ||
        agents.length > 0 ||
        logins(true).length + logins(false).length > 0 ||
        files(true).length + files(false).length > 0 ||
        unknown.length > 0) && (
        <Section title={leaving.them.hand.title}>
          {byHand && <p>{leaving.them.hand.accounts}</p>}
          {agents.length > 0 && <p>{leaving.them.hand.keys(shared.list(agents))}</p>}
          {logins(true).length > 0 && <p>{leaving.them.hand.logins(shared.list(logins(true)))}</p>}
          {logins(false).length > 0 && (
            <p>{leaving.them.hand.loginsUnknown(shared.list(logins(false)))}</p>
          )}
          {files(true).length > 0 && <p>{leaving.them.hand.files(shared.list(files(true)))}</p>}
          {files(false).length > 0 && <p>{leaving.them.hand.planned(shared.list(files(false)))}</p>}
          {unknown.length > 0 && <p>{leaving.them.hand.unknown(shared.list(unknown))}</p>}
        </Section>
      )}
      <div className="waiting ask">
        <h2>{later ? words.askOn(able.length) : words.askNow(able.length)}</h2>
        {later ? (
          <Form
            label={words.askOn(able.length)}
            submit={{ label: words.set(able.length), busyLabel: leaving.setting, action: setDate }}
            aside={<Button onClick={onBack}>{leaving.no}</Button>}
          >
            <Field name="at" label={leaving.day} type="date" value={day} onChange={setDay} />
            <Field
              name="time"
              label={leaving.clock}
              type="time"
              value={clock}
              onChange={setClock}
              help={leaving.zone(Intl.DateTimeFormat().resolvedOptions().timeZone)}
            />
          </Form>
        ) : (
          <ActionButton
            tone="main"
            label={words.yesNow(able.length)}
            busyLabel={leaving.busy}
            action={end}
          >
            <Button onClick={onBack}>{leaving.no}</Button>
          </ActionButton>
        )}
      </div>
    </div>
  );
};

const Gone = ({ done }: { done: Done }) => {
  const { show } = useOpen();
  // It takes the place of the question, and of the button that had the focus.
  const heading = useRef<HTMLHeadingElement>(null);
  useEffect(() => moveFocus(heading.current), []);
  const title =
    done.kind === "ended"
      ? words.done.out(done.people.length)
      : words.done.leave(done.people.length, moment(done.at));
  return (
    <div className="stack">
      <header>
        <p className="soft">{words.kind}</p>
        <h1 tabIndex={-1} ref={heading}>
          {title}
        </h1>
      </header>
      {done.kind === "ended" ? <p>{words.done.left}</p> : <p>{words.done.until}</p>}
      {done.kind === "ended" && done.unwritten > 0 && (
        <p>
          <b>{words.done.only(done.unwritten)}</b>
        </p>
      )}
      <Lines label={title}>
        {done.people.map((person) => (
          <li key={person.id} className="outcome">
            <p>
              <button
                type="button"
                className="link-button"
                onClick={() => show(thingId("person", person.id))}
              >
                {done.kind === "ended"
                  ? words.done.report(person.name)
                  : words.done.page(person.name)}
              </button>
            </p>
          </li>
        ))}
      </Lines>
    </div>
  );
};
