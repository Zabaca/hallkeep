import { useEffect } from "react";
import { useApi, useOrganization } from "../api/organization.ts";
import { readAgain, useRead } from "../api/read.ts";
import { ActionButton } from "../kit/Button.tsx";
import type { Load } from "../lib/load.ts";
import { useUnseen } from "../save/unseen.ts";
import { useSomebodyElse } from "../session/who.ts";
import { addressIn } from "./areas.ts";
import { words } from "./Unseen.words.ts";
import "../kit/Waiting.css";
import "./Unseen.css";

/** What the reader asked for and nobody saw. With somebody else there, nothing is said of it. */
export const Unseen = () => {
  const other = useSomebodyElse();
  const { all, forget } = useUnseen();
  if (other !== undefined) return null;
  return all.map((one) =>
    "key" in one ? (
      <LostKey key={one.key} agent={one.agent} id={one.key} done={() => forget(one)} />
    ) : (
      <LostLink key={one.invitation} id={one.invitation} done={() => forget(one)} />
    ),
  );
};

const isGone = (load: Load<unknown>) =>
  load.state === "failed" && load.problem.code.endsWith("not_found");

/** Nothing is said before it is read, nor of one that is over: that is forgotten. */
const useSaid = (load: Load<unknown>, isOver: boolean, done: () => void): boolean => {
  const over = isOver || isGone(load);
  useEffect(() => {
    if (over) done();
  }, [over, done]);
  return load.state !== "loading" && !over;
};

const LostLink = ({ id, done }: { id: string; done: () => void }) => {
  const { name } = useOrganization();
  const { load } = useRead("/invitations/{invitation}", { invitation: id });
  const it = load.state === "ready" ? load.value : undefined;
  const isOver = it !== undefined && it.state !== "open" && it.state !== "suspended";
  if (!useSaid(load, isOver, done)) return null;
  return (
    <p className="waiting unseen">
      {words.link(it?.address)}{" "}
      <a className="link-button" href={`${addressIn(name, "people")}?open=invitation.${id}`}>
        {words.open}
      </a>
    </p>
  );
};

const LostKey = ({ agent, id, done }: { agent: string; id: string; done: () => void }) => {
  const api = useApi();
  const { load } = useRead("/agents/{agent}", { agent });
  const it = load.state === "ready" ? load.value : undefined;
  const isOver = it !== undefined && !it.keys.some((key) => key.id === id && key.state === "works");
  if (!useSaid(load, isOver, done)) return null;
  return (
    <div className="waiting unseen stack-tight">
      <p>{words.key(it?.name)}</p>
      <ActionButton
        label={words.end}
        busyLabel={words.ending}
        action={async () => {
          await api.remove("/keys/{key}", { key: id });
          await readAgain();
        }}
      />
    </div>
  );
};
