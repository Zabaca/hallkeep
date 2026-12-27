import { useEffect, useState } from "react";
import { useOrganization } from "../api/organization.ts";
import { useList } from "../api/read.ts";
import { thingId } from "../app/areas.ts";
import { Page, PageHead } from "../app/Page.tsx";
import { useOpen } from "../frame/use-open.ts";
import { Button } from "../kit/Button.tsx";
import { Field } from "../kit/Form.tsx";
import { RuledList } from "../kit/RuledList.tsx";
import { byName } from "../lib/by-name.ts";
import { ready } from "../lib/load.ts";
import { More } from "../log/Happened.tsx";
import { words } from "./groups.words.ts";

/** With more groups than this, one is looked for and not read for. */
const FEW = 8;

export default function Groups() {
  const organization = useOrganization();
  const [typed, setTyped] = useState("");
  const [search, setSearch] = useState("");
  useEffect(() => {
    const timer = setTimeout(() => setSearch(typed.trim()), 200);
    return () => clearTimeout(timer);
  }, [typed]);
  const groups = useList("/groups", {}, search === "" ? {} : { search });
  const { open, show } = useOpen();
  const { load, more } = groups;
  // Sorted once all of them are here; before that, a name could come after the end of the list.
  const all = load.state === "ready" && more === undefined;
  const counted = all && search === "";
  const [many, setMany] = useState(false);
  // Once there is a field to look with, it stays while it is used.
  if (!many && load.state === "ready" && (load.value.length > FEW || more !== undefined)) {
    setMany(true);
  }
  return (
    <Page title={words.title}>
      <div className="stack-tight">
        <PageHead
          title={counted && load.value.length > 0 ? words.count(load.value.length) : words.title}
        >
          {organization.may("manage_groups") && (
            <Button onClick={() => show("new-group")}>{words.add}</Button>
          )}
        </PageHead>
        {many && <Field name="search" label={words.search} value={typed} onChange={setTyped} />}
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
          empty={
            search === ""
              ? { title: words.empty.title, children: words.empty.detail }
              : { title: words.nobody }
          }
          selected={open}
          onOpen={show}
        />
        <More of={groups} />
      </div>
    </Page>
  );
}
