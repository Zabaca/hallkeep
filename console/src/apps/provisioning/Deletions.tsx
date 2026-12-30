import { useState } from "react";
import { useApi } from "../../api/organization.ts";
import { type Read, readAgain } from "../../api/read.ts";
import { Confirm } from "../../kit/Confirm.tsx";
import { ProblemError } from "../../lib/problem.ts";
import { moment } from "../../people/moment.ts";
import type { Look, Preview, Provisioning } from "./looked.ts";
import { Counted, useIsOver } from "./Preview.tsx";
import { words } from "./Questions.words.ts";

/** What a preview would delete: the names, and a yes of its own, which counts after the one to the rest. */
export const Deletions = ({
  is,
  last,
  look,
}: {
  is: Provisioning;
  last: Preview;
  look: Read<Look>;
}) => {
  const api = useApi();
  const say = words.deletions;
  const many = last.counts.delete;
  const isOver = useIsOver(last.good_until);
  /** By its id: the API has said that it is not what would be deleted any more. */
  const [outdated, setOutdated] = useState<string>();
  if (last.deletions_agreed_at !== null)
    return <p role="status">{say.said(many, moment(last.deletions_agreed_at))}</p>;
  if (outdated === last.id) return <p role="status">{say.old}</p>;
  if (many === 0 || isOver || is.state !== "on") return null;
  const agree = async () => {
    const at = { app: is.app.id, preview: last.id };
    const path = "/apps/{app}/provisioning/preview/{preview}/yes";
    try {
      // Where nothing else is to be done, the yes to the rest was never asked for. The API wants it first.
      if (last.agreed_at === null) await api.post(path, at, { part: "usual" });
      look.put(await api.post(path, at, { part: "deletions" }));
    } catch (thrown) {
      const isOld = thrown instanceof ProblemError && thrown.problem.code === "preview_outdated";
      if (isOld) setOutdated(last.id);
      // The first of the two may have been taken.
      readAgain();
      if (!isOld) throw thrown;
      return;
    }
    readAgain();
  };
  return (
    <>
      {/* Before the yes to the rest they stand in the preview above. */}
      {last.agreed_at !== null && (
        <>
          <h3>{say.title(many)}</h3>
          <div className="looked">
            <Counted is={is} last={last} kind="delete" few={many <= 10} />
          </div>
        </>
      )}
      <div className="buttons">
        <Confirm
          trigger={say.trigger(many)}
          title={say.ask(many, is.app.title)}
          lost={[say.lost]}
          yes={{ label: say.yes, busyLabel: words.saying, action: agree }}
          no={say.no}
        />
      </div>
    </>
  );
};
