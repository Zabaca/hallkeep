import { useId, useState } from "react";
import { clockTime, exactTime, shortTime } from "../lib/time.ts";
import "./When.css";

/**
 * A time in the reader's own zone, short, with the exact one on hover and on focus. Escape
 * puts the exact one away again.
 */
export const When = ({
  at,
  now,
  clockOnly = false,
}: {
  at: string;
  now?: Date | undefined;
  /** Under a heading that already says the day. */
  clockOnly?: boolean;
}) => {
  const id = useId();
  const [dismissed, setDismissed] = useState(false);
  const moment = new Date(at);
  return (
    // biome-ignore lint/a11y/noStaticElementInteractions: hover and focus only show the exact time
    <span
      className="when"
      data-dismissed={dismissed || undefined}
      onMouseLeave={() => setDismissed(false)}
      onBlur={() => setDismissed(false)}
      onKeyDown={(event) => {
        if (event.key !== "Escape" || dismissed) return;
        event.preventDefault();
        event.stopPropagation();
        setDismissed(true);
      }}
    >
      {/* biome-ignore lint/a11y/noNoninteractiveTabindex: a keyboard has to reach the exact time */}
      <time dateTime={at} tabIndex={0} aria-describedby={id}>
        {clockOnly ? clockTime(moment) : shortTime(moment, now ?? new Date())}
      </time>
      <span className="when-exact" role="tooltip" id={id}>
        {exactTime(moment)}
      </span>
    </span>
  );
};
