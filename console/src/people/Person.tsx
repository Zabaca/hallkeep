import type { ReactNode } from "react";
import type { Answer } from "../api/client.ts";
import { useApi, useOrganization } from "../api/organization.ts";
import { type Read, readAgain, useList, useRead } from "../api/read.ts";
import { Section, Thing } from "../app/Page.tsx";
import { useOpen } from "../frame/use-open.ts";
import { ActionButton, Button } from "../kit/Button.tsx";
import { HappenedTo } from "../log/Happened.tsx";
import { Accounts } from "./Accounts.tsx";
import { Belongs } from "./Belongs.tsx";
import { CustomerAccess } from "./CustomerAccess.tsx";
import { words as customer } from "./Customers.words.ts";
import { Details } from "./Details.tsx";
import { Left } from "./Left.tsx";
import { words as left } from "./Left.words.ts";
import { moment } from "./moment.ts";
import { words as nameOut } from "./NameOut.words.ts";
import { Opens } from "./Opens.tsx";
import { words } from "./Person.words.ts";
import { inReach } from "./roles.ts";
import { Signing } from "./Signing.tsx";

type Shown = Answer<"get", "/people/{person}">;

export default function Person({ id }: { id: string }) {
  const person = useRead("/people/{person}", { person: id });
  const self = useOrganization().caller.id === id;
  return (
    <Thing
      of={person.load}
      kind={words.kind}
      title={(it) => {
        if (it.ended_at === null) return it.name;
        return it.name_removed_at === null ? left.out(it.name) : nameOut.gone;
      }}
      under={(it) => {
        if (it.name_removed_at !== null) return "";
        return self ? `${it.address} · ${words.you}` : it.address;
      }}
    >
      {(it) => (it.ended_at === null ? <Here it={it} read={person} /> : <Left person={it} />)}
    </Thing>
  );
}

/** Someone who is here: what they can open first. */
const Here = ({ it, read }: { it: Shown; read: Read<Shown> }) => {
  const organization = useOrganization();
  const { show } = useOpen();
  const self = organization.caller.id === it.id;
  const reach = inReach(organization.role, it.roles);
  const may = organization.may("manage_people") && reach;
  const app = organization.customerOf ?? undefined;
  const gives = app !== undefined && organization.may("manage_access");
  return (
    <>
      {!reach && organization.may("manage_people") && <p>{words.above}</p>}
      {it.leaving !== null && <Leaves it={it} date={it.leaving} may={may} read={read} />}
      <Opens id={it.id} noneHelp={gives ? customer.noneHelp(app.title) : undefined}>
        {gives && <CustomerAccess person={it.id} app={app} />}
      </Opens>
      <Belongs person={it} />
      <Signing person={it} />
      {organization.may("change_organization") && <Accounts person={it} />}
      {organization.may("read_audit_log") && (
        <Section title={words.lately}>
          <HappenedTo id={it.id} />
        </Section>
      )}
      <Details person={it} read={read} />
      {/* The rarest and gravest thing here, at the end. The line at the top finds it too. */}
      {may && (
        <Section title={words.leaving.title}>
          <p>{self ? words.leaving.self : words.leaving.detail}</p>
          <div className="buttons">
            <Button onClick={() => show(`leaving.${it.id}`)}>
              {self ? words.leaveSelf(organization.title) : words.leave(it.name)}
            </Button>
          </div>
        </Section>
      )}
    </>
  );
};

/** That they leave, when, and the way back until then. */
const Leaves = ({
  it,
  date,
  may,
  read,
}: {
  it: Shown;
  date: NonNullable<Shown["leaving"]>;
  may: boolean;
  read: Read<Shown>;
}) => {
  const api = useApi();
  const { caller } = useOrganization();
  const self = caller.id === it.id;
  // What somebody else decided about them is not theirs to undo.
  const decided = self && !date.own && !date.held;
  const by = date.by.id === caller.id ? words.date.you : (date.by.name ?? undefined);
  const stays = async () => {
    await api.remove("/people/{person}/leaving", { person: it.id });
    await read.fresh().catch(() => undefined);
    readAgain();
  };
  const back = (
    <ActionButton label={words.date.stays} busyLabel={words.date.taking} action={stays} />
  );
  return (
    <Section title={words.date.title}>
      {date.held ? (
        <p>{words.date.held(moment(date.at))}</p>
      ) : (
        <>
          <p className="told-large">{words.date.leaves(moment(date.at))}</p>
          {by !== undefined && (
            <p className="soft">{self ? words.date.mine(by) : words.date.by(by)}</p>
          )}
        </>
      )}
      {may && decided && <p>{words.date.decided}</p>}
      {may && !decided && self && !date.own && <IfOnlyOwner id={it.id}>{back}</IfOnlyOwner>}
      {may && !decided && (!self || date.own) && back}
    </Section>
  );
};

/** What only the last owner may do about a date that somebody else set: with another one it is for that one. */
const IfOnlyOwner = ({ id, children }: { id: string; children: ReactNode }) => {
  const owners = useList("/people", {}, { role: "owner" });
  if (owners.load.state === "loading") return null;
  const others = owners.load.state === "ready" && owners.load.value.some((one) => one.id !== id);
  return others ? <p>{words.date.decided}</p> : children;
};
