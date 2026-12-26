import type { Answer } from "../api/client.ts";
import { useApi } from "../api/organization.ts";
import { type Read, readAgain, useInLists } from "../api/read.ts";
import { useOpen } from "../frame/use-open.ts";
import { Confirm } from "../kit/Confirm.tsx";
import { words } from "./App.words.ts";
import { heldTo } from "./held-to.ts";
import type { Users } from "./Secret.tsx";
import { words as secretWords } from "./Secret.words.ts";

type AppInFull = Answer<"get", "/apps/{app}">;

/** Turning an app off, and removing it. Each says first who loses what. */
export const Ends = ({
  read,
  app,
  users,
}: {
  read: Read<AppInFull>;
  app: AppInFull;
  users: Users | undefined;
}) => {
  const api = useApi();
  const inLists = useInLists();
  const { close } = useOpen();
  const { title } = app;
  const ours = users === undefined || users.n === 0 ? [] : [words.who(users.n, users.more, title)];
  const theirs =
    users === undefined || users.others === 0 ? [] : [secretWords.others(users.others)];
  const who = [...ours, ...theirs];
  const front = app.oidc.front_check_address === null ? [] : [words.remove.front];
  return (
    <div className="buttons">
      {app.enabled && (
        <Confirm
          trigger={words.off.trigger(title)}
          tone="plain"
          title={words.off.title(title)}
          lost={[...who, words.off.ends(title), words.off.kept]}
          yes={{
            label: words.off.yes(title),
            busyLabel: words.off.busy,
            action: () =>
              heldTo(read, async (version) => {
                const params = { app: app.id };
                const made = await api.patch(
                  "/apps/{app}",
                  params,
                  { enabled: false },
                  { version },
                );
                read.put(made);
                readAgain();
              }),
          }}
          no={words.off.no(title)}
        />
      )}
      <Confirm
        trigger={words.remove.trigger(title)}
        title={words.remove.title(title)}
        lost={[...who, words.remove.access, words.remove.secrets, ...front]}
        yes={{
          label: words.remove.yes(title),
          busyLabel: words.remove.busy,
          action: () =>
            heldTo(read, async (version) => {
              await api.remove("/apps/{app}", { app: app.id }, { version });
              inLists("/apps", (all) => all.filter((one) => one.id !== app.id));
              close();
              readAgain();
            }),
        }}
        no={words.remove.no(title)}
      />
    </div>
  );
};
