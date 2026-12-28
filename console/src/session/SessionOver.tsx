import { useEffect, useRef, useState } from "react";
import { Dialog, Heading, Modal, ModalOverlay } from "react-aria-components";
import { onSessionOver } from "../api/client.ts";
import { useOrganization } from "../api/organization.ts";
import { ActionButton, Button } from "../kit/Button.tsx";
import { words } from "./SessionOver.words.ts";
import { signInAgain } from "./sign-in.ts";
import "../kit/Confirm.css";

/**
 * Stands over the page once the API says that nobody is signed in any more. The page stays under it
 * as it is, and forms are there again after signing in.
 */
export const SessionOver = () => {
  const { caller } = useOrganization();
  const [over, setOver] = useState(false);
  /** When the question was last put aside: what was asked before then does not put it again. */
  const aside = useRef(0);
  const close = () => {
    aside.current = performance.now();
    setOver(false);
  };
  useEffect(() => {
    onSessionOver((asked) => {
      if (asked >= aside.current) setOver(true);
    });
    return () => onSessionOver(() => {});
  }, []);
  return (
    <ModalOverlay className="overlay" isOpen={over} onOpenChange={(open) => !open && close()}>
      <Modal className="modal">
        <Dialog role="alertdialog" className="dialog">
          <Heading slot="title">{words.title}</Heading>
          <p>{words.detail}</p>
          <ActionButton
            tone="go"
            label={words.signIn}
            busyLabel={words.going}
            action={async () => {
              if (await signInAgain(caller.id)) close();
            }}
          >
            <Button onClick={close}>{words.later}</Button>
          </ActionButton>
        </Dialog>
      </Modal>
    </ModalOverlay>
  );
};
