import type { ReactNode } from "react";
import type { Act } from "../kit/Button.tsx";
import { ProblemView } from "../kit/ProblemView.tsx";
import { useAction } from "../lib/use-action.ts";
import "./Lines.css";

/** A short list in ruled lines inside a page about something else. */
export const Lines = ({ label, children }: { label: string; children: ReactNode }) => (
  <ul className="lines" aria-label={label}>
    {children}
  </ul>
);

/** One line, and the one thing that can be done with it. */
export const Line = ({
  act,
  children,
}: {
  /** `said` is what a screen reader hears, where the label alone does not say of whom. */
  act?: (Act & { said?: string }) | undefined;
  children: ReactNode;
}) => {
  const { busy, problem, run } = useAction();
  return (
    <li>
      <span className="line-what">{children}</span>
      {act !== undefined && (
        <button
          type="button"
          className="link-button"
          aria-disabled={busy || undefined}
          aria-label={busy ? undefined : act.said}
          onClick={() => run(act.action)}
        >
          {busy ? act.busyLabel : act.label}
        </button>
      )}
      {problem !== undefined && (
        <div className="line-problem">
          <ProblemView problem={problem} />
        </div>
      )}
    </li>
  );
};
