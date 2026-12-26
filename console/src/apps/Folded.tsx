import type { ReactNode } from "react";
import { words } from "./App.words.ts";

/** What is there for who asks, when there is nothing to do with it any more. */
export const Folded = ({ closed, children }: { closed: boolean; children: ReactNode }) => {
  const inside = <div className="stack-tight">{children}</div>;
  return closed ? (
    <details className="quiet-details">
      <summary>{words.show}</summary>
      {inside}
    </details>
  ) : (
    inside
  );
};
