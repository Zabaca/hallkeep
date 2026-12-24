import type { Load } from "../lib/load.ts";
import { words as advanced } from "./Advanced.words.ts";
import { Breakable } from "./Breakable.tsx";
import { CopyButton } from "./CopyButton.tsx";
import { type Empty, Loaded } from "./Loaded.tsx";
import { words } from "./Values.words.ts";
import "./Values.css";

export interface Value {
  label: string;
  /** Null when it is set but not shown, such as a secret; `note` then says what is known. */
  value: string | null;
  note?: string | undefined;
  /** An exact string: shown in the mono face, with a button to copy it. */
  exact?: boolean | undefined;
  unusual?: boolean | undefined;
}

/** Names and their values in ruled lines. */
export const Values = ({
  label,
  of,
  empty = { title: words.none },
}: {
  label: string;
  of: Load<Value[]>;
  empty?: Empty | undefined;
}) => (
  <Loaded of={of} what={label.toLowerCase()} empty={empty} rows={4}>
    {(values) => (
      <dl className="values" aria-label={label}>
        {values.map((item) => (
          <div key={item.label} className="value">
            <dt>
              {item.label}
              {item.unusual === true && <span className="unusual">{advanced.marked}</span>}
            </dt>
            <dd>
              {item.value === null ? (
                <span>{item.note ?? words.set}</span>
              ) : (
                <>
                  {item.exact === true ? (
                    <span className="mono">
                      <Breakable text={item.value} />
                    </span>
                  ) : (
                    <span>{item.value}</span>
                  )}
                  {item.exact === true && <CopyButton text={item.value} what={item.label} />}
                </>
              )}
            </dd>
          </div>
        ))}
      </dl>
    )}
  </Loaded>
);
