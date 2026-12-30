import { useApi } from "../../api/organization.ts";
import { type Read, readAgain, useList } from "../../api/read.ts";
import { Confirm } from "../../kit/Confirm.tsx";
import { ProblemError } from "../../lib/problem.ts";
import type { Line, Look, Preview, Provisioning } from "./looked.ts";
import { Counted, PAGE, useIsOver } from "./Preview.tsx";
import { words } from "./Questions.words.ts";

/** What came of the yes to the deletions of this preview. */
export interface Deleted {
  id: string;
  says: string;
}

/** So many are named in the dialog. */
const NAMED = 10;

const nameOf = ({ person, address, step }: Line): string => {
  const { whose, nobody } = words.deletions;
  const account = step?.account;
  return person === null
    ? whose(account?.name ?? nobody, account?.user_name ?? null)
    : whose(person.name, address);
};

/** What a preview would delete: the names, and a yes of its own, which counts after the one to the rest. */
export const Deletions = ({
  is,
  last,
  look,
  deleted,
  onDeleted,
  onGone,
}: {
  is: Provisioning;
  last: Preview;
  look: Read<Look>;
  deleted: Deleted | undefined;
  onDeleted: (deleted: Deleted) => void;
  /** The dialog was open, and what it asked about is no more what would be deleted. */
  onGone: () => void;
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
        {/* By its preview: with another one it goes, or a yes would be to accounts that nobody has read there. */}
        <Ask key={last.id} app={is.app} last={last} agree={agree} onGone={onGone} />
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
  onGone: () => void;
}) => {
  const say = words.deletions;
  const many = last.counts.delete;
  const path = "/apps/{app}/provisioning/preview/{preview}/lines";
  const { load } = useList(path, { app: app.id, preview: last.id }, { kind: "delete" }, PAGE);
  const named = load.state === "ready" ? load.value.slice(0, NAMED).map(nameOf) : [];
  return (
    <Confirm
      trigger={say.trigger(many)}
      title={say.ask(many, app.title)}
      lost={[
        ...named,
        ...(named.length > 0 && many > named.length ? [say.more(many - named.length)] : []),
      ]}
      note={load.state === "failed" ? say.unread : say.lost(many)}
      yes={{ label: say.yes, busyLabel: words.saying, action: agree }}
      no={say.no}
      waits={load.state !== "ready"}
      onGone={onGone}
    />
  );
};
