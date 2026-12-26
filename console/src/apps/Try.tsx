import { useEffect, useState } from "react";
import { useApi, useOrganization } from "../api/organization.ts";
import { useRead } from "../api/read.ts";
import { Line, Lines } from "../app/Lines.tsx";
import { Section } from "../app/Page.tsx";
import { buttonClass } from "../kit/Button.tsx";
import { Field } from "../kit/Form.tsx";
import { Loaded } from "../kit/Loaded.tsx";
import { Name } from "../kit/Name.tsx";
import { Steps } from "../kit/Steps.tsx";
import { ready } from "../lib/load.ts";
import { Explained, type Explanation, offers, stepsOf } from "./Explained.tsx";
import { words } from "./Try.words.ts";
import { isIn, type useWatch } from "./use-watch.ts";

interface Tried {
  id: string;
  title: string;
  /** Where it is opened. */
  address: string | undefined;
  /** Of an app that signs people in itself: its client id. */
  client: string | undefined;
}

/** A link to the test sign-in, which shows what the app would be told and tells it nothing. */
const TestLink = ({ app }: { app: Tried }) =>
  app.client === undefined ? null : (
    <p>
      <a href={`/oauth/try?client_id=${app.client}`} target="_blank" rel="noopener">
        {words.told(app.title)}
      </a>
    </p>
  );

type Watch = ReturnType<typeof useWatch>;

export const Try = ({
  app,
  watch,
  step,
  waits,
}: {
  app: Tried;
  /** For the reader's own next sign-in. */
  watch: Watch;
  /** Its number among the steps of a new app. */
  step?: number | undefined;
  /** Whether trying it is what there is to do now. */
  waits: boolean;
}) => {
  const organization = useOrganization();
  const title = step === undefined ? words.title : `${step}. ${words.title}`;
  // What happened is told from the log, which is not everybody's to read.
  if (!organization.may("read_audit_log")) {
    return (
      <Section title={title}>
        <TestLink app={app} />
      </Section>
    );
  }
  return (
    <Section title={title}>
      <Watched app={app} watch={watch} step={step} waits={waits} />
      <TestLink app={app} />
      <details className="quiet-details">
        <summary>{words.other}</summary>
        <Other app={app} />
      </details>
    </Section>
  );
};

const Watched = ({
  app,
  watch,
  step,
  waits,
}: {
  app: Tried;
  watch: Watch;
  step: number | undefined;
  waits: boolean;
}) => {
  const { caller } = useOrganization();
  const { watching, seen, start } = watch;
  const about = { app: app.title, self: seen?.person?.id === caller.id };
  const works = seen !== undefined && isIn(seen);
  const stopped = seen?.outcome === "stopped";
  // With a button that mends it there is one thing to press, and it is not this one.
  const mends = seen !== undefined && stopped && offers(seen);
  return (
    <div className="stack-tight">
      {!watching && (
        <p>{app.client === undefined ? words.howFront(app.title) : words.how(app.title)}</p>
      )}
      <div aria-live="polite" className="stack-tight">
        {watching && seen === undefined && (
          <Steps
            of={ready([{ id: "wait", state: "running" as const, text: words.waiting(app.title) }])}
          />
        )}
        {works && (
          <div className="stack-tight">
            <p className="works">{words.works}</p>
            <Steps of={ready(stepsOf(seen, about))} />
          </div>
        )}
        {seen !== undefined && !works && stopped && (
          <Explained of={seen} onMended={start} first={step !== undefined} />
        )}
        {seen !== undefined && !works && !stopped && <Steps of={ready(stepsOf(seen, about))} />}
      </div>
      {app.address !== undefined && !works && !mends && (
        <div className="buttons">
          <a
            className={buttonClass(waits && !watching ? "go" : "main")}
            href={app.address}
            target="_blank"
            rel="noopener"
            onClick={start}
          >
            {watching ? words.again(app.title) : words.open(app.title)}
          </a>
        </div>
      )}
    </div>
  );
};

const PAUSE = 200;

/** What somebody else would meet if they opened it now. */
const Other = ({ app }: { app: Tried }) => {
  const [typed, setTyped] = useState("");
  const [asked, setAsked] = useState("");
  const [answer, setAnswer] = useState<Explanation>();
  const api = useApi();
  useEffect(() => {
    const timer = setTimeout(() => setAsked(typed.trim()), PAUSE);
    return () => clearTimeout(timer);
  }, [typed]);
  return (
    <div className="stack-tight">
      <Field
        name="who"
        label={words.find}
        help={words.otherHelp}
        value={typed}
        onChange={(value) => {
          setTyped(value);
          setAnswer(undefined);
        }}
      />
      {answer !== undefined ? (
        <Explained of={answer} />
      ) : (
        asked !== "" &&
        typed.trim() !== "" && (
          <Found
            search={asked}
            check={async (person) => {
              const { value } = await api.get("/explanation", {}, { person, app: app.id });
              setAnswer(value);
            }}
          />
        )
      )}
    </div>
  );
};

const Found = ({ search, check }: { search: string; check: (person: string) => unknown }) => {
  const { load } = useRead("/people", {}, { search, limit: 6 });
  return (
    <Loaded of={load} what={words.found} rows={1}>
      {({ items }) =>
        items.length === 0 ? (
          <p role="status">{words.nobody}</p>
        ) : (
          <Lines label={words.found}>
            {items.map((person) => (
              <Line
                key={person.id}
                act={{
                  label: words.check,
                  busyLabel: words.checking,
                  action: () => check(person.id),
                }}
              >
                <Name kind="person" name={person.name} />{" "}
                <span className="soft">{person.address}</span>
              </Line>
            ))}
          </Lines>
        )
      }
    </Loaded>
  );
};
