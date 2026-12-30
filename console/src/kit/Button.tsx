import type { ComponentProps, ReactNode } from "react";
import { useAction } from "../lib/use-action.ts";
import { ProblemView } from "./ProblemView.tsx";
import { useRest } from "./RestingList.tsx";
import "./Button.css";

/**
 * `go` is the accent: only for what waits for this person. `main` is the thing this page is
 * for, `danger` takes something away.
 */
export type Tone = "plain" | "main" | "go" | "danger";

export const buttonClass = (tone: Tone = "plain") => `button button-${tone}`;

type Props = Omit<ComponentProps<"button">, "className"> & {
  tone?: Tone;
  busy?: boolean;
  /** Said instead of the label while it runs, such as "Adding…". */
  busyLabel?: string | undefined;
};

/** A busy button stays where it is and keeps the focus; pressing it again does nothing. */
export const Button = ({
  tone,
  busy = false,
  busyLabel,
  children,
  onClick,
  type = "button",
  ...rest
}: Props) => {
  const { waits, presses } = useRest();
  const isOff = busy || rest["aria-disabled"] === true || rest["aria-disabled"] === "true";
  const off = isOff || waits;
  return (
    <button
      {...presses}
      {...rest}
      type={type}
      className={buttonClass(tone)}
      aria-busy={busy || undefined}
      aria-disabled={off || undefined}
      data-at-rest={waits && !isOff ? false : undefined}
      onClick={(event) => {
        if (off) event.preventDefault();
        else onClick?.(event);
      }}
    >
      {busy && <span className="spinner" aria-hidden="true" />}
      {busy ? (busyLabel ?? children) : children}
    </button>
  );
};

export interface Act {
  /** Says what will happen: "Yes, make Tom an admin", not "Confirm". */
  label: string;
  busyLabel: string;
  /** A failure is thrown, as a problem where there is one, and shown under the button. */
  action: () => unknown;
}

/** A button that does something which takes a moment and can fail. */
export const ActionButton = ({
  label,
  busyLabel,
  action,
  tone,
  children,
}: Act & { tone?: Tone; children?: ReactNode }) => {
  const { busy, problem, run } = useAction();
  return (
    <div className="action">
      <div className="buttons">
        <Button
          tone={tone ?? "plain"}
          busy={busy}
          busyLabel={busyLabel}
          onClick={() => run(action)}
        >
          {label}
        </Button>
        {children}
      </div>
      {problem !== undefined && <ProblemView problem={problem} />}
    </div>
  );
};
