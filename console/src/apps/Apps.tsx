import type { Answer } from "../api/client.ts";
import { useOrganization } from "../api/organization.ts";
import { useAll, useList } from "../api/read.ts";
import { thingId } from "../app/areas.ts";
import { Page, PageHead, Section } from "../app/Page.tsx";
import { useOpen } from "../frame/use-open.ts";
import { Button } from "../kit/Button.tsx";
import { CopyAs } from "../kit/CopyAs.tsx";
import { RuledList, type State } from "../kit/RuledList.tsx";
import { byName } from "../lib/by-name.ts";
import { loading, ready } from "../lib/load.ts";
import { More } from "../log/Happened.tsx";
import { words } from "./Apps.words.ts";
import { Offers, useOffers } from "./Offers.tsx";

type Listed = Answer<"get", "/apps">["items"][number];

/** What is wrong with an app, which its row says, and only then. */
const troubleOf = (app: Listed, organization: string): State | undefined => {
  if (!app.enabled) return { tone: "plain", text: words.off };
  // Of one that nobody ever got into, anybody's request could say so.
  if (app.sign_ins?.state === "stopped" && app.sign_ins.ever_worked) {
    return { tone: "bad", text: words.broken };
  }
  return app.grants === 0 ? { tone: "plain", text: words.nobody(organization) } : undefined;
};

export default function Apps() {
  const organization = useOrganization();
  const apps = useList("/apps", {});
  const { open, show } = useOpen();
  const { load, more } = apps;
  // Sorted once all of them are here; before that, a name could come after the end of the list.
  const all = load.state === "ready" && more === undefined;
  const others = useAll("/apps-from-others", {}).load;
  const none = all && load.value.length === 0;
  // An organization may have only what others opened to it, and "No apps yet" would be wrong there.
  const onlyOthers = none && others.state === "ready" && others.value.length > 0;
  // What is offered stands above them, and would push them down when it came later.
  const offers = useOffers();
  const waits = offers.waits || (none && others.state === "loading");
  const own = waits ? loading : load;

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
        <Offers of={offers.of} />
        {!onlyOthers && (
          <RuledList
            label={words.title}
            of={
              own.state === "ready"
                ? ready(
                    byName(own.value, (app) => (all ? app.title : "")).map((app) => ({
                      id: thingId("app", app.id),
                      kind: "app" as const,
                      name: app.title,
                      state: troubleOf(app, organization.title),
                    })),
                  )
                : own
            }
            empty={{ title: words.empty.title, children: words.empty.detail }}
            selected={open}
            onOpen={show}
          />
        )}
        <More of={apps} />
        {all && load.value.length > 0 && (
          <div>
            <CopyAs command={words.command} file={words.file} />
          </div>
        )}
        {(others.state === "failed" || (others.state === "ready" && others.value.length > 0)) && (
          <Section title={words.others.title}>
            <RuledList
              label={words.others.title}
              of={
                others.state === "ready"
                  ? ready(
                      byName(others.value, (app) => app.title).map((app) => ({
                        id: thingId("app-from-other", app.id),
                        kind: "app" as const,
                        name: app.title,
                        meta: words.others.of(app.from),
                        state: app.enabled
                          ? undefined
                          : { tone: "plain" as const, text: words.off },
                      })),
                    )
                  : others
              }
              empty={{ title: words.others.title }}
              selected={open}
              onOpen={show}
            />
            <div>
              <CopyAs command={words.others.command} />
            </div>
          </Section>
        )}
      </div>
    </Page>
  );
}
