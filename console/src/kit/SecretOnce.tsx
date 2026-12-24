import { useEffect, useId, useRef, useState } from "react";
import { Button } from "./Button.tsx";
import { CopyButton } from "./CopyButton.tsx";
import { words } from "./SecretOnce.words.ts";
import "./SecretOnce.css";
import "./Waiting.css";

/**
 * A secret, the one time it can be seen. Once the person says they have it, it is taken out
 * of the page; leaving before that asks first. It waits for them, so it is in the accent.
 */
export const SecretOnce = ({
  label,
  value,
  onKept,
}: {
  label: string;
  value: string;
  onKept?: (() => void) | undefined;
}) => {
  // Which secret was kept: a new one in the same place is shown again.
  const [keptValue, setKeptValue] = useState<string>();
  const kept = keptValue === value;
  const after = useRef<HTMLParagraphElement>(null);
  const id = useId();

  useEffect(() => {
    if (kept) {
      after.current?.focus();
      return;
    }
    const warn = (event: BeforeUnloadEvent) => event.preventDefault();
    window.addEventListener("beforeunload", warn);
    return () => window.removeEventListener("beforeunload", warn);
  }, [kept]);

  if (kept) {
    return (
      <p ref={after} tabIndex={-1} className="secret-kept">
        {words.kept(label)}
      </p>
    );
  }
  return (
    <section className="waiting secret" aria-labelledby={id}>
      <h2 id={id}>{words.title(label)}</h2>
      <p>{words.once}</p>
      <div className="secret-value">
        <code>{value}</code>
        <CopyButton text={value} what={label} />
      </div>
      <div className="buttons">
        <Button
          tone="main"
          onClick={() => {
            setKeptValue(value);
            onKept?.();
          }}
        >
          {words.keep}
        </Button>
      </div>
    </section>
  );
};
