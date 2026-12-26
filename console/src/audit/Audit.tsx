import { useId, useSyncExternalStore } from "react";
import { useOrganization } from "../api/organization.ts";
import { useList } from "../api/read.ts";
import { Page, PageHead } from "../app/Page.tsx";
import { useOpen } from "../frame/use-open.ts";
import { Button, buttonClass } from "../kit/Button.tsx";
import { Log } from "../kit/Log.tsx";
import { replaceAddress, subscribeAddress } from "../lib/address-bar.ts";
import { ready } from "../lib/load.ts";
import { clockTime } from "../lib/time.ts";
import { More } from "../log/Happened.tsx";
import { type AuditEntry, Sentence } from "../log/Sentence.tsx";
import { words } from "./Audit.words.ts";
import { type Filters, filtersIn, queryOf, withFilter } from "./filters.ts";
import { Picker } from "./Picker.tsx";
import "../kit/Button.css";
import "./Audit.css";

/** How many entries are read at once: quick however long the log is. */
const PAGE = 50;

const useFilters = () => {
  const search = useSyncExternalStore(subscribeAddress, () => window.location.search);
  const set = (key: keyof Filters, value: string | undefined) =>
    replaceAddress(withFilter(window.location.href, key, value));
  return { filters: filtersIn(search), set };
};

/** Who did that, and when: sentences, a line of filters, and the whole of it as a file. */
export default function Audit() {
  const organization = useOrganization();
  const { show } = useOpen();
  const { filters, set } = useFilters();
  const query = queryOf(filters);
  const log = useList("/audit-log", {}, query as never, PAGE);
  const filtered = Object.keys(query).length > 0;
  const exported = new URLSearchParams(query as Record<string, string>).toString();

  const clear = () => {
    for (const key of ["who", "about", "kind", "from", "to"] as const) set(key, undefined);
  };
  const lineOf = (entry: AuditEntry) => {
    const when = clockTime(new Date(entry.at));
    return {
      id: entry.id,
      at: entry.at,
      sentence: (
        <span className="theirs">
          <Sentence entry={entry} />{" "}
          <button
            type="button"
            className="link-button"
            data-thing={`entry.${entry.id}@${entry.at}`}
            aria-label={words.detailsSaid(when)}
            onClick={() => show(`entry.${entry.id}@${entry.at}`)}
          >
            {words.details}
          </button>
        </span>
      ),
    };
  };

  return (
    <Page title={words.title}>
      <div className="stack-tight">
        <PageHead title={words.title}>
          <a
            className={buttonClass()}
            href={`/api/v1/organizations/${organization.id}/audit-log/export${exported === "" ? "" : `?${exported}`}`}
            download="audit-log.jsonl"
          >
            {words.export}
          </a>
        </PageHead>
        <Filtering filters={filters} set={set} />
        <Log
          of={log.load.state === "ready" ? ready(log.load.value.map(lineOf)) : log.load}
          compact
          empty={
            filtered
              ? {
                  title: words.nothing.title,
                  children: <Button onClick={clear}>{words.nothing.clear}</Button>,
                }
              : words.none
          }
        />
        <More of={log} />
      </div>
    </Page>
  );
}

const Filtering = ({
  filters,
  set,
}: {
  filters: Filters;
  set: (key: keyof Filters, value: string | undefined) => void;
}) => {
  const what = useId();
  const from = useId();
  const to = useId();
  const text = words.filters;
  return (
    <search className="filters" aria-label={text.label}>
      <Picker
        label={text.who}
        of={["person", "agent"]}
        chosen={filters.who}
        onChoose={(one) => set("who", one)}
      />
      <Picker
        label={text.about}
        of={["person", "group", "app"]}
        chosen={filters.about}
        onChoose={(one) => set("about", one)}
      />
      <div className="field">
        <label htmlFor={what}>{text.what}</label>
        <select
          id={what}
          className="input"
          value={filters.kind ?? ""}
          onChange={(event) => set("kind", event.target.value)}
        >
          <option value="">{text.anything}</option>
          {words.kinds.map(([kind, label]) => (
            <option key={kind} value={kind}>
              {label}
            </option>
          ))}
        </select>
      </div>
      <div className="field">
        <label htmlFor={from}>{text.from}</label>
        <input
          id={from}
          type="date"
          className="input"
          value={filters.from ?? ""}
          onChange={(event) => set("from", event.target.value)}
        />
      </div>
      <div className="field">
        <label htmlFor={to}>{text.to}</label>
        <input
          id={to}
          type="date"
          className="input"
          value={filters.to ?? ""}
          onChange={(event) => set("to", event.target.value)}
        />
      </div>
    </search>
  );
};
