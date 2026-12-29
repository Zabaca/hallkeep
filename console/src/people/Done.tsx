import { useState } from "react";
import { useApi, useOrganization } from "../api/organization.ts";
import { readAgain } from "../api/read.ts";
import { ProblemView } from "../kit/ProblemView.tsx";
import { useAction } from "../lib/use-action.ts";
import type { Departure } from "./departure.ts";
import { words } from "./Left.words.ts";
import { makerOf } from "./maker.ts";
import { useSaid } from "./use-opened-to-print.ts";

/** What a line of the report is ticked by, and whether it is. */
type Tickable = Pick<Departure["keys"][number], "line" | "ticked">;

/**
 * The tick of a line that needs a person. It changes nothing but the report. It can be set by whoever
 * may end people, where the report is written down; whoever only reads is told who set it.
 */
export const Done = ({
  report,
  of,
  what,
}: {
  report: Departure;
  of: Tickable;
  /** Which line, for someone who hears the box and not the line around it. */
  what: string;
}) => {
  const api = useApi();
  const organization = useOrganization();
  const { busy, problem, run } = useAction();
  const { onPaper, when } = useSaid();
  // What was just asked for is shown at once, until the report says what became of it.
  const [asked, setAsked] = useState(false);
  const { line, ticked } = of;
  if (line === null) return null;
  const by =
    ticked === null
      ? undefined
      : words.done.by(
          makerOf(organization, ticked.by, onPaper) ?? words.done.somebody,
          when(ticked.at),
        );
  if (!organization.may("manage_people") || report.kept_until === null) {
    return by === undefined ? null : <p className="soft">{by}</p>;
  }
  const set = async (done: boolean) => {
    const person = report.person.id;
    if (done) await api.put("/people/{person}/departure/ticks", { person }, { line });
    else await api.remove("/people/{person}/departure/ticks", { person }, undefined, { line });
    await readAgain();
  };
  return (
    <>
      <label className="check under">
        <input
          type="checkbox"
          aria-label={words.done.what(what)}
          aria-disabled={busy || undefined}
          checked={busy ? asked : ticked !== null}
          onChange={(event) => {
            if (busy) return;
            const done = event.target.checked;
            setAsked(done);
            run(() => set(done));
          }}
        />
        <b>{words.done.label}</b>
        {by !== undefined && <span className="soft">{by}</span>}
      </label>
      {problem !== undefined && <ProblemView problem={problem} />}
    </>
  );
};
