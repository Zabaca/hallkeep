import { Fragment, useRef, useSyncExternalStore } from "react";
import { useOrganization } from "../api/organization.ts";
import { useList } from "../api/read.ts";
import { ListHeading, Page } from "../app/Page.tsx";
import { Button, buttonClass } from "../kit/Button.tsx";
import { Loaded } from "../kit/Loaded.tsx";
import { subscribeAddress, tellAddress } from "../lib/address-bar.ts";
import { dayName } from "../lib/time.ts";
import { More } from "../log/Happened.tsx";
import type { AuditEntry } from "../log/Sentence.tsx";
import { dayOf, words } from "./Audit.words.ts";
import { Entries } from "./Entries.tsx";
import { type Filters, filtersIn, queryOf, withFilter } from "./filters.ts";
import { kinds } from "./kinds.words.ts";
import { Look } from "./Look.tsx";
import { NameOf } from "./names.tsx";
import "../kit/Button.css";
import "./Audit.css";

/** How many entries are read at once: quick however long the log is. */
const PAGE = 50;
/** How much of a name the title holds; the words under it hold all of it. */
const IN_TITLE = 40;

const useFilters = () => {
  const search = useSyncExternalStore(subscribeAddress, () => window.location.search);
  const set = <K extends keyof Filters>(key: K, value: Filters[K]) => {
    // An entry opened before the filter changed is closed by dropping it from this address, not
    // by going back, which would bring the old filter with it.
    window.history.replaceState(null, "", withFilter(window.location.href, key, value));
    tellAddress();
  };
  return { filters: filtersIn(search), set };
};

/** Who did that, and when: sentences, one field to look with, and the whole of it as a file. */
export default function Audit() {
  const organization = useOrganization();
  const { filters, set } = useFilters();
  const query = queryOf(filters);
  const log = useList("/audit-log", {}, query as never, PAGE);
  const filtered = Object.keys(query).length > 0;
  /** What the title last said, which stays while the next is read: it moves once, not twice. */
  const said = useRef<{ filters: Filters; entries: AuditEntry[]; more: boolean }>(undefined);
  if (log.load.state === "ready") {
    said.current = { filters, entries: log.load.value, more: log.more !== undefined };
  }
  const title = log.load.state === "failed" ? undefined : said.current;
  const exported = new URLSearchParams(
    Object.entries(query).flatMap(([name, value]) => [value].flat().map((one) => [name, one])),
  ).toString();

  const clear = () => {
    for (const key of ["who", "about", "kind", "from", "to"] as const) set(key, undefined);
  };

  return (
    <Page title={words.tab}>
      <div className="stack-tight">
        {/* A title of two lines would push the field down from under a finger. */}
        <ListHeading
          className="theirs"
          data-coming={(log.load.state === "loading" && said.current === undefined) || undefined}
        >
          {title === undefined ? words.tab : <Said {...title} />}
        </ListHeading>
        <Look filters={filters} set={set}>
          <Loaded of={log.load} what={words.tab} rows={5}>
            {(entries) =>
              entries.length > 0 ? (
                <Entries entries={entries} />
              ) : filtered ? (
                <div className="empty">
                  <p className="empty-title">{words.nothing.title}</p>
                  <Button onClick={clear}>{words.nothing.clear}</Button>
                </div>
              ) : (
                <p>{words.none.title}</p>
              )
            }
          </Loaded>
          <More of={log} />
        </Look>
        <div className="buttons">
          <a
            className={buttonClass()}
            href={`/api/v1/organizations/${organization.id}/audit-log/export${exported === "" ? "" : `?${exported}`}`}
            download="audit-log.jsonl"
          >
            {words.export}
          </a>
        </div>
      </div>
    </Page>
  );
}

/** The state of what is shown: how many, of what, by whom, about what and since when. */
const Said = ({
  filters,
  entries,
  more,
}: {
  filters: Filters;
  entries: AuditEntry[];
  more: boolean;
}) => {
  const { who, about, kind, from, to } = filters;
  if (who === undefined && about === undefined && kind === undefined && !from && !to) {
    const now = new Date();
    const today = dayName(now, now);
    const count = entries.filter((one) => dayName(new Date(one.at), now) === today).length;
    return words.today(count, more && count === entries.length);
  }
  const { one, many } = (kind === undefined ? undefined : kinds[kind]?.look) ?? words.thing;
  const parts = [
    words.counted(entries.length, more, one, many),
    who !== undefined && (
      <>
        {words.by} <NameOf chosen={who} most={IN_TITLE} />
      </>
    ),
    ...(about ?? []).map((one, at) => (
      <>
        {at === 0 ? words.about : words.and} <NameOf chosen={one} most={IN_TITLE} />
      </>
    )),
    from !== undefined && words.since(dayOf(from)),
    to !== undefined && words.until(dayOf(to)),
  ].filter((part) => part !== false);
  return parts.map((part, at) => (
    // biome-ignore lint/suspicious/noArrayIndexKey: the parts of a sentence never move
    <Fragment key={at}>
      {at > 0 && " "}
      {part}
    </Fragment>
  ));
};
