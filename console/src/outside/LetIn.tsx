import { useRef, useState } from "react";
import { useApi, useOrganization } from "../api/organization.ts";
import { readAgain, useRead } from "../api/read.ts";
import type { components } from "../api/schema.ts";
import { addressIn } from "../app/areas.ts";
import { Lines } from "../app/Lines.tsx";
import { Handle, Section } from "../app/Page.tsx";
import { ActionButton } from "../kit/Button.tsx";
import { Checks } from "../kit/Form.tsx";
import { ProblemView } from "../kit/ProblemView.tsx";
import { moveFocus } from "../lib/focus.ts";
import { say } from "../lib/say.ts";
import { words } from "./Outside.words.ts";
import { customersOf, type Login, notCounted } from "./outside.ts";

type Said = components["schemas"]["OutsideLoginLetIn"];

/**
 * Whom it let in, and turning it off. Off works at once: nothing waits for the counts to come, since the other
 * server may have been broken into.
 */
export const LetIn = ({ login }: { login: Login }) => {
  const api = useApi();
  const organization = useOrganization();
  const at = { outside_login: login.id };
  const read = useRead("/outside-logins/{outside_login}/let-in", at);
  const [ticked, setTicked] = useState<readonly string[]>([]);
  const said = read.load.state === "ready" ? read.load.value : undefined;
  // With the last one that is on, the rules stop naming an outside login.
  const all = useRead("/outside-logins", {});
  const rules = useRead("/rules", {});
  const last =
    login.enabled &&
    all.load.state === "ready" &&
    !all.load.value.logins.some((one) => one.enabled && one.id !== login.id) &&
    rules.load.state === "ready" &&
    rules.load.value.methods.includes("outside_login");
  const box = useRef<HTMLDivElement>(null);
  const some = said !== undefined && (said.people.connected > 0 || said.agents.length > 0);
  if (!login.enabled && !some && read.load.state !== "failed") return null;
  const agents = said?.agents ?? [];
  const log = addressIn(organization.name, "audit-log");
  // One that is off already stays so, and the agents end all the same.
  const turnOff = async () => {
    const body = ticked.length > 0 ? { end_agents: [...ticked] } : {};
    // The button goes with it, so the focus goes to the top of what now stands here.
    const thing = box.current?.closest<HTMLElement>(".leaf-thing");
    await api.post("/outside-logins/{outside_login}/turn-off", at, body);
    setTicked([]);
    await readAgain();
    moveFocus(thing);
  };
  return (
    <div ref={box}>
      <Section title={login.enabled ? words.off.title : words.off.letIn}>
        {login.enabled && <p>{words.off.does}</p>}
        {login.enabled && login.customers_of.length > 0 && (
          <p>{words.customers.off(customersOf(login))}</p>
        )}
        {last && <p>{words.off.lastOne}</p>}
        {read.load.state === "failed" && (
          <ProblemView problem={read.load.problem} onRetry={read.load.retry} />
        )}
        {said !== undefined && <Counts said={said} />}
        {organization.may("manage_agents") && agents.length > 0 && (
          <Checks
            name="end_agents"
            legend={words.off.agents}
            help={words.off.agentsHelp(said?.agents_in_all ?? agents.length)}
            value={ticked}
            onChange={setTicked}
            options={agents.map((agent) => ({
              id: agent.id,
              label: words.off.end(agent.name),
              note: agent.says,
            }))}
          />
        )}
        {!login.enabled && agents.length > 0 && !organization.may("manage_agents") && (
          <>
            <p>{words.off.goOn(said?.agents_in_all ?? agents.length)}</p>
            <Lines label={words.off.agents}>
              {agents.map((agent) => (
                <li key={agent.id}>
                  <Handle kind="agent" id={agent.id} name={agent.name} />
                </li>
              ))}
            </Lines>
          </>
        )}
        {!login.enabled && ticked.length > 0 && (
          <ActionButton
            tone="danger"
            label={words.off.endThem(ticked.length)}
            busyLabel={words.off.ending}
            action={async () => {
              await turnOff();
              say(words.off.ended(ticked.length));
            }}
          />
        )}
        {login.enabled && (
          <ActionButton
            tone="danger"
            label={words.off.turnOff(login.title)}
            busyLabel={words.off.turning}
            action={async () => {
              await turnOff();
              say(words.off.turned(login.title));
            }}
          />
        )}
        {said !== undefined && <Who said={said} />}
        <p>
          {words.off.more} <a href={log}>{words.off.log}</a>
        </p>
      </Section>
    </div>
  );
};

const Counts = ({ said }: { said: Said }) => {
  const { people } = said;
  if (people.connected === 0) return <p>{words.off.nobody}</p>;
  const lines = [
    words.off.connected(people.connected),
    people.no_way > 0 && words.off.noWay(people.no_way),
    ...notCounted(people),
  ].filter((line) => line !== false);
  return <p>{lines.join(" ")}</p>;
};

const Who = ({ said }: { said: Said }) =>
  said.people.connected === 0 ? null : (
    <Lines label={words.off.who}>
      {said.connected.map((one) => (
        <li key={one.member}>
          <Handle kind="person" id={one.member} name={one.name} />
        </li>
      ))}
    </Lines>
  );
