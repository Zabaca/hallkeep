import { useApi } from "../api/organization.ts";
import { useRead } from "../api/read.ts";
import { Section } from "../app/Page.tsx";
import { Loaded } from "../kit/Loaded.tsx";
import { words } from "./Look.words.ts";
import { LookForm } from "./LookForm.tsx";

/** Of one app, on its page. For whoever may change the app. */
export const AppLook = ({ app }: { app: string }) => {
  const api = useApi();
  const read = useRead("/apps/{app}/look", { app });
  return (
    <Section title={words.ofApp}>
      <Loaded of={read.load} what={words.ofApp} rows={3}>
        {(look) => (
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
        )}
      </Loaded>
    </Section>
  );
};
