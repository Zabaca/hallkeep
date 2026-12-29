import { useRef, useState } from "react";
import { useApi } from "../../../api/organization.ts";
import { ActionButton } from "../../../kit/Button.tsx";
import { ProblemError } from "../../../lib/problem.ts";
import { Tick } from "../../Tick.tsx";
import { words } from "./Certificate.words.ts";
import type { Done } from "./EachApp.tsx";
import { type App, type Key, leaveAtOnce } from "./keys.ts";

/**
 * Somebody may have the key: what they can do until the certificate is out of each app, and the way to have every
 * app go over at once. `out` are the titles of those that let nobody in after that.
 */
export const Theft = ({
  old,
  trust,
  out,
  stolen,
  isOther,
  done,
}: {
  old: Key;
  trust: readonly App[];
  out: readonly string[];
  /** The fingerprint of each key that this was pressed for on this visit, by its id. */
  stolen: Map<string, string>;
  /** There is a new one already, and this is about the one from before. */
  isOther: boolean;
  done: Done;
}) => {
  const api = useApi();
  const [knows, setKnows] = useState(false);
  // Where it stopped halfway they are changed already, and do not have the new one all the same.
  const changed = useRef(new Set<string>());
  const alone = out.length === 1 ? out[0] : undefined;
  const act = () => {
    if (out.length > 0 && !knows) {
      throw new ProblemError({ code: "value_missing", title: words.tickFirst, detail: "" });
    }
    if (old.certificate !== null) stolen.set(old.id, old.certificate.fingerprint);
    for (const title of out) changed.current.add(title);
    const those = [...changed.current].sort((one, other) => one.localeCompare(other));
    return done(
      leaveAtOnce(api, old),
      words.outNow(
        trust.map((app) => app.title),
        those,
        [...stolen.values()],
      ),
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
        {isOther && out.length > 1 && <p>{words.still(out.join(", "))}</p>}
        {isOther && <p>{words.otherKey}</p>}
        {out.length > 0 && (
          <Tick
            name="knows"
            label={words.know(out.length, alone)}
            note={words.knowNote}
            value={knows}
            onChange={setKnows}
          />
        )}
        <ActionButton
          tone="danger"
          label={words.allNow(out.length, alone, !isOther && out.length === 0)}
          busyLabel={words.changing}
          action={act}
        />
      </div>
    </details>
  );
};
