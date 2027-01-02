import type { Answer } from "../api/client.ts";
import { useApi, useOrganization } from "../api/organization.ts";
import { readAgain, useRead } from "../api/read.ts";
import { addressIn } from "../app/areas.ts";
import { Section } from "../app/Page.tsx";
import { theDate } from "../apps/when.ts";
import { Confirm } from "../kit/Confirm.tsx";
import { ProblemView } from "../kit/ProblemView.tsx";
import { moveFocus } from "../lib/focus.ts";
import { say } from "../lib/say.ts";
import { words } from "./Accounts.words.ts";
import { inReach } from "./roles.ts";

type Person = Answer<"get", "/people/{person}">;

/**
 * What somebody is known by at other login servers, and removing one that was never theirs. Those that they took off
 * are here too: nobody else can connect one while it is written down to them. Nothing shows where there is none.
 */
export const Accounts = ({ person }: { person: Person }) => {
  const organization = useOrganization();
  const api = useApi();
  const read = useRead("/people/{person}/outside-accounts", { person: person.id });
  const logins = useRead("/outside-logins", {});
  const accounts = read.load.state === "ready" ? read.load.value.accounts : [];
  // Whoever may not see them is told nothing, as where there is none.
  if (read.load.state === "failed" && read.load.problem.code !== "not_permitted") {
    return (
      <Section title={words.title}>
        <ProblemView problem={read.load.problem} onRetry={read.load.retry} />
      </Section>
    );
  }
  if (accounts.length === 0) return null;
  // Your own is on your own page.
  const may = inReach(organization.role, person.roles) && organization.caller.id !== person.id;
  const takesAnybody = (id: string) =>
    logins.load.state === "ready" &&
    logins.load.value.logins.some((one) => one.id === id && one.lets_in === "everybody");
  const log = addressIn(organization.name, "audit-log");
  return (
    <Section title={words.title}>
      <ul className="lines" aria-label={words.title}>
        {accounts.map((account) => {
          const none = account.login_removed ? words.loginRemoved : words.takenOff;
          const login = account.login?.title ?? none(account.issuer);
          const date = theDate(account.connected_at);
          const lost =
            account.login === null
              ? [words.apps(person.name)]
              : [
                  words.removeLost(person.name),
                  words.signedOut(person.name),
                  words.apps(person.name),
                  words.onlyWay,
                  ...(takesAnybody(account.login.id) ? [words.asNew(account.login.title)] : []),
                ];
          return (
            <li key={account.id}>
              <span className="line-what">
                {login}
                <br />
                <span className="soft">{words.since(date)}</span>
                {account.address !== null && (
                  <>
                    <br />
                    <span className="soft">{account.address}</span>
                  </>
                )}
                {account.login_removed && (
                  <>
                    <br />
                    <span className="soft">{words.stays}</span>
                  </>
                )}
              </span>
              {/* By that row somebody who was ended is known again, so nothing leads to removing it. */}
              {may && !account.login_removed && (
                <Confirm
                  tone="plain"
                  trigger={words.notIt}
                  triggerSaid={words.notItSaid(login, date)}
                  title={
                    account.login === null
                      ? words.removeTakenOff(person.name, date)
                      : words.removeTitle(account.login.title, person.name, date)
                  }
                  lost={lost}
                  note={
                    <>
                      {words.note} <a href={log}>{words.log}</a>
                    </>
                  }
                  no={words.keep}
                  yes={{
                    label: words.yes,
                    busyLabel: words.removing,
                    action: async () => {
                      const at = { person: person.id, outside_account: account.id };
                      await api.remove("/people/{person}/outside-accounts/{outside_account}", at);
                      say(words.removed(person.name));
                      await readAgain();
                      // The button went with its row, so the focus goes to the top of the person.
                      const thing = document.querySelector<HTMLElement>(".leaf-thing[tabindex]");
                      requestAnimationFrame(() => moveFocus(thing));
                    },
                  }}
                />
              )}
            </li>
          );
        })}
      </ul>
    </Section>
  );
};
