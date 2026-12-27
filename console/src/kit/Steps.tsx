import type { Load } from "../lib/load.ts";
import type { Problem } from "../lib/problem.ts";
import { CopyButton } from "./CopyButton.tsx";
import { Icon } from "./Icon.tsx";
import { type Empty, Loaded } from "./Loaded.tsx";
import { ProblemView } from "./ProblemView.tsx";
import { words } from "./Steps.words.ts";
import "./Steps.css";

export interface Step {
  id: string;
  text: string;
  state: "ok" | "stopped" | "not" | "running";
  sent?: string | undefined;
  received?: string | undefined;
  /** Why it stopped. */
  problem?: Problem | undefined;
}

const icons = { ok: "ok", stopped: "bad", not: "not", running: "running" } as const;

const Exchange = ({ kind, text }: { kind: string; text: string }) => (
  <div>
    <div className="exchange-head">
      <b>{kind}</b>
      <CopyButton text={text} what={kind.toLowerCase()} />
    </div>
    <pre className="code">{text}</pre>
  </div>
);

/** A test sign-in, step by step: how far it got, what was sent and what came back. */
export const Steps = ({
  of,
  empty = { title: words.none },
}: {
  of: Load<Step[]>;
  empty?: Empty | undefined;
}) => (
  <Loaded of={of} what={words.what} empty={empty} rows={4}>
    {(steps) => (
      <ol className="steps" aria-label={words.label}>
        {steps.map((step) => (
          <li key={step.id} className="step" data-state={step.state}>
            <Icon name={icons[step.state]} />
            <div>
              <p>
                {step.state === "not" ? (
                  words.notReached(step.text)
                ) : (
                  <>
                    <span className="visually-hidden">{words.state[step.state]}: </span>
                    {step.text}
                  </>
                )}
              </p>
              {step.problem !== undefined && <ProblemView problem={step.problem} />}
              {(step.sent !== undefined || step.received !== undefined) && (
                <details className="exchange" open={step.state === "stopped"}>
                  <summary>{words.exchange}</summary>
                  <div>
                    {step.sent !== undefined && <Exchange kind={words.sent} text={step.sent} />}
                    {step.received !== undefined && (
                      <Exchange kind={words.received} text={step.received} />
                    )}
                  </div>
                </details>
              )}
            </div>
          </li>
        ))}
      </ol>
    )}
  </Loaded>
);
