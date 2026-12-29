import type { Answer } from "../api/client.ts";
import { useApi, useOrganization } from "../api/organization.ts";
import { readAgain, useRead } from "../api/read.ts";
import { Section } from "../app/Page.tsx";
import { theDate } from "../apps/when.ts";
import { Confirm } from "../kit/Confirm.tsx";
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
  const accounts = read.load.state === "ready" ? read.load.value.accounts : [];
  if (accounts.length === 0) return null;
  // Your own is on your own page.
  const may = inReach(organization.role, person.roles) && organization.caller.id !== person.id;
  return (
    <Section title={words.title}>
      <ul className="lines" aria-label={words.title}>
        {accounts.map((account) => {
          const login = account.login?.title ?? words.takenOff(account.issuer);
          return (
            <li key={account.id}>
              <span className="line-what">
                {login}
                <br />
                <span className="soft">{words.since(theDate(account.connected_at))}</span>
                {account.address !== null && (
                  <>
                    <br />
                    <span className="soft">{account.address}</span>
                  </>
                )}
              </span>
              {may && (
                <Confirm
                  tone="plain"
                  trigger={words.notIt}
                  title={words.removeTitle(person.name)}
                  lost={[words.removeLost(person.name), words.signedOut(person.name)]}
                  note={words.note}
                  no={words.keep}
                  yes={{
                    label: words.yes,
                    busyLabel: words.removing,
                    action: async () => {
                      const at = { person: person.id, outside_account: account.id };
                      await api.remove("/people/{person}/outside-accounts/{outside_account}", at);
                      say(words.removed(person.name));
                      await readAgain();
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
