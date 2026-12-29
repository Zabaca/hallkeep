import { type ReactNode, useEffect, useRef, useState } from "react";
import type { Answer } from "../api/client.ts";
import { useApi, useOrganization } from "../api/organization.ts";
import { readAgain, useRead } from "../api/read.ts";
import { Lines } from "../app/Lines.tsx";
import { Section } from "../app/Page.tsx";
import { ActionButton, Button } from "../kit/Button.tsx";
import { Loaded } from "../kit/Loaded.tsx";
import "../kit/Waiting.css";
import { moveFocus } from "../lib/focus.ts";
import { dayName } from "../lib/time.ts";
import { moment } from "./moment.ts";
import { words } from "./NameOut.words.ts";
import { words as shared } from "./shared.words.ts";

type Person = Answer<"get", "/people/{person}">;

/** How long somebody has been gone before their name can be taken out. */
const AFTER = 30 * 24 * 60 * 60 * 1000;

/** For somebody who asks for their data to be gone: an owner takes out their name and address, for good. */
export const NameOut = ({ person }: { person: Person }) => {
  const organization = useOrganization();
  const [asks, setAsks] = useState(false);
  const [now] = useState(() => Date.now());
  if (person.name_removed_at !== null) return <Taken at={person.name_removed_at} />;
  if (organization.role !== "owner" || person.ended_at === null) return null;
  const from = Date.parse(person.ended_at) + AFTER;
  if (now < from) {
    return <p className="soft">{words.from(dayName(new Date(from), new Date(now)))}</p>;
  }
  if (asks) return <Question person={person} no={() => setAsks(false)} />;
  return (
    <Section title={words.title}>
      <p>{words.for}</p>
      <div className="buttons">
        <Button onClick={() => setAsks(true)}>{words.open(person.name)}</Button>
      </div>
    </Section>
  );
};

/** It takes the place of the button that had the focus, or of the question. */
const useFocused = <E extends HTMLElement>() => {
  const at = useRef<E>(null);
  useEffect(() => {
    moveFocus(at.current);
  }, []);
  return at;
};

const Taken = ({ at }: { at: string }) => {
  const line = useRef<HTMLParagraphElement>(null);
  useEffect(() => {
    if (document.activeElement === document.body) moveFocus(line.current, { preventScroll: true });
  }, []);
  return (
    <p ref={line} tabIndex={-1}>
      {words.taken(moment(at))}
    </p>
  );
};

const Line = ({ children }: { children: ReactNode }) => (
  <li className="outcome">
    <p>{children}</p>
  </li>
);

/** All that it does is said before the yes, and which apps go on knowing them. */
const Question = ({ person, no }: { person: Person; no: () => void }) => {
  const api = useApi();
  const organization = useOrganization();
  const top = useFocused<HTMLHeadingElement>();
  const kept = useRead("/people/{person}/name", { person: person.id });

  const remove = async () => {
    await api.remove("/people/{person}/name", { person: person.id });
    await readAgain();
  };

  return (
    <div className="waiting ask">
      <h2 ref={top} tabIndex={-1}>
        {words.ask(person.name)}
      </h2>
      <Loaded of={kept.load} what={words.reading}>
        {({ apps, elsewhere }) => {
          const stays = apps.length > 0 || elsewhere !== null;
          return (
            <>
              <Lines label={words.title}>
                <Line>{words.says(organization.title)}</Line>
                <Line>{words.kept}</Line>
                {apps.map(({ app, names, given_id }) => (
                  <li key={app.id} className="outcome">
                    <p>
                      {names.length === 0
                        ? words.print(app.title)
                        : words.knows(app.title, shared.list(names))}
                    </p>
                    {given_id && (
                      <p className="soft">
                        {words.take(app.title)}{" "}
                        <code>{`hallkeep saml take-id ${app.name} --person ${person.id}`}</code>
                      </p>
                    )}
                  </li>
                ))}
                {elsewhere !== null && <Line>{words.elsewhere(elsewhere)}</Line>}
                {stays && <Line>{words.stays}</Line>}
                <Line>{words.ids}</Line>
                <Line>{words.own}</Line>
                <Line>{words.waits}</Line>
                <Line>{words.typed}</Line>
              </Lines>
              <p>
                <b>{words.forGood}</b>
              </p>
              <ActionButton
                tone="main"
                label={words.yes(person.name)}
                busyLabel={words.busy}
                action={remove}
              >
                <Button onClick={no}>{words.no}</Button>
              </ActionButton>
            </>
          );
        }}
      </Loaded>
    </div>
  );
};
