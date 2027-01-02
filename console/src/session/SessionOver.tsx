import { useEffect, useRef, useState } from "react";
import { Dialog, Heading, Modal, ModalOverlay } from "react-aria-components";
import { onSessionOver } from "../api/client.ts";
import { useOrganization } from "../api/organization.ts";
import { MeantButton } from "../kit/MeantButton.tsx";
import { ProblemView } from "../kit/ProblemView.tsx";
import { loadAgain } from "../lib/leaving.ts";
import { useAction } from "../lib/use-action.ts";
import { words } from "./SessionOver.words.ts";
import { goSignIn, signInAgain } from "./sign-in.ts";
import { useSomebodyElse } from "./who.ts";
import "../kit/Confirm.css";

/**
 * Stands over the page once the API says that nobody is signed in any more, or somebody else is. The
 * page stays under it as it is, and forms are there again after signing in.
 */
export const SessionOver = () => {
  const { id, caller } = useOrganization();
  const [over, setOver] = useState(false);
  const other = useSomebodyElse();
  /** Which of the others was put aside: the next thing that is not sent brings it up again. */
  const [seen, setSeen] = useState<typeof other>();
  /** When the question was last put aside: what was asked before then does not put it again. */
  const aside = useRef(0);
  const { busy, problem, run } = useAction();
  const asked = useRef<HTMLElement>(null);
  const isOther = other !== undefined && other !== seen;
  const here = other?.find((one) => one.id === id);
  const named = here?.caller_name ?? other?.find((one) => one.caller_name !== null)?.caller_name;
  /** Where it asks for another sign-in first, nothing says whether it is them or another. */
  const unsaid = isOther && named === undefined && here?.role === null ? here : undefined;
  const isAnother = isOther && unsaid === undefined;
  const name = named ?? words.other.someone;
  const close = () => {
    aside.current = performance.now();
    setOver(false);
    setSeen(other);
  };
  useEffect(() => {
    onSessionOver((asked) => {
      if (asked >= aside.current) setOver(true);
    });
    return () => onSessionOver(() => {});
  }, []);
  return (
    <ModalOverlay
      className="overlay"
      isOpen={over || isOther}
      onOpenChange={(open) => !open && close()}
    >
      <Modal className="modal">
        <Dialog ref={asked} role="alertdialog" className="dialog">
          <Heading slot="title">
            {isAnother
              ? words.other.title(name)
              : unsaid === undefined
                ? words.title
                : words.unsaid.title(unsaid.title)}
          </Heading>
          {isAnother ? (
            <>
              <p>{words.other.detail(name)}</p>
              <p>{words.other.kept(caller.name, name)}</p>
            </>
          ) : unsaid === undefined ? (
            <p>{words.detail(caller.name)}</p>
          ) : (
            <>
              <p>{words.unsaid.detail}</p>
              <p>{words.unsaid.kept}</p>
            </>
          )}
          {problem !== undefined && <ProblemView problem={problem} />}
          {/* It comes up under a press, so none of these takes the second click of a double click. */}
          <div className="buttons">
            {isAnother ? (
              <>
                <MeantButton seen={asked} tone="go" onClick={goSignIn}>
                  {words.other.again(caller.name)}
                </MeantButton>
                <MeantButton seen={asked} tone="danger" onClick={loadAgain}>
                  {words.other.go(name)}
                </MeantButton>
              </>
            ) : (
              <MeantButton
                seen={asked}
                tone="go"
                busy={busy}
                busyLabel={words.going}
                onClick={() =>
                  run(async () => {
                    if (await signInAgain(caller.id)) close();
                  })
                }
              >
                {words.signIn}
              </MeantButton>
            )}
            <MeantButton seen={asked} isWayOut onClick={close}>
              {words.later}
            </MeantButton>
          </div>
        </Dialog>
      </Modal>
    </ModalOverlay>
  );
};
