import type { Answer } from "../../../api/client.ts";
import { useApi, useOrganization } from "../../../api/organization.ts";
import { useList } from "../../../api/read.ts";
import { Handle } from "../../../app/Page.tsx";
import { ActionButton } from "../../../kit/Button.tsx";
import { RestingList } from "../../../kit/RestingList.tsx";
import { inASentence } from "../../when.ts";
import { words } from "./Certificate.words.ts";
import {
  type App,
  activeOf,
  goOver,
  type Key,
  type Login,
  newOf,
  oldOf,
  type usersOf,
} from "./keys.ts";
import { OneCertificate } from "./OneCertificate.tsx";

type Entry = Answer<"get", "/audit-log">["items"][number];

/** What was done to the certificate: at which app, when it was one, or to be rid of which. */
export type Done = (
  made: Promise<unknown>,
  says: string,
  of?: { app?: App; old?: Key },
) => Promise<void>;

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
  const organization = useOrganization();
  const may = organization.may("manage_apps");
  const [active, next, before] = [activeOf(login), newOf(login), oldOf(login)];
  const wentOver = (app: App) =>
    since.find(
      ({ details, at }) =>
        "app" in details &&
        (details.app as { id: string }).id === app.id &&
        "key" in details &&
        details.key === next?.id &&
        Date.parse(at) >= Date.parse(active?.since ?? at),
    )?.at;
  return (
    <RestingList className="ruled certificate-apps" aria-label={words.list}>
      {users.map(({ app, isOld }) => {
        const at = isOld ? undefined : wentOver(app);
        const uses = isOld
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
              {!app.enabled
                ? `. ${words.off}`
                : app.grants === 0 && `. ${words.unused(organization.title)}`}
            </p>
            {may && isOld && next !== undefined && next.certificate !== null && (
              <details className="quiet-details">
                <summary>{words.change(app.title)}</summary>
                <ol className="certificate-steps stack-tight">
                  <li>{words.stay(app.title)}</li>
                  <li>
                    {words.put(app.title)}
                    <OneCertificate of={next.certificate} />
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
                        done(
                          goOver(api, next, app.id),
                          app.grants > 0
                            ? words.changed(app.title)
                            : words.changedUntried(app.title, organization.title),
                          { app },
                        )
                      }
                    />
                  </li>
                  <li>{words.after(app.title)}</li>
                </ol>
              </details>
            )}
            {may && !isOld && before !== undefined && before.certificate !== null && (
              <>
                <details className="quiet-details">
                  <summary>{words.needsOld(app.title)}</summary>
                  <OneCertificate of={before.certificate} />
                </details>
                <ActionButton
                  label={words.back(app.title)}
                  busyLabel={words.goingBack}
                  action={() => done(goOver(api, before, app.id), words.wentBack(app.title))}
                />
              </>
            )}
          </li>
        );
      })}
    </RestingList>
  );
};
