import type { ReactNode } from "react";
import { words } from "./Saved.words.ts";

/** The row of a secret that is not shown any more, with what can be done about that beside it. */
export const Saved = ({ label, children }: { label: string; children: ReactNode }) => (
  <dl className="values" aria-label={label}>
    <div className="value">
      <dt>{label}</dt>
      <dd>
        <span>{words.saved}</span>
        {children}
      </dd>
    </div>
  </dl>
);
