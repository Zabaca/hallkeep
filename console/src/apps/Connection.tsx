import type { ReactNode } from "react";
import { Section } from "../app/Page.tsx";
import { words } from "./App.words.ts";
import { theDate } from "./when.ts";

/**
 * How the app and Hallkeep are connected. A section of its own while that is being done, and one
 * folded line once there is nothing to do about it.
 */
export const Connection = ({
  title,
  since,
  folded,
  waits,
  children,
}: {
  /** Of the section, while it is open to all. */
  title: string;
  /** When the app was added. */
  since: string;
  folded: boolean;
  /** Whether something in it is still to be done, so it is not to be hidden. */
  waits: boolean;
  children: ReactNode;
}) =>
  folded ? (
    <details className="connection" open={waits || undefined}>
      <summary>{words.connection(theDate(since))}</summary>
      <div className="stack-tight">{children}</div>
    </details>
  ) : (
    <Section title={title}>{children}</Section>
  );
