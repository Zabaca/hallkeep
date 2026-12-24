import { useEffect, useState } from "react";
import { words } from "./CopyButton.words.ts";
import "./CopyButton.css";

/** Copies a value and says that it did, or that it could not. */
export const CopyButton = ({ text, what }: { text: string; what: string }) => {
  const [state, setState] = useState<"idle" | "copied" | "failed">("idle");
  useEffect(() => {
    if (state !== "copied") return;
    const timer = setTimeout(() => setState("idle"), 1600);
    return () => clearTimeout(timer);
  }, [state]);

  const copy = () => {
    // Outside https there is no clipboard at all, which is a failure like any other.
    Promise.resolve()
      .then(() => navigator.clipboard.writeText(text))
      .then(
        () => setState("copied"),
        () => setState("failed"),
      );
  };

  return (
    <span className="copy">
      <button
        type="button"
        className="copy-button"
        data-copied={state === "copied" || undefined}
        onClick={copy}
        aria-label={words.copyWhat(what)}
      >
        {state === "copied" ? words.copied : words.copy}
      </button>
      <span role="status" className={state === "failed" ? "copy-failed" : "visually-hidden"}>
        {state === "copied" ? words.copied : state === "failed" ? words.failed : ""}
      </span>
    </span>
  );
};
