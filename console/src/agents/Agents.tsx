import { useEffect, useState } from "react";
import { useOrganization } from "../api/organization.ts";
import { useList } from "../api/read.ts";
import type { components } from "../api/schema.ts";
import { thingId } from "../app/areas.ts";
import { Page, PageHead } from "../app/Page.tsx";
import { theDate } from "../apps/when.ts";
import { useOpen } from "../frame/use-open.ts";
import { ActionButton, Button } from "../kit/Button.tsx";
import { Field } from "../kit/Form.tsx";
import { type Row, RuledList } from "../kit/RuledList.tsx";
import { ready } from "../lib/load.ts";
import { words } from "./Agents.words.ts";
import { words as area } from "./area.words.ts";
import { doing } from "./does.ts";
import { whenUsed } from "./used.ts";

type Agent = components["schemas"]["AgentInList"];

const PAGE = 50;
/** With more agents than this, one is looked for and not read for. */
const FEW = 8;

const rowOf = (one: Agent): Row => {
  const does = doing(one.key);
  const used = one.last_used_at === null ? words.never : words.used(whenUsed(one.last_used_at));
  const base = { id: thingId("agent", one.id), kind: "agent" as const, name: one.name };
  if (one.ended_at !== null) {
    return {
      ...base,
      meta: words.endedOn(theDate(one.ended_at)),
      state: { tone: "plain", text: words.ended },
      gone: true,
    };
  }
  if (does === "nothing") {
    return {
      ...base,
      meta: [one.key.state === "expired" ? words.keyOver : undefined, used]
        .filter(Boolean)
        .join(" · "),
      state: { tone: "bad", text: area.short.nothing },
    };
  }
  return {
    ...base,
    meta: [area.short[does], used, words.keyEnds(theDate(one.key.expires_at))].join(" · "),
  };
};

export default function Agents() {
  const organization = useOrganization();
  const { open, show } = useOpen();
  const [typed, setTyped] = useState("");
  const [search, setSearch] = useState("");
  const [ended, setEnded] = useState(false);
  useEffect(() => {
    const timer = setTimeout(() => setSearch(typed.trim()), 200);
    return () => clearTimeout(timer);
  }, [typed]);
  const query = { ...(search === "" ? {} : { search }), ...(ended ? { ended: true } : {}) };
  const agents = useList("/agents", {}, query, PAGE);
  const { load, total } = agents;
  // Once there is a field to look with, it stays while it is used.
  const [many, setMany] = useState(false);
  if (!many && total !== undefined && total > FEW) setMany(true);
  const title = () => {
    if (total === undefined || total === 0) return area.title;
    return search === "" ? words.count(total) : words.found(total);
  };
  return (
    <Page title={area.title}>
      <div className="stack-tight">
        <PageHead title={title()}>
          {organization.may("manage_agents") && (
            <Button tone="main" onClick={() => show("new-agent")}>
              {area.adding}
            </Button>
          )}
        </PageHead>
        <p>{words.what}</p>
        {many && <Field name="search" label={words.find} value={typed} onChange={setTyped} />}
        <RuledList
          label={area.title}
          of={load.state === "ready" ? ready(load.value.map(rowOf)) : load}
          empty={
            search === ""
              ? { title: words.empty.title, children: words.empty.detail }
              : { title: words.nobody.title, children: words.nobody.detail }
          }
          selected={open}
          onOpen={show}
        />
        {agents.more !== undefined && (
          <ActionButton label={words.more} busyLabel={words.getting} action={agents.more} />
        )}
        <label className="check">
          <input type="checkbox" checked={ended} onChange={(e) => setEnded(e.target.checked)} />
          <span>{words.withEnded}</span>
        </label>
      </div>
    </Page>
  );
}
