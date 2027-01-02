import type { Answer } from "../api/client.ts";
import { useApi, useOrganization } from "../api/organization.ts";
import type { Read } from "../api/read.ts";
import { Lines } from "../app/Lines.tsx";
import { ActionButton } from "../kit/Button.tsx";
import { ProblemView } from "../kit/ProblemView.tsx";
import { words } from "./Restored.words.ts";

export type Restore = Answer<"get", "/restore">;

/** What came back with a backup and only people can judge, until an owner says that it was looked at. */
export const Restored = ({ of, onDone }: { of: Read<Restore>; onDone: () => unknown }) => {
  const api = useApi();
  const { role } = useOrganization();
  if (of.load.state === "loading") return null;
  if (of.load.state === "failed") {
    return <ProblemView problem={of.load.problem} onRetry={of.load.retry} />;
  }
  const { restored_at, known_until, to_look_at } = of.load.value;
  if (restored_at === null) return null;
  return (
    <section className="home-owed stack-tight" aria-label={words.title}>
      <h2>{words.title}</h2>
      <p>{words.since(restored_at, known_until)}</p>
      <p>{words.left}</p>
      <Lines label={words.title}>
        {to_look_at.map((one) => (
          <li key={one.code} className="outcome">
            <p>
              {one.what} <span className="soft">{one.who}</span>
            </p>
            <p>
              <a href={one.page}>{words.links[one.code] ?? words.look}</a>
            </p>
          </li>
        ))}
      </Lines>
      {role === "owner" ? (
        <>
          <p>{words.doneMeans}</p>
          <ActionButton
            label={words.done}
            busyLabel={words.saying}
            action={async () => {
              of.put(await api.post("/restore/done", {}, undefined));
              onDone();
            }}
          />
        </>
      ) : (
        <p>{words.byOwner}</p>
      )}
    </section>
  );
};
