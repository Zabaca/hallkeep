import { useRef, useState } from "react";
import type { Answer } from "../api/client.ts";
import { useApi } from "../api/organization.ts";
import { type ReadList, readAgain, useList, useRead } from "../api/read.ts";
import { Lines } from "../app/Lines.tsx";
import { Handle, Section, Thing } from "../app/Page.tsx";
import { ActionButton, Button } from "../kit/Button.tsx";
import { Checks } from "../kit/Form.tsx";
import { Loaded } from "../kit/Loaded.tsx";
import { moveFocus } from "../lib/focus.ts";
import type { Load } from "../lib/load.ts";
import { More } from "../log/Happened.tsx";
import { onDay, until } from "./moment.ts";
import { words } from "./NotCome.words.ts";
import "./people.css";

type Counts = Answer<"get", "/not-come/counts">;
type Waits = Answer<"get", "/not-come">["items"][number];
type Written = Answer<"post", "/not-come/letters">;

const PAGE = 100;

/** After "until". */
const day = (at: string) => onDay(at).replace(/^on /, "");
const items = (load: Load<Waits[]>) => (load.state === "ready" ? load.value : []);

/** Whoever a move from another login brought and who has not come, and a letter to several of them. */
export default function NotCome() {
  const counts = useRead("/not-come/counts", {});
  return (
    <Thing of={counts.load} kind={words.kind} title={(it) => words.title(it.people)}>
      {(it) => (it.people === 0 ? <p>{words.none}</p> : <Who counts={it} />)}
    </Thing>
  );
}

const Who = ({ counts }: { counts: Counts }) => {
  // Those who need a letter stand first.
  const need = useList("/not-come", {}, { needs_letter: true }, PAGE);
  const others = useList("/not-come", {}, { needs_letter: false }, PAGE);
  const owners = counts.owners_who_wait ?? [];
  return (
    <>
      <div className="stack-tight">
        <p>{words.what}</p>
        {counts.first_password_ends_at !== null && (
          <p>{words.ends(onDay(counts.first_password_ends_at))}</p>
        )}
        {counts.need_letter > 0 && <p>{words.needLetter(counts.need_letter)}</p>}
      </div>
      {owners.length > 0 && (
        <Section title={words.owners.title}>
          <p>{words.owners.detail}</p>
          <Lines label={words.owners.title}>
            {owners.map((one) => (
              <li key={one.address} className="outcome">
                <p>
                  <b>{one.name}</b> <span className="soft">{one.address}</span>
                </p>
              </li>
            ))}
          </Lines>
        </Section>
      )}
      <Loaded of={need.load} what={words.all}>
        {() => (
          <Loaded of={others.load} what={words.all}>
            {() =>
              counts.letters === null ? (
                <All need={need} others={others} />
              ) : (
                <Write letters={counts.letters} need={need} others={others} />
              )
            }
          </Loaded>
        )}
      </Loaded>
      <p className="soft">{words.mistake}</p>
    </>
  );
};

/** The next of a list, which goes by name. */
const Next = ({ of }: { of: ReadList<Waits> }) => (
  <More of={of} label={words.next(Math.min(PAGE, (of.total ?? 0) - items(of.load).length))} />
);

/** For whoever may only read. */
const All = ({ need, others }: { need: ReadList<Waits>; others: ReadList<Waits> }) => (
  <Section title={words.all}>
    <Those label={words.all} who={[...items(need.load), ...items(others.load)]} />
    <Next of={need} />
    <Next of={others} />
  </Section>
);

const Those = ({ label, who }: { label: string; who: Waits[] }) => (
  <Lines label={label}>
    {who.map((one) => (
      <li key={one.id} className="outcome">
        <p>
          <Handle kind="person" id={one.id} name={one.name} />
        </p>
        <p className="soft">
          {one.address},{" "}
          {one.password_until === null ? words.byLetter : words.until(day(one.password_until))}
        </p>
        {one.recovery !== null && <p>{words.under.until(until(one.recovery.until))}</p>}
      </li>
    ))}
  </Lines>
);

const Write = ({
  letters,
  need,
  others,
}: {
  letters: NonNullable<Counts["letters"]>;
  need: ReadList<Waits>;
  others: ReadList<Waits>;
}) => {
  const api = useApi();
  const mail = useRead("/mail", {});
  const [chosen, setChosen] = useState<readonly string[]>();
  const [written, setWritten] = useState<Written>();

  const all = [...items(need.load), ...items(others.load)];
  const free = (one: Waits) => one.can_be_written_to && one.recovery === null;
  const needy = items(need.load).filter(free);
  const able = items(others.load).filter(free);
  const under = all.filter((one) => one.recovery !== null);
  const roles = all.filter((one) => !one.can_be_written_to && one.recovery === null);
  // Whoever needs one is marked to begin with, as many as can be written to at once.
  const wanted = new Set(chosen ?? needy.slice(0, letters.at_once).map((one) => one.id));
  // In the order of the list, which is the order in which they go.
  const marked = [...needy, ...able].map((one) => one.id).filter((id) => wanted.has(id));
  const full = marked.length > letters.at_once;
  const noMail = mail.load.state === "ready" && mail.load.value.through === "nothing";

  const option = (one: Waits) => ({
    id: one.id,
    label: one.name,
    note:
      one.password_until === null
        ? one.address
        : `${one.address}, ${words.until(day(one.password_until))}`,
  });
  const mark = (among: Waits[]) => (now: string[]) => {
    const here = new Set(among.map((one) => one.id));
    setChosen([...marked.filter((id) => !here.has(id)), ...now]);
  };

  return (
    <>
      {written !== undefined ? (
        <Came
          written={written}
          again={() => {
            setWritten(undefined);
            setChosen(undefined);
          }}
        />
      ) : noMail ? (
        <p>{words.write.noMail}</p>
      ) : needy.length + able.length > 0 || need.more !== undefined || others.more !== undefined ? (
        <Section title={words.write.title}>
          <p>{words.write.detail}</p>
          {needy.length === 0 && need.more !== undefined && <p>{words.write.allWritten}</p>}
          {needy.length > 0 && (
            <Checks
              name="need"
              legend={words.write.needs}
              under
              options={needy.map(option)}
              value={marked}
              onChange={(now) =>
                mark(needy)(now.filter((id) => needy.some((one) => one.id === id)))
              }
            />
          )}
          <Next of={need} />
          {(able.length > 0 || others.more !== undefined) && (
            <details className="more">
              <summary>{words.write.password(others.total ?? able.length)}</summary>
              <Checks
                name="password"
                legend={words.write.works}
                help={words.write.worksHelp}
                under
                options={able.map(option)}
                value={marked}
                onChange={(now) =>
                  mark(able)(now.filter((id) => able.some((one) => one.id === id)))
                }
              />
              <Next of={others} />
            </details>
          )}
          <p role="status">
            {full
              ? words.write.marked(letters.at_once)
              : letters.left > 0 && marked.length > letters.left
                ? words.write.over(letters.left, marked.length)
                : words.write.left(letters.left)}
          </p>
          {letters.left > 0 && marked.length > 0 && !full && (
            <ActionButton
              tone="main"
              label={words.write.send(Math.min(marked.length, letters.left))}
              busyLabel={words.write.sending}
              action={async () => {
                const { value } = await api.post("/not-come/letters", {}, { people: marked });
                setWritten(value);
                readAgain();
              }}
            />
          )}
        </Section>
      ) : null}
      {under.length > 0 && (
        <Section title={words.under.title}>
          <p>{words.under.detail}</p>
          <Those label={words.under.title} who={under} />
        </Section>
      )}
      {roles.length > 0 && (
        <Section title={words.roles.title}>
          <p>{words.roles.detail}</p>
          <Those label={words.roles.title} who={roles} />
        </Section>
      )}
    </>
  );
};

/** What came of it: how many go, and who got none, with why. */
const Came = ({ written, again }: { written: Written; again: () => void }) => {
  const focused = useRef(false);
  return (
    <div className="stack-tight">
      <h2
        tabIndex={-1}
        // The button that was pressed is gone, so the focus goes to what came of it.
        ref={(element) => {
          if (element === null || focused.current) return;
          focused.current = true;
          moveFocus(element);
        }}
      >
        {words.written.sent(written.sent.length)}
      </h2>
      {written.not_sent.length > 0 && (
        <>
          <p>
            <b>{words.written.not(written.not_sent.length)}</b>
          </p>
          <Lines label={words.written.not(written.not_sent.length)}>
            {written.not_sent.map((one) => (
              <li key={one.id} className="outcome">
                <p>
                  <b>{one.name ?? words.written.unknown}</b>
                </p>
                <p>{one.why}</p>
              </li>
            ))}
          </Lines>
        </>
      )}
      <div className="buttons">
        <Button onClick={again}>{words.written.more}</Button>
      </div>
    </div>
  );
};
