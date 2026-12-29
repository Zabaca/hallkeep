import type { Answer } from "../api/client.ts";
import { useOrganization } from "../api/organization.ts";
import { type Read, useRead } from "../api/read.ts";
import { Section, Thing } from "../app/Page.tsx";
import { useOpen } from "../frame/use-open.ts";
import { Button } from "../kit/Button.tsx";
import { HappenedTo } from "../log/Happened.tsx";
import { Belongs } from "./Belongs.tsx";
import { Details } from "./Details.tsx";
import { Left } from "./Left.tsx";
import { words as left } from "./Left.words.ts";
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
  return (
    <>
      {!reach && organization.may("manage_people") && <p>{words.above}</p>}
      <Opens id={it.id} />
      <Belongs person={it} />
      <Signing person={it} />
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
