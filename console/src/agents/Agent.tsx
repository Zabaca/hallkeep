import type { Answer } from "../api/client.ts";
import { useApi, useOrganization } from "../api/organization.ts";
import { readAgain, useList, useRead } from "../api/read.ts";
import { addressIn } from "../app/areas.ts";
import { Section, Thing } from "../app/Page.tsx";
import { inASentence, theDate } from "../apps/when.ts";
import { useOpen } from "../frame/use-open.ts";
import { Advanced } from "../kit/Advanced.tsx";
import { Button } from "../kit/Button.tsx";
import { Confirm } from "../kit/Confirm.tsx";
import { Happened } from "../log/Happened.tsx";
import { inReach } from "../people/roles.ts";
import { words } from "./Agent.words.ts";
import { words as area } from "./area.words.ts";
import { doing, endsSoon, type Key, lessened, mostOf } from "./does.ts";
import "./agents.css";

type Shown = Answer<"get", "/agents/{agent}">;

/** An agent beside the list: what it did, what it may do now, and how it ends. */
export default function Agent({ id }: { id: string }) {
  const agent = useRead("/agents/{agent}", { agent: id });
  return (
    <Thing
      of={agent.load}
      kind={words.kind}
      title={(it) => it.name}
      under={(it) => {
        if (it.ended_at !== null) return undefined;
        const most = mostOf(ownKeys(it));
        return area.short[most === undefined ? "nothing" : doing(most)];
      }}
    >
      {(it) => (
        <>
          <Did id={it.id} />
          {it.ended_at === null ? <Live agent={it} /> : <Over at={it.ended_at} />}
        </>
      )}
    </Thing>
  );
}

const ownKeys = (of: Shown): Key[] => of.keys.filter((key) => key.agent.id === of.id);

const Did = ({ id }: { id: string }) =>
  useOrganization().may("read_audit_log") ? <Lately id={id} /> : null;

const Lately = ({ id }: { id: string }) => {
  const organization = useOrganization();
  const log = useList("/audit-log", {}, { actor: id }, 5);
  return (
    <Section title={words.did}>
      <Happened of={log} none={words.nothingYet} />
      {log.load.state === "ready" && log.load.value.length > 0 && (
        <p>
          <a href={`${addressIn(organization.name, "audit-log")}?who=agent.${id}`}>{words.all}</a>
        </p>
      )}
    </Section>
  );
};

const Over = ({ at }: { at: string }) => {
  const organization = useOrganization();
  const { show } = useOpen();
  return (
    <>
      <p>{words.over(theDate(at))}</p>
      {organization.may("manage_agents") && (
        <div className="buttons">
          <Button onClick={() => show("new-agent")}>{area.adding}</Button>
        </div>
      )}
    </>
  );
};

const Live = ({ agent }: { agent: Shown }) => {
  const organization = useOrganization();
  // Nobody changes an agent whose role is above their own, such as an owner's when they are no owner.
  const manages = organization.may("manage_agents");
  const may = manages && inReach(organization.role, [agent.role]);
  const own = ownKeys(agent);
  const most = mostOf(own);
  const does = most === undefined ? "nothing" : doing(most);
  return (
    <>
      <Section title={words.may}>
        <p>{words.does[does]}</p>
        <Limits of={most} />
        <Health own={own} most={most} />
        {!may && <p className="soft">{manages ? words.above : words.only}</p>}
        {may && <NewKeyButton id={agent.id} />}
        {own.length > 0 && (
          <Advanced count={own.length} holds={words.held(own.length)}>
            <h3>{words.keys}</h3>
            <ul className="keys">
              {own.map((key) => (
                <li key={key.id}>
                  <OneKey of={key} may={may} />
                </li>
              ))}
            </ul>
          </Advanced>
        )}
      </Section>
      {may && <End agent={agent} />}
    </>
  );
};

const NewKeyButton = ({ id }: { id: string }) => {
  const { show } = useOpen();
  return (
    <div className="buttons">
      <Button onClick={() => show(`new-key.${id}`)}>{words.newKey}</Button>
    </div>
  );
};

/** What narrows it: the apps that it changes, and whether what is risky waits. */
const Limits = ({ of }: { of: Key | undefined }) => {
  const organization = useOrganization();
  const settings = useRead("", {});
  if (of === undefined) return null;
  const does = doing(of);
  const changes = does === "changes" || does === "all";
  const waits = settings.load.state === "ready" ? settings.load.value.agents_need_approval : null;
  return (
    <>
      {changes && of.apps !== null && (
        <p>
          {of.apps.length === 0 ? words.noApps : words.apps(of.apps.map((a) => a.title).join(", "))}
        </p>
      )}
      {changes && waits === true && <p>{words.waits}</p>}
      {changes && waits === false && (
        <p>
          {words.noWait}{" "}
          {organization.may("change_organization") && (
            <a href={`${addressIn(organization.name, "settings")}?open=setting.agents`}>
              {words.noWaitChange}
            </a>
          )}
        </p>
      )}
      {lessened(of) && <p>{words.lessened}</p>}
    </>
  );
};

/** When it was used and until when it works, or why it does nothing and what to do. */
const Health = ({ own, most }: { own: readonly Key[]; most: Key | undefined }) => {
  const may = useOrganization().may("manage_agents");
  const used = own
    .map((key) => key.last_used_at)
    .filter((at) => at !== null)
    .sort()
    .at(-1);
  if (most === undefined || most.does === null) {
    const why = () => {
      if (most === undefined) return words.why.ended;
      const by = most.made_by.name;
      return by === null ? words.why.ended : words.why.maker(by);
    };
    return (
      <>
        <p>{why()}</p>
        {!may && <p>{words.why.askAdmin}</p>}
      </>
    );
  }
  const date = theDate(most.expires_at);
  const working = own.filter((key) => key.does !== null).length;
  return (
    <>
      <p>{used === undefined ? words.never : words.used(inASentence(used))}</p>
      <p>
        {working > 1
          ? words.several(working, date)
          : endsSoon(most.expires_at)
            ? words.soon(date)
            : words.ends(date)}
      </p>
    </>
  );
};

const OneKey = ({ of, may }: { of: Key; may: boolean }) => {
  const api = useApi();
  const by = of.made_by.name;
  const line = [
    area.short[doing(of)],
    words.keyLine.ends(theDate(of.expires_at)),
    of.last_used_at === null
      ? words.keyLine.never
      : words.keyLine.used(inASentence(of.last_used_at)),
    by === null ? words.keyLine.operator : words.keyLine.by(by),
  ].join(" · ");
  return (
    <div className="stack-tight">
      <div>
        <p>{words.key(theDate(of.created_at))}</p>
        <p className="soft">{line}</p>
      </div>
      {may && (
        <div className="buttons">
          <Confirm
            trigger={words.endKey.trigger}
            title={words.endKey.ask}
            lost={[words.endKey.stops]}
            no={words.endKey.no}
            yes={{
              label: words.endKey.yes,
              busyLabel: words.endKey.busy,
              action: async () => {
                await api.remove("/keys/{key}", { key: of.id });
                await readAgain();
              },
            }}
          />
        </div>
      )}
    </div>
  );
};

/** What ends with it, named before it does. */
const End = ({ agent }: { agent: Shown }) => {
  const api = useApi();
  const others = Map.groupBy(
    agent.keys.filter((key) => key.agent.id !== agent.id),
    (key) => key.agent.name,
  );
  const lost = [
    words.end.own(ownKeys(agent).length),
    ...[...others].map(([name, keys]) => words.end.other(name, keys.length)),
    words.end.requests,
  ];
  return (
    <Section title={words.end.title}>
      <p>{words.end.detail}</p>
      <div className="buttons">
        <Confirm
          trigger={words.end.trigger(agent.name)}
          title={words.end.ask(agent.name)}
          lost={lost}
          no={words.end.no(agent.name)}
          yes={{
            label: words.end.yes,
            busyLabel: words.end.busy,
            action: async () => {
              await api.remove("/agents/{agent}", { agent: agent.id });
              await readAgain();
            },
          }}
        />
      </div>
    </Section>
  );
};
