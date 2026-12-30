import { type ReactNode, useEffect, useId, useRef, useState } from "react";
import { moveFocus } from "../lib/focus.ts";
import type { Load } from "../lib/load.ts";
import { useAction } from "../lib/use-action.ts";
import { type Act, Button, buttonClass } from "./Button.tsx";
import { type Copies, CopyAs } from "./CopyAs.tsx";
import { Loaded } from "./Loaded.tsx";
import { ProblemView } from "./ProblemView.tsx";
import { words } from "./Requests.words.ts";
import { RestingList, useRest } from "./RestingList.tsx";
import { When } from "./When.tsx";
import "./Requests.css";
import "./Waiting.css";

export interface Answer {
  said: "yes" | "no";
  /** What is now so: "Tom Okafor is an admin." */
  outcome: string;
  /** Who answered, by name. */
  by: string;
  at: string;
  undo?: Act | undefined;
}

export interface Ask {
  id: string;
  sentence: ReactNode;
  /** What to look at before a yes: that it is not known who this is. */
  doubts?: readonly string[] | undefined;
  /** What it does to people, before what it does to settings. */
  consequence?: string | undefined;
  /** What a yes brings with it besides, or that this is not known. */
  also?: string | undefined;
  /** While that is still being read: the yes waits for it, or it would be given blind. */
  waits?: boolean | undefined;
  /** The reason the agent gave, in its own words. */
  reason?: string | undefined;
  /** Under a longer thing: who it is for, until when, and how much more there is to read. */
  note?: ReactNode;
  /** Somebody else answers it, so it does not stand in the accent. */
  quiet?: boolean | undefined;
  /** Answered here, or a longer thing to read before answering: here, or on a page of its own. */
  choice:
    | { yes: Act; no: Act }
    | { read: string; onRead: () => void }
    | { read: string; href: string };
  /** In the place of the buttons, such as a form with why it is a no. */
  instead?: ReactNode;
  copy?: Copies | undefined;
  answer?: Answer | undefined;
}

const Waiting = ({
  ask,
  run,
  running,
}: {
  ask: Ask;
  run: (act: Act, which: "yes" | "no") => void;
  running: "yes" | "no" | undefined;
}) => {
  const { choice } = ask;
  const id = useId();
  if ("read" in choice) {
    return (
      <div className="ask-brief">
        <div className="ask-text" id={id}>
          <p className="ask-sentence">{ask.sentence}</p>
          {ask.consequence !== undefined && <p>{ask.consequence}</p>}
          {ask.note !== undefined && <p className="soft">{ask.note}</p>}
        </div>
        {"href" in choice ? (
          <a
            className={buttonClass(ask.quiet === true ? "plain" : "main")}
            href={choice.href}
            aria-describedby={id}
          >
            {choice.read}
          </a>
        ) : (
          <Button onClick={choice.onRead}>{choice.read}</Button>
        )}
      </div>
    );
  }
  return (
    <>
      <p className="ask-sentence" id={id}>
        {ask.sentence}
      </p>
      {ask.doubts?.map((doubt) => (
        <p key={doubt}>{doubt}</p>
      ))}
      {ask.consequence !== undefined && <p>{ask.consequence}</p>}
      {ask.also !== undefined && <p id={`${id}-also`}>{ask.also}</p>}
      {ask.reason !== undefined && <p>{words.reason(ask.reason)}</p>}
      {ask.instead ?? (
        <div className="buttons ask-buttons">
          <Button
            tone="main"
            busy={running === "yes"}
            busyLabel={choice.yes.busyLabel}
            aria-disabled={running === "no" || ask.waits}
            aria-describedby={ask.also === undefined ? id : `${id} ${id}-also`}
            onClick={() => run(choice.yes, "yes")}
          >
            {choice.yes.label}
          </Button>
          <Button
            busy={running === "no"}
            busyLabel={choice.no.busyLabel}
            aria-disabled={running === "yes"}
            aria-describedby={id}
            onClick={() => run(choice.no, "no")}
          >
            {choice.no.label}
          </Button>
          {ask.copy !== undefined && (
            <span className="ask-copy">
              <CopyAs {...ask.copy} />
            </span>
          )}
        </div>
      )}
    </>
  );
};

/**
 * One request: waiting in the accent, then the answer written on the request itself. The
 * focus follows what the person did, so a keyboard is never dropped at the top of the page.
 */
export const Request = ({
  ask,
  now,
  coming,
}: {
  ask: Ask;
  now?: Date | undefined;
  /** While something of it is on its way: what comes after waits with it. */
  coming?: boolean | undefined;
}) => {
  const { busy, problem, run } = useAction();
  const { waits, presses } = useRest();
  const chosen = useRef<"yes" | "no" | "undo">(undefined);
  const item = useRef<HTMLLIElement>(null);
  const answered = ask.answer !== undefined;
  const before = useRef(answered);
  const [last, setLast] = useState<"yes" | "no" | "undo">();

  useEffect(() => {
    if (before.current === answered) return;
    before.current = answered;
    if (chosen.current === undefined) return;
    const next = item.current?.querySelector<HTMLElement>(
      answered ? "[data-answered]" : ".ask-buttons button",
    );
    moveFocus(next);
    chosen.current = undefined;
  }, [answered]);

  const act = (it: Act, which: "yes" | "no" | "undo") => {
    if (busy) return;
    chosen.current = which;
    setLast(which);
    run(it.action).then((ok) => {
      // Nothing changed, so a later change that someone else made takes no focus from here.
      if (!ok) chosen.current = undefined;
    });
  };
  const running = busy && (last === "yes" || last === "no") ? last : undefined;
  const announced =
    running === undefined || "read" in ask.choice ? undefined : ask.choice[running].busyLabel;
  const { answer } = ask;
  const undo = answer?.undo;

  return (
    <li
      ref={item}
      className={
        answer !== undefined ? "ask answered" : ask.quiet === true ? "ask others" : "ask waiting"
      }
    >
      {answer === undefined ? (
        <Waiting ask={ask} run={act} running={running} />
      ) : (
        <p className="ask-answer">
          <span data-answered tabIndex={-1}>
            <b>{words.said[answer.said]}</b> {answer.outcome}{" "}
            <span className="soft small">
              {answer.by}, <When at={answer.at} now={now} />
            </span>
          </span>{" "}
          {undo !== undefined && (
            <button
              type="button"
              className="link-button"
              {...presses}
              aria-disabled={busy || waits || undefined}
              onClick={() => !waits && act(undo, "undo")}
            >
              {busy ? undo.busyLabel : undo.label}
            </button>
          )}
        </p>
      )}
      <p role="status" className="visually-hidden">
        {announced}
      </p>
      {problem !== undefined && <ProblemView problem={problem} />}
      {coming === true && <span data-coming hidden />}
    </li>
  );
};

export const Requests = ({ of, now }: { of: Load<Ask[]>; now?: Date | undefined }) => (
  <Loaded of={of} what={words.what} empty={{ title: words.none }} rows={4}>
    {(asks) => (
      <RestingList className="asks">
        {asks.map((ask) => (
          <Request key={ask.id} ask={ask} now={now} />
        ))}
      </RestingList>
    )}
  </Loaded>
);
