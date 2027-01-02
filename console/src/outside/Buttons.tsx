import { useApi, useOrganization } from "../api/organization.ts";
import { type Read, readAgain } from "../api/read.ts";
import type { components } from "../api/schema.ts";
import { useOpen } from "../frame/use-open.ts";
import { Confirm } from "../kit/Confirm.tsx";
import { CopyAs } from "../kit/CopyAs.tsx";
import { moveFocus } from "../lib/focus.ts";
import type { Load } from "../lib/load.ts";
import { ProblemError, toProblem } from "../lib/problem.ts";
import { say } from "../lib/say.ts";
import { words } from "./Outside.words.ts";
import { commandOf, customersOf, type Login, notCounted } from "./outside.ts";
import { words as saml } from "./Saml.words.ts";

type LetIn = components["schemas"]["OutsideLoginLetIn"];

/** The command that makes one like it, and the way to remove one that is off. */
export const Buttons = ({
  login,
  read,
  came,
}: {
  login: Login;
  read: Read<Login>;
  /** Whom it let in: what goes with it is read before there is a yes to its removal. */
  came: Load<LetIn>;
}) => {
  const api = useApi();
  const may = useOrganization().may("change_organization");
  const { close } = useOpen();
  const counts = came.state === "ready" ? came.value : undefined;
  const command = commandOf(login);
  return (
    <div className="buttons">
      {command !== undefined && <CopyAs command={command} />}
      {may && !login.enabled && (
        <Confirm
          trigger={words.one.remove(login.title)}
          title={words.one.removeTitle(login.title)}
          lost={[
            login.kind === "saml" ? saml.removeLost : words.one.removeLost,
            ...(login.customers_of.length > 0
              ? [words.customers.remove(customersOf(login), login.title)]
              : []),
            ...(login.kind === "google" || login.kind === "github"
              ? [words.customers.removeGone]
              : []),
            ...(counts?.people.connected
              ? [words.one.removePeople(counts.people.connected), words.one.removeConnected]
              : []),
            ...(counts?.people.no_way ? [words.off.noWay(counts.people.no_way)] : []),
            ...(counts?.people.connected ? notCounted(counts.people) : []),
            ...(counts?.agents_in_all ? [words.one.removeAgents(counts.agents_in_all)] : []),
          ]}
          waits={counts === undefined}
          unread={came.state === "failed" ? came : undefined}
          no={words.one.keep(login.title)}
          yes={{
            label: words.one.remove(login.title),
            busyLabel: words.one.removing,
            action: async () => {
              const at = { outside_login: login.id };
              const sent = api.remove("/outside-logins/{outside_login}", at, {
                version: read.version,
              });
              await sent.catch(async (thrown) => {
                // It may have been changed meanwhile. The next press is on what stands there now.
                await readAgain();
                if (toProblem(thrown).code !== "version_old") throw thrown;
                const title = words.one.removeChanged;
                throw new ProblemError({ code: "version_old", title, detail: "" });
              });
              say(words.one.removed(login.title));
              close();
              await readAgain();
              // The page closed under the dialog, when nothing behind it could take the focus yet.
              requestAnimationFrame(() => moveFocus(document.getElementById("main")));
            },
          }}
        />
      )}
    </div>
  );
};
