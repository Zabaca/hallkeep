import { useList } from "../api/read.ts";
import { Advanced } from "../kit/Advanced.tsx";
import { Checks } from "../kit/Form.tsx";
import type { FieldOf } from "../save/use-saving.ts";
import { words } from "./Key.words.ts";
import { Unasked } from "./Unasked.tsx";
import "../apps/apps.css";

export const USUAL_DAYS = "90";
/** What narrows a key to some apps, behind Advanced. */
export const Narrow = ({
  apps,
  changes,
  open,
}: {
  /** Whether it stands open. Left out, it is open when something in it is not the usual. */
  open?: boolean | undefined;
  apps: FieldOf<readonly string[]>;
  /** Whether it changes anything at all. Only then is there something to narrow to some apps. */
  changes: boolean;
}) => {
  const all = useList("/apps", {});
  const offered = all.load.state === "ready" ? all.load.value : [];
  const unusual = Number(apps.value.length > 0);
  if (!changes || offered.length === 0) return null;
  return (
    <Advanced count={1} unusual={unusual} open={open ?? (unusual > 0 || undefined)}>
      <Checks
        name={apps.name}
        legend={words.apps}
        help={words.appsHelp}
        options={offered.map((app) => ({ id: app.id, label: app.title }))}
        value={apps.value}
        onChange={apps.onChange}
      />
      <Unasked apps={apps.value} />
    </Advanced>
  );
};
