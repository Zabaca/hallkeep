import { useRef, useState } from "react";
import { useApi } from "../../../api/organization.ts";
import { ActionButton } from "../../../kit/Button.tsx";
import { ProblemError } from "../../../lib/problem.ts";
import { Tick } from "../../Tick.tsx";
import { words } from "./Certificate.words.ts";
import type { Done } from "./EachApp.tsx";
import { type App, isBelow, type Key, leaveAtOnce, stillThere } from "./keys.ts";

/**
 * Somebody else may have the key: what they can do until the certificate is out of each app, and the way to have every
 * app go over at once. `out` are those that let nobody in after that.
 */
export const Theft = ({
  old,
  trust,
  out,
  stolen,
  isOther,
  shut,
  done,
}: {
  old: Key;
  trust: readonly App[];
  out: readonly App[];
  /** The fingerprint of each key that this was pressed for on this visit, by its id. */
  stolen: Map<string, string>;
  /** There is a new one already, and this is about the one from before. */
  isOther: boolean;
  /** The one that apps would go over to does not open: which of the two it is. */
  shut: "new" | "old" | undefined;
  done: Done;
}) => {
  const api = useApi();
  // A tick is for the apps that it named. Once another one is among them, it is to be given again.
  const these = out.map((app) => app.id).join(" ");
  const [known, setKnown] = useState<string>();
  const knows = known === these;
  // Where it stopped halfway they are changed already, and do not have the new one all the same.
  const changed = useRef(new Map<string, App>());
  const alone = out.length === 1 ? out[0]?.title : undefined;
  const act = () => {
    if (out.length > 0 && !knows) {
      throw new ProblemError({ code: "value_missing", title: words.tickFirst, detail: "" });
    }
    const titles = trust.map((app) => app.title);
    const goes = () => {
      if (old.certificate !== null) stolen.set(old.id, old.certificate.fingerprint);
      for (const app of out) changed.current.set(app.id, app);
    };
    return done(
      leaveAtOnce(api, old, { all: trust, stop: out }, goes),
      (now) => {
        // One that was removed still trusts the old one, and is not answered with the new one.
        const those = stillThere(now, [...changed.current.values()]);
        those.sort((one, other) => one.localeCompare(other));
        return words.outNow(titles, those, [...stolen.values()], isBelow(now));
      },
      { old },
    );
  };
  return (
    <details className="connection">
      <summary>{words.somebody}</summary>
      <div className="stack-tight">
        {trust.length > 0 && (
          <>
            <p>{words.theft(trust.length)}</p>
            <ul>
              {trust.map((app) => (
                <li key={app.id}>{app.title}</li>
              ))}
            </ul>
          </>
        )}
        {isOther && out.length > 1 && <p>{words.still(out.map((app) => app.title).join(", "))}</p>}
        {isOther && <p>{words.otherKey}</p>}
        {shut !== undefined ? (
          <p>
            <b>{words.shutFirst(shut === "new")}</b>
          </p>
        ) : (
          <>
            {out.length > 0 && (
              <Tick
                name="knows"
                label={words.know(out.length, alone)}
                note={words.knowNote}
                value={knows}
                onChange={(is) => setKnown(is ? these : undefined)}
              />
            )}
            <ActionButton
              tone="danger"
              label={words.allNow(out.length, alone, !isOther && out.length === 0)}
              busyLabel={words.changing}
              action={act}
            />
          </>
        )}
      </div>
    </details>
  );
};
