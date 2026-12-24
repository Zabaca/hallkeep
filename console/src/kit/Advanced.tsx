import type { ReactNode } from "react";
import { words } from "./Advanced.words.ts";
import "./Advanced.css";

/**
 * Closed, saying how many settings are in it and whether any is not the usual, so that
 * nobody has to open it to know it can be left alone.
 */
export const Advanced = ({
  count,
  unusual = 0,
  children,
}: {
  count: number;
  unusual?: number;
  children: ReactNode;
}) => (
  <details className="advanced">
    <summary>
      <b>{words.title}</b>
      <span className="advanced-count">
        {words.count(count)},{" "}
        <span data-unusual={unusual > 0 || undefined}>{words.unusual(unusual)}</span>
      </span>
      <span className="advanced-toggle" aria-hidden="true">
        <span className="when-closed">{words.open}</span>
        <span className="when-open">{words.close}</span>
      </span>
    </summary>
    <div className="advanced-body">{children}</div>
  </details>
);
