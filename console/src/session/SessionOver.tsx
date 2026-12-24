import { useEffect, useState } from "react";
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
  useEffect(() => {
    onSessionOver(() => setOver(true));
    return () => onSessionOver(() => {});
  }, []);
  return (
    <ModalOverlay className="overlay" isOpen={over} onOpenChange={setOver}>
      <Modal className="modal">
        <Dialog role="alertdialog" className="dialog">
          <Heading slot="title">{words.title}</Heading>
          <p>{words.detail}</p>
          <ActionButton
            tone="go"
            label={words.signIn}
            busyLabel={words.going}
            action={async () => {
              if (await signInAgain(caller.id)) setOver(false);
            }}
          >
            <Button onClick={() => setOver(false)}>{words.later}</Button>
          </ActionButton>
        </Dialog>
      </Modal>
    </ModalOverlay>
  );
};
