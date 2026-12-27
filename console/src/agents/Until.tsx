import { useId, useState } from "react";
import { Choice } from "../apps/Choice.tsx";
import { theDate } from "../apps/when.ts";
import type { FieldOf } from "../save/use-saving.ts";
import { words } from "./Key.words.ts";
import { USUAL_DAYS } from "./Narrow.tsx";

const DAYS = ["7", "30", USUAL_DAYS, "365"] as const;
const DAY = 24 * 60 * 60 * 1000;

/**
 * How long the key works and for which apps, said before the button that makes it, with the way to
 * change how long. The apps are chosen under Advanced.
 */
export const Until = ({
  days,
  apps,
  changes,
}: {
  days: FieldOf<string>;
  apps: readonly string[];
  /** Whether it changes anything at all. One that only reads reads every app. */
  changes: boolean;
}) => {
  const [open, setOpen] = useState(false);
  const id = useId();
  const date = theDate(new Date(Date.now() + Number(days.value) * DAY).toISOString());
  const where = () => {
    if (!changes) return "";
    return apps.length === 0 ? words.everyApp : words.chosenApps(apps.length);
  };
  return (
    <div className="stack-tight">
      <p>{words.until(date, where())}</p>
      <p>
        <button
          type="button"
          className="link-button"
          aria-expanded={open}
          aria-controls={id}
          onClick={() => setOpen(!open)}
        >
          {words.changeDays}
        </button>
      </p>
      <div id={id} hidden={!open}>
        <Choice
          name={days.name}
          legend={words.days}
          // Also how long the key before worked, when that is none of these.
          options={[...new Set<string>([...DAYS, days.value])]
            .sort((a, b) => Number(a) - Number(b))
            .map((one) => ({ id: one, label: words.day(Number(one)) }))}
          value={days.value}
          onChange={days.onChange}
        />
      </div>
    </div>
  );
};
