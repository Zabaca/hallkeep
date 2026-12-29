import type { Answer } from "../api/client.ts";
import { useOrganization } from "../api/organization.ts";
import type { Read } from "../api/read.ts";
import { Lines } from "../app/Lines.tsx";
import { Handle } from "../app/Page.tsx";
import { ProblemView } from "../kit/ProblemView.tsx";
import { moment } from "../people/moment.ts";
import { words } from "./Leaving.words.ts";

export type Dates = Read<Answer<"get", "/leaving">>;
type Dated = Answer<"get", "/leaving">["items"][number];

/** A date that did not go as it was set is for owners to read. */
const isForOwners = (one: Dated) => one.date.held || one.was_owner_by_then;

/** Who leaves in the next two weeks, and for owners what did not go as it was set. */
export const Leaving = ({ of }: { of: Dates }) => {
  const { role } = useOrganization();
  if (of.load.state === "loading") return null;
  if (of.load.state === "failed") {
    return (
      <div className="stack-tight">
        <p>{words.unread}</p>
        <ProblemView problem={of.load.problem} onRetry={of.load.retry} />
      </div>
    );
  }
  const shown = of.load.value.items.filter((one) => role === "owner" || !isForOwners(one));
  if (shown.length === 0) return null;
  return (
    <section className="home-owed stack-tight" aria-label={words.title}>
      <h2>{words.title}</h2>
      <Lines label={words.title}>
        {shown.map((one) => (
          <li key={one.person.id} className="outcome">
            <p>
              <Handle kind="person" id={one.person.id} name={one.person.name} /> {said(one)}
            </p>
          </li>
        ))}
      </Lines>
    </section>
  );
};

const said = ({ date, was_owner_by_then }: Dated): string => {
  const when = moment(date.at);
  if (date.held) return words.held(when);
  return was_owner_by_then
    ? words.wasOwner(when, date.by.name ?? words.somebody)
    : words.leaves(when);
};
