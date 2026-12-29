import { useApi } from "../api/organization.ts";
import { useRead } from "../api/read.ts";
import { thingId } from "../app/areas.ts";
import { Section, Thing } from "../app/Page.tsx";
import { useOpen } from "../frame/use-open.ts";
import { Button } from "../kit/Button.tsx";
import { Loaded } from "../kit/Loaded.tsx";
import { words } from "./Look.words.ts";
import { LookForm } from "./LookForm.tsx";
import { summary } from "./look.ts";

/** What the line on an app's page and the thing beside it are called. */
const KIND = "app-look";

/**
 * On an app's page, for whoever may change the app: what is set for it, and the way to change it. The form
 * opens in place of the page, where it has one "Advanced" and one "Save" to itself.
 */
export const AppLookLine = ({ app }: { app: string }) => {
  const { show } = useOpen();
  const read = useRead("/apps/{app}/look", { app });
  return (
    <Section title={words.ofApp}>
      <Loaded of={read.load} what={words.ofApp} rows={1}>
        {(look) => (
          <>
            <p>{summary(look, words.organizations)}</p>
            <div className="buttons">
              <Button onClick={() => show(thingId(KIND, app))}>{words.changeLook}</Button>
            </div>
          </>
        )}
      </Loaded>
    </Section>
  );
};

/** Beside the list of apps, as `app-look.<id>`. */
export default function AppLook({ id: app }: { id: string }) {
  const api = useApi();
  const { show } = useOpen();
  const read = useRead("/apps/{app}/look", { app });
  const its = useRead("/apps/{app}", { app });
  const title = its.load.state === "ready" ? its.load.value.title : undefined;
  return (
    <Thing
      of={read.load}
      kind={words.ofApp}
      title={() => title ?? words.ofApp}
      under={(look) => summary(look, words.organizations)}
    >
      {(look) => (
        <>
          {title !== undefined && (
            <p>
              <button
                type="button"
                className="link-button"
                onClick={() => show(thingId("app", app))}
              >
                {words.backTo(title)}
              </button>
            </p>
          )}
          <LookForm
            look={look}
            at={{
              name: `app.${app}.look`,
              read,
              change: (body, version) => api.patch("/apps/{app}/look", { app }, body, { version }),
              picture: (dark, picture) => {
                const path = dark ? "/apps/{app}/look/picture-dark" : "/apps/{app}/look/picture";
                return picture === null
                  ? api.remove(path, { app })
                  : api.put(path, { app }, { picture });
              },
            }}
          />
        </>
      )}
    </Thing>
  );
}
