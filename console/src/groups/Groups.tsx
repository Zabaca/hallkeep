import { useOrganization } from "../api/organization.ts";
import { useList } from "../api/read.ts";
import { thingId } from "../app/areas.ts";
import { Page, PageHead } from "../app/Page.tsx";
import { useOpen } from "../frame/use-open.ts";
import { Button } from "../kit/Button.tsx";
import { RuledList } from "../kit/RuledList.tsx";
import { byName } from "../lib/by-name.ts";
import { ready } from "../lib/load.ts";
import { More } from "../log/Happened.tsx";
import { words } from "./groups.words.ts";

export default function Groups() {
  const organization = useOrganization();
  const groups = useList("/groups", {});
  const { open, show } = useOpen();
  const { load, more } = groups;
  // Sorted once all of them are here; before that, a name could come after the end of the list.
  const all = load.state === "ready" && more === undefined;
  return (
    <Page title={words.title}>
      <div className="stack-tight">
        <PageHead
          title={all && load.value.length > 0 ? words.count(load.value.length) : words.title}
        >
          {organization.may("manage_groups") && (
            <Button onClick={() => show("new-group")}>{words.add}</Button>
          )}
        </PageHead>
        <RuledList
          label={words.title}
          of={
            load.state === "ready"
              ? ready(
                  byName(load.value, (group) => (all ? group.title : "")).map((group) => ({
                    id: thingId("group", group.id),
                    kind: "group",
                    name: group.title,
                    meta: group.name,
                  })),
                )
              : load
          }
          empty={{ title: words.empty.title, children: words.empty.detail }}
          selected={open}
          onOpen={show}
        />
        <More of={groups} />
      </div>
    </Page>
  );
}
