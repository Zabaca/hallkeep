import { useOpen } from "../frame/use-open.ts";
import { Icon } from "../kit/Icon.tsx";
import { clockTime, dayName } from "../lib/time.ts";
import { type AuditEntry, Sentence } from "../log/Sentence.tsx";
import { words } from "./Audit.words.ts";

/** The address part that opens an entry: the API finds one only by its moment. */
export const entryThing = (entry: AuditEntry) => `entry.${entry.id}@${entry.at}`;

/**
 * The log under its days. The time of a line opens its entry, and is the line's own stop for a
 * keyboard; on a phone an arrow at the right edge does it too, for a thumb.
 */
export const Entries = ({ entries }: { entries: AuditEntry[] }) => {
  const { open, show } = useOpen();
  const now = new Date();
  const days = Map.groupBy(entries, (entry) => dayName(new Date(entry.at), now));
  return (
    <div className="entries">
      {[...days].map(([day, on]) => (
        <section key={day}>
          <h2>{day}</h2>
          <ul>
            {on.map((entry) => {
              const thing = entryThing(entry);
              const when = clockTime(new Date(entry.at));
              return (
                <li key={entry.id}>
                  <button
                    type="button"
                    className="entry-when"
                    data-thing={thing}
                    aria-label={words.open(when)}
                    aria-current={open === thing || undefined}
                    onClick={() => show(thing)}
                  >
                    <time dateTime={entry.at}>{when}</time>
                  </button>
                  <p className="theirs">
                    <Sentence entry={entry} />
                  </p>
                  {/* The same as the time, for a thumb: a keyboard has the time. */}
                  <button
                    type="button"
                    className="entry-arrow"
                    tabIndex={-1}
                    aria-hidden="true"
                    onClick={() => show(thing)}
                  >
                    <Icon name="job" />
                  </button>
                </li>
              );
            })}
          </ul>
        </section>
      ))}
    </div>
  );
};
