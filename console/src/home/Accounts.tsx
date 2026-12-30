import type { Answer } from "../api/client.ts";
import { useApi, useOrganization } from "../api/organization.ts";
import { addressIn, thingId } from "../app/areas.ts";
import { ActionButton } from "../kit/Button.tsx";
import { words } from "./Home.words.ts";

export type ToSeeTo = Answer<"get", "/provisioning">["apps"][number];

/** What somebody can do about the accounts in an app, one block for each app. */
export const Accounts = ({ app, fresh }: { app: ToSeeTo; fresh: () => Promise<unknown> }) => {
  const api = useApi();
  const { name } = useOrganization();
  const { id, title } = app.app;
  const asked = app.waiting - app.not_done;
  const { stopped } = app;
  return (
    <div className="home-owed stack-tight">
      {stopped !== null && (
        <p>
          {words.accounts.stopped(title)} {stopped.detail}
          {/* A request of the API is not for this page. */}
          {!stopped.fix.includes('"') && ` ${stopped.fix}`}
        </p>
      )}
      {asked > 0 && <p>{words.accounts.waits(asked, title)}</p>}
      {app.not_done > 0 && <p>{words.accounts.notDone(app.not_done, title)}</p>}
      <p>
        <a href={addressIn(name, `apps?open=${thingId("app", id)}`)}>
          {words.accounts.open(title)}
        </a>
      </p>
      {app.not_done > 0 && stopped === null && (
        <ActionButton
          label={words.accounts.again(title)}
          busyLabel={words.accounts.trying}
          action={async () => {
            await api.post("/apps/{app}/provisioning/again", { app: id }, undefined);
            await fresh();
          }}
        />
      )}
    </div>
  );
};
