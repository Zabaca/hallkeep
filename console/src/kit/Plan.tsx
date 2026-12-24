import { type ReactNode, useId, useRef, useState } from "react";
import type { Load } from "../lib/load.ts";
import { useAction } from "../lib/use-action.ts";
import { type Act, Button } from "./Button.tsx";
import { type Empty, Loaded } from "./Loaded.tsx";
import { words } from "./Plan.words.ts";
import { ProblemView } from "./ProblemView.tsx";
import "./Plan.css";

/** The old words, struck and still readable. */
export const Was = ({ children }: { children: ReactNode }) => (
  <del>
    <span className="visually-hidden">{words.was} </span>
    {children}
  </del>
);

/** The new words, beside them. */
export const Becomes = ({ children }: { children: ReactNode }) => (
  <ins>
    <span className="visually-hidden">{words.becomes} </span>
    {children}
  </ins>
);

export interface Change {
  id: string;
  kind: "add" | "change" | "remove";
  /** A sentence, with `Was` and `Becomes` where something differs. */
  sentence: ReactNode;
  /** What it does to people, in plain words. */
  effect: string;
  /** Who gains something, such as "8 people get Vaultwarden". */
  gains?: string | undefined;
  /** Who loses something. A plan with any of these needs a tick before it can be applied. */
  loses?: string | undefined;
}

const Correction = ({ change }: { change: Change }) => (
  <li className="change" data-kind={change.kind}>
    <span className="change-kind">{words.kind[change.kind]}</span>
    <div>
      <p className="change-sentence">{change.sentence}</p>
      <p>{change.effect}</p>
      {change.gains !== undefined && <p className="change-gains">{change.gains}</p>}
      {change.loses !== undefined && <p className="change-loses">{change.loses}</p>}
    </div>
  </li>
);

const Answering = ({ changes, apply, refuse }: { changes: Change[]; apply: Act; refuse: Act }) => {
  const losses = changes.flatMap((c) => (c.loses === undefined ? [] : [c.loses]));
  const seen = losses.join("\n");
  // The tick is for these losses: if the plan changes under it, it is no longer ticked.
  const [ticked, setTicked] = useState<string>();
  const allowed = losses.length === 0 || ticked === seen;
  const applying = useAction();
  const refusing = useAction();
  const tick = useRef<HTMLInputElement>(null);
  const why = useId();
  const busy = applying.busy || refusing.busy;
  const problem = applying.problem ?? refusing.problem;

  return (
    <div className="plan-answer">
      {losses.length > 0 && (
        <label className="check plan-tick">
          <input
            ref={tick}
            type="checkbox"
            checked={ticked === seen}
            onChange={(event) => setTicked(event.target.checked ? seen : undefined)}
          />
          <b>{words.seen(losses)}</b>
        </label>
      )}
      <div className="buttons">
        <Button
          tone="main"
          busy={applying.busy}
          busyLabel={apply.busyLabel}
          aria-disabled={!allowed || refusing.busy}
          aria-describedby={allowed ? undefined : why}
          onClick={() => {
            refusing.clear();
            applying.run(apply.action);
          }}
        >
          {apply.label}
        </Button>
        <Button
          busy={refusing.busy}
          busyLabel={refuse.busyLabel}
          aria-disabled={busy}
          onClick={() => {
            applying.clear();
            refusing.run(refuse.action);
          }}
        >
          {refuse.label}
        </Button>
      </div>
      {!allowed && (
        <p className="help" id={why}>
          {words.tickFirst}
        </p>
      )}
      {problem !== undefined && <ProblemView problem={problem} />}
    </div>
  );
};

/** A plan reads as corrections, each with who gains and who loses, and is answered whole. */
export const Plan = ({
  of,
  apply,
  refuse,
  empty = { title: words.none },
}: {
  of: Load<Change[]>;
  apply: Act;
  refuse: Act;
  empty?: Empty | undefined;
}) => (
  <Loaded of={of} what={words.what} empty={empty} rows={6}>
    {(changes) => (
      <div className="plan">
        <ol className="changes">
          {changes.map((change) => (
            <Correction key={change.id} change={change} />
          ))}
        </ol>
        <Answering changes={changes} apply={apply} refuse={refuse} />
      </div>
    )}
  </Loaded>
);
