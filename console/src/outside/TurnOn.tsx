import { useRef, useState } from "react";
import { useApi, useOrganization } from "../api/organization.ts";
import { type Read, readAgain, useRead } from "../api/read.ts";
import { addressIn } from "../app/areas.ts";
import { Section } from "../app/Page.tsx";
import { ActionButton, buttonClass } from "../kit/Button.tsx";
import { ProblemView } from "../kit/ProblemView.tsx";
import { Values } from "../kit/Values.tsx";
import { moveFocus } from "../lib/focus.ts";
import { ready } from "../lib/load.ts";
import { ProblemError } from "../lib/problem.ts";
import { say } from "../lib/say.ts";
import { words } from "./Outside.words.ts";
import { customersOf, type Login, whereItLeads } from "./outside.ts";
import { words as saml } from "./Saml.words.ts";
import { Believed } from "./SamlBelieved.tsx";
import { NOTHING_SAID, type Said, turnsOn, unsaid } from "./saml.ts";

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
  // What was ticked counts for the login as it was read, and for no other.
  const [ticked, setTicked] = useState<{ version: typeof read.version; said: Said }>();
  const said = ticked?.version === read.version && ticked ? ticked.said : NOTHING_SAID;
  const server = login.saml;
  const lastBy = server?.last_try?.by;
  const byAnother = server !== null && lastBy?.id !== organization.caller.id;
  const turnOn = async () => {
    const lacks = server === null ? undefined : unsaid(server, said);
    if (lacks !== undefined) {
      throw new ProblemError({ code: "value_missing", title: lacks, detail: "" });
    }
    // The button goes with it, so the focus goes to the top of what then stands here.
    const thing = box.current?.closest<HTMLElement>(".leaf-thing");
    const body = server === null ? (undefined as never) : turnsOn(server, said);
    const sent = api.post("/outside-logins/{outside_login}/turn-on", at, body, {
      version: read.version,
    });
    await sent.catch(async (thrown) => {
      // Somebody may have changed or tried it meanwhile. The next press is on what stands there now.
      if (server !== null) await readAgain();
      throw thrown;
    });
    say(words.on.turned(login.title));
    await readAgain();
    moveFocus(thing);
  };
  return (
    <div ref={box}>
      <Section title={words.on.title}>
        {server !== null && (
          <p>
            <b>{saml.on.notAudited}</b> {saml.on.notAuditedMore}
          </p>
        )}
        <p>{login.who_could_come}</p>
        <p>{joins}</p>
        <Values
          label={words.on.leads}
          of={ready(whereItLeads(login, organization.may("read_audit_log")))}
        />
        <p>{words.on.believed}</p>
        {connected !== undefined && connected > 0 && <p>{words.on.before(connected)}</p>}
        {login.customers_of.length > 0 && <p>{words.customers.on(customersOf(login))}</p>}
        {is !== undefined && !second && !is.methods.includes("outside_login") && (
          <p>{words.on.rulesTake}</p>
        )}
        {rules.load.state === "failed" && (
          <ProblemView problem={rules.load.problem} onRetry={rules.load.retry} />
        )}
        {second && (
          <p>
            {words.on.second}{" "}
            <a href={`${addressIn(organization.name, "settings")}?open=setting.signin`}>
              {words.on.rules}
            </a>
          </p>
        )}
        {organization.role !== "owner" && <p>{words.on.owner}</p>}
        {organization.role === "owner" && !second && byAnother && (
          <>
            <p>{saml.on.anothers(lastBy?.name ?? saml.on.somebody)}</p>
            <p>
              <a
                className={buttonClass("main")}
                href={login.try_address}
                target="_blank"
                rel="noopener"
              >
                {words.one.tryIt}
              </a>
            </p>
          </>
        )}
        {organization.role === "owner" && !second && !byAnother && server !== null && (
          <>
            <p>{saml.on.read}</p>
            <Believed
              server={server}
              said={said}
              say={(said) => setTicked({ version: read.version, said })}
            />
          </>
        )}
        {organization.role === "owner" && is !== undefined && !second && !byAnother && (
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
