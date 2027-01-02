import { type ReactNode, useRef, useState } from "react";
import type { Answer } from "../api/client.ts";
import { useApi } from "../api/organization.ts";
import { readAgain, useAll, useRead } from "../api/read.ts";
import { Lines } from "../app/Lines.tsx";
import { Handle, Section, Thing } from "../app/Page.tsx";
import { ActionButton, Button } from "../kit/Button.tsx";
import { Checks } from "../kit/Form.tsx";
import { Loaded } from "../kit/Loaded.tsx";
import { moveFocus } from "../lib/focus.ts";
import { onDay, until } from "./moment.ts";
import { words } from "./NotCome.words.ts";
import "./people.css";

type Counts = Answer<"get", "/not-come/counts">;
type Waits = Answer<"get", "/not-come">["items"][number];
type Written = Answer<"post", "/not-come/letters">;

/** How many of a list are shown at a time. */
const PAGE = 100;

/** After "until". */
const day = (at: string) => onDay(at).replace(/^on /, "");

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
  // All of them: who was written to and who still waits can only be said when each was looked at.
  const { load } = useAll("/not-come", {});
  const owners = counts.owners_who_wait ?? [];
  const written =
    load.state === "ready" ? load.value.filter((one) => one.recovery !== null).length : 0;
  return (
    <>
      <div className="stack-tight">
        <p>{words.what}</p>
        {counts.first_password_ends_at !== null && (
          <p>{words.ends(onDay(counts.first_password_ends_at))}</p>
        )}
        {counts.need_letter > 0 && <p>{words.needLetter(counts.need_letter)}</p>}
        {written > 0 && load.state === "ready" && (
          <p>{words.under.count(written, load.value.length - written)}</p>
        )}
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
      <Loaded of={load} what={words.all}>
        {(all) => {
          // By name, and those who need a letter stand first.
          const need = all.filter((one) => one.password_until === null);
          const who = [...need, ...all.filter((one) => one.password_until !== null)];
          return counts.letters === null ? (
            <Section title={words.all}>
              <Paged of={who}>{(shown) => <Those label={words.all} who={shown} />}</Paged>
            </Section>
          ) : (
            <Write letters={counts.letters} all={who} />
          );
        }}
      </Loaded>
      <p className="soft">{words.mistake}</p>
    </>
  );
};

/** So many of them at a time, with a way to the next. */
const Paged = ({ of, children }: { of: Waits[]; children: (shown: Waits[]) => ReactNode }) => {
  const [pages, setPages] = useState(1);
  const left = of.length - pages * PAGE;
  return (
    <>
      {children(of.slice(0, pages * PAGE))}
      {left > 0 && (
        <div className="buttons">
          <Button onClick={() => setPages(pages + 1)}>{words.next(Math.min(PAGE, left))}</Button>
        </div>
      )}
    </>
  );
};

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

const Write = ({ letters, all }: { letters: NonNullable<Counts["letters"]>; all: Waits[] }) => {
  const api = useApi();
  const mail = useRead("/mail", {});
  const [chosen, setChosen] = useState<readonly string[]>();
  const [written, setWritten] = useState<Written>();

  const free = (one: Waits) => one.can_be_written_to && one.recovery === null;
  // Whoever was written to stands apart, so those who were not come first.
  const needy = all.filter((one) => one.password_until === null && free(one));
  const able = all.filter((one) => one.password_until !== null && free(one));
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
      ) : needy.length + able.length > 0 ? (
        <Section title={words.write.title}>
          <p>{words.write.detail}</p>
          <div className="buttons">
            <Button onClick={() => setChosen([])}>{words.write.none}</Button>
          </div>
          {needy.length > 0 && (
            <Paged of={needy}>
              {(shown) => (
                <Checks
                  name="need"
                  legend={words.write.needs}
                  under
                  options={shown.map(option)}
                  value={marked}
                  onChange={(now) =>
                    mark(shown)(now.filter((id) => shown.some((one) => one.id === id)))
                  }
                />
              )}
            </Paged>
          )}
          {able.length > 0 && (
            <details className="more">
              <summary>{words.write.password(able.length)}</summary>
              <Paged of={able}>
                {(shown) => (
                  <Checks
                    name="password"
                    legend={words.write.works}
                    help={words.write.worksHelp}
                    under
                    options={shown.map(option)}
                    value={marked}
                    onChange={(now) =>
                      mark(shown)(now.filter((id) => shown.some((one) => one.id === id)))
                    }
                  />
                )}
              </Paged>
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
          <Paged of={under}>{(shown) => <Those label={words.under.title} who={shown} />}</Paged>
        </Section>
      )}
      {roles.length > 0 && (
        <Section title={words.roles.title}>
          <p>{words.roles.detail}</p>
          <Paged of={roles}>{(shown) => <Those label={words.roles.title} who={shown} />}</Paged>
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
