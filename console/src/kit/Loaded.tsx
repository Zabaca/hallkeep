import { type ReactNode, useEffect } from "react";
import type { Load } from "../lib/load.ts";
import { say } from "../lib/say.ts";
import { words } from "./Loaded.words.ts";
import { ProblemView } from "./ProblemView.tsx";
import "./Loaded.css";

export interface Empty {
  /** What there is none of yet. */
  title: string;
  /** What to do about that, when there is something. */
  children?: ReactNode;
}

/** Waited for longer than this, it is said what is loading. What comes at once speaks for itself. */
const SAID_AFTER = 1_000;

/**
 * The three things every part with data says before it has any: on its way, not coming and
 * why, or none. A part that shows a list takes a `Load` and goes through here, so a screen
 * cannot forget them.
 */
export function Loaded<T>({
  of,
  what,
  empty,
  rows = 3,
  children,
}: {
  of: Load<T>;
  /** Named to a screen reader while it loads: "apps". */
  what: string;
  empty?: Empty | undefined;
  rows?: number;
  children: (value: T) => ReactNode;
}) {
  const waiting = of.state === "loading";
  useEffect(() => {
    if (!waiting) return;
    const timer = setTimeout(() => say(words.loading(what)), SAID_AFTER);
    return () => clearTimeout(timer);
  }, [waiting, what]);
  if (waiting) {
    return (
      <div className="skeleton">
        <span className="visually-hidden">{words.loading(what)}</span>
        {Array.from({ length: rows }, (_, i) => (
          // biome-ignore lint/suspicious/noArrayIndexKey: identical bars that never move
          <span key={i} className="skeleton-row" aria-hidden="true" />
        ))}
      </div>
    );
  }
  if (of.state === "failed") return <ProblemView problem={of.problem} onRetry={of.retry} />;
  if (empty !== undefined && Array.isArray(of.value) && of.value.length === 0) {
    return (
      <div className="empty">
        <p className="empty-title">{empty.title}</p>
        {empty.children !== undefined && <div className="soft">{empty.children}</div>}
      </div>
    );
  }
  return children(of.value);
}
