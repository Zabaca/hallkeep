import { useOrganization } from "../api/organization.ts";
import { useList } from "../api/read.ts";
import { thingId } from "../app/areas.ts";
import { Page, PageHead } from "../app/Page.tsx";
import { useOpen } from "../frame/use-open.ts";
import { Button } from "../kit/Button.tsx";
import { CopyAs } from "../kit/CopyAs.tsx";
import { RuledList } from "../kit/RuledList.tsx";
import { byName } from "../lib/by-name.ts";
import { ready } from "../lib/load.ts";
import { More } from "../log/Happened.tsx";
import { words } from "./Apps.words.ts";

/** How many names of those who have access a line shows. */
const NAMED = 2;

export default function Apps() {
  const organization = useOrganization();
  const apps = useList("/apps", {});
  const access = useList("/access", {});
  const { open, show } = useOpen();
  const { load, more } = apps;
  // Sorted once all of them are here; before that, a name could come after the end of the list.
  const all = load.state === "ready" && more === undefined;

  const whoHas = (app: string, grants: number): string => {
    if (grants === 0) return words.nobody;
    // Said by name only when all the access that there is was read.
    if (access.load.state !== "ready" || access.more !== undefined) return words.given(grants);
    const names = access.load.value
      .filter((one) => one.app.id === app)
      .map((one) => one.group?.title ?? one.person?.name ?? "");
    return words.some(names.slice(0, NAMED), Math.max(0, names.length - NAMED));
  };

  return (
    <Page title={words.title}>
      <div className="stack-tight">
        <PageHead
          title={all && load.value.length > 0 ? words.count(load.value.length) : words.title}
        >
          {organization.may("manage_apps") && (
            <Button tone="main" onClick={() => show("new-app")}>
              {words.add}
            </Button>
          )}
        </PageHead>
        <RuledList
          label={words.title}
          of={
            load.state === "ready"
              ? ready(
                  byName(load.value, (app) => (all ? app.title : "")).map((app) => ({
                    id: thingId("app", app.id),
                    kind: "app" as const,
                    name: app.title,
                    meta: app.enabled ? whoHas(app.id, app.grants) : words.off,
                  })),
                )
              : load
          }
          empty={{ title: words.empty.title, children: words.empty.detail }}
          selected={open}
          onOpen={show}
        />
        <More of={apps} />
        {all && load.value.length > 0 && (
          <div>
            <CopyAs command={words.command} file={words.file} />
          </div>
        )}
      </div>
    </Page>
  );
}
