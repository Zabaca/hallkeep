import { type ReactNode, useId } from "react";
import type { Load } from "../lib/load.ts";
import { dayName } from "../lib/time.ts";
import { useAction } from "../lib/use-action.ts";
import type { Act } from "./Button.tsx";
import { type Empty, Loaded } from "./Loaded.tsx";
import { words } from "./Log.words.ts";
import { Name, type Named } from "./Name.tsx";
import { ProblemView } from "./ProblemView.tsx";
import { When } from "./When.tsx";
import "./Log.css";

export interface Entry {
  id: string;
  /** The entry's number in the audit log, where it has one. */
  number?: number | undefined;
  at: string;
  /** "ops-agent gave Clinic managers access to Notion", its names as handles. */
  sentence: ReactNode;
  /** Who did it; left out for what Hallkeep does by itself. */
  by?: Named | undefined;
  undo?: Act | undefined;
}

interface Shown {
  now?: Date | undefined;
  /** Beside something else, as on Home: the sentence already says who, so only it is shown. */
  compact?: boolean | undefined;
}

/** One ruled line: when, what, who, entry number. */
export const LogLine = ({ entry, now, compact = false }: Shown & { entry: Entry }) => {
  const { busy, problem, run } = useAction();
  const id = useId();
  const { undo } = entry;
  return (
    <li className="log-line">
      <span className="log-when">
        <When at={entry.at} now={now} clockOnly />
      </span>
      <p className="log-what" id={id}>
        {entry.sentence}
      </p>
      {!compact && (
        <>
          <span className="log-who">
            {entry.by === undefined ? words.itself : <Name {...entry.by} />}
          </span>
          <span className="log-number">
            {entry.number === undefined ? "" : words.number(entry.number)}
          </span>
        </>
      )}
      {undo !== undefined && (
        <button
          type="button"
          className="link-button log-undo"
          aria-describedby={id}
          aria-disabled={busy || undefined}
          onClick={() => run(undo.action)}
        >
          {busy ? undo.busyLabel : undo.label}
        </button>
      )}
      {problem !== undefined && (
        <div className="log-problem">
          <ProblemView problem={problem} />
        </div>
      )}
    </li>
  );
};

/** What happened, newest first, under the day it happened on. */
export const Log = ({
  of,
  now,
  compact,
  empty = { title: words.none },
}: Shown & {
  of: Load<Entry[]>;
  empty?: Empty | undefined;
}) => (
  <Loaded of={of} what={words.what} empty={empty} rows={5}>
    {(entries) => {
      const days = Map.groupBy(entries, (e) => dayName(new Date(e.at), now ?? new Date()));
      return (
        <div className={compact === true ? "log log-compact" : "log"}>
          {[...days].map(([day, on]) => (
            <section key={day}>
              <h3>{day}</h3>
              <ul>
                {on.map((entry) => (
                  <LogLine key={entry.id} entry={entry} now={now} compact={compact} />
                ))}
              </ul>
            </section>
          ))}
        </div>
      );
    }}
  </Loaded>
);
