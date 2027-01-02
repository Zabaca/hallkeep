import type { Answer } from "../api/client.ts";
import { useApi, useOrganization } from "../api/organization.ts";
import { readAgain, useList, useRead } from "../api/read.ts";
import { addressIn } from "../app/areas.ts";
import { Handle, Section, Thing } from "../app/Page.tsx";
import { inASentence, theDate } from "../apps/when.ts";
import { useOpen } from "../frame/use-open.ts";
import { Advanced } from "../kit/Advanced.tsx";
import { Button } from "../kit/Button.tsx";
import { Confirm } from "../kit/Confirm.tsx";
import { ready } from "../lib/load.ts";
import { Happened } from "../log/Happened.tsx";
import { inReach } from "../people/roles.ts";
import { useUnseen } from "../save/unseen.ts";
import { words } from "./Agent.words.ts";
import { AppList } from "./AppList.tsx";
import { answered } from "./answered.ts";
import { words as area } from "./area.words.ts";
import { doing, endsSoon, type Key, lessened, mostOf, sameReach, working } from "./does.ts";
import { madeInPlace } from "./keys.ts";
import { Unasked } from "./Unasked.tsx";
import { whenUsed } from "./used.ts";
import { Waits } from "./Waits.tsx";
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
          {it.ended_at === null && <Older agent={it} />}
          <Did id={it.id} />
          {it.ended_at === null ? <Live agent={it} /> : <Over at={it.ended_at} />}
        </>
      )}
    </Thing>
  );
}

const ownKeys = (of: Shown): Key[] => of.keys.filter((key) => key.agent.id === of.id);

/** Nobody changes an agent whose role is above their own, such as an owner's when they are no owner. */
const useMayChange = (agent: Shown): boolean => {
  const organization = useOrganization();
  return organization.may("manage_agents") && inReach(organization.role, [agent.role]);
};

/** The keys that were made with these, for other agents: they go on when one of these is ended. */
const madeMore = (agent: Shown): boolean => agent.keys.length > ownKeys(agent).length;

/**
 * The keys that the newest one was made to take the place of and that still work, with the way to end
 * them. Whoever has just made a new one, for a key that leaked as for any, sees this first and need not
 * know where keys are.
 */
const Older = ({ agent }: { agent: Shown }) => {
  const api = useApi();
  const may = useMayChange(agent);
  // A key that nobody saw takes the place of none.
  const unseen = new Set(useUnseen().all.map((one) => ("key" in one ? one.key : undefined)));
  const [newest, ...rest] = working(ownKeys(agent)).filter((key) => !unseen.has(key.id));
  if (!may || newest === undefined) return null;
  const older = madeInPlace.has(newest.id) ? rest : rest.filter((key) => sameReach(key, newest));
  const [one] = older;
  if (one === undefined) return null;
  const n = older.length;
  const when = inASentence(one.created_at);
  return (
    <Section title={words.old.title(n)}>
      <p>{words.old.next(agent.name, n)}</p>
      {older.map((key) => (
        <p key={key.id} className="soft">
          {words.old.which(
            inASentence(key.created_at),
            key.last_used_at === null ? null : whenUsed(key.last_used_at),
          )}
        </p>
      ))}
      <div className="buttons">
        <Confirm
          trigger={words.old.end(n)}
          title={n === 1 ? words.endKey.ask(when, false) : words.old.ask(n)}
          lost={[n === 1 ? words.endKey.stops : words.old.stops]}
          note={madeMore(agent) ? words.endKey.others : undefined}
          no={words.old.no(n)}
          yes={{
            label: words.old.yes(n),
            busyLabel: words.endKey.busy,
            action: async () => {
              for (const key of older) await api.remove("/keys/{key}", { key: key.id });
              await readAgain();
            },
          }}
        />
      </div>
    </Section>
  );
};

const Did = ({ id }: { id: string }) =>
  useOrganization().may("read_audit_log") ? <Lately id={id} /> : null;

const Lately = ({ id }: { id: string }) => {
  const organization = useOrganization();
  const log = useList("/audit-log", {}, { actor: id }, 5);
  const asked = useRead("/approvals", {}, { limit: 200 });
  const { load } = log;
  const said =
    load.state === "ready" && asked.load.state === "ready"
      ? ready(answered(load.value, asked.load.value.items, organization.caller.id))
      : load;
  return (
    <Section title={words.did}>
      <Happened of={{ ...log, load: said }} none={words.nothingYet} />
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
  const manages = organization.may("manage_agents");
  const may = useMayChange(agent);
  const own = ownKeys(agent);
  const most = mostOf(own);
  const made = madeMore(agent);
  const works = working(own);
  const several = works.length > 1;
  const newest = several ? works[0] : undefined;
  const keys = (
    <ul className="keys">
      {own.map((key) => (
        <li key={key.id}>
          <OneKey of={key} may={may} made={made} newest={key.id === newest?.id} />
        </li>
      ))}
    </ul>
  );
  return (
    <>
      <Section title={words.may}>
        <May own={own} most={most} />
        <Health own={own} most={most} />
        {!may && <p className="soft">{manages ? words.above : words.only}</p>}
        {may && <NewKeyButton id={agent.id} />}
        {/* More than one that works is nothing to fold away. */}
        {several ? (
          <>
            <h3>{words.keys}</h3>
            {keys}
          </>
        ) : (
          own.length > 0 && (
            <Advanced count={own.length} holds={words.held(own.length)}>
              <h3>{words.keys}</h3>
              {keys}
            </Advanced>
          )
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

const changesSomething = (key: Key): boolean => ["changes", "all"].includes(doing(key));

/**
 * What all its keys can do together: the apps of each that changes something, and everything as soon
 * as one of them has no limit. Then whether what is risky waits.
 */
const May = ({ own, most }: { own: readonly Key[]; most: Key | undefined }) => {
  const organization = useOrganization();
  const settings = useRead("", {});
  const changing = own.filter(changesSomething);
  const unlimited = mostOf(changing.filter((key) => key.apps === null));
  const apps = [
    ...new Map(changing.flatMap((key) => key.apps ?? []).map((app) => [app.id, app])).values(),
  ];
  const changes = unlimited !== undefined || apps.length > 0;
  const waits = settings.load.state === "ready" ? settings.load.value.agents_need_approval : null;
  const what = () => {
    if (unlimited !== undefined) return <p>{words.does[doing(unlimited)]}</p>;
    if (changing.length === 0) {
      return <p>{words.does[most === undefined ? "nothing" : doing(most)]}</p>;
    }
    if (apps.length === 0) return <p>{words.noApps}</p>;
    return (
      <>
        <p>{words.apps}</p>
        <AppList of={apps} />
        <p>{words.rest}</p>
      </>
    );
  };
  return (
    <>
      {what()}
      <Unasked apps={apps.map((app) => app.id)} />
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
      {changes && waits !== null && <Waits off={!waits} />}
      {most !== undefined && lessened(most) && <p>{words.lessened}</p>}
    </>
  );
};

/** Whoever made a key, as the thing it is. */
const Maker = ({ of }: { of: Key["made_by"] }) =>
  of.id === null || of.name === null || (of.kind !== "person" && of.kind !== "agent") ? (
    of.name
  ) : (
    <Handle kind={of.kind} id={of.id} name={of.name} />
  );

/** When it was used and until when it works, or why it does nothing and what to do. */
const Health = ({ own, most }: { own: readonly Key[]; most: Key | undefined }) => {
  const may = useOrganization().may("manage_agents");
  const used = own
    .map((key) => key.last_used_at)
    .filter((at) => at !== null)
    .sort()
    .at(-1);
  if (most === undefined || most.does === null) {
    return (
      <>
        {most === undefined || most.made_by.name === null ? (
          <p>{words.why.ended}</p>
        ) : (
          <p>
            <Maker of={most.made_by} /> {words.why.maker}
          </p>
        )}
        {!may && <p>{words.why.askAdmin}</p>}
      </>
    );
  }
  const works = working(own);
  const count = works.length;
  // With several, each has its date in the list, and the newest is the one that is meant to stay.
  const last = count > 1 ? (works[0] ?? most) : most;
  const date = theDate(last.expires_at);
  return (
    <>
      <p>{used === undefined ? words.never(count) : words.used(whenUsed(used))}</p>
      {count > 1 && <p>{words.several(count)}</p>}
      {count === 1 && !endsSoon(last.expires_at) && <p>{words.ends(date)}</p>}
      {endsSoon(last.expires_at) && <p>{count > 1 ? words.newestSoon(date) : words.soon(date)}</p>}
    </>
  );
};

const OneKey = ({
  of,
  may,
  made,
  newest,
}: {
  of: Key;
  may: boolean;
  made: boolean;
  newest: boolean;
}) => {
  const api = useApi();
  const when = inASentence(of.created_at);
  const line = [
    area.short[doing(of)],
    words.keyLine.ends(theDate(of.expires_at)),
    of.last_used_at === null ? words.keyLine.never : words.keyLine.used(whenUsed(of.last_used_at)),
  ].join(" · ");
  const narrows = !of.read_only && of.role !== "auditor";
  return (
    <div className="stack-tight">
      <div>
        <p>{words.key(when, newest)}</p>
        <p className="soft">{line}</p>
        {of.made_by.name === null ? (
          <p className="soft">{words.keyLine.operator}</p>
        ) : (
          <p className="soft">
            {words.keyLine.by} <Maker of={of.made_by} />
          </p>
        )}
      </div>
      {narrows && of.apps === null && <p>{words.keyLine.everyApp}</p>}
      {narrows && of.apps?.length === 0 && <p>{words.keyLine.gone}</p>}
      {narrows && of.apps !== null && of.apps.length > 0 && (
        <div>
          <p>{words.keyLine.apps}</p>
          <AppList of={of.apps} />
        </div>
      )}
      {may && (
        <div className="buttons">
          <Confirm
            trigger={words.endKey.trigger}
            title={words.endKey.ask(when, newest)}
            lost={[words.endKey.stops]}
            note={made ? words.endKey.others : undefined}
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
  const asked = useRead("/approvals", {}, { waiting: true });
  const others = Map.groupBy(
    agent.keys.filter((key) => key.agent.id !== agent.id),
    (key) => key.agent.name,
  );
  // Its own, and those asked with a key that ends with it. Where they cannot all be counted, none is
  // named.
  const requests = () => {
    if (asked.load.state !== "ready" || asked.load.value.next !== null) return [words.end.whatever];
    const dropped = asked.load.value.items.filter(
      (one) => one.agent.id === agent.id || agent.keys.some((key) => key.id === one.key),
    ).length;
    return dropped === 0 ? [] : [words.end.requests(dropped)];
  };
  const lost = [
    words.end.own(ownKeys(agent).length),
    ...[...others].map(([name, keys]) => words.end.other(name, keys.length)),
    ...requests(),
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
