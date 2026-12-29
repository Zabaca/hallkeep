import type { Answer } from "../../../api/client.ts";
import { useApi, useOrganization } from "../../../api/organization.ts";
import { useList } from "../../../api/read.ts";
import { Handle } from "../../../app/Page.tsx";
import { ActionButton } from "../../../kit/Button.tsx";
import { inASentence } from "../../when.ts";
import { words } from "./Certificate.words.ts";
import { type App, activeOf, besideOf, goOver, type Login, type usersOf } from "./keys.ts";
import { OneCertificate } from "./OneCertificate.tsx";

type Entry = Answer<"get", "/audit-log">["items"][number];

/** What was done to the certificate, and at which app, when it was one. */
export type Done = (made: Promise<unknown>, says: string, app?: App) => Promise<void>;

/** Each app with the certificate that it is answered with, and the way over to the new one and back. */
export const EachApp = (at: { login: Login; users: ReturnType<typeof usersOf>; done: Done }) =>
  useOrganization().may("read_audit_log") ? <WithTimes {...at} /> : <Rows {...at} since={[]} />;

const WithTimes = (at: Omit<Parameters<typeof Rows>[0], "since">) => {
  // One question for all of them. Whoever went over long ago stands there without a time.
  const { load } = useList("/audit-log", {}, { kind: "saml_app_key_changed" });
  return <Rows {...at} since={load.state === "ready" ? load.value : []} />;
};

const Rows = ({
  login,
  users,
  done,
  since,
}: {
  login: Login;
  users: ReturnType<typeof usersOf>;
  done: Done;
  since: readonly Entry[];
}) => {
  const api = useApi();
  const may = useOrganization().may("manage_apps");
  const [active, before] = [activeOf(login), besideOf(login)];
  const wentOver = (app: App) =>
    since.find(
      ({ details, at }) =>
        "app" in details &&
        (details.app as { id: string }).id === app.id &&
        Date.parse(at) >= Date.parse(active?.since ?? at),
    )?.at;
  return (
    <ul className="ruled certificate-apps" aria-label={words.list}>
      {users.map(({ app, stays }) => {
        const at = stays ? undefined : wentOver(app);
        const uses = stays
          ? words.isOld
          : at === undefined
            ? words.isNew
            : words.isNewSince(inASentence(at));
        return (
          <li key={app.id}>
            <p>
              <Handle kind="app" id={app.id} name={app.title} />
            </p>
            <p className="soft">
              {uses}
              {app.enabled && app.grants > 0 ? "" : `. ${words.unused}`}
            </p>
            {may && stays && active !== undefined && active.certificate !== null && (
              <details className="quiet-details">
                <summary>{words.change(app.title)}</summary>
                <ol className="certificate-steps stack-tight">
                  <li>{words.stay(app.title)}</li>
                  <li>
                    {words.put(app.title)}
                    <OneCertificate of={active.certificate} />
                    <ul>
                      <li>{words.two}</li>
                      <li>{words.one}</li>
                      <li>{words.reads}</li>
                    </ul>
                  </li>
                  <li>
                    <ActionButton
                      tone="main"
                      label={words.hasIt(app.title)}
                      busyLabel={words.changing}
                      action={() =>
                        done(goOver(api, active, app.id), words.changed(app.title), app)
                      }
                    />
                  </li>
                  <li>{words.after(app.title)}</li>
                </ol>
              </details>
            )}
            {may && !stays && before !== undefined && before.certificate !== null && (
              <ActionButton
                label={words.back(app.title)}
                busyLabel={words.goingBack}
                action={() => done(goOver(api, before, app.id), words.wentBack(app.title))}
              />
            )}
          </li>
        );
      })}
    </ul>
  );
};
