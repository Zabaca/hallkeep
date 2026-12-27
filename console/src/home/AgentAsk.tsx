import { useOrganization } from "../api/organization.ts";
import type { components } from "../api/schema.ts";
import { Handle } from "../app/Page.tsx";
import { Request } from "../kit/Requests.tsx";
import { until } from "../people/moment.ts";
import { inReach, type Role } from "../people/roles.ts";
import { words } from "./AgentAsk.words.ts";

export type Approval = components["schemas"]["Approval"];

/** Whether someone with this role may answer it. The page of the request has the last word. */
export const answers = (role: Role, of: Approval): boolean => inReach(role, [of.needs_role]);

/**
 * What an agent asks for. The yes is given on the page of the request alone, which says all of it. Its
 * first sentence is as the API gives it, with what others wrote in quotes.
 */
export const AgentAsk = ({ of }: { of: Approval }) => {
  const mine = answers(useOrganization().role, of);
  const [first, ...more] = of.says;
  const person = of.on_word_of;
  return (
    <Request
      ask={{
        id: of.id,
        quiet: !mine,
        sentence: (
          <>
            {words.agent} “<bdi>{of.agent.name}</bdi>” {words.asks}
          </>
        ),
        consequence: first,
        note: (
          <>
            {more.length > 0 && `${words.more(more.length)} `}
            {person === null ? (
              words.atTheMachine
            ) : (
              <>
                <Handle kind="person" id={person.id} name={person.name} /> {words.answersFor}
              </>
            )}{" "}
            {words.open(until(of.expires_at))}
            {!mine && ` ${words.whoAnswers[of.needs_role] ?? ""}`}
          </>
        ),
        choice: { read: mine ? words.readAndAnswer : words.read, href: of.page },
      }}
    />
  );
};
