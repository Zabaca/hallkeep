import { useApi, useOrganization } from "../api/organization.ts";
import { type Read, readAgain, useRead } from "../api/read.ts";
import { Section, Thing } from "../app/Page.tsx";
import { theDate } from "../apps/when.ts";
import { useOpen } from "../frame/use-open.ts";
import { buttonClass } from "../kit/Button.tsx";
import { Confirm } from "../kit/Confirm.tsx";
import { CopyAs } from "../kit/CopyAs.tsx";
import { Values } from "../kit/Values.tsx";
import { moveFocus } from "../lib/focus.ts";
import { ready } from "../lib/load.ts";
import { say } from "../lib/say.ts";
import { words as area } from "./area.words.ts";
import { LetIn } from "./LetIn.tsx";
import { words } from "./Outside.words.ts";
import { commandOf, type Login, notCounted, stageOf, whatIsSet, whereItLeads } from "./outside.ts";
import { Settings } from "./Settings.tsx";
import { TurnOn } from "./TurnOn.tsx";

const under = (login: Login) => {
  const stage = stageOf(login);
  if (stage !== "ready") return words.one.under[stage];
  return words.one.under.ready(theDate(login.tried_at ?? ""));
};

/** One outside login: what is to be done with it next, and then what is set. */
export default function OutsideLogin({ id }: { id: string }) {
  const read = useRead("/outside-logins/{outside_login}", { outside_login: id });
  const all = useRead("/outside-logins", {});
  const kinds = all.load.state === "ready" ? all.load.value.kinds : [];
  return (
    <Thing of={read.load} kind={area.one} title={(it) => it.title} under={under}>
      {(login) => (
        <Whole
          login={login}
          read={read}
          foundAt={kinds.find((one) => one.kind === login.kind)?.found_at}
        />
      )}
    </Thing>
  );
}

const Whole = ({
  login,
  read,
  foundAt,
}: {
  login: Login;
  read: Read<Login>;
  foundAt: string | undefined;
}) => {
  const api = useApi();
  const organization = useOrganization();
  const may = organization.may("change_organization");
  const { close } = useOpen();
  const stage = stageOf(login);
  // What goes with it is read before there is a yes to its removal.
  const came = useRead("/outside-logins/{outside_login}/let-in", { outside_login: login.id });
  const counts = came.load.state === "ready" ? came.load.value : undefined;
  // Nothing of it is set up or removed here (ticket 45).
  if (stage === "saml") return <p>{words.one.saml}</p>;
  const address = ready([
    { label: words.one.returnLabel, value: login.return_address, exact: true },
  ]);
  const command = commandOf(login);
  return (
    <>
      {may && stage === "missing" && (
        <Section title={words.one.returnTitle(words.names[login.kind])}>
          <Values label={words.one.returnLabel} of={address} />
          {foundAt !== undefined && <p>{foundAt}</p>}
        </Section>
      )}
      {may && stage === "untried" && (
        <Section title={words.one.tryTitle}>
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
          <p className="soft">{words.one.tryNote}</p>
        </Section>
      )}
      {may && stage === "ready" && <TurnOn login={login} read={read} />}
      {may && <LetIn login={login} />}
      <Section title={words.one.settings}>
        {may ? <Settings login={login} read={read} /> : <p>{words.one.cannot}</p>}
        {stage === "on" && (
          <Values
            label={words.one.set}
            of={ready([
              ...whereItLeads(login, organization.may("read_audit_log")),
              ...whatIsSet(login),
            ])}
          />
        )}
        {stage !== "missing" && <Values label={words.one.returnLabel} of={address} />}
        {may && stage === "ready" && (
          <p>
            <a href={login.try_address} target="_blank" rel="noopener">
              {words.one.tryAgain}
            </a>
          </p>
        )}
      </Section>
      <div className="buttons">
        {command !== undefined && <CopyAs command={command} />}
        {may && !login.enabled && (
          <Confirm
            trigger={words.one.remove(login.title)}
            title={words.one.removeTitle(login.title)}
            lost={[
              words.one.removeLost,
              ...(counts?.people.connected
                ? [words.one.removePeople(counts.people.connected)]
                : []),
              ...(counts?.people.no_way ? [words.off.noWay(counts.people.no_way)] : []),
              ...(counts?.people.connected ? notCounted(counts.people) : []),
              ...(counts?.agents_in_all ? [words.one.removeAgents(counts.agents_in_all)] : []),
            ]}
            waits={counts === undefined}
            unread={came.load.state === "failed" ? came.load : undefined}
            no={words.one.keep(login.title)}
            yes={{
              label: words.one.remove(login.title),
              busyLabel: words.one.removing,
              action: async () => {
                const at = { outside_login: login.id };
                await api.remove("/outside-logins/{outside_login}", at, { version: read.version });
                say(words.one.removed(login.title));
                close();
                await readAgain();
                // The page closed under the dialog, when nothing behind it could take the focus yet.
                requestAnimationFrame(() => moveFocus(document.getElementById("main")));
              },
            }}
          />
        )}
      </div>
    </>
  );
};
