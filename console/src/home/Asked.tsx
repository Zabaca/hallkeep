import { useEffect, useRef, useState } from "react";
import { useApi, useOrganization } from "../api/organization.ts";
import { type ReadList, readAgain, useRead } from "../api/read.ts";
import type { components } from "../api/schema.ts";
import { Handle } from "../app/Page.tsx";
import { Button } from "../kit/Button.tsx";
import { Field, Form } from "../kit/Form.tsx";
import { ProblemView } from "../kit/ProblemView.tsx";
import { type Answer, Request } from "../kit/Requests.tsx";
import { words } from "./Asked.words.ts";

export type AccessRequest = components["schemas"]["AccessRequest"];

/** So many are shown at first. */
const SHOWN = 5;

/** Why it is a no, which is theirs to leave empty. */
const WhyNot = ({
  title,
  onSay,
  onLeave,
}: {
  title: string;
  onSay: (reason: string) => Promise<void>;
  onLeave: () => void;
}) => {
  const [reason, setReason] = useState("");
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => box.current?.querySelector("input")?.focus(), []);
  return (
    <div ref={box}>
      <Form
        label={title}
        submit={{ label: words.no, busyLabel: words.sayingNo, action: () => onSay(reason.trim()) }}
        aside={<Button onClick={onLeave}>{words.leave}</Button>}
      >
        <Field
          name="reason"
          label={words.whyNot}
          help={words.theyRead}
          value={reason}
          onChange={setReason}
        />
      </Form>
    </div>
  );
};

/** What a name does not say of whoever has it. */
const doubtsAbout = (person: AccessRequest["person"]): string[] => [
  ...(person.address_is_verified ? [] : [words.notShown]),
  ...(person.name_is_shared ? [words.sameName(person.name)] : []),
];

const One = ({
  of,
  answer,
  onAnswer,
}: {
  of: AccessRequest;
  answer: Answer | undefined;
  onAnswer: (answer: Answer) => void;
}) => {
  const api = useApi();
  const { caller } = useOrganization();
  const [saysNo, setSaysNo] = useState(false);
  const rules = useRead("/rules", {});
  // What somebody has set up is not told to the console, so it is said of whoever has not.
  const asksMore =
    rules.load.state === "ready" &&
    rules.load.value.second_step &&
    rules.load.value.methods.some((way) => way === "password" || way === "email_code");
  const { person, app } = of;
  // The address goes with it: once it is answered, nothing else says which of two it was.
  const who = `${person.name} (${person.address})`;
  const params = { request: of.id };
  const answered = (said: Answer["said"], outcome: string) => {
    onAnswer({ said, outcome, by: caller.name, at: new Date().toISOString() });
    readAgain();
  };
  const no = async (reason: string) => {
    const body = reason === "" ? {} : { reason };
    await api.post("/access-requests/{request}/decline", params, body);
    answered("no", words.stays(who, app.title));
  };
  return (
    <Request
      ask={{
        id: of.id,
        sentence: (
          <>
            <Handle kind="person" id={person.id} name={person.name} /> <bdi>({person.address})</bdi>{" "}
            {words.asks} <Handle kind="app" id={app.id} name={app.title} />
          </>
        ),
        doubts: doubtsAbout(person),
        consequence: of.why === null ? undefined : words.wrote(of.why),
        choice: {
          yes: {
            label: words.yes,
            busyLabel: words.giving,
            action: async () => {
              await api.post("/access-requests/{request}/accept", params, {});
              const opens = words.opens(who, app.title);
              answered("yes", asksMore ? `${opens} ${words.secondStep}` : opens);
            },
          },
          no: { label: words.no, busyLabel: words.sayingNo, action: () => setSaysNo(true) },
        },
        instead: saysNo ? (
          <WhyNot title={words.noTo(who, app.title)} onSay={no} onLeave={() => setSaysNo(false)} />
        ) : undefined,
        answer,
      }}
    />
  );
};

/** Who waits for access, and what was just answered, which stays where it was until the page is left. */
export const Asked = ({ of }: { of: ReadList<AccessRequest> }) => {
  const { caller } = useOrganization();
  const [answers, setAnswers] = useState<ReadonlyMap<string, [AccessRequest, Answer]>>(new Map());
  const [all, setAll] = useState(false);
  if (of.load.state === "failed") {
    return <ProblemView problem={of.load.problem} onRetry={of.load.retry} />;
  }
  if (of.load.state !== "ready") return null;
  const waiting = othersOf(of.load.value, caller.id).filter((one) => !answers.has(one.id));
  const shown = all ? waiting : waiting.slice(0, SHOWN);
  const answered = [...answers.values()].map(([one]) => one);
  // In the order in which they asked, which is that of their ids.
  const lines = [...shown, ...answered].sort((a, b) => (a.id < b.id ? -1 : 1));
  if (lines.length === 0) return null;
  return (
    <div className="home-owed stack-tight">
      <ul className="asks" aria-label={words.who}>
        {lines.map((one) => (
          <One
            key={one.id}
            of={one}
            answer={answers.get(one.id)?.[1]}
            onAnswer={(answer) => setAnswers((old) => new Map(old).set(one.id, [one, answer]))}
          />
        ))}
      </ul>
      {shown.length < waiting.length && (
        <div className="buttons">
          <Button onClick={() => setAll(true)}>{words.all(waiting.length - shown.length)}</Button>
        </div>
      )}
    </div>
  );
};

/** Nobody answers what they asked for themselves, so it does not wait for them. */
export const othersOf = (asked: readonly AccessRequest[], caller: string): AccessRequest[] =>
  asked.filter((one) => one.person.id !== caller);
