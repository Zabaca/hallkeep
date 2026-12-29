import { useState } from "react";
import { useApi } from "../../../api/organization.ts";
import { ActionButton } from "../../../kit/Button.tsx";
import { ProblemError } from "../../../lib/problem.ts";
import { Tick } from "../../Tick.tsx";
import { words } from "./Certificate.words.ts";
import type { Done } from "./EachApp.tsx";
import { type App, type Key, leaveAtOnce } from "./keys.ts";

/**
 * Somebody may have the key: what they can do until the certificate is out of each app, and the way to have every
 * app go over at once. `out` are those that let nobody in after that.
 */
export const Theft = ({
  old,
  trust,
  out,
  more,
  isOther,
  done,
}: {
  old: Key;
  trust: readonly App[];
  out: number;
  more: boolean;
  /** There is a new one already, and this is about the one from before. */
  isOther: boolean;
  done: Done;
}) => {
  const api = useApi();
  const [knows, setKnows] = useState(false);
  const act = () => {
    if (out > 0 && !knows) {
      throw new ProblemError({ code: "value_missing", title: words.tickFirst, detail: "" });
    }
    return done(leaveAtOnce(api, old), words.outNow(out, more));
  };
  return (
    <details className="connection">
      <summary>{words.somebody}</summary>
      <div className="stack-tight">
        {trust.length > 0 && (
          <>
            <p>{words.theft(trust.length, more)}</p>
            <ul>
              {trust.map((app) => (
                <li key={app.id}>{app.title}</li>
              ))}
            </ul>
          </>
        )}
        {isOther && <p>{words.otherKey}</p>}
        {out > 0 && (
          <Tick
            name="knows"
            label={words.know(out, more)}
            note={words.knowNote}
            value={knows}
            onChange={setKnows}
          />
        )}
        <ActionButton
          tone="danger"
          label={words.allNow(out, more)}
          busyLabel={words.changing}
          action={act}
        />
      </div>
    </details>
  );
};
