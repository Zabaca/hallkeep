import { useRef } from "react";
import { useApi, useOrganization } from "../api/organization.ts";
import { type Read, readAgain, useRead } from "../api/read.ts";
import { addressIn } from "../app/areas.ts";
import { Section } from "../app/Page.tsx";
import { ActionButton } from "../kit/Button.tsx";
import { ProblemView } from "../kit/ProblemView.tsx";
import { Values } from "../kit/Values.tsx";
import { moveFocus } from "../lib/focus.ts";
import { ready } from "../lib/load.ts";
import { say } from "../lib/say.ts";
import { words } from "./Outside.words.ts";
import { type Login, whereItLeads } from "./outside.ts";

/**
 * Turning one on. What it does is said here in full, and the button under it is the yes, held to the version that the
 * page shows. It takes an owner who signed in lately: the server says so where they did not.
 */
export const TurnOn = ({ login, read }: { login: Login; read: Read<Login> }) => {
  const api = useApi();
  const organization = useOrganization();
  const at = { outside_login: login.id };
  const rules = useRead("/rules", {});
  const came = useRead("/outside-logins/{outside_login}/let-in", at);
  const box = useRef<HTMLDivElement>(null);
  const is = rules.load.state === "ready" ? rules.load.value : undefined;
  const connected = came.load.state === "ready" ? came.load.value.people.connected : undefined;
  // The server's own words where everybody joins; else it says nothing of them until the login is on.
  const joins = login.notes.find((note) => note.code === "who_joins")?.detail ?? words.on.invited;
  const second = is?.second_step === true;
  const turnOn = async () => {
    // The button goes with it, so the focus goes to the top of what then stands here.
    const thing = box.current?.closest<HTMLElement>(".leaf-thing");
    await api.post("/outside-logins/{outside_login}/turn-on", at, undefined as never, {
      version: read.version,
    });
    say(words.on.turned(login.title));
    await readAgain();
    moveFocus(thing);
  };
  return (
    <div ref={box}>
      <Section title={words.on.title}>
        <p>{login.who_could_come}</p>
        <p>{joins}</p>
        <Values
          label={words.on.leads}
          of={ready(whereItLeads(login, organization.may("read_audit_log")))}
        />
        <p>{words.on.believed}</p>
        {connected !== undefined && connected > 0 && <p>{words.on.before(connected)}</p>}
        {is !== undefined && !second && !is.methods.includes("outside_login") && (
          <p>{words.on.rulesTake}</p>
        )}
        {rules.load.state === "failed" && <ProblemView problem={rules.load.problem} />}
        {second && (
          <p>
            {words.on.second}{" "}
            <a href={`${addressIn(organization.name, "settings")}?open=setting.signin`}>
              {words.on.rules}
            </a>
          </p>
        )}
        {organization.role !== "owner" && <p>{words.on.owner}</p>}
        {organization.role === "owner" && is !== undefined && !second && (
          <ActionButton
            tone="main"
            label={words.on.turnOn(login.title)}
            busyLabel={words.on.turning}
            action={turnOn}
          />
        )}
      </Section>
    </div>
  );
};
