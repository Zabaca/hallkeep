import { type ReactNode, useEffect, useRef, useState } from "react";
import {
  Button as AriaButton,
  Dialog,
  DialogTrigger,
  Heading,
  Modal,
  ModalOverlay,
} from "react-aria-components";
import { type Problem, ProblemError } from "../lib/problem.ts";
import { useAction } from "../lib/use-action.ts";
import { type Act, Button, buttonClass, type Tone } from "./Button.tsx";
import { words } from "./Confirm.words.ts";
import { ProblemView } from "./ProblemView.tsx";
import "./Confirm.css";

/**
 * Asks before something is lost, naming what. The way out has the focus, the button that
 * goes on says what it does, and while it runs the dialog cannot be dismissed.
 */
export const Confirm = ({
  trigger,
  triggerSaid,
  tone = "danger",
  title,
  lost,
  note,
  yes,
  no,
  waits = false,
  unless,
  unread,
  isLoss = true,
  onGone,
}: {
  /** What goes on all the same, when someone could think that it goes too. */
  note?: ReactNode;
  trigger: string;
  /** What a screen reader calls the button, where the same words stand on several. It holds them. */
  triggerSaid?: string | undefined;
  tone?: Tone;
  /** "Remove Grafana?" */
  title: string;
  /** Each thing that goes, in a sentence of its own. */
  lost: string[];
  yes: Omit<Act, "action"> & { action: (isKnown: boolean) => unknown };
  /** The way out, saying what stays: "Keep Grafana". */
  no: string;
  /** While what goes is still being read: the yes waits for it, or it would be given blind. */
  waits?: boolean;
  /**
   * The code of a refusal of something that whoever is asked can know better than Hallkeep. Once it came, the yes waits
   * for a tick by what they know, and is told of it.
   */
  unless?: { code: string; label: string; note: string };
  /** Why what goes could not be read, so that a yes that waits for it says why, with another try. */
  unread?: { problem: Problem; retry?: (() => void) | undefined } | undefined;
  /** Not where nothing goes, and it only cannot be taken back or reaches further than it seems. */
  isLoss?: boolean;
  /** The page took it away while it was open and nobody had answered it. Whoever read it is told so there. */
  onGone?: () => void;
}) => {
  const [open, setOpen] = useState(false);
  const [refused, setRefused] = useState(false);
  const [known, setKnown] = useState(false);
  const { busy, problem, run, clear } = useAction();
  const turn = (next: boolean) => {
    clear();
    setRefused(false);
    setKnown(false);
    setOpen(next);
  };
  const act = async () => {
    try {
      await yes.action(known);
    } catch (thrown) {
      if (thrown instanceof ProblemError && thrown.problem.code === unless?.code) setRefused(true);
      throw thrown;
    }
  };
  const gone = useRef<() => void>(undefined);
  gone.current = open && !busy ? onGone : undefined;
  useEffect(() => () => gone.current?.(), []);
  return (
    <DialogTrigger
      isOpen={open}
      onOpenChange={(next) => {
        if (!busy) turn(next);
      }}
    >
      <AriaButton
        className={buttonClass(tone)}
        {...(triggerSaid === undefined ? {} : { "aria-label": triggerSaid })}
      >
        {trigger}
      </AriaButton>
      <ModalOverlay className="overlay" isDismissable={!busy} isKeyboardDismissDisabled={busy}>
        <Modal className="modal">
          <Dialog role="alertdialog" className="dialog">
            <Heading slot="title">{title}</Heading>
            <p>{isLoss ? words.lost : words.comes}</p>
            <ul className="lost">
              {lost.map((item) => (
                <li key={item}>{item}</li>
              ))}
            </ul>
            {note !== undefined && <p>{note}</p>}
            {unread !== undefined && (
              <ProblemView problem={unread.problem} onRetry={unread.retry} />
            )}
            {problem !== undefined && <ProblemView problem={problem} />}
            {refused && unless !== undefined && (
              <label className="check under">
                <input
                  type="checkbox"
                  checked={known}
                  disabled={busy}
                  onChange={(event) => setKnown(event.target.checked)}
                />
                <b>{unless.label}</b>
                <span className="soft">{unless.note}</span>
              </label>
            )}
            <div className="buttons">
              <Button
                tone="danger"
                busy={busy}
                aria-disabled={waits || (refused && !known)}
                busyLabel={yes.busyLabel}
                onClick={async () => {
                  if (await run(act)) turn(false);
                }}
              >
                {yes.label}
              </Button>
              <Button tone="main" autoFocus aria-disabled={busy} onClick={() => turn(false)}>
                {no}
              </Button>
            </div>
          </Dialog>
        </Modal>
      </ModalOverlay>
    </DialogTrigger>
  );
};
