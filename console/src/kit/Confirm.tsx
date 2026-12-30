import { useEffect, useRef, useState } from "react";
import {
  Button as AriaButton,
  Dialog,
  DialogTrigger,
  Heading,
  Modal,
  ModalOverlay,
} from "react-aria-components";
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
  tone = "danger",
  title,
  lost,
  note,
  yes,
  no,
  waits = false,
  isLoss = true,
  onGone,
}: {
  /** What goes on all the same, when someone could think that it goes too. */
  note?: string | undefined;
  trigger: string;
  tone?: Tone;
  /** "Remove Grafana?" */
  title: string;
  /** Each thing that goes, in a sentence of its own. */
  lost: string[];
  yes: Act;
  /** The way out, saying what stays: "Keep Grafana". */
  no: string;
  /** While what goes is still being read: the yes waits for it, or it would be given blind. */
  waits?: boolean;
  /** Not where nothing goes, and it only cannot be taken back or reaches further than it seems. */
  isLoss?: boolean;
  /** The page took it away while it was open and nobody had answered it. Whoever read it is told so there. */
  onGone?: () => void;
}) => {
  const [open, setOpen] = useState(false);
  const { busy, problem, run, clear } = useAction();
  const gone = useRef<() => void>(undefined);
  gone.current = open && !busy ? onGone : undefined;
  useEffect(() => () => gone.current?.(), []);
  return (
    <DialogTrigger
      isOpen={open}
      onOpenChange={(next) => {
        if (busy) return;
        clear();
        setOpen(next);
      }}
    >
      <AriaButton className={buttonClass(tone)}>{trigger}</AriaButton>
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
            {problem !== undefined && <ProblemView problem={problem} />}
            <div className="buttons">
              <Button
                tone="danger"
                busy={busy}
                aria-disabled={waits}
                busyLabel={yes.busyLabel}
                onClick={async () => {
                  if (await run(yes.action)) setOpen(false);
                }}
              >
                {yes.label}
              </Button>
              <Button
                tone="main"
                autoFocus
                aria-disabled={busy}
                onClick={() => {
                  clear();
                  setOpen(false);
                }}
              >
                {no}
              </Button>
            </div>
          </Dialog>
        </Modal>
      </ModalOverlay>
    </DialogTrigger>
  );
};
