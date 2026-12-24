import { useId, useRef, useState } from "react";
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
  const exact = useRef<HTMLSpanElement>(null);
  /** Keeps the exact time inside the window, for a time near its right edge. */
  const place = () => {
    const tip = exact.current;
    if (tip === null) return;
    tip.style.translate = "";
    const over = tip.getBoundingClientRect().right - (document.documentElement.clientWidth - 8);
    if (over > 0) tip.style.translate = `${-over}px`;
  };
  return (
    // biome-ignore lint/a11y/noStaticElementInteractions: hover and focus only show the exact time
    <span
      className="when"
      data-dismissed={dismissed || undefined}
      onMouseEnter={place}
      onFocus={place}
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
      <span ref={exact} className="when-exact" role="tooltip" id={id}>
        {exactTime(moment)}
      </span>
    </span>
  );
};
