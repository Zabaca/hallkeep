import { type ReactNode, useEffect, useId, useRef, useState } from "react";
import { Dialog, Heading, Modal, ModalOverlay } from "react-aria-components";
import { moveFocus } from "../lib/focus.ts";
import { hold, left } from "../lib/holding.ts";
import { say } from "../lib/say.ts";
import { CopyButton } from "./CopyButton.tsx";
import { MeantButton } from "./MeantButton.tsx";
import { words } from "./SecretOnce.words.ts";
import "./Confirm.css";
import "./SecretOnce.css";
import "./Waiting.css";

/**
 * A secret, the one time it can be seen. Once the person says they have it, it is taken out
 * of the page. Before that, whatever would close it asks first: another page of the console, Escape,
 * the browser's back, and closing the tab. It waits for them, so it is in the accent.
 */
export const SecretOnce = ({
  label,
  value,
  first,
  onKept,
  inside = false,
  children,
}: {
  /** The children show the secret where it goes, so it does not stand by itself. */
  inside?: boolean | undefined;
  /** What stands large in place of the bare secret, which it holds: then that is among the rest. */
  first?: { heading: string; value: string; what: string } | undefined;
  label: string;
  value: string;
  onKept?: (() => void) | undefined;
  /** What is needed along with it. It goes when the secret does. */
  children?: ReactNode;
}) => {
  // Which secret was kept: a new one in the same place is shown again.
  const [keptValue, setKeptValue] = useState<string>();
  const kept = keptValue === value;
  const after = useRef<HTMLParagraphElement>(null);
  const asked = useRef<HTMLElement>(null);
  /** Where they were going when they were asked. */
  const [going, setGoing] = useState<{ go: () => void }>();
  const release = useRef(() => {});
  const id = useId();
  // That it is here is news, which the focus does not always bring to it.
  useEffect(() => say(words.title(label)), [label]);

  useEffect(() => {
    if (kept) {
      moveFocus(after.current);
      return;
    }
    const warn = (event: BeforeUnloadEvent) => event.preventDefault();
    window.addEventListener("beforeunload", warn);
    release.current = hold((go) => setGoing({ go }));
    return () => {
      window.removeEventListener("beforeunload", warn);
      release.current();
    };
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
      {inside ? null : first === undefined ? (
        <div className="secret-value">
          <code>{value}</code>
          <CopyButton text={value} what={label} />
        </div>
      ) : (
        <div>
          <h3>{first.heading}</h3>
          <div className="secret-value first">
            <code>{first.value}</code>
            <CopyButton text={first.value} what={first.what} />
          </div>
        </div>
      )}
      {children}
      <div className="buttons">
        <MeantButton
          tone="main"
          onClick={() => {
            release.current();
            say(words.kept(label));
            setKeptValue(value);
            onKept?.();
          }}
        >
          {words.keep}
        </MeantButton>
      </div>
      <ModalOverlay
        className="overlay"
        isOpen={going !== undefined}
        onOpenChange={(open) => !open && setGoing(undefined)}
      >
        <Modal className="modal">
          <Dialog ref={asked} role="alertdialog" className="dialog">
            <Heading slot="title">{words.leaving.title(label)}</Heading>
            <p>{words.leaving.detail}</p>
            <div className="buttons">
              <MeantButton
                seen={asked}
                tone="danger"
                onClick={() => {
                  release.current();
                  left();
                  setGoing(undefined);
                  going?.go();
                }}
              >
                {words.leaving.go}
              </MeantButton>
              <MeantButton
                seen={asked}
                isWayOut
                tone="main"
                autoFocus
                onClick={() => setGoing(undefined)}
              >
                {words.leaving.stay(label)}
              </MeantButton>
            </div>
          </Dialog>
        </Modal>
      </ModalOverlay>
    </section>
  );
};
