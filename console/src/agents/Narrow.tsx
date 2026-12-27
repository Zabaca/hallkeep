import { useList } from "../api/read.ts";
import { Choice } from "../apps/Choice.tsx";
import { Advanced } from "../kit/Advanced.tsx";
import { Checks } from "../kit/Form.tsx";
import type { FieldOf } from "../save/use-saving.ts";
import { words } from "./Key.words.ts";
import "../apps/apps.css";

export const USUAL_DAYS = "90";
const DAYS = ["7", "30", USUAL_DAYS, "365"] as const;

/** What narrows a key, behind Advanced: only these apps, and for how long. */
export const Narrow = ({
  apps,
  days,
  changes,
  open,
}: {
  /** Whether it stands open. Left out, it is open when something in it is not the usual. */
  open?: boolean | undefined;
  apps: FieldOf<readonly string[]>;
  days: FieldOf<string>;
  /** Whether it changes anything at all. Only then is there something to narrow to some apps. */
  changes: boolean;
}) => {
  const all = useList("/apps", {});
  const offered = all.load.state === "ready" ? all.load.value : [];
  const narrowed = changes && apps.value.length > 0;
  const unusual = Number(narrowed) + Number(days.value !== USUAL_DAYS);
  const some = changes && offered.length > 0;
  return (
    <Advanced count={some ? 2 : 1} unusual={unusual} open={open ?? (unusual > 0 || undefined)}>
      {some && (
        <Checks
          name={apps.name}
          legend={words.apps}
          help={words.appsHelp}
          options={offered.map((app) => ({ id: app.id, label: app.title }))}
          value={apps.value}
          onChange={apps.onChange}
        />
      )}
      <Choice
        name={days.name}
        legend={words.days}
        // Also how long the key before worked, when that is none of these.
        options={[...new Set<string>([...DAYS, days.value])]
          .sort((a, b) => Number(a) - Number(b))
          .map((id) => ({ id, label: words.day(Number(id)) }))}
        value={days.value}
        onChange={days.onChange}
      />
    </Advanced>
  );
};
