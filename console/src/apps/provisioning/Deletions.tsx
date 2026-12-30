import { useApi } from "../../api/organization.ts";
import { type Read, readAgain } from "../../api/read.ts";
import { Confirm } from "../../kit/Confirm.tsx";
import { ProblemError } from "../../lib/problem.ts";
import type { Look, Preview, Provisioning } from "./looked.ts";
import { Counted, useIsOver } from "./Preview.tsx";
import { words } from "./Questions.words.ts";

/** What came of the yes to the deletions of this preview. */
export interface Deleted {
  id: string;
  says: string;
}

/** What a preview would delete: the names, and a yes of its own, which counts after the one to the rest. */
export const Deletions = ({
  is,
  last,
  look,
  deleted,
  onDeleted,
}: {
  is: Provisioning;
  last: Preview;
  look: Read<Look>;
  deleted: Deleted | undefined;
  onDeleted: (deleted: Deleted) => void;
}) => {
  const api = useApi();
  const say = words.deletions;
  const many = last.counts.delete;
  const isOver = useIsOver(last.good_until);
  if (deleted?.id === last.id) return <p role="status">{deleted.says}</p>;
  if (many === 0 || isOver || is.state !== "on") return null;
  const agree = async () => {
    const at = { app: is.app.id, preview: last.id };
    const path = "/apps/{app}/provisioning/preview/{preview}/yes";
    let says: string = say.said;
    try {
      // Where nothing else is to be done, the yes to the rest was never asked for. The API wants it first.
      if (last.agreed_at === null) await api.post(path, at, { part: "usual" });
      look.put(await api.post(path, at, { part: "deletions" }));
    } catch (thrown) {
      if (!(thrown instanceof ProblemError) || thrown.problem.code !== "preview_outdated") {
        // The first of the two may have been taken.
        readAgain();
        throw thrown;
      }
      says = say.old;
    }
    onDeleted({ id: last.id, says });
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
