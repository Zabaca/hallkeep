import type { Answer } from "../api/client.ts";
import { useApi } from "../api/organization.ts";
import { type Read, readAgain, useInLists } from "../api/read.ts";
import { useOpen } from "../frame/use-open.ts";
import { Confirm } from "../kit/Confirm.tsx";
import { ProblemError } from "../lib/problem.ts";
import { words } from "./App.words.ts";
import { forGood, kindsOf } from "./for-good.ts";
import { heldTo } from "./held-to.ts";
import { type Users, whoLoses } from "./Secret.tsx";

type AppInFull = Answer<"get", "/apps/{app}">;

/** What goes too stands in the dialog by then, read again, so the answer does not say it once more. */
const saidAbove = (thrown: unknown): never => {
  if (thrown instanceof ProblemError && thrown.problem.code === "goes_for_good") {
    throw new ProblemError({ ...thrown.problem, ...words.remove.more });
  }
  throw thrown;
};

/** Turning an app off, and removing it. Each says first who loses what. */
export const Ends = ({
  read,
  app,
  users,
}: {
  read: Read<AppInFull>;
  app: AppInFull;
  users: Users;
}) => {
  const api = useApi();
  const inLists = useInLists();
  const { close } = useOpen();
  const { title } = app;
  const who = whoLoses(users, title, (n, more) => words.who(n, more, title));
  const waits = users === "reading";
  // Hallkeep tells an app that uses SAML nothing, so nobody is out of it by this, and it has no secret.
  const bySaml = app.oidc === null;
  const connection = app.for_good.saml ? [] : [words.remove.connection];
  const gone = bySaml ? [...connection, words.remove.staysIn(title)] : [words.remove.secrets];
  const front = app.oidc?.front_check_address ? [words.remove.front] : [];
  return (
    <div className="buttons">
      {app.enabled && (
        <Confirm
          trigger={words.off.trigger(title)}
          tone="plain"
          title={words.off.title(title)}
          lost={[
            ...who,
            bySaml ? words.off.staysIn(title) : words.off.ends(title),
            ...(app.for_good.accounts > 0 ? [words.off.accounts(title)] : []),
            words.off.kept,
          ]}
          waits={waits}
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
        lost={[...who, ...forGood(app.for_good), words.remove.access, ...gone, ...front]}
        waits={waits}
        yes={{
          label: words.remove.yes(title),
          busyLabel: words.remove.busy,
          action: () =>
            heldTo(read, async (version) => {
              // What was said here. When something of another kind goes too by now, nothing is removed.
              const said = { for_good: kindsOf(app.for_good) };
              await api.remove("/apps/{app}", { app: app.id }, { version }, said);
              inLists("/apps", (all) => all.filter((one) => one.id !== app.id));
              close();
              readAgain();
            }).catch(saidAbove),
        }}
        no={words.remove.no(title)}
      />
    </div>
  );
};
