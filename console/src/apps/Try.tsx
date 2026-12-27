import { useEffect, useState } from "react";
import { useApi, useOrganization } from "../api/organization.ts";
import { useRead } from "../api/read.ts";
import { Line, Lines } from "../app/Lines.tsx";
import { Field } from "../kit/Form.tsx";
import { Loaded } from "../kit/Loaded.tsx";
import { Name } from "../kit/Name.tsx";
import { Steps } from "../kit/Steps.tsx";
import { ready } from "../lib/load.ts";
import { Explained, type Explanation, stepsOf } from "./Explained.tsx";
import { Open } from "./Open.tsx";
import { words } from "./Try.words.ts";
import type { useWatch } from "./use-watch.ts";

interface Tried {
  id: string;
  title: string;
  /** Where it is opened. */
  address: string | undefined;
  /** Of an app that signs people in itself: its client id. */
  client: string | undefined;
  /** Whether anyone has ever got in. */
  proven: boolean;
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

/** Opening the app to sign in, what it would be told, and what others would meet. */
export const Try = ({
  app,
  watch,
  onOpen,
  waits,
}: {
  app: Tried;
  /** For the reader's own next sign-in. */
  watch: Watch;
  /** When they press the button that opens the app. */
  onOpen: () => Promise<void>;
  /** Whether trying it is what there is to do now. */
  waits: boolean;
}) => {
  const organization = useOrganization();
  // What happened is told from the log, which is not everybody's to read.
  if (!organization.may("read_audit_log")) return <TestLink app={app} />;
  return (
    <>
      <Now app={app} watch={watch} onOpen={onOpen} waits={waits} />
      <TestLink app={app} />
      <details className="quiet-details">
        <summary>{words.other}</summary>
        <Other app={app} />
      </details>
    </>
  );
};

const Now = ({
  app,
  watch,
  onOpen,
  waits,
}: {
  app: Tried;
  watch: Watch;
  onOpen: () => Promise<void>;
  waits: boolean;
}) => {
  const { caller } = useOrganization();
  const { seen } = watch;
  const watching = watch.watching && watch.gotIn === undefined;
  const about = { app: app.title, self: seen?.person?.id === caller.id };
  return (
    <div className="stack-tight">
      {!watching && (
        <p>{app.client === undefined ? words.howFront(app.title) : words.how(app.title)}</p>
      )}
      <div aria-live="polite">
        {watching && seen === undefined && (
          <Steps
            of={ready([{ id: "wait", state: "running" as const, text: words.waiting(app.title) }])}
          />
        )}
        {seen !== undefined && <Steps of={ready(stepsOf(seen, about))} />}
      </div>
      <Open
        address={app.address}
        label={watching ? words.again(app.title) : words.open(app.title)}
        waits={waits && !watching}
        unnoted={watch.unnoted}
        onPress={onOpen}
      />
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
        // Said before it is asked, so that a yes is not taken for more than it is.
        help={app.proven ? words.otherHelp : `${words.otherHelp} ${words.unproven(app.title)}`}
        value={typed}
        onChange={(value) => {
          setTyped(value);
          setAnswer(undefined);
        }}
      />
      {answer !== undefined ? (
        <div className="stack-tight">
          <Explained of={answer} />
        </div>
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
