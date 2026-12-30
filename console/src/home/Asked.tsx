import { useEffect, useRef, useState } from "react";
import { useApi, useOrganization } from "../api/organization.ts";
import { type ReadList, readAgain, useRead } from "../api/read.ts";
import type { components } from "../api/schema.ts";
import { Handle } from "../app/Page.tsx";
import { Button } from "../kit/Button.tsx";
import { Field, Form } from "../kit/Form.tsx";
import { ProblemView } from "../kit/ProblemView.tsx";
import { type Answer, Request } from "../kit/Requests.tsx";
import { RestingList } from "../kit/RestingList.tsx";
import { moveFocus } from "../lib/focus.ts";
import { AgentAsk, type Approval, answers } from "./AgentAsk.tsx";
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
  useEffect(() => moveFocus(box.current?.querySelector("input")), []);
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
  ...(person.is_from_outside ? [words.fromOutside] : []),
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
  // What somebody has set up is not told to the console, so it is said of whoever has not. Before
  // the yes, and after it.
  const second = () => {
    if (rules.load.state === "loading") return { ahead: words.secondReading };
    if (rules.load.state === "failed") {
      return { ahead: words.secondUnread, after: words.secondUnread };
    }
    const { second_step, methods } = rules.load.value;
    const typed = methods.some((way) => way === "password" || way === "email_code");
    return second_step && typed ? { ahead: words.secondAhead, after: words.secondStep } : {};
  };
  const { ahead, after } = second();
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
      coming={rules.load.state === "loading"}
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
        also: ahead,
        waits: rules.load.state === "loading",
        choice: {
          yes: {
            label: words.yes,
            busyLabel: words.giving,
            action: async () => {
              await api.post("/access-requests/{request}/accept", params, {});
              const opens = words.opens(who, app.title);
              answered("yes", after === undefined ? opens : `${opens} ${after}`);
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

/** One that waits: a person for access, or an agent for a yes. */
type Waiting = { id: string; access?: AccessRequest; agent?: Approval };

// In the order in which they asked, which is that of their ids.
const inOrder = (all: Waiting[]) => all.sort((a, b) => (a.id < b.id ? -1 : 1));

const Unread = ({ of, said }: { of: ReadList<unknown> | undefined; said: string }) =>
  of?.load.state === "failed" ? (
    <div className="stack-tight">
      <p>{said}</p>
      <ProblemView problem={of.load.problem} onRetry={of.load.retry} />
    </div>
  ) : null;

/**
 * Who waits for access and which agents ask for a yes, as one list: first what the reader may answer,
 * then what somebody else does. What was just answered stays where it was until the page is left.
 */
export const Asked = ({
  of,
  agents,
}: {
  of?: ReadList<AccessRequest> | undefined;
  agents?: ReadList<Approval> | undefined;
}) => {
  const { caller, role } = useOrganization();
  const [given, setGiven] = useState<ReadonlyMap<string, [AccessRequest, Answer]>>(new Map());
  const [all, setAll] = useState(false);
  // Both at once, or one would move what was there first.
  if (of?.load.state === "loading" || agents?.load.state === "loading") return null;
  const access = of?.load.state === "ready" ? othersOf(of.load.value, caller.id) : [];
  const asking = agents?.load.state === "ready" ? agents.load.value : [];
  const mine: Waiting[] = [
    ...access.filter((one) => !given.has(one.id)).map((one) => ({ id: one.id, access: one })),
    ...asking.filter((one) => answers(role, one)).map((one) => ({ id: one.id, agent: one })),
  ];
  const theirs: Waiting[] = asking
    .filter((one) => !answers(role, one))
    .map((one) => ({ id: one.id, agent: one }));
  const waiting = [...inOrder(mine), ...inOrder(theirs)];
  const shown = all ? waiting : waiting.slice(0, SHOWN);
  const answered: Waiting[] = [...given.values()].map(([one]) => ({ id: one.id, access: one }));
  const notMine = new Set(theirs.map((one) => one.id));
  const lines = [
    ...inOrder([...shown.filter((one) => !notMine.has(one.id)), ...answered]),
    ...shown.filter((one) => notMine.has(one.id)),
  ];
  return (
    <>
      <Unread of={of} said={words.accessUnread} />
      <Unread of={agents} said={words.agentsUnread} />
      {lines.length > 0 && (
        <div className="home-owed stack-tight">
          <RestingList className="asks" aria-label={words.who}>
            {lines.map(({ id, access, agent }) =>
              agent !== undefined ? (
                <AgentAsk key={id} of={agent} />
              ) : access !== undefined ? (
                <One
                  key={id}
                  of={access}
                  answer={given.get(id)?.[1]}
                  onAnswer={(answer) => setGiven((old) => new Map(old).set(id, [access, answer]))}
                />
              ) : null,
            )}
          </RestingList>
          {shown.length < waiting.length && (
            <div className="buttons">
              <Button onClick={() => setAll(true)}>
                {words.all(waiting.length - shown.length)}
              </Button>
            </div>
          )}
        </div>
      )}
    </>
  );
};

/** Nobody answers what they asked for themselves, so it does not wait for them. */
export const othersOf = (asked: readonly AccessRequest[], caller: string): AccessRequest[] =>
  asked.filter((one) => one.person.id !== caller);
