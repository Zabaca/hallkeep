import { useApi, useOrganization } from "../../api/organization.ts";
import { type Read, readAgain } from "../../api/read.ts";
import { ActionButton } from "../../kit/Button.tsx";
import { Confirm } from "../../kit/Confirm.tsx";
import { ProblemError } from "../../lib/problem.ts";
import { heldTo } from "../held-to.ts";
import { words as closing } from "./Accounts.words.ts";
import type { Provisioning } from "./looked.ts";
import { words } from "./Questions.words.ts";

/**
 * Whose the workspace is that the token leads to, which nobody but a person can know. With that said, accounts are closed
 * without asking, so the number of those that wait for it goes with the word.
 */
export const Workspace = ({ is, read }: { is: Provisioning; read: Read<Provisioning> }) => {
  const api = useApi();
  const { title: own, role } = useOrganization();
  const say = words.workspace;
  const app = is.app.title;
  const deletes = is.connection?.closing === "delete";
  const send = (body: { own: boolean; closes?: number }) =>
    heldTo(read, async (version) => {
      const held = version === undefined ? {} : { version };
      const path = "/apps/{app}/provisioning/workspace";
      try {
        read.put(await api.post(path, { app: is.app.id }, body, held));
      } catch (thrown) {
        const { code } = thrown instanceof ProblemError ? thrown.problem : { code: "" };
        // By now it closes another number, which is read and stands in the same dialog then.
        if (code === "question_outdated") await read.fresh();
        throw thrown;
      }
      readAgain();
    });
  if (is.own_workspace) {
    return (
      <>
        <p>
          {say.said(own, app, deletes)}{" "}
          {is.waiting_for_owner > 0 ? say.ownersStill(is.waiting_for_owner) : say.unlessOwner}{" "}
          {role === "owner" && say.forOwner}
        </p>
        <ActionButton
          label={say.back}
          busyLabel={say.takingBack}
          action={() => send({ own: false })}
        />
      </>
    );
  }
  return (
    <>
      <p>{closing.closesNone(app, own)}</p>
      <div className="buttons">
        <Confirm
          tone="plain"
          trigger={say.trigger}
          title={say.ask(own)}
          lost={[
            ...(is.closed_when_said > 0 ? [say.waiting(is.closed_when_said, deletes)] : []),
            say.from(app, own, deletes),
            ...(role === "owner"
              ? []
              : [
                  ...(is.waiting_for_owner > 0 ? [say.ownersWait(is.waiting_for_owner)] : []),
                  say.ownersStay,
                ]),
          ]}
          isLoss={false}
          note={say.look(app)}
          yes={{
            label: say.yes(own),
            busyLabel: say.busy,
            action: () => send({ own: true, closes: is.closed_when_said }),
          }}
          no={say.no}
        />
      </div>
    </>
  );
};
