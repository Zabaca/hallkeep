import { useState } from "react";
import { useApi } from "../../api/organization.ts";
import { type Read, readAgain, useList } from "../../api/read.ts";
import { Confirm } from "../../kit/Confirm.tsx";
import { ProblemError } from "../../lib/problem.ts";
import { moment } from "../../people/moment.ts";
import type { Look, Preview, Provisioning } from "./looked.ts";
import { Counted, PAGE, useIsOver } from "./Preview.tsx";
import { words } from "./Questions.words.ts";
import { deletedBy } from "./questions.ts";

/** What a preview would delete: the names, and a yes of its own, which counts after the one to the rest. */
export const Deletions = ({
  is,
  last,
  look,
  setGone,
}: {
  is: Provisioning;
  last: Preview;
  look: Read<Look>;
  /** What is said when the dialog was open and what it asked about was no more what would be deleted. */
  setGone: (said: string | undefined) => void;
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
    setGone(undefined);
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
        {/* By its preview: with another one it goes, or a yes would be to accounts that nobody has read there. */}
        <Ask
          key={last.id}
          app={is.app}
          last={last}
          agree={agree}
          onGone={(isUnsure) => setGone(isUnsure ? say.unsure : say.gone)}
        />
      </div>
    </>
  );
};

const Ask = ({
  app,
  last,
  agree,
  onGone,
}: {
  app: Provisioning["app"];
  last: Preview;
  agree: () => Promise<void>;
  onGone: (isUnsure: boolean) => void;
}) => {
  const say = words.deletions;
  const many = last.counts.delete;
  const path = "/apps/{app}/provisioning/preview/{preview}/lines";
  const { load } = useList(path, { app: app.id, preview: last.id }, { kind: "delete" }, PAGE);
  return (
    <Confirm
      trigger={say.trigger(many)}
      title={say.ask(many, app.title)}
      lost={load.state === "ready" ? deletedBy(last, load.value) : []}
      note={load.state === "failed" ? say.unread : say.lost(many)}
      yes={{ label: say.yes, busyLabel: words.saying, action: agree }}
      no={say.no}
      waits={load.state !== "ready"}
      onGone={onGone}
    />
  );
};
