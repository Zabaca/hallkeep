import type { Load } from "../lib/load.ts";
import { Icon } from "./Icon.tsx";
import { type Empty, Loaded } from "./Loaded.tsx";
import { Name, type Named } from "./Name.tsx";
import "./RuledList.css";

export interface State {
  tone: "ok" | "bad" | "plain";
  text: string;
}

export interface Row extends Named {
  id: string;
  meta?: string | undefined;
  state?: State | undefined;
  /** What is not there any more: its mark is not in the colour of those that are. */
  gone?: boolean | undefined;
}

export const StateText = ({ tone, text }: State) => (
  <span className={`state state-${tone}`}>
    {tone !== "plain" && <Icon name={tone} />}
    {text}
  </span>
);

/** A list in ruled lines. With `onOpen` each line opens its thing beside the list. */
export const RuledList = ({
  label,
  of,
  empty,
  selected,
  onOpen,
}: {
  label: string;
  of: Load<Row[]>;
  empty: Empty;
  selected?: string | undefined;
  onOpen?: ((id: string) => void) | undefined;
}) => (
  <Loaded of={of} what={label.toLowerCase()} empty={empty} rows={5}>
    {(rows) => (
      <ul className="ruled" aria-label={label}>
        {rows.map((row) => {
          const inside = (
            <>
              <span className={row.gone === true ? "row-name gone" : "row-name"}>
                <Name kind={row.kind} name={row.name} />
              </span>
              {row.meta !== undefined && <span className="row-meta">{row.meta}</span>}
              {row.state !== undefined && <StateText {...row.state} />}
            </>
          );
          return (
            <li key={row.id}>
              {onOpen === undefined ? (
                <div className="row">{inside}</div>
              ) : (
                <button
                  type="button"
                  className="row"
                  data-thing={row.id}
                  aria-current={selected === row.id || undefined}
                  onClick={() => onOpen(row.id)}
                >
                  {inside}
                </button>
              )}
            </li>
          );
        })}
      </ul>
    )}
  </Loaded>
);
